//! The amp room's page (PLAN.md P63.5): the rig on its wall, the list of rigs beside it, the player's own things along
//! the foot. New code (no Python source).
//!
//! `Page` is what the page knows beside the board that sounds: where the rig came from (`bench`), what the list shows,
//! what is open. Each part draws in the rectangle it's given and returns what was asked for (`Ask`); only `act` does it.
//! The one rule: what's drawn as the rig is `Rack::heard`, the board the engine was sent, and nothing else is.
//!
//! Seats: `songs` (the Songs tab and "In your songs") and `takes` (the loop, Record and the takes) are drawn plainly for now
//! (P63.7, P63.9).

mod foot;
mod gear;
mod insong;
mod keys;
mod list;
mod naming;
mod piece;
#[cfg(feature = "shots")]
pub mod shots;
mod songs;
mod stage;
mod takes;
#[cfg(test)]
mod tests;
mod tips;
mod top;

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Align2, Event, Painter, Rect, Response, Sense, Ui, WidgetInfo, WidgetType, pos2, vec2};
use qrs_audio::Engine;
use qrs_audio::board::played::Di;
use qrs_audio::board::{Block, Board, finish, nam};
use qrs_audio::tone::ToneSpec;
use qrs_ui::text;
use qrs_ui::tip::Tip;

use super::bench::{self, Bench, From, Now, Picked, Undos, earlier};
use super::compare::Compare;
use super::easy::{self, Easy, Make};
use super::light::{Light, Sound};
use super::line::Signal;
use super::look::{self, Type, px};
use super::parts::{self, Key, Mark, St};
use super::places::{self, PlaceKind};
use super::riff::{self, Looper};
use super::takes::Takes;
use super::{RoomView, rigs, strip};
use crate::captures::levels;
use crate::pedalboard as pb;
use crate::player::board::captures::has_cab;
use crate::player::board::change::To;
use crate::soundlinks::now_secs;
use crate::state::AppState;

pub use list::Tab;

/// What's in the middle of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum View {
    /// The whole rig.
    #[default]
    Rig,
    /// One piece, by its uid.
    Piece(u32),
    /// All your gear.
    Gear(Want),
    /// What you've recorded.
    Takes,
}

/// What the gear page is open for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Want {
    /// A look round.
    Look,
    /// A piece to go in before this one (None: at the end). `kind`: what the place is for, when it's for one kind.
    Add {
        before: Option<u32>,
        kind: Option<PlaceKind>,
    },
    /// Another piece in this one's place.
    Change(u32),
}

/// A small panel over the page, hung by the key that opened it (`Menu::at`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    /// The "..." key's.
    More,
    /// "Make it", where the keys have no row of their own.
    Make,
    /// "?": the keys.
    Keys,
    /// A take's "...".
    Take,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Menu {
    pub which: Which,
    pub at: Rect,
}

/// What a part of the page was asked for. `Page::act` does it.
#[derive(Clone, Debug)]
pub enum Ask {
    /// Leave the room.
    Back,
    // the rig
    Undo,
    Redo,
    /// The rig as it was put on, or yours again.
    Compare,
    /// Compare goes from one to the other by itself, while a loop runs.
    BackAndForth,
    PutBack,
    Save,
    /// Asks for a name first.
    SaveAs,
    /// Another name for the rig of yours on the page.
    Rename,
    /// The name is as it's typed: save. Or it isn't to be saved.
    Name,
    NoName,
    /// Put this rig on.
    PutOn(Box<Picked>),
    Star(From, bool),
    /// A rig of yours goes (it's asked for by name).
    Delete(String),
    // the page
    Tab(Tab),
    Find,
    View(View),
    Menu(Which, Rect),
    CloseMenu,
    // the pieces
    /// On, or off.
    Switch(u32),
    /// Knob `.1` of the piece to `.2`; it's kept once it rests.
    Knob(u32, usize, f32),
    /// "Try this": what the piece's page says to try, done.
    Try(u32),
    /// The piece's knobs as one of its places to start from.
    Start(u32, usize),
    /// The one the rig keeps beside the one that plays, instead of it.
    SwitchTo(u32),
    /// The cab IR the capture came with.
    OwnIr(u32),
    // the gear
    /// Hear this in that piece's place, before it's chosen; and have the one that was there back.
    Hear(u32, To),
    HearBack,
    Put(To, gear::Into),
    StarGear(&'static str, bool),
    /// Files of captures they have.
    AddFiles,
    /// The piece goes before that one (None: to the end).
    Move(u32, Option<u32>),
    TakeOut(u32),
    // the easy knobs
    /// Easy knob `.0` to `.1` (0 to 1); the drag goes on.
    Turn(usize, f32),
    /// A drag of an easy knob is over.
    Turned,
    /// Back to where the rig had it.
    Unturn(usize),
    Make(Make),
    // the foot
    HearGuitar,
    /// Settings, at that part of it: the input itself, or its level.
    SetLevel(&'static str),
    Gate,
    Volume(f32),
    VolumeSet,
    /// "Loop my riff", or the end of the loop.
    Loop,
    Record,
    /// Hear a take, or stop it.
    PlayTake(PathBuf),
    /// Loop its dry guitar through this rig.
    LoopTake(PathBuf),
    /// Only this part of it (s).
    LoopPart(PathBuf, Range<f64>),
    /// Hear it from here (s).
    SeekTake(PathBuf, f64),
    NameTake(PathBuf),
    /// Its folder, with it picked out in it.
    ShowTake(Option<PathBuf>),
    /// Asks before a take is deleted; the answer.
    DropTake(PathBuf),
    DeleteTake(bool),
    /// Whether a recording keeps the dry guitar beside it.
    KeepDry(bool),
    /// A line on the page ("..." has it): the signal, less motion.
    Setting(&'static str, bool),
    // over a song, and to one
    /// The song plays the rig that's on trial, from now on (false: only for the tone of it that's playing).
    UseInSong(bool),
    /// The trial is over: the song's rig again.
    SongsRig,
    /// The song's own rig, without your changes to it.
    OwnRig,
    /// Open that song and try this rig over it.
    OpenSong(songs::Fit),
    /// Your rig is the tone outside the room too, not the one picked in Settings.
    Outside,
    /// Settings, where the folders of songs are.
    AddSongs,
}

/// What a part draws with.
pub(super) struct Cx<'a> {
    pub ui: &'a Ui,
    pub p: Painter,
    pub st: &'a mut AppState,
    pub room: &'a mut RoomView,
    /// The window is laid out narrow (`look::narrow`).
    pub narrow: bool,
}

impl Cx<'_> {
    pub fn ctx(&self) -> &egui::Context {
        self.ui.ctx()
    }

    /// `a` of the look's pixels in a narrow window, else `b`.
    pub fn n(&self, a: f32, b: f32) -> f32 {
        px(if self.narrow { a } else { b })
    }

    /// Say it while the pointer is on `r`, under it (over it: `up`).
    pub fn tip(&mut self, resp: &Response, up: bool, tip: impl FnOnce() -> Tip) {
        if !resp.hovered() || resp.dragged() {
            return;
        }
        let r = resp.rect;
        let (at, anchor) = if up {
            (pos2(r.center().x, r.min.y - px(6.0)), Align2::CENTER_BOTTOM)
        } else {
            (pos2(r.center().x, r.max.y + px(6.0)), Align2::CENTER_TOP)
        };
        self.room.rack.tip = Some((tip(), at, anchor));
    }
}

/// An easy knob under the pointer: the rig as the drag began.
struct Turning {
    knob: usize,
    q: Easy,
    start: Board,
}

/// How long the rig has sounded as it is (`earlier::SOUNDED`).
#[derive(Default)]
struct Sounded {
    board: Board,
    secs: f32,
    kept: bool,
}

/// How the guitar comes in, for the foot to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guitar {
    Fine,
    /// No input is open.
    None,
    /// There's one, and nothing has come from it since the room opened.
    Silent,
    /// Hear guitar is off.
    Muted,
}

/// A silence this long after opening the room isn't tuning up.
const SILENT: Duration = Duration::from_secs(12);
/// A guitar at least this loud (dB, its peak) is there.
const THERE: f32 = -52.0;
/// How long a line of news stays over the stage.
const SAID: Duration = Duration::from_millis(3200);

pub struct Page {
    pub bench: Bench,
    undos: Undos,
    pub view: View,
    pub menu: Option<Menu>,
    pub list: list::List,
    pub songs: songs::Songs,
    /// The piece the keyboard is on (or the open one).
    pub sel: Option<u32>,
    /// The rig as it's heard, and what's drawn of it: a piece for each place (`places`).
    heard: Board,
    drawn: Board,
    places: Vec<places::Place>,
    light: Light,
    signal: Signal,
    /// Another rig is on since the last frame: the light takes its time.
    fresh: bool,
    /// When the light and the line last went on (egui's clock).
    ticked: Option<f64>,
    turning: Option<Turning>,
    /// The easy knob in the hand, and where the hand has it.
    held: Option<(usize, f32)>,
    /// The wheel turned an easy knob or the volume then: kept once it rests.
    wheeled: Option<Instant>,
    /// Where the wheel turns something this frame.
    wheels: Vec<(Rect, keys::Wheel)>,
    stage: stage::Hands,
    piece: piece::Open,
    gear: gear::Gear,
    /// The piece that isn't heard, while W is held.
    held_out: Option<u32>,
    /// The piece that was in the place another is being tried in (`Rack::hearing`).
    was_there: Option<Block>,
    said: Option<(String, Instant)>,
    /// The rig against itself as it was put on; the loop; what's been recorded.
    cmp: Compare,
    looper: Looper,
    takes: Takes,
    /// What the takes' page has open.
    shelf: takes::Shelf,
    /// The engine the loop and the takes play on.
    engine: Option<Arc<Engine>>,
    sounded: Sounded,
    opened: Instant,
    guitar_seen: bool,
    /// Set for a picture or a test: how the guitar comes in.
    pub staged: Option<Guitar>,
    /// A picture's menu, opened by its key's box once that is drawn.
    #[cfg(feature = "shots")]
    opens: Option<&'static str>,
    #[cfg(feature = "shots")]
    staged_loop: Option<riff::View>,
    /// The "?" key's box: its list of keys opens there, for the key on the keyboard too.
    keys_at: Option<Rect>,
    /// A control had the keyboard last frame (Esc gives it back first).
    focused: bool,
    /// Save is asking for the rig's name.
    pub naming: Option<naming::Naming>,
    /// Every control of this frame: its box and its name (the tests' eyes, and a script's: `say_where`).
    #[cfg(any(test, feature = "shots"))]
    pub controls: Vec<(Rect, String)>,
    /// The boxes the page was cut into this frame.
    #[cfg(test)]
    pub frame: Option<Frame>,
}

/// The page's boxes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub top: Rect,
    pub list: Rect,
    /// Everything between the list and the page's right edge.
    pub main: Rect,
    pub foot: Rect,
}

impl Frame {
    pub fn new(area: Rect, narrow: bool) -> Frame {
        let k = look::text_room().max(1.0);
        let n = |a: f32, b: f32| px(if narrow { a } else { b });
        let (m, gap) = (n(8.0, 14.0), n(8.0, 10.0));
        let r = area.shrink(m);
        let top = Rect::from_min_size(r.min, vec2(r.width(), n(46.0, 52.0) * k.min(1.12)));
        let foot = Rect::from_min_max(
            pos2(r.min.x, r.max.y - n(70.0, 84.0) * (1.0 + 0.4 * (k - 1.0))),
            r.max,
        );
        let y = (top.max.y + gap, foot.min.y - gap);
        let wide = n(206.0, 312.0) * (1.0 + 0.4 * (k - 1.0));
        let list = Rect::from_min_max(pos2(r.min.x, y.0), pos2(r.min.x + wide, y.1));
        Frame {
            top,
            list,
            main: Rect::from_min_max(pos2(list.max.x + gap, y.0), pos2(r.max.x, y.1)),
            foot,
        }
    }
}

/// Somebody has a capture. (With none, the word isn't on the page: PLAN.md 15.)
pub(super) fn any_captures() -> bool {
    crate::captures::ON && crate::captures::with(|l| !l.items.is_empty())
}

impl Page {
    /// The room is walked into, outside songs. (`RoomView::open` has set the engine going.)
    pub fn open(room: &mut RoomView, st: &mut AppState) -> Page {
        let t = now_secs();
        super::backdrop::ready(&st.ctx); // (its pictures are on their way before the first frame needs them)
        let bench = bench::open(&mut st.userdata, &mut st.config, t);
        st.save_config();
        let tab = match bench.from {
            From::Mine(_) => Tab::Mine,
            _ if bench.draft.is_some() => Tab::Mine,
            From::Song { .. } => Tab::Songs,
            _ => Tab::Ready,
        };
        Page::with(room, st, bench, tab)
    }

    fn with(room: &mut RoomView, st: &mut AppState, bench: Bench, tab: Tab) -> Page {
        let heard = room.rack.board_now(st);
        let sound = Sound::of(&heard);
        let engine = st.audio.as_ref().map(|a| a.engine.clone());
        let (looper, takes) = Page::players(st, engine.clone());
        // (on a thread; the tests' desks would start hundreds)
        if !cfg!(test) {
            crate::soundlinks::measure_missing(&st.userdata);
        }
        let mut page = Page {
            bench,
            undos: Undos::default(),
            view: View::Rig,
            menu: None,
            list: list::List::new(tab),
            songs: songs::Songs::default(),
            sel: None,
            heard,
            drawn: Board::default(),
            places: Vec::new(),
            light: Light::new(sound),
            signal: Signal::default(),
            fresh: false,
            ticked: None,
            turning: None,
            held: None,
            wheeled: None,
            wheels: Vec::new(),
            stage: stage::Hands::default(),
            piece: piece::Open::default(),
            gear: gear::Gear::default(),
            held_out: None,
            was_there: None,
            said: None,
            cmp: Compare::default(),
            looper,
            takes,
            shelf: takes::Shelf::default(),
            engine,
            sounded: Sounded::default(),
            opened: Instant::now(),
            guitar_seen: false,
            staged: None,
            #[cfg(feature = "shots")]
            opens: None,
            #[cfg(feature = "shots")]
            staged_loop: None,
            focused: false,
            naming: None,
            keys_at: None,
            #[cfg(any(test, feature = "shots"))]
            controls: Vec::new(),
            #[cfg(test)]
            frame: None,
        };
        page.settings(st);
        if !room.song {
            room.rack.title = Some(page.bench.name.clone());
        }
        page
    }

    /// The loop and the takes, on the engine there is.
    fn players(st: &AppState, engine: Option<Arc<Engine>>) -> (Looper, Takes) {
        let dir = st.config.recordings_dir(&st.data.root);
        (
            Looper::open(&st.ctx, engine.clone(), st.instrument(), &st.data.root),
            Takes::open(&st.ctx, engine, dir, st.rec.arrived),
        )
    }

    fn settings(&mut self, st: &AppState) {
        self.signal.off = st.config.bool("room_still_line", false);
        let calm = crate::motion::less(&st.config);
        (self.light.calm, self.signal.calm) = (calm, calm);
    }

    /// The room is left: the rig on the page is kept (a changed one in Mine), the engine back on what plays outside songs.
    pub fn leave(&mut self, room: &mut RoomView, st: &mut AppState) {
        self.looper.leave();
        self.takes.leave();
        self.hear_mine(room, st);
        // (a piece that was only being tried goes; the one they had is the rig's)
        room.rack.hear_back(st);
        room.rack.without(st, None);
        room.rack.board_commit(st);
        if room.song {
            self.leave_song(room, st);
            return;
        }
        let t = now_secs();
        bench::leave(&mut st.userdata, &mut st.config, &mut self.bench, t);
        if let Some(e) = room.rack.engine().cloned() {
            // (whatever of the room's is still on its way goes in before it, not after)
            e.flush_tone();
            e.set_tone(crate::tones::current(&st.config));
            e.set_monitor(st.monitor_on());
        }
        self.rig_to_try(room, st);
        st.save_config();
    }

    /// The room is there: its lamps come up.
    pub fn arrive(&mut self) {
        self.light.arrive();
        self.ticked = None;
    }

    /// It's being left: they go down.
    pub fn light_down(&mut self) {
        self.light.leave();
    }

    /// Settings were open over the room, which goes on playing its rig (D939).
    pub fn settings_closed(&mut self, room: &mut RoomView, st: &AppState) {
        if let Some(e) = room.rack.engine().cloned()
            && !matches!(e.tone(), ToneSpec::Board { .. })
        {
            let board = room.rack.heard(st);
            e.set_tone(ToneSpec::Board { board });
        }
        room.rack.board.sent = None; // (sent again)
        self.settings(st);
    }

    /// News, in the line over the stage (or over the foot of what covers it).
    pub fn say(&mut self, words: impl Into<String>) {
        let w = words.into();
        if !w.is_empty() {
            self.said = Some((w, Instant::now() + SAID));
        }
    }

    pub(super) fn said(&self) -> Option<&str> {
        self.said.as_ref().map(|s| s.0.as_str())
    }

    /// The rig isn't as it was put on, or was built here and is nowhere else.
    pub fn changed(&self, room: &mut RoomView, st: &AppState) -> bool {
        let b = room.rack.board_now(st);
        self.bench.changed(&b)
    }

    /// There's something for Save: it was changed, or it has never been saved.
    pub fn unsaved(&self, room: &mut RoomView, st: &AppState) -> bool {
        let new = self.bench.from == From::New && !self.heard.blocks.is_empty();
        new || self.changed(room, st)
    }

    /// The other side of Compare is what's heard.
    pub(super) fn comparing(&self) -> bool {
        self.cmp.heard().is_some()
    }

    /// The loop's key gives the last riff back: the room has been opened with one, and nothing's been played yet.
    pub(super) fn offers_last(&self) -> bool {
        !self.guitar_seen && self.looper.state() == riff::State::Off && self.looper.last().is_some()
    }

    fn guitar(&self, room: &RoomView, st: &AppState) -> Guitar {
        if let Some(g) = self.staged {
            return g;
        }
        let input = room.rack.engine().is_some_and(|e| e.status().input.is_some());
        if !input {
            Guitar::None
        } else if room.hear_off(st) {
            Guitar::Muted
        } else if !self.guitar_seen && self.opened.elapsed() > SILENT {
            Guitar::Silent
        } else {
            Guitar::Fine
        }
    }

    // -- controls ---------------------------------------------------------------------------------------------------

    /// Every control of the page is made here, so that every one has a name for a screen reader and can be reached with
    /// Tab. `on`: switched on or chosen, for one that can be.
    pub(super) fn control(
        &mut self,
        ui: &Ui,
        r: Rect,
        id: impl egui::AsId,
        name: &str,
        sense: Sense,
        (kind, on): (WidgetType, Option<bool>),
    ) -> Response {
        let resp = ui.interact(r, egui::Id::new(id).with("room-page"), sense | Sense::FOCUSABLE);
        resp.widget_info(|| match on {
            Some(on) => WidgetInfo::selected(kind, true, on, name),
            None => WidgetInfo::labeled(kind, true, name),
        });
        if resp.has_focus() {
            self.focused = true;
        }
        if resp.hovered() && sense.senses_click() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        #[cfg(any(test, feature = "shots"))]
        if cfg!(test) || crate::drive::on() {
            self.controls.push((r, name.to_string()));
        }
        resp
    }

    /// A key: drawn and pressed. `name`: what it does, when its words don't say.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn key(
        &mut self,
        cx: &Cx,
        r: Rect,
        id: &'static str,
        words: &str,
        mark: Mark,
        look: Key,
        on: Option<bool>,
        name: &str,
    ) -> Response {
        let name = if name.is_empty() { words } else { name };
        let resp = self.control(cx.ui, r, id, name, Sense::click(), (WidgetType::Button, on));
        crate::layoutcheck::control(cx.ctx(), cx.p.layer_id(), r, name);
        parts::key(&cx.p, r, words, mark, look, St::of(&resp).on(on == Some(true)));
        #[cfg(feature = "shots")]
        if self.opens == Some(id) {
            let which = match id {
                "top-more" => Which::More,
                "top-keys" => Which::Keys,
                _ => Which::Make,
            };
            self.menu = Some(Menu { which, at: r });
        }
        resp
    }

    // -- a frame ----------------------------------------------------------------------------------------------------

    /// What the engine has, and what's drawn of it.
    fn look_at(&mut self, room: &mut RoomView, st: &AppState) {
        self.heard = room.rack.heard(st);
        self.was_there = room.rack.hearing().map(|h| h.1);
        self.places = places::places(&self.heard, has_cab, nam::is_registered);
        let shown = |b: &&Block| self.places.iter().any(|p| p.shown == b.uid);
        self.drawn = Board {
            blocks: self.heard.blocks.iter().filter(shown).copied().collect(),
            ..self.heard.clone()
        };
        if self.sel.is_some_and(|u| self.drawn.index_of(u).is_none()) {
            self.sel = None;
        }
        if let View::Piece(u) = self.view
            && self.drawn.index_of(u).is_none()
        {
            // (it was changed for the one it's kept beside, or it's gone)
            let now = self.places.iter().find(|p| p.kept.contains(&u)).map(|p| p.shown);
            self.view = now.map_or(View::Rig, View::Piece);
        }
        if let View::Gear(Want::Change(u)) = self.view
            && self.drawn.index_of(u).is_none()
            && let Some(p) = (self.places.iter()).find(|p| p.kept.contains(&u) || p.gone.contains(&u))
        {
            self.view = View::Gear(Want::Change(p.shown));
        }
        if let View::Piece(u) = self.view {
            self.sel = Some(u);
        }
        if self.sel.is_some() {
            room.rack.board.sel = self.sel;
        }
    }

    /// Whether the sound reaches a piece that's on.
    fn used(&self, uid: u32) -> bool {
        self.places
            .iter()
            .find(|p| p.shown == uid)
            .is_none_or(|p| p.unused.is_none())
    }

    /// The light and the line go on by the time since the last frame.
    fn tick(&mut self, cx: &Cx, feet: &[super::line::Foot]) {
        let sound = Sound::of(&self.heard);
        if std::mem::take(&mut self.fresh) {
            self.light.rig(sound);
        } else {
            self.light.turn(sound);
        }
        self.light.record(cx.st.rec.status().is_some());
        if cx.room.shot {
            super::backdrop::wait();
            #[cfg(feature = "shots")]
            self.play_soft(sound, feet);
            return;
        }
        let now = cx.ctx().input(|i| i.time);
        let dt = self.ticked.map_or(0.0, |t| (now - t) as f32);
        self.ticked = Some(now);
        let peak = match cx.room.listen.peak_db {
            d if d > -90.0 => crate::calibrate::lin(d),
            _ => 0.0,
        };
        self.light.tick(dt, peak);
        self.signal.tick(dt, peak, feet);
        self.light.pace().and(self.signal.pace()).ask(cx.ctx());
    }

    /// A capture that plays was deleted, or its file is gone since last time: ours plays for it at once, as when a rig
    /// is put on, instead of the guitar going through dry.
    fn mend(&mut self, room: &mut RoomView, st: &mut AppState) {
        let was = room.rack.board_now(st);
        if !bench::dry(&was) {
            return;
        }
        self.hear_mine(room, st);
        let (mut b, names) = bench::mended(&was);
        if b == was {
            return;
        }
        // (as loud as every rig, unless its level was set by hand)
        let bass = st.instrument().is_bass();
        let level = |b: &Board| finish::level_for(&levels::measure(b, &Di::Reference(bass)));
        let ours = room.rack.level_app(st).filter(|l| rigs::at_level(&was, *l));
        let app = ours.map(|l| level(&b).unwrap_or(l));
        b.level_db = app.unwrap_or(b.level_db);
        if !room.song && bench::dry(&self.bench.base) {
            if self.bench.changed(&was) {
                self.bench.base = bench::mended(&self.bench.base).0;
            } else {
                (self.bench.base, self.bench.level_app) = (b.clone(), app);
            }
        }
        room.rack.mend(st, b, app);
        self.list.stale();
        self.say(bench::stand_in_line(&names));
    }

    /// The rig as it is now has sounded this much longer; one that was left after a while goes on the earlier list.
    fn clock(&mut self, room: &mut RoomView, st: &mut AppState) {
        let now = room.rack.board_now(st);
        if !rigs::same_sound(&now, &self.sounded.board) {
            let was = std::mem::replace(
                &mut self.sounded,
                Sounded {
                    board: now,
                    ..Sounded::default()
                },
            );
            self.remember(st, &was);
        }
        let dt = st.ctx.input(|i| i.stable_dt).min(0.1);
        let heard = !self.comparing() && room.listen.peak_db > THERE;
        if heard {
            self.sounded.secs += dt;
            self.guitar_seen = true;
        }
    }

    fn remember(&mut self, st: &mut AppState, was: &Sounded) {
        if f64::from(was.secs) < earlier::SOUNDED || was.kept {
            return;
        }
        let now = Now {
            board: &was.board,
            level_app: Some(was.board.level_db),
        };
        let t = now_secs();
        if let Some(e) = earlier::Earlier::of(&self.bench, now, t) {
            earlier::remember(&mut st.userdata, &e, t);
        }
    }

    pub fn ui(&mut self, room: &mut RoomView, ui: &mut Ui, st: &mut AppState, area: Rect) {
        let _steady = text::steady();
        let ctx = ui.ctx().clone();
        let p = ui.painter().clone();
        p.rect_filled(area, 0.0, look::PAGE);
        #[cfg(any(test, feature = "shots"))]
        self.controls.clear();
        self.wheels.clear();
        self.focused = false;
        // the engine in step
        crate::soundlinks::settle(&mut st.userdata);
        room.rack.engine = st.audio.as_ref().map(|a| a.engine.clone());
        if !room.song {
            room.rack.title = Some(self.bench.name.clone());
        }
        room.rack.begin_frame(&ctx);
        self.hold(room, st);
        room.rack.board_update(st);
        self.in_step(room, st);
        self.mend(room, st);
        self.play_on(room, st);
        room.listen.set_instrument(st.instrument());
        let live = room.listen.update(room.rack.engine.as_deref());
        crate::repaint::request_after(
            &ctx,
            if live || self.moving() {
                crate::repaint::LIVE
            } else {
                crate::repaint::REST
            },
        );
        if self
            .wheeled
            .is_some_and(|w| w.elapsed() > Duration::from_millis(700))
        {
            self.wheeled = None;
            self.turning = None;
            room.rack.board_commit(st);
            st.save_config();
        }
        self.clock(room, st);
        self.look_at(room, st);

        let narrow = look::narrow(area.width());
        let f = Frame::new(area, narrow);
        #[cfg(test)]
        {
            self.frame = Some(f);
        }
        let mut cx = Cx {
            ui,
            p,
            st,
            room,
            narrow,
        };
        let mut ask = top::draw(self, &mut cx, f.top);
        // (a download's badge has a place of its own at the list's foot: over the page it hid a key or a knob)
        let mut list = f.list;
        if crate::downloads::any() {
            cx.room.t3k_at = Some((list.left_bottom(), list.width()));
            list.max.y -= px(36.0) + px(8.0);
        }
        ask = ask.or(list::draw(self, &mut cx, list));
        let (over, main) = insong::band(self, &mut cx, f.main);
        ask = ask.or(over).or(match self.view {
            View::Rig => stage::draw(self, &mut cx, main),
            View::Piece(u) => piece::draw(self, &mut cx, main, u),
            View::Gear(w) => gear::draw(self, &mut cx, main, w),
            View::Takes => takes::page(self, &mut cx, main),
        });
        ask = ask.or(foot::draw(self, &mut cx, f.foot));
        if self.view != View::Rig {
            self.news(&cx, f.main);
        }
        ask = ask.or(self.over(&mut cx, area));
        if let Some(a) = ask {
            self.act(cx.room, cx.st, a);
            ctx.request_repaint();
        }
        #[cfg(feature = "shots")]
        self.say_where(cx.room, &cx.p);
        cx.room.rack.spots_end();
        self.last(cx.room, ui, cx.st, area);
    }

    /// Where every control is, for a script that drives the app (`tools/rigtile-check.py`): "room:Mine".
    #[cfg(feature = "shots")]
    fn say_where(&self, room: &mut RoomView, p: &Painter) {
        if crate::drive::on() {
            for (r, n) in &self.controls {
                room.rack.spot(p, format!("room:{}", n.replace(' ', "_")), *r);
            }
        }
    }

    /// The loop, the takes and Compare go on by a frame.
    fn play_on(&mut self, room: &mut RoomView, st: &AppState) {
        let same = match (&self.engine, &room.rack.engine) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if !same {
            self.engine = room.rack.engine.clone();
            (self.looper, self.takes) = Page::players(st, self.engine.clone());
        }
        let said = self.looper.poll(st.instrument(), self.takes.playing().is_some());
        let more = self.takes.poll(st.rec.arrived).map(|s| st.instrument().say(&s));
        for s in said.into_iter().chain(more) {
            self.say(s);
        }
        let now = room.rack.board_now(st);
        self.cmp.watch(&now, &self.bench);
        self.cmp
            .tick(Instant::now(), self.looper.state(), self.looper.next_note_in());
        self.cmp.put(&mut room.rack, st);
    }

    /// Something of theirs moves on the page.
    fn moving(&self) -> bool {
        self.looper.state() != riff::State::Off || self.takes.playing().is_some() || self.cmp.going()
    }

    /// The loop as the page shows it.
    fn loop_view(&self) -> riff::View {
        #[cfg(feature = "shots")]
        if let Some(v) = &self.staged_loop {
            return v.clone();
        }
        self.looper.view()
    }

    /// What goes on longer than a line of news: which side of Compare is heard, what the loop does.
    pub(super) fn state_words(&self) -> String {
        match self.cmp.words(&self.bench) {
            w if w.is_empty() => self.loop_view().words,
            w => w,
        }
    }

    /// What was said, over the foot of a view that has no line for it.
    fn news(&self, cx: &Cx, r: Rect) {
        let Some(s) = self.said() else { return };
        let st = Type::Key.style(look::TEXT);
        let w = (text::width(cx.ctx(), s, st) + px(40.0)).min(r.width() - px(40.0));
        let h = px(36.0) * look::text_room().max(1.0);
        let b = Rect::from_center_size(pos2(r.center().x, r.max.y - px(20.0) - 0.5 * h), vec2(w, h));
        parts::panel(&cx.p, b);
        text::draw(
            &cx.p,
            s,
            b.center(),
            Align2::CENTER_CENTER,
            st,
            Some(w - px(24.0)),
        );
    }

    /// Over the page: a piece's card, the rig's name, a menu.
    fn over(&mut self, cx: &mut Cx, area: Rect) -> Option<Ask> {
        // (a capture's face asks for another: here that's the gear, on its side)
        if let Some(uid) = cx.room.rack.board.choose.take() {
            return Some(Ask::View(View::Gear(Want::Change(uid))));
        }
        if self.naming.is_some() {
            return naming::draw(self, cx, area);
        }
        if self.takes.asked().is_some() {
            return takes::question(self, cx, area);
        }
        keys::menu(self, cx, area)
    }

    /// The end of a frame: what the rack and the room said, the tip, when to look again.
    fn last(&mut self, room: &mut RoomView, ui: &Ui, st: &AppState, area: Rect) {
        room.rack.reqs.clear();
        for (a, b) in std::mem::take(&mut room.rack.said) {
            self.say(line_of(&a, &b));
        }
        if let Some((_, until)) = &self.said {
            match until.checked_duration_since(Instant::now()) {
                Some(d) => st.ctx.request_repaint_after(d),
                None if room.shot => {}
                None => self.said = None,
            }
        }
        if let Some((tip, pos, anchor)) = room.rack.tip.take()
            && self.menu.is_none()
        {
            tips::draw(ui.painter(), &tip, pos, anchor, area);
        }
    }

    // -- what was asked ---------------------------------------------------------------------------------------------

    /// Do what was asked for: the only place anything on the page changes anything.
    pub fn act(&mut self, room: &mut RoomView, st: &mut AppState, ask: Ask) {
        // (a menu's row does its thing and the menu goes)
        if !matches!(ask, Ask::Menu(..)) {
            self.menu = None;
        }
        let tried = room.rack.hearing().is_some();
        self.settle(room, st, &ask);
        match ask {
            // (what's taken back is the piece that was being tried)
            Ask::Undo if tried => self.hear_mine(room, st),
            Ask::Back => room.closed = true,
            Ask::Undo => {
                self.hear_mine(room, st);
                if self.wheeled.take().is_some() {
                    room.rack.board_commit(st);
                }
                room.rack.undo_edit(st);
            }
            Ask::Redo => {
                self.hear_mine(room, st);
                room.rack.redo_edit(st);
            }
            Ask::Compare => self.compare(room, st, false),
            Ask::BackAndForth => self.compare(room, st, true),
            Ask::PutBack => self.put_back(room, st),
            Ask::Save => self.save(room, st),
            Ask::SaveAs => self.ask_name(room, st),
            Ask::Name => self.named(room, st),
            Ask::NoName => self.naming = None,
            Ask::Rename => self.ask_rename(st),
            Ask::PutOn(p) => self.put_on(room, st, *p),
            Ask::Star(from, on) => {
                bench::set_star(&mut st.userdata, &from, on);
                self.list.stale();
            }
            Ask::Delete(name) => self.delete(room, st, &name),
            Ask::Tab(t) => self.list.go(t),
            Ask::Find => match self.view {
                View::Gear(_) if !self.gear.theirs => self.gear.find(),
                View::Gear(_) => {
                    if let Some(d) = &mut self.gear.lib {
                        d.finding = true;
                    }
                }
                _ => self.list.find(),
            },
            Ask::View(v) => self.show(room, st, v),
            Ask::Menu(which, at) => {
                let same = self.menu.is_some_and(|m| m.which == which);
                self.menu = (!same).then_some(Menu { which, at });
            }
            Ask::CloseMenu => {}
            Ask::Switch(u) => {
                self.learned(st, stage::HINT_SWITCH);
                self.hear_mine(room, st);
                room.rack.toggle_block(st, u);
                let b = room.rack.board_now(st);
                if let Some(x) = b.index_of(u).map(|i| b.blocks[i]) {
                    self.say(format!("{} {}", easy::name(&x), if x.on { "on" } else { "off" }));
                }
            }
            Ask::Move(u, before) => {
                self.learned(st, stage::HINT_MOVE);
                self.move_piece(room, st, u, before);
            }
            Ask::TakeOut(u) => {
                self.hear_mine(room, st);
                self.sel = None;
                room.rack.remove_block(st, u);
                if self.view == View::Piece(u) {
                    self.view = View::Rig;
                }
            }
            Ask::Knob(u, k, v) => {
                self.hear_mine(room, st);
                room.rack.set_knob(st, u, k, v);
            }
            Ask::Try(u) => self.with_piece(room, st, u, |b| piece::to_try(b).done(b)),
            Ask::Start(u, i) => self.with_piece(room, st, u, |b| {
                let mut out = *b;
                let s = crate::player::gearinfo::about(b.def().id).and_then(|a| a.starts.get(i));
                let Some(s) = s else { return (out, String::new()) };
                // (its front panel: what's behind it is the piece's own)
                let v = crate::player::gearinfo::start_values(b.def(), s);
                for (k, kd) in b.def().knobs.iter().enumerate().filter(|k| !k.1.back) {
                    out.v[k] = kd.clamp(v[k]);
                }
                (out, format!("{}: {}", easy::name(b), s.name))
            }),
            Ask::SwitchTo(u) => {
                self.hear_mine(room, st);
                if room.rack.switch_to(st, u).is_some() {
                    self.view = View::Piece(u);
                    let b = room.rack.board_now(st);
                    let n = b.index_of(u).map(|i| name(&b.blocks[i])).unwrap_or_default();
                    self.say(format!("{n} plays now. The other stays in the rig"));
                }
            }
            Ask::OwnIr(u) => {
                self.hear_mine(room, st);
                if room.rack.use_own_ir(st, u).is_some() {
                    room.rack.said.clear();
                    self.say("The cab IR it came with is on");
                }
            }
            Ask::Hear(u, to) => self.hear_in_place(room, st, u, to),
            Ask::HearBack => {
                room.rack.hear_back(st);
            }
            Ask::Put(to, into) => self.put_in(room, st, to, into),
            Ask::StarGear(id, on) => gear::set_star(st, id, on),
            Ask::AddFiles => {
                if let View::Gear(w) = self.view {
                    self.add_files(w);
                }
            }
            Ask::Turn(k, u) => self.turn(room, st, k, u),
            Ask::Turned => {
                self.turning = None;
                room.rack.board_commit(st);
            }
            Ask::Unturn(k) => {
                let b = room.rack.board_now(st);
                let q = |b: &Board| easy::easy(b).into_iter().nth(k);
                // (what the knob turns may not have been there: then there's nowhere to go back to)
                if let (Some(now), Some(was)) = (q(&b), q(&self.bench.base))
                    && let Some(u) = easy::turn(&self.bench.base, &was).filter(|_| now.label == was.label)
                {
                    self.turning = None;
                    self.turn(room, st, k, u);
                    self.turning = None;
                    room.rack.board_commit(st);
                }
            }
            Ask::Make(m) => {
                self.hear_mine(room, st);
                let made = easy::make(&room.rack.board_now(st), m);
                if let Some(b) = made.board {
                    room.rack.rig_step(st, b, m.label());
                }
                self.say(made.said);
            }
            Ask::HearGuitar => {
                if let Some(said) = room.toggle_hear(st) {
                    self.say(said);
                }
            }
            Ask::SetLevel(at) => room.want_settings = Some(at),
            Ask::Gate => {
                self.hear_mine(room, st);
                let b = room.rack.board_now(st);
                match strip::gate_of(&b) {
                    Some(i) => {
                        let on = !b.blocks[i].on;
                        room.rack.toggle_block(st, b.blocks[i].uid);
                        self.say(if on { "Noise gate on" } else { "Noise gate off" });
                    }
                    None => {
                        let at = qrs_audio::board::gate_slot(&b);
                        room.rack.add_block(st, at, strip::gate_model());
                        room.rack.said.clear();
                        self.say("Noise gate on: it's quiet when you stop playing");
                    }
                }
            }
            Ask::Volume(g) => {
                strip::set_output(room, st, g);
                // (written once it rests)
                self.wheeled = Some(Instant::now());
            }
            Ask::VolumeSet => st.save_config(),
            Ask::Record => {
                if let Some((a, b)) =
                    crate::recording::toggle(st, crate::recording::Page::Room, &self.bench.name)
                {
                    self.say(line_of(&a, &b));
                }
            }
            Ask::Loop => {
                self.takes.stop();
                let said = if self.offers_last() {
                    self.looper.play_last()
                } else {
                    self.looper.press()
                };
                self.said = None;
                self.say(said.unwrap_or_default());
            }
            Ask::PlayTake(path) => {
                let said = if self.takes.playing().is_some_and(|p| p.path == path) {
                    self.takes.stop();
                    None
                } else {
                    self.shown(st, &path);
                    self.takes.play(&path, 0.0)
                };
                self.say(st.instrument().say(&said.unwrap_or_default()));
            }
            Ask::SeekTake(path, at) => {
                let said = self.takes.play(&path, at);
                self.say(st.instrument().say(&said.unwrap_or_default()));
            }
            Ask::LoopTake(path) => self.loop_take(st, &path, None),
            Ask::LoopPart(path, part) => self.loop_take(st, &path, Some(part)),
            Ask::NameTake(path) => {
                let named =
                    |v: &[super::takes::Take]| v.iter().find(|t| t.path == path).map(|t| t.name.clone());
                let name = self.takes.list().and_then(|l| named(l.ok()?)).unwrap_or_default();
                let mut n = naming::Naming::new(name, Vec::new());
                n.take = Some(path);
                self.naming = Some(n);
            }
            Ask::ShowTake(path) => self.takes.open_folder(path.as_deref()),
            Ask::DropTake(path) => {
                self.takes.ask_delete(&path);
            }
            Ask::DeleteTake(true) => {
                let said = self.takes.delete_asked();
                self.say(st.instrument().say(&said.unwrap_or_default()));
            }
            Ask::DeleteTake(false) => self.takes.keep_asked(),
            Ask::KeepDry(on) => {
                crate::recording::set_keeps_dry(&mut st.config, on);
                st.save_config();
            }
            Ask::Setting(key, on) => {
                st.config.set(key, serde_json::json!(on));
                st.save_config();
                self.settings(st);
            }
            Ask::Outside => {
                let own = crate::tones::songs_own(&st.config);
                let spec = crate::tones::spec_for(&st.config, "board");
                crate::tones::store(&mut st.config, &spec);
                crate::tones::set_songs_own(&mut st.config, own);
                st.save_config();
                self.say("Your rig is what plays when no song is open");
            }
            Ask::AddSongs => room.want_settings = Some("library"),
            Ask::UseInSong(all) => self.use_in_song(room, st, all),
            Ask::SongsRig => self.songs_rig(room, st),
            Ask::OwnRig => self.own_rig(room, st),
            Ask::OpenSong(f) => {
                room.want_song = Some(f.want());
                room.closed = true;
            }
        }
    }

    /// A piece that's being tried in another's place, and something else is asked for: what saves or changes the rig keeps
    /// it, what goes back or goes away has the one that was there back, and what only listens leaves it on.
    fn settle(&mut self, room: &mut RoomView, st: &mut AppState, ask: &Ask) {
        if room.rack.hearing().is_none() {
            return;
        }
        match ask {
            Ask::Save
            | Ask::SaveAs
            | Ask::Rename
            | Ask::Gate
            | Ask::Switch(_)
            | Ask::Move(..)
            | Ask::Knob(..)
            | Ask::Turn(..) => {
                room.rack.hear_keep(st);
            }
            Ask::Undo
            | Ask::Redo
            | Ask::PutBack
            | Ask::PutOn(_)
            | Ask::Delete(_)
            | Ask::Make(_)
            | Ask::TakeOut(_)
            | Ask::View(_)
            | Ask::Put(_, gear::Into::NewRig | gear::Into::Belongs | gear::Into::Before(_))
            | Ask::Back => {
                room.rack.hear_back(st);
            }
            _ => {}
        }
    }

    /// The piece `u` as `f` makes it, one step called what `f` says, the rig as loud.
    fn with_piece(
        &mut self,
        room: &mut RoomView,
        st: &mut AppState,
        u: u32,
        f: impl Fn(&Block) -> (Block, String),
    ) {
        self.hear_mine(room, st);
        self.wheeled = None;
        room.rack.board_commit(st);
        let b = room.rack.board_now(st);
        let Some(x) = b.index_of(u).map(|i| b.blocks[i]) else {
            return;
        };
        let (to, said) = f(&x);
        if to != x {
            room.rack.rig_step(st, piece::with(&b, to), &said);
            self.say(said);
        }
    }

    /// A take's picture is shown on the takes' page.
    fn shown(&mut self, st: &AppState, path: &std::path::Path) {
        if let Some(Ok(v)) = self.takes.list()
            && let Some(t) = v.iter().find(|t| t.path == path)
        {
            self.shelf.show(&st.ctx, t);
        }
    }

    fn loop_take(&mut self, st: &AppState, path: &std::path::Path, part: Option<Range<f64>>) {
        self.shown(st, path);
        let said = self.takes.loop_take(&mut self.looper, path, part);
        self.say(st.instrument().say(&said.unwrap_or_default()));
    }

    /// Yours is heard again (Compare ends): what's changed is what sounds.
    fn hear_mine(&mut self, room: &mut RoomView, st: &AppState) {
        self.cmp.end();
        self.cmp.put(&mut room.rack, st);
    }

    /// The other side of Compare, or back and forth by itself (`auto`).
    fn compare(&mut self, room: &mut RoomView, st: &mut AppState, auto: bool) {
        room.rack.board_commit(st);
        let now = room.rack.board_now(st);
        let bass = st.instrument().is_bass();
        let said = if auto {
            let riff = self.looper.state();
            self.cmp.back_and_forth(&now, &self.bench, bass, riff, &st.ctx)
        } else {
            self.cmp.tap(&now, &self.bench, bass, &st.ctx)
        };
        self.cmp.put(&mut room.rack, st);
        // (which side is heard is said for as long as it is)
        self.said = None;
        self.say(said.unwrap_or_default());
    }

    fn put_back(&mut self, room: &mut RoomView, st: &mut AppState) {
        self.hear_mine(room, st);
        room.rack.board_commit(st);
        let before = room.rack.board_now(st);
        let t = now_secs();
        let now = Now {
            board: &before,
            level_app: room.rack.level_app(st),
        };
        if let Some(e) = earlier::Earlier::of(&self.bench, now, t) {
            earlier::remember(&mut st.userdata, &e, t);
            self.sounded.kept = true;
            // (the draft it was is under "Earlier" now, not still in the list as changed and unsaved, P63.11)
            bench::let_draft_go(&mut st.userdata, &mut self.bench);
        }
        let from = room.rack.hist_len();
        let b = bench::put_back(&self.bench);
        room.rack.set_level_app(st, self.bench.level_app);
        room.rack.board_edit(st, |x| *x = b);
        room.rack.step_as_one(st, from, before, "Put back".into());
        room.rack.set_level_app(st, self.bench.level_app);
        st.save_config();
        self.sel = None;
        self.view = View::Rig;
        self.fresh = true;
        self.list.stale();
        self.say(format!(
            "{} as it was. Yours is under \u{201c}Earlier\u{201d} in Mine",
            self.bench.name
        ));
    }

    fn put_on(&mut self, room: &mut RoomView, st: &mut AppState, picked: Picked) {
        if room.song {
            self.try_on(room, st, picked);
            return;
        }
        self.hear_mine(room, st);
        room.rack.board_commit(st);
        let was = room.rack.board_now(st);
        let news = bench::stand_in_line(&picked.stand_ins);
        let t = now_secs();
        let on = bench::put_on_page(&mut st.userdata, &mut st.config, &mut self.bench, picked, t);
        let Some(mut board) = on else {
            // (it's the one on the page)
            self.view = View::Rig;
            return;
        };
        let list = bench::list(&st.userdata);
        let steps = (self.bench.draft.as_deref())
            .and_then(|d| self.undos.back(d, &mut board))
            .unwrap_or_default();
        pb::set_my_board(&mut st.config, &board);
        let left = room.rack.rig_on(st, board, steps);
        // (where the one that left is now, if it needed keeping: its steps wait there)
        let kept = |r: &&rigs::Rig| r.draft.is_some() && rigs::same_sound(&rigs::scene_of(r, 0), &was);
        if let Some(r) = list.iter().find(kept) {
            self.undos.leave(&r.name, left);
        }
        st.save_config();
        self.sounded = Sounded::default();
        self.turning = None;
        self.sel = None;
        self.view = View::Rig;
        self.fresh = true;
        self.said = None;
        self.list.stale();
        self.say(news);
    }

    fn save(&mut self, room: &mut RoomView, st: &mut AppState) {
        self.hear_mine(room, st);
        room.rack.board_commit(st);
        self.keep(room, st, None);
    }

    /// Save (`named`: as that). A rig with no name yet, or one that can't be saved over, asks for one.
    fn keep(&mut self, room: &mut RoomView, st: &mut AppState, named: Option<bench::Named>) {
        if room.song && room.rack.song_bench(st).is_some() {
            self.keep_over_song(room, st, named);
            return;
        }
        let board = room.rack.board_now(st);
        let now = Now {
            board: &board,
            level_app: pb::my_level_app(&st.config),
        };
        let t = now_secs();
        match bench::save(&bench::list(&st.userdata), &self.bench, now, named.as_ref(), t) {
            Ok(s) => {
                bench::write(&mut st.userdata, &s.writes, t);
                self.bench = s.bench;
                bench::keep_bench(&mut st.config, &bench::list(&st.userdata), &self.bench);
                st.save_config();
                self.list.stale();
                self.list.go(Tab::Mine);
                self.say(format!("Saved \u{201c}{}\u{201d} in Mine", s.name));
            }
            Err(bench::NotSaved::Empty) => self.say("There's nothing in it to save yet"),
            Err(bench::NotSaved::NoName | bench::NotSaved::Taken(_)) => self.ask_name(room, st),
        }
    }

    fn ask_name(&mut self, room: &mut RoomView, st: &mut AppState) {
        self.hear_mine(room, st);
        room.rack.board_commit(st);
        let board = room.rack.board_now(st);
        if board.blocks.is_empty() {
            self.say("There's nothing in it to save yet");
            return;
        }
        let rigs = bench::list(&st.userdata);
        // (the page's own name if nobody has it: a second of the same name gets a number)
        let name = match self.bench.from {
            From::New => "My rig",
            _ => &self.bench.name,
        };
        let name = rigs::fresh_name(&rigs, name);
        self.menu = None;
        self.naming = Some(naming::Naming::new(
            name,
            rigs.into_iter().map(|r| r.name).collect(),
        ));
    }

    /// The page's rig of yours that's saved, by its name.
    fn own_name(&self, st: &AppState) -> Option<String> {
        let rigs = bench::list(&st.userdata);
        self.bench
            .mine(&rigs)
            .filter(|r| r.draft.is_none())
            .map(|r| r.name.clone())
    }

    fn ask_rename(&mut self, st: &AppState) {
        let Some(was) = self.own_name(st) else { return };
        let others = (bench::list(&st.userdata).into_iter())
            .map(|r| r.name)
            .filter(|n| !crate::soundlinks::same_name(n, &was))
            .collect();
        let mut n = naming::Naming::new(was.clone(), others);
        n.was = Some(was);
        self.naming = Some(n);
    }

    /// The question is answered: saved by that name.
    fn named(&mut self, room: &mut RoomView, st: &mut AppState) {
        let Some(n) = self.naming.take() else { return };
        let name = n.text.trim().to_string();
        if let Some(path) = n.take {
            match self.takes.rename(&path, &name) {
                Ok(now) => self.shelf.renamed(&path, now),
                Err(why) => self.say(why),
            }
            return;
        }
        if name.is_empty() || n.was.is_some() && n.taken() {
            self.naming = Some(n); // (it says so)
            return;
        }
        if let Some(was) = n.was {
            self.hear_mine(room, st);
            if bench::rename(&mut st.userdata, &mut self.bench, &was, &name) {
                bench::keep_bench(&mut st.config, &bench::list(&st.userdata), &self.bench);
                st.save_config();
                self.list.stale();
                self.say(format!("It's called \u{201c}{name}\u{201d} now"));
            }
            return;
        }
        let rigs = bench::list(&st.userdata);
        let there = rigs.iter().find(|r| crate::soundlinks::same_name(&r.name, &name));
        let board = room.rack.board_now(st);
        let named = bench::Named {
            tags: match there {
                Some(r) => r.tags.clone(),
                None => vec![crate::soundlinks::character(&board).into()],
            },
            color: there.map_or(2, |r| r.color),
            star: there.is_some_and(rigs::Rig::starred),
            replace: there.is_some(),
            name: there.map_or(name, |r| r.name.clone()),
        };
        self.keep(room, st, Some(named));
    }

    fn delete(&mut self, room: &mut RoomView, st: &mut AppState, name: &str) {
        use crate::soundlinks::same_name;
        self.hear_mine(room, st);
        room.rack.board_commit(st);
        let t = now_secs();
        let list = bench::list(&st.userdata);
        let is = |n: &str| same_name(n, name);
        // (it's the one on the page, or its changes are: it leaves the page too, or it would look as if it hadn't gone)
        let here = self.bench.draft.as_deref().is_some_and(is)
            || matches!(&self.bench.from, From::Mine(n) if self.bench.draft.is_none() && is(n));
        let mut said = name.to_string();
        if let Some(r) = list.iter().find(|r| is(&r.name)) {
            said = r.draft.as_ref().map_or(r.name.clone(), |d| d.name.clone());
            let mut e = Picked::mine(r);
            if here {
                // (as it's heard now, not as it was last put away)
                e.board = room.rack.board_now(st);
                e.level_app = room.rack.level_app(st);
            }
            let now = Now {
                board: &e.board,
                level_app: e.level_app,
            };
            // (as something made from nothing: where it came from is what's going)
            let was = Bench {
                from: From::New,
                name: said.clone(),
                ..Bench::default()
            };
            if let Some(e) = earlier::Earlier::of(&was, now, t) {
                earlier::remember(&mut st.userdata, &e, t);
            }
        }
        // (the songs that play it keep it as their own)
        crate::soundlinks::delete(&mut st.userdata, name);
        if let Some(rig) = room.rack.board.rig.as_mut() {
            rig.resolve(&st.userdata);
        }
        if here {
            self.after_deleted(room, st, &list, name);
        }
        self.list.stale();
        self.say(format!(
            "Deleted \u{201c}{said}\u{201d}. It's under \u{201c}Earlier\u{201d} for a week"
        ));
    }

    /// The rig on the page was deleted: the next of yours goes on, or the first ready-made one; over a song, the song's.
    fn after_deleted(&mut self, room: &mut RoomView, st: &mut AppState, was: &[rigs::Rig], name: &str) {
        if room.song {
            if room.rack.trial_done_with() {
                self.songs_rig(room, st);
            }
            return;
        }
        let mut was: Vec<&rigs::Rig> = was.iter().collect();
        was.sort_by(|a, b| b.saved.total_cmp(&a.saved));
        let at = was
            .iter()
            .position(|r| crate::soundlinks::same_name(&r.name, name));
        let next = at.and_then(|i| was.get(i + 1).or_else(|| was.get(i.checked_sub(1)?)));
        let next = next.map(|r| Picked::mine(r)).or_else(|| Picked::ready("Clean"));
        // (nothing of it is put away: it's under "Earlier" already)
        self.bench = Bench {
            from: From::Ready(String::new()),
            base: room.rack.board_now(st),
            ..Bench::default()
        };
        if let Some(p) = next {
            self.put_on(room, st, p);
        }
    }

    fn show(&mut self, room: &mut RoomView, st: &mut AppState, v: View) {
        if let View::Piece(u) = v {
            self.learned(st, stage::HINT_OPEN);
            self.sel = Some(u);
        }
        if v == View::Takes {
            self.takes.refresh();
        }
        self.view = v;
        self.piece = piece::Open::default();
        gear::opened(self, room, st, v);
    }

    /// The gear found on a capture by its name (the downloads card's way in).
    pub fn show_capture(&mut self, room: &mut RoomView, st: &mut AppState, name: &str) {
        self.show(room, st, View::Gear(Want::Look));
        gear::show_capture(self, name);
    }

    fn move_piece(&mut self, room: &mut RoomView, st: &mut AppState, u: u32, before: Option<u32>) {
        self.hear_mine(room, st);
        let b = room.rack.board_now(st);
        let Some(i) = b.index_of(u) else { return };
        let rest: Vec<u32> = b.blocks.iter().map(|x| x.uid).filter(|x| *x != u).collect();
        let to = before
            .and_then(|x| rest.iter().position(|r| *r == x))
            .unwrap_or(rest.len());
        if to != i {
            room.rack.move_block(st, u, to);
            room.rack.board_commit(st);
        }
    }

    /// Easy knob `k` at `u`: from the rig as the drag began, so several knobs keep their shares.
    fn turn(&mut self, room: &mut RoomView, st: &mut AppState, k: usize, u: f32) {
        if self.turning.as_ref().is_none_or(|t| t.knob != k) {
            self.hear_mine(room, st);
            room.rack.board_commit(st);
            let start = room.rack.board_now(st);
            let Some(q) = easy::easy(&start).into_iter().nth(k) else {
                return;
            };
            self.turning = Some(Turning { knob: k, q, start });
        }
        let Some(t) = &self.turning else { return };
        let b = easy::turned(&t.start, &t.q, u);
        room.rack.board_edit(st, |x| *x = b);
    }

    /// A recording is finished and kept: said on the page, which has it under Takes.
    pub(in crate::room) fn recorded(&mut self, st: &mut AppState) {
        if let Some(secs) = st.rec.take_saved() {
            self.takes.refresh();
            self.say(format!(
                "Recorded {}. Hear it beside Takes, or loop it from there",
                crate::recording::clock(secs)
            ));
        }
    }

    /// Letters go in a box.
    fn typing(&self) -> bool {
        self.list.finding || self.naming.is_some() || self.gear.typing()
    }

    /// The piece that isn't heard while W is held: the one under the pointer, else the one that's chosen.
    fn hold(&mut self, room: &mut RoomView, st: &AppState) {
        let typing = self.typing();
        let down = st
            .ctx
            .input(|i| i.key_down(egui::Key::W) && i.modifiers.is_none());
        let of = self.stage.over.or(self.sel);
        let uid = of.filter(|_| down && !typing && !room.shot);
        self.held_out = uid;
        room.rack.without(st, uid);
    }

    /// The hint line's part `i` has been done once: it isn't needed again.
    fn learned(&mut self, st: &mut AppState, i: usize) {
        let was = stage::hints_left(&st.config);
        if was[i] {
            let mut now = was;
            now[i] = false;
            st.config.set("room_hints", serde_json::json!(now));
            st.save_config();
        }
    }

    pub fn event(&mut self, room: &mut RoomView, st: &mut AppState, ev: &Event) {
        keys::handle(self, room, st, ev);
    }
}

/// The rack's news in one line: its second half where it says more than which key takes it back (the page has that key).
fn line_of(a: &str, b: &str) -> String {
    let b = b.trim_start_matches([' ', '\u{b7}']).trim();
    if b.is_empty() || b.contains("Ctrl Z") || b.contains("Undo") {
        a.to_string()
    } else {
        format!("{a} \u{b7} {b}")
    }
}

/// A piece's name on the page.
pub(super) fn name(b: &Block) -> String {
    easy::name(b)
}
