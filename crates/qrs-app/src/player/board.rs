//! The Rig tile (the Pedalboard tile before P37.12; PLAN.md P14.3-P14.4, D26), and the rack it shares with the
//! amp room.
//!
//! The tile: the song's tones (the one playing lit; SONG follows the chart's tone changes), the chain as small
//! pedals (click one to show it, double-click or its light to switch it, drag to move it, + to add one), the
//! shown block's face with every control (drag a knob up or down, Shift for fine, the wheel for steps,
//! double-click for its default; ‹ › try the other models of its kind; the footswitch), the input and output
//! meters and DRY, which bypasses everything while held on to compare. The expand key opens the amp room, where the
//! rest is done (`room/page`). The board's own big view and editor went at P63.12: nothing opened them any more.
//!
//! Edits go to the running board in place (tails ring on) and are kept when the mouse lets go: a song's tone in
//! userdata.json (`rigs`), your own board in config.json (`tone_board`). The header names the sound that's on, a
//! drop-down of your sounds (`sounds.rs`); a change lights a Save key that keeps it as one (`savechip.rs`, P56.4).

use qrs_ui::tip::{Gesture, Tip};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Align2, Color32, CursorIcon, Event, Key, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2, pos2, vec2,
};
use qrs_audio::board::{self, Block, Board, Face, Kind, MAX_BLOCKS, MODELS, Unit, catalog};
use qrs_audio::rt::ToneFade;
use qrs_audio::tone::ToneSpec;
use qrs_ui::icons::Icon;
use qrs_ui::keys;
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, RoundKind, interact};

use super::PlayerView;
use super::tiles::CLOSE_SLOT;
use crate::pedalboard::{self as pb, SongRig};
use crate::pedalfaces::{self as faces, Detail, Hot};
use crate::room::rigs::at_level;
use crate::state::AppState;

pub(crate) mod captures;
pub(crate) mod change;
mod edit;
pub(crate) mod keep;
mod puton;
mod rows;
mod savechip;
mod sounds;
#[cfg(test)]
mod tiletests;
pub(crate) mod trying;
pub(crate) use trying::Trial;

/// A tone picked by hand on the tile (it holds until the song or part changes, or SONG is turned back on).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Tone(usize),
    Mine,
}

/// The block browser: where it adds (or which block it changes) and what it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Picker {
    Kinds { at: usize },
    Models { at: usize, kind: Kind },
}

/// A knob being turned: which copy of the face holds it (`tag`: the tile, the room's open
/// unit...), the block and knob, where the drag started and the knob's turn there. Only the face with the same tag
/// moves or ends it (B1, P37.1: two copies of one face used to fight over it, and the knob never turned).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct KnobDrag {
    pub tag: &'static str,
    pub uid: u32,
    pub knob: usize,
    pub start: Pos2,
    pub u0: f32,
    pub across: bool,
    pub len: f32,
}

/// A block being dragged along the chain to a new place.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MoveDrag {
    pub uid: u32,
    pub grab: f32,
    pub x: f32,
    /// Down from the unit's top to the pointer, and the lifted unit's top (a chain in rows).
    pub grab_y: f32,
    pub y: f32,
    pub moved: bool,
    /// The pass its strip last drew it in: the button coming up is the strip's to see (and drop) the next pass;
    /// `board_update` runs first and ends only a move whose strip has gone (P38.1).
    pub pass: u64,
}

/// What a control does with a knob drag this frame (`drag_step`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DragAct {
    /// Nothing for this control.
    Idle,
    /// A press on it: a drag starts here.
    Start,
    /// It holds the drag: the pointer has moved this far (points, along its direction) since the start.
    Turn(f32),
    /// It held the drag and the button is up: keep the edit.
    End,
}

/// The drag rule for one control of one face (pure, so it's tested): `tag`/`uid`/`knob` are the control, `down_here`
/// whether the button went down on it (egui gives a press to one widget only), `pos` the pointer, `any_down` whether
/// any button is still held anywhere. A face with another tag never ends a drag it doesn't hold.
pub(crate) fn drag_step(
    state: Option<&KnobDrag>,
    tag: &'static str,
    uid: u32,
    knob: usize,
    down_here: bool,
    pos: Option<Pos2>,
    any_down: bool,
) -> DragAct {
    let owned = state.is_some_and(|d| d.tag == tag && d.uid == uid && d.knob == knob);
    if owned {
        let d = state.expect("owned");
        return match (any_down, pos) {
            (true, Some(p)) => Act::turn(d, p),
            (true, None) => DragAct::Turn(0.0),
            (false, _) => DragAct::End,
        };
    }
    if down_here && pos.is_some() {
        return DragAct::Start;
    }
    DragAct::Idle
}

struct Act;
impl Act {
    fn turn(d: &KnobDrag, p: Pos2) -> DragAct {
        DragAct::Turn(if d.across {
            p.x - d.start.x
        } else {
            d.start.y - p.y
        })
    }
}

/// Where a lifted block would land on the chain: an accent bar at `x`, over `y`.
fn drop_mark(p: &egui::Painter, x: f32, y: (f32, f32)) {
    let th = t();
    let bar = Rect::from_min_max(pos2(x - px(1.5), y.0), pos2(x + px(1.5), y.1));
    paint::glow(p, bar, th.accent, 6.0, Some(0.5), Some(px(1.5)));
    p.rect_filled(bar, px(1.5), th.accent);
    for yy in [y.0, y.1] {
        p.circle_filled(pos2(x, yy), px(3.5), th.accent);
    }
}

/// The Needle Comp's ratio key under `at`, its keys' tray centred on `c`: 4 and 8 on top, 12 and 20 under them
/// (the face's `RATIO_KEYS`).
pub(crate) fn ratio_key(c: Pos2, at: Pos2) -> f32 {
    match (at.x >= c.x, at.y >= c.y) {
        (false, false) => 4.0,
        (true, false) => 8.0,
        (false, true) => 12.0,
        (true, true) => 20.0,
    }
}

/// A control the wheel can turn: (block, knob, its rect).
#[derive(Clone, Copy, Debug)]
struct WheelSpot {
    uid: u32,
    knob: usize,
    rect: Rect,
}

pub struct BoardUi {
    /// Where the chain drew its units last frame (uid, rect).
    #[cfg(test)]
    chips: Vec<(u32, Rect)>,
    /// The Rig card's rows for this song's tones (P62.19).
    chain_rows: usize,
    /// The engine's clip count last seen, until when the input meter shows CLIP, and when it was last said.
    clips_seen: Option<u32>,
    clip_until: Option<Instant>,
    clip_said: Option<Instant>,
    pub rig: Option<SongRig>,
    rig_for: String,
    /// `inputguard::played` when this rig's song was opened: what's played since teaches the hand.
    hand_since: u64,
    /// Where the song was last frame, and since when the guitar has been at rest.
    pos_seen: f64,
    rest_from: Option<Instant>,
    /// A test's guitar: the input's level (0..1), where there is no engine.
    #[cfg(test)]
    pub test_input: Option<f32>,
    /// The song's tone in force now (followed from the chart).
    pub song_tone: usize,
    pub pick: Option<Pick>,
    mine: Option<Board>,
    /// The rig on trial over the song: what plays while there is one (P63.4).
    trying: Option<trying::Trial>,
    /// The piece left out while a key is held (`Rack::without`).
    without: Option<u32>,
    /// Pieces changed for others, as they were; the rigs they were on, with the level each had; every level quickRS gave
    /// the board here; the rig after the last change, with the one it was made as loud as; and the rig being evened after
    /// a change (`change`).
    /// `hearing`: a piece heard in another's place before it's chosen.
    left: Vec<change::Left>,
    evened: Vec<Board>,
    gave: Vec<f32>,
    like: Option<(Board, Board)>,
    evening: Option<change::Evening>,
    hearing: Option<change::Hearing>,
    /// The block shown on the tile.
    pub sel: Option<u32>,
    pub picker: Option<Picker>,
    drag: Option<KnobDrag>,
    pub(crate) moving: Option<MoveDrag>,
    dirty: bool,
    wheeled: Option<Instant>,
    /// Everything bypassed, to compare with the dry guitar.
    pub dry: bool,
    pub(crate) sent: Option<Board>,
    /// Whose board that was (`send` tells a song going on to its next tone from another rig put on).
    sent_for: Option<Source>,
    /// Save as: the name being typed (P56.4).
    naming: Option<savechip::Naming>,
    wheel: Vec<WheelSpot>,
    tile_rect: Rect,
    /// Edits that can be undone (the board before, what changed), newest last; and redone.
    hist: Vec<(Board, String)>,
    redo: Vec<(Board, String)>,
    /// The board as last kept, and which board that is (the history is per board).
    kept: Option<Board>,
    kept_for: String,
    /// What's heard instead of the board shown (the amp room's Compare, a tone heard from its row): the one record of
    /// it. What the screen says you're hearing is read from here, so it can't disagree (P61.R3 H1).
    pub audition: Option<Board>,
    /// This is the amp room's rack, not the player's Rig card's.
    pub in_room: bool,
    /// Your saved sounds listed on the tile (P23.3), and the picks that can be taken back, newest last (P56.4).
    sounds: Option<sounds::SoundPick>,
    steps: Vec<sounds::Step>,
    /// The last edit kept, to offer saving for; your board just saved as a sound (which board it was on, when); the
    /// last edit made; where what plays comes from, as last worked out (`savechip`).
    offer: Option<savechip::Offer>,
    saved_mine: Option<(String, Instant)>,
    edited_at: Option<Instant>,
    known: Option<savechip::Known>,
    /// Song complete's "Keep this sound" (P63.7).
    keep: Option<keep::Seen>,
    /// The song has moved on to another tone, and the tile stays on the one in use (FOLLOW reads HOLDING).
    holding: bool,
    /// The pass the tile was last drawn in.
    tile_pass: u64,
    /// The toast said now stays a little longer (it says what a save did).
    linger: bool,
    /// Screenshots: `rigs` and `rig_sounds` as they were before a shot changed them.
    #[cfg(feature = "shots")]
    shot_was: Option<[Option<serde_json::Value>; 2]>,
    /// Where the tile's parts are, for the driver (`savechip::Spots`).
    spots: savechip::Spots,
    /// The two IR cabs an amp of ours put off (`captures::engage_keeping`).
    ir_pair: Vec<u32>,
    /// A capture unit whose file is asked for: the amp room's gear has the captures.
    pub choose: Option<u32>,
    /// The frame `begin_frame` last ran in (it runs once a frame, whoever calls it first).
    frame: u64,
    /// Faces and strips drawn now are under an overlay: drawn only, nothing turns or takes the wheel (B1, B4).
    pub inert: bool,
    /// The starting board last put on your board from the tile's pills (song with no rig): lit, and YOURS reads
    /// BACK until it's taken back (B6).
    tile_preset: Option<usize>,
}

impl Default for BoardUi {
    fn default() -> Self {
        BoardUi {
            #[cfg(test)]
            chips: Vec::new(),
            clips_seen: None,
            clip_until: None,
            clip_said: None,
            rig: None,
            rig_for: String::new(),
            hand_since: crate::inputguard::played(),
            pos_seen: 0.0,
            rest_from: None,
            #[cfg(test)]
            test_input: None,
            song_tone: 0,
            pick: None,
            mine: None,
            trying: None,
            without: None,
            left: Vec::new(),
            evened: Vec::new(),
            gave: Vec::new(),
            like: None,
            evening: None,
            hearing: None,
            sel: None,
            picker: None,
            drag: None,
            moving: None,
            dirty: false,
            wheeled: None,
            dry: false,
            sent: None,
            sent_for: None,
            naming: None,
            wheel: Vec::new(),
            tile_rect: Rect::NOTHING,
            hist: Vec::new(),
            redo: Vec::new(),
            kept: None,
            kept_for: String::new(),
            audition: None,
            in_room: false,
            sounds: None,
            steps: Vec::new(),
            offer: None,
            saved_mine: None,
            edited_at: None,
            known: None,
            keep: None,
            holding: false,
            tile_pass: 0,
            linger: false,
            #[cfg(feature = "shots")]
            shot_was: None,
            spots: Default::default(),
            ir_pair: Vec::new(),
            choose: None,
            frame: u64::MAX,
            inert: false,
            tile_preset: None,
            chain_rows: 1,
        }
    }
}

/// Whose board plays, and is drawn, edited and kept: `Rack::source` alone decides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Source {
    /// One of the song's tones.
    Song(usize),
    /// The rig outside songs.
    Mine,
    /// A rig on trial over the song (P63.4), and which: kept nowhere.
    Trying(u32),
}

/// What the board's UI needs of the song it's shown with (nothing in the amp room: no song, the board is yours).
#[derive(Clone, Debug, Default)]
pub struct SongCtx {
    pub title: String,
    pub display_title: String,
    pub artist: String,
    pub sid: String,
    pub part_name: String,
    /// The part's tones only (`rig`, `base_tone`, `tones`): what `SongRig` reads.
    pub arr: qrs_formats::Arrangement,
    /// The song's position now, and whether it's playing.
    pub pos: f64,
    pub playing: bool,
}

/// The pedalboard's state and UI (the tile, the faces with their controls, the history), owned by the player and by
/// the amp room (D47): everything it needs of its host is here, and what it says or asks goes out through `said`, `tip`
/// and `reqs` for the host to show.
pub struct Rack {
    pub board: BoardUi,
    pub song: SongCtx,
    pub engine: Option<std::sync::Arc<qrs_audio::Engine>>,
    /// The tooltip to draw this frame (text, key, where, anchor).
    pub tip: Option<(Tip, Pos2, Align2)>,
    /// Toasts to show: (text, tail).
    pub said: Vec<(String, String)>,
    pub reqs: Vec<super::PlayerReq>,
    /// What "My board" is called here (the amp room: the rig's name).
    pub title: Option<String>,
}

impl Rack {
    pub fn new(engine: Option<std::sync::Arc<qrs_audio::Engine>>) -> Rack {
        Rack {
            board: BoardUi::default(),
            song: SongCtx::default(),
            engine,
            tip: None,
            said: Vec::new(),
            reqs: Vec::new(),
            title: None,
        }
    }

    pub fn engine(&self) -> Option<&std::sync::Arc<qrs_audio::Engine>> {
        self.engine.as_ref()
    }

    pub fn say(&mut self, text: impl Into<String>, tail: impl Into<String>) {
        self.said.push((text.into(), tail.into()));
    }

    /// There's an edit to undo / to redo.
    pub fn can_undo(&self) -> bool {
        !self.board.hist.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.board.redo.is_empty()
    }

    /// What Undo would take back, in words (the history's own names, D193), for the amp room's tooltip (P54.24).
    pub fn undo_label(&self) -> Option<String> {
        self.board.hist.last().map(|h| h.1.clone())
    }

    /// What Redo would put back.
    pub fn redo_label(&self) -> Option<String> {
        self.board.redo.last().map(|h| h.1.clone())
    }
}

impl PlayerView {
    /// The rack in step with the player: the engine, the song's position, and the part when it changed.
    pub(super) fn rack_sync(&mut self) {
        let e = self.transport.engine().cloned();
        let r = &mut self.rack;
        r.engine = e;
        r.song.pos = self.transport.position();
        r.song.playing = self.transport.playing();
        if r.song.sid != self.sid || r.song.part_name != self.part_name || r.song.title != self.entry.title {
            r.song.title = self.entry.title.clone();
            r.song.display_title = self.entry.display_title();
            r.song.artist = self.entry.artist.clone();
            r.song.sid = self.sid.clone();
            r.song.part_name = self.part_name.clone();
            r.song.arr = qrs_formats::Arrangement {
                rig: self.chart.arr.rig.clone(),
                base_tone: self.chart.arr.base_tone.clone(),
                tones: self.chart.arr.tones.clone(),
                ..Default::default()
            };
        }
    }

    /// What the rack said, its tooltip and its requests, to the player's.
    fn rack_drain(&mut self) {
        let secs = if std::mem::take(&mut self.rack.board.linger) {
            3.5
        } else {
            1.6
        };
        for (a, b) in std::mem::take(&mut self.rack.said) {
            self.say_for(a, b, secs);
        }
        if let Some(t) = self.rack.tip.take() {
            self.tip = Some(t);
        }
        self.reqs.append(&mut self.rack.reqs);
    }

    pub fn board_update(&mut self, st: &mut AppState) {
        self.rack_sync();
        let was = self.rack.board.rig_for.clone();
        self.rack.board_update(st);
        if self.rack.board.rig_for != was {
            self.rack.tone_in_step(st); // (another song or part: its own tone, or the one outside songs)
        }
        self.rack_drain();
    }

    pub fn board_leave(&mut self, st: &mut AppState) {
        self.rack_sync();
        self.rack.board_leave(st);
        self.rack_drain();
    }

    #[cfg(feature = "shots")]
    pub(crate) fn board_use(&mut self, st: &mut AppState) {
        self.rack_sync();
        self.rack.board_use(st);
        self.rack_drain();
    }

    #[cfg(feature = "shots")]
    pub(crate) fn board_shot(&mut self, st: &mut AppState, preset: Option<&str>, sel: Option<&str>) {
        self.rack_sync();
        self.rack.board_shot(st, preset, sel);
        self.rack_drain();
    }

    #[cfg(feature = "shots")]
    pub(crate) fn board_sounds_shot(&mut self, st: &mut AppState, what: &str) {
        self.rack_sync();
        self.rack.sounds_shot(st, what);
        self.rack_drain();
    }

    pub fn board_wheel(&mut self, st: &mut AppState, pos: Pos2, notches: f32, shift: bool) -> bool {
        self.rack_sync();
        let used = self.rack.board_wheel(st, pos, notches, shift);
        self.rack_drain();
        used
    }

    pub fn board_key(&mut self, st: &mut AppState, ev: &Event) -> bool {
        let used = self.rack.board_key(st, ev);
        self.rack_drain();
        used
    }

    pub(super) fn draw_board_tile(
        &mut self,
        ui: &Ui,
        st: &mut AppState,
        x: f32,
        y: f32,
        w: f32,
        lifting: bool,
    ) -> f32 {
        self.rack_sync();
        let h = self.rack.draw_board_tile(ui, st, x, y, w, lifting);
        self.rack_drain();
        h
    }
}

// -- small drawing helpers --------------------------------------------------------------------------------------------

/// What a block is after ("after a 1959 Super Lead"), or the file it runs (a NAM capture's name, P31).
pub(crate) fn after_line(blk: &Block) -> String {
    Rack::file_name(blk).unwrap_or_else(|| format!("after {}", blk.def().after))
}

/// The models to offer for a kind: ours, then a NAM capture or IR cab where captures are on (P31).
pub(crate) fn kind_models(kind: Kind) -> Vec<(usize, &'static board::ModelDef)> {
    catalog::of_kind(kind)
        .chain(catalog::files().filter(move |(_, m)| crate::captures::ON && m.kind == kind))
        .collect()
}

fn caps(p: &Painter, s: &str, pos: Pos2, size: f32, color: Color32, anchor: Align2) -> Rect {
    text::caps(p, s, pos, size, color, anchor, None)
}

/// A phrase and its whole-word beginnings, longest first, without a trailing comma ("real amp, captured", "real amp";
/// P54.36); a lone word only when it says something by itself (6 letters or more: "Acoustic", not "real").
fn word_prefixes(s: &str) -> Vec<String> {
    let words: Vec<&str> = s.split_whitespace().collect();
    (1..=words.len())
        .rev()
        .map(|k| {
            words[..k]
                .join(" ")
                .trim_end_matches([',', ';', ':', '\u{b7}'])
                .trim_end()
                .to_string()
        })
        .filter(|w| w.contains(' ') || w.chars().count() >= 6 || words.len() == 1)
        .collect()
}

/// The pills' widths in `room` from what each needs (P54.36, D545): all grown alike when they fit; when they don't, the
/// short ones keep what they need and only the longest give up room, down to one width.
fn pill_widths(needs: &[f32], room: f32) -> Vec<f32> {
    let total: f32 = needs.iter().sum::<f32>().max(1e-3);
    if total <= room {
        return needs.iter().map(|w| w * room / total).collect();
    }
    // the cap c with sum(min(need, c)) = room
    let mut sorted = needs.to_vec();
    sorted.sort_by(f32::total_cmp);
    let mut left = room;
    let mut cap = 0.0;
    for (i, w) in sorted.iter().enumerate() {
        let rest = (sorted.len() - i) as f32;
        if w * rest >= left {
            cap = left / rest;
            break;
        }
        left -= w;
    }
    needs.iter().map(|w| w.min(cap)).collect()
}

/// A row of pills in a sunken track: the pill family's choice pill (P57.13b: its quiet well and glass thumb, no
/// longer the bright ivory key, D739), its labels in small caps, with the widths each option needs (`pill_widths`: the short ones whole, only the longest, the
/// song's tone names with their whole name in the tooltip, may end in "…", D541), the last `fixed` wide if given
/// (the FOLLOW lamp in the RIG tile's row). The caller takes the clicks on the returned rects. Hover and press floors from the pointer, as the caller's own keys take them.
fn pills_with(
    p: &Painter,
    track: Rect,
    labels: &[String],
    sel: Option<usize>,
    size: f32,
    fixed: Option<f32>,
    tipped: usize,
) -> Vec<Rect> {
    let ctx = p.ctx();
    let strs: Vec<&str> = labels.iter().map(String::as_str).collect();
    let h = track.height();
    let base = widgets::Segmented {
        size,
        pad: 3.0,
        r: h / 2.0,
        inner_r: ((h - 6.0) / 2.0).max(1.0),
        caps: true,
        ..widgets::Segmented::new(&strs, sel)
    };
    let inner_w = track.width() - 2.0 * px(3.0);
    // (the options' margins come in before a name is cut: at 980 wide "ACOUSTIC" read "ACOU…" with room to spare
    // in the others' margins, QA P57.28)
    let words = |l: &str| text::width(ctx, l, base.label_style(800, t().caption));
    let room = inner_w - fixed.unwrap_or(0.0);
    let cut = if fixed.is_some() && !strs.is_empty() {
        &strs[..strs.len() - 1]
    } else {
        &strs[..]
    };
    let natural: f32 = cut.iter().map(|l| words(l) + px(16.0)).sum();
    let tight = natural > room;
    let (margin, inset) = if tight {
        (px(10.0), px(8.0))
    } else {
        (px(16.0), px(12.0))
    };
    // (and the caps' letter spacing goes, before a letter does)
    let base = widgets::Segmented { caps: !tight, ..base };
    let words = |l: &str| text::width(ctx, l, base.label_style(800, t().caption));
    let need = |l: &str| words(l) + margin;
    let widths = match fixed {
        Some(fw) if !strs.is_empty() => {
            let n = strs.len() - 1;
            let mut w = pill_widths(
                &strs[..n].iter().map(|l| need(l)).collect::<Vec<_>>(),
                (inner_w - fw).max(0.0),
            );
            w.push(fw);
            w
        }
        _ => pill_widths(&strs.iter().map(|l| need(l)).collect::<Vec<_>>(), inner_w),
    };
    // (a name cut to its option, its whole name in the caller's tooltip)
    let shown: Vec<String> = strs
        .iter()
        .zip(&widths)
        .enumerate()
        .map(|(i, (l, w))| {
            if i < tipped {
                text::fit_tipped(ctx, l, base.label_style(800, t().caption), w - inset)
            } else {
                l.to_string()
            }
        })
        .collect();
    let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
    let seg = widgets::Segmented {
        labels: &shown,
        widths: Some(widths.clone()),
        ..base
    };
    // (the option under the pointer, from the same rects the pill lays out)
    let mut rects = Vec::with_capacity(widths.len());
    let mut x = track.min.x + px(3.0);
    for w in &widths {
        rects.push(Rect::from_min_size(
            pos2(x, track.min.y + px(3.0)),
            vec2(*w, h - 2.0 * px(3.0)),
        ));
        x += w;
    }
    let (hover, press, down) = ctx.input(|i| {
        (
            i.pointer.hover_pos(),
            i.pointer.press_origin(),
            i.pointer.primary_down(),
        )
    });
    let hover = hover.filter(|m| p.clip_rect().contains(*m));
    let hot = hover.and_then(|m| rects.iter().position(|r| r.contains(m)));
    let held = hot.filter(|&i| down && press.is_some_and(|o| rects[i].contains(o)));
    let id = egui::Id::new(("board-pills", track.min.x.round() as i32, labels.len()));
    widgets::pill_painted(p, track, id, &seg, hot, held)
}

/// A lamp key's label size (small caps, points).
const LAMP_CAPS: f32 = 10.0;

/// How wide a lamp key must be to hold `label` whole: the lamp's slot, the words in the real style, a margin
/// (P54.32: the RIG tile's FOLLOW ran out of its fixed 62-point box at a larger text size).
fn lamp_need(ctx: &egui::Context, label: &str) -> f32 {
    px(19.0) + text::width(ctx, label, Style::caps(LAMP_CAPS, t().caption)) + px(9.0)
}

/// The first of `labels` (longest first) that fits a lamp key `w` wide whole; none: the lamp alone (never cut
/// with "…", P54.32, D510).
fn lamp_label<'a>(ctx: &egui::Context, w: f32, labels: &[&'a str]) -> Option<&'a str> {
    labels.iter().copied().find(|l| lamp_need(ctx, l) <= w + 0.01)
}

/// The RIG tile's FOLLOW key's width on a row `row_w` wide: as wide as its word needs at this text size, up to a
/// third of the row (the tones need the rest); past that the lamp alone (P54.32).
fn follow_w(ctx: &egui::Context, row_w: f32) -> f32 {
    lamp_need(ctx, "FOLLOW").max(px(62.0)).min(row_w / 3.0)
}

/// A pill option's label style at `size` (small caps, tracked), as `pills_with` draws it.
fn pill_style(size: f32) -> Style {
    Style::new(size, 800, t().caption).tracked(text::CAPS_TRACK)
}

/// The label of the pill that's your own rig, after the song's `tones` with `room` for them all: "ALWAYS YOURS" when
/// it's on for every song and that fits whole, else "YOURS" (the line under the row says it's on every song). After
/// Sam Charchian's PR #33 (P62.22).
fn yours_label(
    ctx: &egui::Context,
    tones: &[String],
    room: f32,
    size: f32,
    margin: f32,
    always: bool,
) -> &'static str {
    const WHOLE: &str = "ALWAYS YOURS";
    let need = |l: &str| text::width(ctx, l, pill_style(size)) + margin;
    if always && tones.iter().map(|l| need(l)).sum::<f32>() + need(WHOLE) <= room {
        WHOLE
    } else {
        "YOURS"
    }
}

/// The RIG tile's FOLLOW key's width beside `tones` (P57.31): `follow_w`, but never so wide the tones are cut while
/// the lamp alone would leave them whole ("ACOUS..." at 980 with FOLLOW taking a third of the row); the lamp alone
/// says FOLLOW in its tooltip.
fn follow_fit(ctx: &egui::Context, row_w: f32, tones: &[String], size: f32) -> f32 {
    let need: f32 = tones
        .iter()
        .map(|l| text::width(ctx, l, pill_style(size)) + px(16.0))
        .sum();
    let free = row_w - 2.0 * px(3.0) - need;
    follow_w(ctx, row_w).min(free.max(px(26.0)))
}

/// A small toggle key with a light: (rect, on). Its label is the first of `labels` that fits inside the key.
fn lamp_key(p: &Painter, r: Rect, labels: &[&str], on: bool, hot: bool) {
    let th = t();
    if on {
        keys::key_face(p, r, Some(9.0), false, false);
    } else {
        paint::inset(p, r, Some(9.0), 2.0, Fill::Base);
    }
    lamp_mark(
        p,
        r,
        labels,
        on,
        if on { keys::key_ink(false) } else { th.caption },
    );
    if hot {
        p.rect_stroke(
            r.expand(1.0),
            10.0,
            Stroke::new(1.0, th.accent.gamma_multiply(0.6)),
            egui::StrokeKind::Outside,
        );
    }
}

/// A lamp and then its label (lamp before label wherever a lamp is part of a key, ui-art #17): lit, the accent's
/// light; off, a dark well with a hairline rim, not a tinted bead.
fn lamp_mark(p: &Painter, r: Rect, labels: &[&str], on: bool, ink: egui::Color32) {
    let th = t();
    let lc = pos2(r.min.x + px(11.0), r.center().y);
    if on {
        paint::led(p, lc, 7.0, th.accent);
    } else {
        p.circle(lc, 3.0, th.base_lo, Stroke::new(1.0, th.line));
    }
    if let Some(label) = lamp_label(p.ctx(), r.width(), labels) {
        caps(
            p,
            label,
            pos2(lc.x + px(8.0), r.center().y),
            LAMP_CAPS,
            ink,
            Align2::LEFT_CENTER,
        );
    }
}

/// A level meter: a groove, the target band, the level, and a dB readout (CLIP while the input clips). The label
/// keeps clear of the readout at its widest: a device name after " · " that doesn't fit is cut to its first word
/// ("IN · FOCUSRITE"), or left off if even that doesn't fit (the header names the device too).
fn meter(p: &Painter, r: Rect, label: &str, peak: f32, target: bool, clip: bool) {
    let _steady = qrs_ui::text::steady();
    let th = t();
    let db = 20.0 * peak.max(1e-6).log10();
    let ud = |d: f32| ((d + 60.0) / 60.0).clamp(0.0, 1.0);
    let ctx = p.ctx();
    let mut read_w = text::width(ctx, "-100 dB", Style::new(9.0, 800, th.caption));
    // (larger text in a narrow tile left "OUT" no room beside the widest reading: the one shown, then)
    if text::width(ctx, label, Style::caps(9.0, th.caption)) > r.width() - read_w - px(8.0) {
        read_w = text::width(
            ctx,
            &format!("{:.0} dB", db.max(-60.0)),
            Style::new(9.0, 800, th.caption),
        );
    }
    let room = (r.width() - read_w - px(8.0)).max(px(12.0));
    let fits = |s: &str| text::width(ctx, s, Style::caps(9.0, th.caption)) <= room;
    let mut label = label.to_string();
    if !fits(&label)
        && let Some((head, name)) = label.split_once(" \u{b7} ")
    {
        let word = name.split_whitespace().next().unwrap_or(name);
        let short = format!("{head} \u{b7} {word}");
        label = if fits(&short) { short } else { head.to_string() };
    }
    text::caps(
        p,
        &label,
        pos2(r.min.x, r.min.y + px(5.0)),
        9.0,
        th.caption,
        Align2::LEFT_CENTER,
        Some(room),
    );
    // (the one meter scale, D1053; a target meter is amber under its band too)
    let hot = f64::from(db) >= qrs_ui::knobs::METER_AMBER_DB;
    let color = if clip || f64::from(db) >= qrs_ui::knobs::METER_RED_DB {
        th.miss
    } else if hot {
        th.warn
    } else if target && db > -18.0 {
        th.hit
    } else if target {
        th.warn
    } else {
        th.hit
    };
    let txt = if clip {
        "CLIP".to_string()
    } else if peak < 1e-5 {
        "\u{2212}\u{221e}".to_string()
    } else {
        format!("{:.0} dB", db)
    };
    text::draw(
        p,
        &txt,
        pos2(r.max.x, r.min.y + px(5.0)),
        Align2::RIGHT_CENTER,
        Style::new(9.0, 800, if peak < 1e-5 { th.caption } else { color }),
        None,
    );
    let g = Rect::from_min_max(pos2(r.min.x, r.max.y - px(8.0)), r.max);
    paint::inset(p, g, Some(4.0), 1.5, Fill::Color(th.track));
    let inner = g.shrink(1.0);
    if target {
        let band = Rect::from_min_max(
            pos2(inner.min.x + inner.width() * ud(-18.0), inner.min.y),
            pos2(inner.min.x + inner.width() * ud(-6.0), inner.max.y),
        );
        p.rect_filled(band, 2.0, th.hit.gamma_multiply(0.18));
    }
    let fill = Rect::from_min_max(inner.min, pos2(inner.min.x + inner.width() * ud(db), inner.max.y));
    p.rect_filled(fill, 3.0, color);
}

/// A kind's colour as words on the page, readable in every theme.
pub(super) fn kind_ink(k: Kind) -> Color32 {
    paint::ink_on(faces::kind_colour(k), t().screen)
}

/// A tone's label for a pill: its first word, at most six letters ("clean lead" → "CLEAN", "breakdown" → "BREAK").
fn short_tone(label: &str) -> String {
    let w = label.split(' ').next().unwrap_or(label).to_uppercase();
    // (the first word whole up to 8 letters, ACOUSTIC among them; longer ones cut with an ellipsis: "ACOUS" read
    // as a typo, P37.4b; the pills share the row by their labels' widths)
    if w.chars().count() > 8 {
        let mut s: String = w.chars().take(7).collect();
        s.push('…');
        s
    } else {
        w
    }
}

/// Strip a device name to its first words ("Focusrite USB ASIO", "Analogue 1 + 2").
fn short_device(n: &str) -> String {
    let n = n.split('(').next().unwrap_or(n).trim();
    let mut s: String = n.chars().take(22).collect();
    if n.chars().count() > 22 {
        s.push('\u{2026}');
    }
    s.to_uppercase()
}

/// A cab's two mic knobs say the same: a named mic sets its type, and another type is that type's own mic again (the
/// picture and the lit type said Condenser while a dynamic played).
fn one_mic(b: &mut Block, turned: &str) {
    let d = b.def();
    let (Some(t), Some(m)) = (d.knob_index("mic_type"), d.knob_index("mic_model")) else {
        return;
    };
    match turned {
        "mic_type" => b.v[m] = 0.0,
        "mic_model" => b.v[t] = crate::pedalfaces::mic_kind(b) as f32,
        _ => {}
    }
}

/// What changed between two boards, in a few words ("Treble 6.0 \u{2192} 6.5", "Added Mean Green").
fn change_label(before: &Board, after: &Board) -> String {
    if before.blocks.len() < after.blocks.len()
        && let Some(n) = after.blocks.iter().find(|b| before.index_of(b.uid).is_none())
    {
        return format!("Added {}", n.def().name);
    }
    if before.blocks.len() > after.blocks.len()
        && let Some(o) = before.blocks.iter().find(|b| after.index_of(b.uid).is_none())
    {
        return format!("Took off {}", o.def().name);
    }
    // (moved: the one without which both are in the same order, not the first of those it went past)
    let order = |b: &Board, but: u32| {
        b.blocks
            .iter()
            .map(|x| x.uid)
            .filter(|u| *u != but)
            .collect::<Vec<_>>()
    };
    if order(before, 0) != order(after, 0)
        && let Some(m) = (after.blocks.iter()).find(|m| order(before, m.uid) == order(after, m.uid))
    {
        return format!("Moved {}", m.def().name);
    }
    for (i, a) in after.blocks.iter().enumerate() {
        let Some(j) = before.index_of(a.uid) else {
            continue;
        };
        let o = &before.blocks[j];
        if o.model != a.model {
            return format!("{} \u{2192} {}", o.def().name, a.def().name);
        }
        if o.on != a.on {
            return format!("{} {}", a.def().name, if a.on { "on" } else { "off" });
        }
        let def = a.def();
        let changed: Vec<usize> = (0..def.knobs.len())
            .filter(|&k| (o.v[k] - a.v[k]).abs() > 1e-6)
            .collect();
        match changed.as_slice() {
            [] => {}
            [k] => {
                let kd = def.knobs[*k];
                let text = |b: &Block| match def.file {
                    true => crate::pedalfaces::knob_text(b, *k),
                    false => kd.text(b.v[*k]),
                };
                return format!("{} {} \u{2192} {}", kd.label, text(o), text(a));
            }
            ks => return format!("{} knobs of {}", ks.len(), def.name),
        }
        if i != j {
            return format!("Moved {}", def.name);
        }
    }
    if (before.level_db - after.level_db).abs() > 1e-6 {
        return "Rig level".into();
    }
    "The rig".into()
}

/// The layout to draw `shown` with: `l` (made from `blk` at the frame's start) unless the model changed since, as when
/// ‹ › swaps it mid-frame; drawing a 2-knob pedal with a 4-knob pedal's layout indexed past its knobs (crash 2026-12-17).
fn shown_layout(blk: &Block, shown: &Block, l: faces::Layout, r: Rect, detail: Detail) -> faces::Layout {
    if shown.def().id == blk.def().id {
        l
    } else {
        faces::layout(shown, r, detail)
    }
}

/// A block as a miniature of its face (the chain strips): selected, under the mouse, off.
fn mini(p: &Painter, r: Rect, b: &Block, sel: bool, hot: bool, dim: bool) {
    let th = t();
    let r = if sel { r.translate(vec2(0.0, -2.0)) } else { r };
    let l = faces::layout(b, r, Detail::Board);
    faces::miniature(p, r, b, px(90.0));
    if dim {
        // (about 45% of it left, into the strip's own colour: black on a dark face barely showed, R2 M6)
        paint::wash(p, r, th.base, 0.55);
    }
    if sel {
        p.rect_stroke(
            r.expand(3.0),
            l.radius + 3.0,
            Stroke::new(2.0, th.accent),
            egui::StrokeKind::Outside,
        );
    } else if hot {
        p.rect_stroke(
            r.expand(2.5),
            l.radius + 2.5,
            Stroke::new(1.2, th.accent.gamma_multiply(0.6)),
            egui::StrokeKind::Outside,
        );
    }
}

/// The Rig card's key to the amp room: whole, and beside a long name.
const CHANGE: [&str; 2] = ["Change this sound", "Change"];

impl Rack {
    // -- which board ------------------------------------------------------------------------------------------------

    pub(crate) fn source(&self, st: &AppState) -> Source {
        if let Some(x) = &self.board.trying {
            return Source::Trying(x.no);
        }
        let n = self.board.rig.as_ref().map(|r| r.tones.len()).unwrap_or(0);
        match self.board.pick {
            Some(Pick::Mine) => Source::Mine,
            Some(Pick::Tone(i)) if i < n => Source::Song(i),
            // (a song with no tones of its own that was put on a sound plays it, whatever FOLLOW says)
            _ if n > 0 && (pb::follow(&st.config) || self.any_tone()) => {
                Source::Song(self.board.song_tone.min(n - 1))
            }
            _ => Source::Mine,
        }
    }

    fn mine(&mut self, st: &AppState) -> &mut Board {
        if self.board.mine.is_none() {
            self.board.mine = Some(pb::my_board(&st.config));
        }
        self.board.mine.get_or_insert_with(Board::default)
    }

    /// The board the tile shows and edits (and the engine plays, when the tone is the pedalboard: see `heard`).
    pub fn board_now(&mut self, st: &AppState) -> Board {
        match self.source(st) {
            Source::Song(i) => self
                .board
                .rig
                .as_ref()
                .and_then(|r| r.tones.get(i))
                .map(|t| t.board.clone())
                .unwrap_or_default(),
            Source::Mine => self.mine(st).clone(),
            Source::Trying(_) => self
                .board
                .trying
                .as_ref()
                .map(|x| x.board.clone())
                .unwrap_or_default(),
        }
    }

    /// The rig exactly as it is heard, for the stage to draw: `board_now`, or what it's compared with, with the piece held
    /// out (`without`) off. It is what `board_send` gives the engine, and there is no other way to it.
    pub(crate) fn heard(&mut self, st: &AppState) -> Board {
        let mut b = match &self.board.audition {
            Some(b) => b.clone(),
            None => self.board_now(st),
        };
        for x in &mut b.blocks {
            if self.board.dry || self.board.without == Some(x.uid) {
                x.on = false;
            }
        }
        b
    }

    /// What's playing, as words: "Be Yourself · wah solo" or "My board".
    fn board_title(&self, st: &AppState) -> String {
        match self.source(st) {
            Source::Song(i) => {
                let label = self
                    .board
                    .rig
                    .as_ref()
                    .and_then(|r| r.tones.get(i))
                    .map(|t| format!("{}{}", t.label, if t.edited { " (yours)" } else { "" }))
                    .unwrap_or_default();
                format!("{} \u{b7} {label}", self.song.title)
            }
            Source::Mine => self.title.clone().unwrap_or_else(|| "Your sound".into()),
            Source::Trying(_) => self
                .board
                .trying
                .as_ref()
                .map(|x| x.bench.name.clone())
                .unwrap_or_default(),
        }
    }

    pub(crate) fn board_edit(&mut self, st: &mut AppState, f: impl FnOnce(&mut Board)) {
        // (an edit is heard: a board being auditioned, the room's A/B or a preview, steps aside, B8)
        if self.board.audition.take().is_some() {
            self.say("Back to your sound", "  \u{b7}  comparison off");
        }
        match self.source(st) {
            Source::Song(i) => {
                if let Some(t) = self.board.rig.as_mut().and_then(|r| r.tones.get_mut(i)) {
                    f(&mut t.board);
                }
            }
            Source::Mine => f(self.mine(st)),
            Source::Trying(_) => {
                if let Some(x) = self.board.trying.as_mut() {
                    f(&mut x.board);
                }
            }
        }
        self.board.dirty = true;
        self.board.edited_at = Some(Instant::now());
        self.board_send(st);
    }

    /// Keep the edits (a song's tone in userdata.json, your board in config.json).
    pub(crate) fn board_commit(&mut self, st: &mut AppState) {
        if !self.board.dirty {
            return;
        }
        self.board.dirty = false;
        self.board.wheeled = None;
        self.level_still_given(st);
        match self.source(st) {
            Source::Song(i) => {
                if let Some(r) = self.board.rig.as_mut()
                    && let Some(b) = r.tones.get(i).map(|t| t.board.clone())
                {
                    r.keep(i, &b, &mut st.userdata);
                }
            }
            Source::Mine => {
                let b = self.mine(st).clone();
                pb::set_my_board(&mut st.config, &b);
                st.save_config();
            }
            // (a trial is kept by whoever ends it)
            Source::Trying(_) => {}
        }
        // the change goes on the board's history (to undo)
        let key = self.source_key(st);
        if self.board.kept_for == key {
            let now = self.board_now(st);
            if let Some(before) = self.board.kept.take()
                && before != now
            {
                let label = change_label(&before, &now);
                self.board.hist.push((before, label));
                if self.board.hist.len() > 100 {
                    self.board.hist.remove(0);
                }
                self.board.redo.clear();
            }
            self.board.kept = Some(now);
        }
        self.offer_save(st);
    }

    /// Which board is shown, as a key (the edit history is per board).
    fn source_key(&self, st: &AppState) -> String {
        format!("{}|{:?}", self.board.rig_for, self.source(st))
    }

    pub(crate) fn board_mode(&self) -> bool {
        self.engine()
            .is_some_and(|e| matches!(e.tone(), ToneSpec::Board { .. }))
    }

    /// The one way a tone goes from here to the engine: built off this thread, in the order asked for.
    fn send(&mut self, st: &AppState, tone: ToneSpec) {
        let Some(e) = self.engine.clone() else { return };
        let to = self.source(st);
        let from = self.board.sent_for.replace(to);
        // (a song going on to its next tone: no slower than it was)
        let next_tone = matches!((from, to), (Some(Source::Song(a)), Source::Song(b)) if a != b);
        let fade = match (&self.board.sent, tone.board()) {
            (Some(was), Some(now)) if !next_tone => change::fade_for(was, now),
            _ => ToneFade::Edit,
        };
        self.board.sent = tone.board().cloned();
        e.set_tone_later(tone, fade);
    }

    /// Give the engine the board that's heard (only when it changed).
    pub(crate) fn board_send(&mut self, st: &AppState) {
        let Some(e) = self.engine().cloned() else {
            return;
        };
        if !matches!(e.tone(), ToneSpec::Board { .. }) {
            self.board.sent = None;
            return;
        }
        let want = self.heard(st);
        if self.board.sent.as_ref() != Some(&want) {
            self.send(st, ToneSpec::Board { board: want });
        }
    }

    /// Switch the guitar's tone to the pedalboard.
    pub(crate) fn board_use(&mut self, st: &mut AppState) {
        let b = self.board_now(st);
        let spec = ToneSpec::Board { board: b };
        crate::tones::store(&mut st.config, &spec);
        st.save_config();
        self.send(st, spec);
        self.say("Tone: Rig", "");
    }

    /// The song plays a rig here, and not As is or one of the amp's tones.
    pub(crate) fn rig_in_song(&self, st: &AppState) -> bool {
        let own = self.board.rig.is_some() && crate::tones::songs_own(&st.config);
        own || self.board.trying.is_some() || crate::tones::outside(&st.config) == "board"
    }

    /// The engine on what this song plays (D1112): the rig when its own tones are asked for, else the tone outside
    /// songs. The player's only: the amp room always plays the rig.
    pub(crate) fn tone_in_step(&mut self, st: &AppState) {
        let Some(e) = self.engine().cloned() else {
            return;
        };
        if self.rig_in_song(st) {
            if !matches!(e.tone(), ToneSpec::Board { board: b } if Some(&b) == self.board.sent.as_ref()) {
                let board = self.heard(st);
                self.send(st, ToneSpec::Board { board });
            }
            self.board_send(st);
        } else if self.board_mode() {
            self.send(st, crate::tones::current(&st.config));
            self.board.sent = None;
        }
    }

    /// The song's own tones, or the tone outside songs, from now on (the Rig card's list, Settings › Tone; D1112).
    pub(crate) fn songs_own(&mut self, st: &mut AppState, on: bool) {
        self.board_commit(st);
        crate::tones::set_songs_own(&mut st.config, on);
        st.save_config();
        self.tone_picked(st);
    }

    /// The tone was picked elsewhere (Settings): a tone held by hand on the card gives way to it.
    pub(crate) fn tone_picked(&mut self, st: &mut AppState) {
        self.trial_off(st);
        self.board.pick = None;
        self.board.sel = None;
        self.board.naming = None;
        let t = self.song.pos;
        self.board.song_tone = self.board.rig.as_ref().map(|r| r.at(t)).unwrap_or(0);
        self.tone_in_step(st);
    }

    #[cfg(feature = "shots")]
    /// Screenshot mode: a starting board on "mine" and a block shown.
    pub(crate) fn board_shot(&mut self, st: &mut AppState, preset: Option<&str>, sel: Option<&str>) {
        // (the song's rig first, so the next frame doesn't start the tile over)
        self.board_update(st);
        if let Some(name) = preset
            && let Some((_, b)) = board::presets()
                .into_iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            self.board.pick = Some(Pick::Mine);
            self.board.mine = Some(b.renewed());
        }
        // QUICKRS_BOARD_CHAIN="amp_crunch,cab_4x12,...": a board of exactly these models (to see faces side by side)
        if let Ok(chain) = std::env::var("QUICKRS_BOARD_CHAIN") {
            let mut b = Board::default();
            for id in chain.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                if let Some(blk) = Block::of(id) {
                    b.blocks.push(blk);
                }
            }
            self.board.pick = Some(Pick::Mine);
            self.board.mine = Some(b.renewed());
        }
        // (P31: the file blocks get the library's newest capture and IR)
        if crate::captures::ON {
            crate::captures::with(|l| {
                if l.items.is_empty() {
                    *l = crate::captures::Library::open(&st.data.root);
                }
            });
            let newest = |k| {
                crate::captures::with(|l| l.of(k).max_by(|a, c| a.added.total_cmp(&c.added)).map(|i| i.id))
                    .unwrap_or(0)
            };
            let (n, i) = (
                newest(crate::captures::Kind::Nam),
                newest(crate::captures::Kind::Ir),
            );
            if let Some(b) = self.board.mine.as_mut() {
                for blk in &mut b.blocks {
                    match blk.def().id {
                        "amp_nam" => {
                            blk.set_asset(n);
                        }
                        "cab_ir" => {
                            blk.set_asset(i);
                        }
                        _ => {}
                    }
                }
                if let Some(u) = b.blocks.iter().find(|x| x.def().id == "amp_nam").map(|x| x.uid) {
                    captures::engage(b, u, captures::has_cab);
                }
            }
        }
        if let Some(id) = sel {
            let b = self.board_now(st);
            self.board.sel = b.blocks.iter().find(|x| x.def().id == id).map(|x| x.uid);
        }
        self.board.sent = None;
        self.board_send(st);
    }

    /// Leaving the player: your own board goes back on (when the tone is the pedalboard).
    pub fn board_leave(&mut self, st: &mut AppState) {
        self.trial_off(st);
        self.board_commit(st);
        self.hand_learn(st);
        // (the tone outside songs again: your own board, or the tone picked in Settings)
        if self.board_mode() {
            self.send(st, crate::tones::current(&st.config));
        }
    }

    /// The song is left: how hard it was picked teaches the hand the next song's tones are levelled for (P61 round 3).
    /// Never while its own tones play: they keep the levels they have until it's opened again.
    fn hand_learn(&mut self, st: &mut AppState) {
        let part = self.board.rig.as_ref().and_then(SongRig::picked_db);
        crate::inputguard::learn_hand(st, part, self.board.hand_since);
        self.board.hand_since = crate::inputguard::played();
    }

    /// The guitar is at rest: nothing rings that a change of level could be heard on. For half a second, or right
    /// now when the song has just `jumped` (a loop coming round, a seek: what rang belongs to the place left).
    fn resting(&mut self, st: &AppState, jumped: bool) -> bool {
        let level = self.engine().map_or(0.0, |e| e.meters().level);
        #[cfg(test)]
        let level = self.board.test_input.unwrap_or(level);
        // (as it came, before the boost: just over the input's noise, -50 dBFS where that isn't known)
        let cal = crate::inputguard::input(st).map(|i| i.1);
        let floor = cal.as_ref().and_then(|c| c.floor_db.or(c.heard_floor_db));
        let line = floor.map_or(-50.0, |f| (f + 8.0).clamp(-70.0, -40.0));
        if 20.0 * level.max(1e-9).log10() > line {
            self.board.rest_from = None;
            return false;
        }
        let from = *self.board.rest_from.get_or_insert_with(Instant::now);
        jumped || from.elapsed() >= Duration::from_millis(500)
    }

    /// The song tone on the tile while one of the song's tones is being measured: its number, the level quickRS gave it
    /// and its board, as they are before a level lands. None: nothing can land, or Undo's boards aren't this tone's.
    fn tone_before(&self, st: &AppState) -> Option<(usize, f32, Board)> {
        let r = self.board.rig.as_ref()?;
        r.waiting.or(r.held)?;
        let Source::Song(i) = self.source(st) else {
            return None;
        };
        if self.board.kept_for != self.source_key(st) {
            return None;
        }
        let t = r.tones.get(i)?;
        Some((i, t.level_app?, t.board.clone()))
    }

    /// A tone's measured level landed (`was`: `tone_before`): the boards Undo keeps for it follow. One that was the tone
    /// as it stood becomes the tone as it stands (its level, and the gate or make-up that came with it); another at
    /// quickRS's stand-in level gets the level. (Round 3 M1: Undo put the stand-in back and kept it as the player's own.)
    fn level_landed(&mut self, was: Option<(usize, f32, Board)>) {
        let Some((i, a, before)) = was else { return };
        let Some(t) = self.board.rig.as_ref().and_then(|r| r.tones.get(i)) else {
            return;
        };
        let (Some(b), now) = (t.level_app, t.board.clone()) else {
            return;
        };
        if at_level(&now, a) && crate::room::rigs::same_sound(&now, &before) {
            return;
        }
        let b0 = &mut self.board;
        let all = b0.kept.iter_mut().chain(b0.hist.iter_mut().map(|h| &mut h.0));
        for x in all.chain(b0.redo.iter_mut().map(|h| &mut h.0)) {
            if crate::room::rigs::same_sound(x, &before) {
                *x = now.clone();
            } else if at_level(x, a) {
                x.level_db = b;
            }
        }
    }

    /// The interface clipped in the last moments (the input meter shows CLIP).
    fn clipping(&self) -> bool {
        self.board.clip_until.is_some_and(|t| Instant::now() < t)
    }

    /// Every frame: the song's rig, following its tone changes, the engine in step, the level check.
    pub fn board_update(&mut self, st: &mut AppState) {
        // (how loud the sounds saved since are: measured off this thread, P56.3)
        crate::soundlinks::settle(&mut st.userdata);
        let key = format!("{}|{}", self.song.sid, self.song.part_name);
        if self.board.rig_for != key {
            // (a trial was over the song before)
            self.trial_off(st);
            self.board_commit(st);
            // (the song or part before this one teaches the hand this one's tones are levelled for; what was played
            // before a song counts for none)
            self.hand_learn(st);
            self.board.rig_for = key;
            self.board.rig = SongRig::new(&self.song.arr, &self.song.sid, &self.song.part_name, &st.userdata);
            self.sounds_forget();
            // (P41.1: "Always my sound" lasts across songs)
            self.board.pick = pb::always_mine(&st.config).then_some(Pick::Mine);
            self.board.sel = None;
            self.board.picker = None;
            let t = self.song.pos;
            self.board.song_tone = self.board.rig.as_ref().map(|r| r.at(t)).unwrap_or(0);
        }
        // (a sound just put on one of its tones: evened once it's measured, D922; an edit under way comes first)
        // (the tone being played on now waits: never a jump in the middle of it, P61)
        let (t, busy) = (self.song.pos, self.board.holding);
        // (a tone reached before it was measured gets its level in the first rest, or at a quiet jump: round 3, it
        // stayed up to 4.6 dB too quiet for as long as a loop kept it sounding)
        let jumped = t > self.board.pos_seen + 0.5 || t < self.board.pos_seen - 0.05;
        self.board.pos_seen = t;
        let measuring = self
            .board
            .rig
            .as_ref()
            .is_some_and(|r| r.waiting.or(r.held).is_some());
        let free = measuring && self.resting(st, jumped);
        let was = self.tone_before(st);
        if !self.board.dirty
            && let Some(r) = self.board.rig.as_mut()
        {
            let hearing =
                (self.song.playing && !free).then(|| if busy { self.board.song_tone } else { r.at(t) });
            if r.settle(&st.userdata, t, hearing) {
                self.level_landed(was);
            } else if r.waiting.is_some() || r.held.is_some() {
                st.ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        self.board.holding = false;
        if self.board.pick.is_none() && pb::follow(&st.config) {
            let t = self.song.pos;
            if let Some(i) = self.board.rig.as_ref().map(|r| r.at(t))
                && i != self.board.song_tone
            {
                // (the tile is in use: the tone it shows stays till it isn't, P56.4, D722)
                if self.tile_busy(&st.ctx) {
                    self.board.holding = true;
                    st.ctx.request_repaint_after(Duration::from_millis(250));
                } else {
                    self.board_commit(st);
                    self.board.song_tone = i;
                    if self.board.trying.is_none() {
                        self.board.sel = None;
                    }
                }
            }
        }
        // (another board shown: its Save key is quiet)
        let shown = self.source_key(st);
        if self.board.offer.as_ref().is_some_and(|o| o.key != shown) {
            self.board.offer = None;
            self.board.naming = None;
        }
        // a drag or move whose face wasn't drawn to see the button come up: ended, its edit kept (B1). A move whose
        // strip drew it last pass is left to that strip, which drops it where it was let go (P38.1: ending it here,
        // before any strip ran, threw every drop away)
        let up = !st.ctx.input(|i| i.pointer.any_down());
        let pass = st.ctx.cumulative_pass_nr();
        let strip_gone = self.board.moving.is_some_and(|m| m.pass + 1 < pass);
        if up && (self.board.drag.is_some() || strip_gone) {
            self.board.drag = None;
            self.board.moving = None;
            self.board_commit(st);
        }
        if self.board.drag.is_none()
            && self
                .board
                .wheeled
                .is_some_and(|w| w.elapsed() > Duration::from_millis(700))
        {
            self.board_commit(st);
        }
        // a selection that went away: the amp, else the first block
        let b = self.board_now(st);
        if self.board.sel.is_none_or(|u| b.index_of(u).is_none()) {
            self.board.sel = b
                .first(Kind::Amp)
                .or((!b.blocks.is_empty()).then_some(0))
                .map(|i| b.blocks[i].uid);
        }
        // a board shown for the first time: what it is now is where undo stops
        self.history_here(st);
        self.even_piece(st);
        self.board_send(st);
        // the interface clipping while the board plays: CLIP held on the input meter, and said every 30 s at most
        if let Some(clips) = self.engine().map(|e| e.meters().clips) {
            if self.board.clips_seen.is_some_and(|c| clips > c) && self.board_mode() {
                self.board.clip_until = Some(Instant::now() + Duration::from_millis(2500));
                if self
                    .board
                    .clip_said
                    .is_none_or(|t| t.elapsed() > Duration::from_secs(30))
                {
                    self.board.clip_said = Some(Instant::now());
                    self.say(
                        "Your input is clipping",
                        "  \u{b7}  turn the gain knob on your interface down a little",
                    );
                }
            }
            self.board.clips_seen = Some(clips);
        }
    }

    // -- edits --------------------------------------------------------------------------------------------------------

    pub(crate) fn set_knob(&mut self, st: &mut AppState, uid: u32, knob: usize, v: f32) {
        self.board_edit(st, |b| {
            if let Some(i) = b.index_of(uid)
                && let Some(kd) = b.blocks[i].def().knobs.get(knob)
            {
                let blk = b.blocks[i];
                // (a capture's Gain steps through its unit's captures: it snaps to them, and with one capture it
                // has nothing to step to, P37.6c)
                let v = if blk.def().file && kd.key == "gain" {
                    qrs_audio::board::nam::ladder_snap(blk.asset, v)
                } else {
                    v
                };
                b.blocks[i].v[knob] = kd.clamp(v);
                one_mic(&mut b.blocks[i], kd.key);
            }
        });
    }

    pub(crate) fn toggle_block(&mut self, st: &mut AppState, uid: u32) {
        let before = self.board_now(st);
        let mut pair = std::mem::take(&mut self.board.ir_pair);
        self.board_edit(st, |b| {
            if let Some(i) = b.index_of(uid) {
                b.blocks[i].on = !b.blocks[i].on;
                // (an amp or cab switched on takes over from the others: one amp plays, P31)
                if crate::captures::ON {
                    captures::engage_keeping(b, uid, &mut pair);
                }
            }
        });
        self.board.ir_pair = pair;
        self.board_commit(st);
        // (two cab IRs together: said, or that switched-on cab would seem not to have taken over)
        let b = self.board_now(st);
        if captures::pair_of(&b, uid).is_some()
            && let Some(w) = captures::cab_words(&before, &b, uid)
            && let Some(n) = b.index_of(uid).and_then(|i| Self::file_name(&b.blocks[i]))
        {
            self.say(format!("Playing {n}"), format!("  \u{b7}  {w}"));
        }
    }

    /// Step to the next (or previous) model of the block's kind.
    fn cycle_model(&mut self, st: &mut AppState, uid: u32, dir: i32) {
        let b = self.board_now(st);
        let Some(i) = b.index_of(uid) else { return };
        let blk = b.blocks[i];
        // (a capture steps through your captures of its kind, a model through our models: neither turns into the
        // other and loses its file, B15)
        if blk.def().file {
            let kind = captures::kind_of(&blk);
            let ids: Vec<u32> = crate::captures::with(|l| {
                let mut v: Vec<&crate::captures::Item> = l.of(kind).collect();
                v.sort_by_key(|x| x.name.to_lowercase());
                v.into_iter().map(|x| x.id).collect()
            });
            if ids.is_empty() {
                self.choose_file(blk);
                return;
            }
            let at = ids
                .iter()
                .position(|&x| x == blk.asset)
                .map(|p| p as i32)
                .unwrap_or(-1);
            let next = ids[((at + dir).rem_euclid(ids.len() as i32)) as usize];
            self.set_asset(st, uid, next);
            return;
        }
        let kind = blk.def().kind;
        let same: Vec<usize> = catalog::of_kind(kind).map(|(j, _)| j).collect();
        let at = same.iter().position(|&j| j == b.blocks[i].model).unwrap_or(0) as i32;
        let n = same.len() as i32;
        let next = same[((at + dir).rem_euclid(n)) as usize];
        self.change_piece(st, uid, change::To::Model(next));
    }

    pub(crate) fn add_block(&mut self, st: &mut AppState, at: usize, model: usize) {
        if self.board_now(st).blocks.len() >= MAX_BLOCKS {
            self.say("The rig is full", "  \u{b7}  12 blocks at most");
            return;
        }
        let mut blk = Block::new(model);
        if let Some(v) = pb::model_default(&st.config, MODELS[model].id) {
            blk.v = v;
        } else if MODELS[model].id == "gate" {
            // (P41.1, D162-D163: a gentle gate keyed on the input, its threshold over the input's measured noise)
            blk.v = board::new_gate(false).v;
        } else if st.instrument().is_bass() {
            // (a bass player's drive or fuzz: Blend at half, Clean low at 120 Hz, P37.2)
            blk = blk.for_bass();
        }
        let uid = blk.uid;
        self.board_edit(st, |b| {
            let at = at.min(b.blocks.len());
            b.blocks.insert(at, blk);
            // (a new amp or cab plays in place of the one there: P31)
            if crate::captures::ON {
                captures::engage(b, uid, captures::has_cab);
            }
        });
        self.board_commit(st);
        self.board.sel = Some(uid);
        self.board.picker = None;
        self.say(format!("Added {}", MODELS[model].shown_name()), "");
    }

    /// Add a capture (or IR) at `at` in one edit, one undo step (B14: it was add_block then set_asset, and at 12
    /// blocks the capture landed on the selected block instead).
    pub(crate) fn add_capture(&mut self, st: &mut AppState, at: usize, asset: u32) {
        let kind =
            crate::captures::with(|l| l.get(asset).map(|i| i.kind)).unwrap_or(crate::captures::Kind::Nam);
        let Some(mut blk) = Block::of(kind.model()) else {
            return;
        };
        if self.board_now(st).blocks.len() >= MAX_BLOCKS {
            self.say("The rig is full", "  \u{b7}  12 blocks at most");
            return;
        }
        blk.set_asset(asset);
        let uid = blk.uid;
        let ir = crate::captures::with(|l| l.get(asset).and_then(|i| i.ir));
        let before = self.board_now(st);
        self.board_edit(st, |b| {
            let at = at.min(b.blocks.len());
            b.blocks.insert(at, blk);
            if let Some(ir) = ir {
                captures::with_ir(b, uid, ir);
            }
            captures::engage(b, uid, captures::has_cab);
        });
        self.board_commit(st);
        self.board.sel = Some(uid);
        self.board.picker = None;
        if let Some(n) = crate::captures::name_of(asset) {
            let tail = captures::cab_words(&before, &self.board_now(st), uid)
                .map_or(String::new(), |w| format!("  \u{b7}  {w}"));
            self.say(format!("Added {n}"), tail);
        }
    }

    pub(crate) fn remove_block(&mut self, st: &mut AppState, uid: u32) {
        let b = self.board_now(st);
        let Some(i) = b.index_of(uid) else { return };
        let name = b.blocks[i].def().name;
        self.board_edit(st, |b| {
            b.blocks.remove(i);
        });
        self.board_commit(st);
        let b = self.board_now(st);
        self.board.sel = b
            .blocks
            .get(i.min(b.blocks.len().saturating_sub(1)))
            .map(|x| x.uid);
        self.say(format!("Removed {name}"), "  \u{b7}  Undo (Ctrl Z)");
    }

    pub(crate) fn move_block(&mut self, st: &mut AppState, uid: u32, to: usize) {
        self.board_edit(st, |b| {
            if let Some(i) = b.index_of(uid) {
                let blk = b.blocks.remove(i);
                let to = to.min(b.blocks.len());
                b.blocks.insert(to, blk);
            }
        });
    }

    /// A board shown for the first time (another source, another song): what it is now is where undo stops. Run
    /// every frame; the amp room runs it too before a step that changes the source (a sound put on over a song's
    /// tone), so that step is on the new board's history and can be undone.
    pub(crate) fn history_here(&mut self, st: &AppState) {
        let key = self.source_key(st);
        if self.board.kept_for != key {
            self.board.kept_for = key;
            self.board.kept = Some(self.board_now(st));
            self.board.hist.clear();
            self.board.redo.clear();
            self.board.evened.clear();
            self.board.gave.clear();
            self.board.hearing = None;
        }
    }

    /// How many steps undo has.
    pub(crate) fn hist_len(&self) -> usize {
        self.board.hist.len()
    }

    /// The steps since `from` as one (a whole rig put on in the amp room): undo puts `before` back.
    pub(crate) fn step_as_one(&mut self, st: &mut AppState, from: usize, before: Board, label: String) {
        self.board_commit(st);
        self.board.hist.truncate(from);
        self.board.hist.push((before, label));
        if self.board.hist.len() > 100 {
            self.board.hist.remove(0);
        }
        self.board.redo.clear();
        self.board.kept = Some(self.board_now(st));
    }

    pub(crate) fn pick_tone(&mut self, st: &mut AppState, pick: Pick) {
        self.trial_off(st);
        self.board_commit(st);
        if matches!(pick, Pick::Tone(_)) && pb::always_mine(&st.config) {
            pb::set_always_mine(&mut st.config, false);
            st.save_config();
        }
        self.board.pick = Some(pick);
        self.board.sel = None;
        self.board.picker = None;
        self.board.naming = None;
    }

    pub(crate) fn set_follow(&mut self, st: &mut AppState, on: bool) {
        // (over another tone than the rig, `follow` is what says songs play their own: yours for this song only)
        if !on && crate::tones::outside(&st.config) != "board" {
            return self.pick_tone(st, Pick::Mine);
        }
        self.trial_off(st);
        self.board_commit(st);
        pb::set_follow(&mut st.config, on);
        pb::set_always_mine(&mut st.config, false);
        st.save_config();
        self.board.pick = None;
        self.board.sel = None;
        self.board.naming = None;
        if on {
            let t = self.song.pos;
            self.board.song_tone = self.board.rig.as_ref().map(|r| r.at(t)).unwrap_or(0);
        }
    }

    /// Once a frame, whoever draws first (B4): the wheel's places start empty (it was never cleared in the room, so
    /// the wheel hit stale places and the list grew every frame).
    /// The song's tones read again (after the amp room edited them in the song's context), `pick` the tone the room
    /// left playing; the engine gets the board again.
    pub(crate) fn reload_song(&mut self, st: &AppState, pick: Option<Pick>) {
        self.board.rig = SongRig::new(&self.song.arr, &self.song.sid, &self.song.part_name, &st.userdata);
        self.board.rig_for = format!("{}|{}", self.song.sid, self.song.part_name);
        self.board.pick = pick;
        self.board.mine = None;
        self.board.sel = None;
        self.board.sent = None;
        self.board.kept_for = String::new();
        self.sounds_forget();
        self.as_heard(st);
    }

    /// What plays now is the rig the engine has: its pieces are the engine's own, so nothing is built or faded again
    /// (P63.7: through the amp room's door the guitar never changes).
    fn as_heard(&mut self, st: &AppState) {
        let Some(ToneSpec::Board { board: heard }) = self.engine().map(|e| e.tone()) else {
            return;
        };
        let now = self.board_now(st);
        if !crate::room::rigs::same_but_level(&now, &heard) {
            return;
        }
        let as_heard = |b: &mut Board| {
            for (x, o) in b.blocks.iter_mut().zip(&heard.blocks) {
                x.uid = o.uid;
            }
        };
        match self.source(st) {
            Source::Song(i) => {
                if let Some(t) = self.board.rig.as_mut().and_then(|r| r.tones.get_mut(i)) {
                    as_heard(&mut t.board);
                }
            }
            Source::Mine => as_heard(self.mine(st)),
            Source::Trying(_) => {}
        }
    }

    /// The amp room is up: it plays the rig, whatever the song played (the tone outside songs, for one).
    pub(crate) fn rig_plays(&mut self, st: &AppState) {
        if self.board_mode() {
            self.board_send(st);
        } else {
            let board = self.heard(st);
            self.send(st, ToneSpec::Board { board });
        }
    }

    /// The name of the rig that plays, as the Rig card has it.
    pub(crate) fn rig_name(&mut self, st: &AppState) -> String {
        let plays = self.plays(st);
        self.plays_name(st, &plays)
    }

    /// The amp room in a song's context: the song's tones read for it, `pick` the tone playing in the player.
    pub(crate) fn for_song(&mut self, st: &AppState, song: SongCtx, pick: Option<Pick>, song_tone: usize) {
        self.song = song;
        self.reload_song(st, pick);
        self.board.song_tone = song_tone;
    }

    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        let nr = ctx.cumulative_pass_nr();
        if self.board.frame == nr {
            return;
        }
        self.board.frame = nr;
        self.board.wheel.clear();
    }

    /// How many places the wheel can turn this frame (tests: it stays bounded, B4).
    #[cfg(test)]
    pub(crate) fn wheel_len(&self) -> usize {
        self.board.wheel.len()
    }

    /// The wheel over a control turns it (true: the wheel was used here).
    pub fn board_wheel(&mut self, st: &mut AppState, pos: Pos2, notches: f32, shift: bool) -> bool {
        if self.sounds_wheel(pos, notches) {
            return true;
        }
        let Some(spot) = self
            .board
            .wheel
            .iter()
            .rev()
            .find(|w| w.rect.contains(pos))
            .copied()
        else {
            return false;
        };
        let b = self.board_now(st);
        let Some(i) = b.index_of(spot.uid) else {
            return false;
        };
        let blk = b.blocks[i];
        let Some(kd) = blk.def().knobs.get(spot.knob) else {
            return false;
        };
        let v = match kd.unit {
            Unit::Choice(c) => {
                let n = c.len() as f32;
                (blk.v[spot.knob] + notches.signum()).rem_euclid(n)
            }
            _ => kd.from_u(kd.to_u(blk.v[spot.knob]) + notches * if shift { 0.005 } else { 0.025 }),
        };
        self.set_knob(st, spot.uid, spot.knob, v);
        self.board.wheeled = Some(Instant::now());
        true
    }

    /// The keys of the name field and the sounds list, while one is open (true: the event was used).
    pub fn board_key(&mut self, st: &mut AppState, ev: &Event) -> bool {
        use savechip::Typed;
        let Some(n) = self.board.naming.as_mut() else {
            // (the sounds list, while it's open)
            return self.sounds_key(st, ev);
        };
        // (folded away with the field open: the keys are the song's again)
        if self.board.tile_pass + 2 < st.ctx.cumulative_pass_nr() {
            self.board.naming = None;
            return false;
        }
        match n.key(&st.ctx, ev) {
            Typed::No => return false,
            Typed::Yes => {}
            Typed::Cancel => self.board.naming = None,
            Typed::Enter => self.name_done(st),
        }
        true
    }

    // -- a block's face, played with the mouse ----------------------------------------------------------------------

    /// A block's face, played with the mouse: on the tile and in the amp room, `tag` each one's own (B1).
    pub(crate) fn unit_face(&mut self, ui: &Ui, st: &mut AppState, blk: Block, r: Rect, tag: &'static str) {
        let detail = Detail::Full;
        let ctx = ui.ctx().clone();
        let def = blk.def();
        // (every control on a face is real: a capture's skin only where each of its controls maps to a real knob,
        // else the brushed-silver unit with the block's own knobs; the layout's indices are the block's, B3/D101)
        let l = faces::layout(&blk, r, detail);
        // (under an overlay: drawn only, so a hidden copy neither ends a drag nor takes the wheel, B1/B4)
        if self.board.inert {
            let now = self.board_now(st);
            let shown = now.index_of(blk.uid).map(|i| now.blocks[i]).unwrap_or(blk);
            faces::draw(
                ui.painter(),
                r,
                &shown,
                &shown_layout(&blk, &shown, l, r, detail),
                detail,
                Hot::default(),
            );
            return;
        }
        let mut hot = Hot::default();
        let shift = ctx.input(|i| i.modifiers.shift);
        let spots: Vec<(usize, Rect, bool, f32)> = l
            .knobs
            .iter()
            .map(|&k| (k, 10.0))
            // (the added ones are small on their plate: more room round each to take hold of)
            .chain(l.extra.iter().map(|&k| (k, 10.0 + k.2 * 0.4)))
            .map(|((k, c, d), more)| (k, Rect::from_center_size(c, Vec2::splat(d + more)), false, 160.0))
            .chain(l.faders.iter().map(|&(k, tr)| {
                let across = def.face == Face::Cab;
                let hit = if across {
                    tr.expand2(vec2(8.0, 9.0))
                } else {
                    tr.expand2(vec2(10.0, 7.0))
                };
                (k, hit, across, if across { tr.width() } else { tr.height() })
            }))
            .collect();
        for (k, hit, across, len) in spots {
            self.board.wheel.push(WheelSpot {
                uid: blk.uid,
                knob: k,
                rect: hit,
            });
            let resp = interact(ui, hit, (tag, "knob", blk.uid, k), Sense::click_and_drag());
            let kd = def.knobs[k];
            if resp.hovered() || resp.dragged() {
                hot.hover = Some(k);
                ctx.set_cursor_icon(if across {
                    CursorIcon::ResizeHorizontal
                } else {
                    CursorIcon::ResizeVertical
                });
            }
            if resp.double_clicked() {
                self.board.drag = None;
                self.set_knob(st, blk.uid, k, kd.def);
                self.board_commit(st);
                continue;
            }
            // (the Needle Comp's ratio is drawn as its four keys over a hidden dial: a click on a key sets its ratio,
            // P57.31; a drag or the wheel still turns it through the values between)
            if resp.clicked()
                && def.id == "studio_comp"
                && kd.key == "ratio"
                && let Some(at) = resp.interact_pointer_pos()
            {
                self.board.drag = None;
                self.set_knob(st, blk.uid, k, ratio_key(hit.center(), at));
                self.board_commit(st);
                continue;
            }
            let any_down = ctx.input(|i| i.pointer.any_down());
            let pos = ctx.input(|i| i.pointer.interact_pos());
            let act = drag_step(
                self.board.drag.as_ref(),
                tag,
                blk.uid,
                k,
                resp.is_pointer_button_down_on(),
                pos,
                any_down,
            );
            match act {
                DragAct::Idle => {}
                DragAct::Start => {
                    let pos = pos.unwrap_or(hit.center());
                    // a click on a fader's track jumps there
                    let u0 = if def.face == Face::Graphic || across {
                        let tr = l.faders.iter().find(|f| f.0 == k).map(|f| f.1).unwrap_or(hit);
                        if across {
                            ((pos.x - tr.min.x) / tr.width()).clamp(0.0, 1.0)
                        } else {
                            ((tr.max.y - pos.y) / tr.height()).clamp(0.0, 1.0)
                        }
                    } else {
                        kd.to_u(blk.v[k])
                    };
                    if def.face == Face::Graphic || across {
                        self.set_knob(st, blk.uid, k, kd.from_u(u0));
                    }
                    self.board.drag = Some(KnobDrag {
                        tag,
                        uid: blk.uid,
                        knob: k,
                        start: pos,
                        u0,
                        across,
                        len,
                    });
                    hot.active = Some(k);
                }
                DragAct::Turn(moved) => {
                    hot.active = Some(k);
                    if let Some(d) = self.board.drag {
                        let fine = if shift { 0.25 } else { 1.0 };
                        let u = (d.u0 + moved / d.len.max(20.0) * fine).clamp(0.0, 1.0);
                        let v = kd.from_u(u);
                        if (v - blk.v[k]).abs() > 1e-6 {
                            self.set_knob(st, blk.uid, k, v);
                        }
                    }
                }
                DragAct::End => {
                    self.board.drag = None;
                    self.board_commit(st);
                }
            }
        }
        for &(k, cr) in &l.choices {
            self.board.wheel.push(WheelSpot {
                uid: blk.uid,
                knob: k,
                rect: cr,
            });
            let resp = interact(ui, cr.expand(3.0), (tag, "choice", blk.uid, k), Sense::click());
            if resp.hovered() {
                hot.hover = Some(k);
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked()
                && let Unit::Choice(opts) = def.knobs[k].unit
            {
                let n = opts.len();
                // (an amp's switch steps through its positions: Bright Off/On today, any count tomorrow, B16)
                let stepper = faces::silver::choice_stepped(&ctx, &blk, k, cr, r.height());
                let v = if faces::face_of(&blk) == Face::Amp {
                    (blk.v[k].round() + 1.0).rem_euclid(n as f32)
                } else if stepper {
                    // (a stepper: its left half steps back)
                    let x = resp.interact_pointer_pos().map(|p| p.x).unwrap_or(cr.max.x);
                    let step = if x < cr.center().x { -1.0 } else { 1.0 };
                    (blk.v[k].round() + step).rem_euclid(n as f32)
                } else {
                    let x = resp.interact_pointer_pos().map(|p| p.x).unwrap_or(cr.center().x);
                    (((x - cr.min.x) / cr.width() * n as f32).floor()).clamp(0.0, n as f32 - 1.0)
                };
                self.set_knob(st, blk.uid, k, v);
                self.board_commit(st);
            }
        }
        if l.switch.is_positive() {
            let resp = interact(ui, l.switch.expand(4.0), (tag, "switch", blk.uid), Sense::click());
            if resp.hovered() {
                hot.switch = true;
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.toggle_block(st, blk.uid);
            }
        }
        // the face drawn with the values as they now are
        let now = self.board_now(st);
        let shown = now.index_of(blk.uid).map(|i| now.blocks[i]).unwrap_or(blk);
        if shown.def().id != blk.def().id {
            // (‹ › swapped the model this frame: draw the new one with its own layout, nothing hot)
            let l = faces::layout(&shown, r, detail);
            faces::draw(ui.painter(), r, &shown, &l, detail, Hot::default());
            return;
        }
        faces::draw(ui.painter(), r, &shown, &l, detail, hot);
    }

    // -- the chain strip ------------------------------------------------------------------------------------------

    /// The chain in `well`, each block a miniature of its face, in the rows it needs so every unit is in view (P62.19).
    pub(crate) fn chain_ui(&mut self, ui: &Ui, st: &mut AppState, well: Rect) {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let b = self.board_now(st);
        let jack = |x: f32, cy: f32, right: bool| {
            let c = pos2(x, cy);
            p.rect_filled(
                Rect::from_center_size(c, vec2(px(8.0), px(8.0))),
                2.0,
                Color32::from_rgb(109, 122, 135),
            );
            let tip = if right {
                c + vec2(px(6.0), 0.0)
            } else {
                c - vec2(px(6.0), 0.0)
            };
            p.rect_filled(
                Rect::from_center_size(tip, vec2(px(4.0), px(3.0))),
                1.0,
                Color32::from_rgb(154, 166, 178),
            );
        };
        let aspects: Vec<f32> = b.blocks.iter().map(rows::aspect).collect();
        let l = rows::lay(&aspects, well, self.board.chain_rows);
        rows::cables(&p, well, &l);
        jack(well.min.x + px(12.0), l.ys[0], true);
        jack(well.max.x - px(12.0), l.ys[l.ys.len() - 1], false);
        let chips: Vec<(u32, Rect)> = b.blocks.iter().map(|x| x.uid).zip(l.units).collect();
        let (add, gk) = (l.add, px(9.0));
        let view = well.shrink2(vec2(px(6.0), 0.0));
        #[cfg(test)]
        {
            self.board.chips.clone_from(&chips);
        }
        let p = p.with_clip_rect(view.intersect(p.clip_rect()));
        // the chip being dragged follows the mouse; where it would land shows as a gap in the order
        let moving = self.board.moving;
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let mut lifted: Option<(Rect, Block, bool)> = None;
        for (i, (uid, r)) in chips.iter().enumerate() {
            let blk = b.blocks[i];
            // (owner, P37.6c: the remove key at the top right of the hovered unit; it is answered before the unit, and
            // a press on it never selects or drags the unit. Shown while the pointer is over the unit or the key
            // itself, so reaching for it doesn't hide it.)
            let xr = remove_key(*r);
            // (whole: the strip's top edge cut it on a tall unit)
            let xr = xr.translate(vec2(0.0, (view.min.y + px(1.0) - xr.min.y).max(0.0)));
            let near = pointer.is_some_and(|q| r.contains(q) || xr.contains(q));
            let on_x = pointer.is_some_and(|q| xr.contains(q));
            let show_x = near && moving.is_none() && !self.board.inert;
            if show_x {
                let xresp = interact(ui, xr, ("tile", "remove", *uid), Sense::click());
                if xresp.clicked() {
                    self.remove_block(st, *uid);
                    return;
                }
            }
            let sense = if self.board.inert || (show_x && on_x) {
                Sense::hover()
            } else {
                Sense::click_and_drag()
            };
            let resp = interact(ui, *r, ("tile", "chip", *uid), sense);
            let sel = self.board.sel == Some(*uid);
            let hovered = resp.hovered();
            if hovered {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                self.tip = Some((
                    if blk.on {
                        Tip::new(format!("{} \u{b7} {}", blk.def().name, after_line(&blk))).how(&[
                            (Gesture::Click, "show"),
                            (Gesture::DoubleClick, "turn off"),
                            (Gesture::Drag, "reorder"),
                        ])
                    } else {
                        Tip::new(format!("{} (off) \u{b7} {}", blk.def().name, after_line(&blk)))
                            .how(&[(Gesture::DoubleClick, "turn on"), (Gesture::Drag, "reorder")])
                    },
                    pos2(r.center().x, well.max.y + px(4.0)),
                    Align2::CENTER_TOP,
                ));
            }
            if resp.double_clicked() {
                self.toggle_block(st, *uid);
            } else if resp.clicked() {
                self.board.sel = Some(*uid);
                self.board.picker = None;
            }
            // (held where it was pressed: the pointer has already moved by the time a press is a drag)
            if resp.drag_started()
                && let Some(pos) = ctx.input(|i| i.pointer.press_origin().or(i.pointer.interact_pos()))
            {
                self.board.moving = Some(MoveDrag {
                    uid: *uid,
                    grab: pos.x - r.min.x,
                    x: r.min.x,
                    grab_y: pos.y - r.min.y,
                    y: r.min.y,
                    moved: false,
                    pass: ctx.cumulative_pass_nr(),
                });
            }
            if let Some(m) = self.board.moving.as_mut()
                && m.uid == *uid
            {
                m.pass = ctx.cumulative_pass_nr();
                if ctx.input(|i| i.pointer.any_down()) {
                    if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                        m.x = pos.x - m.grab;
                        m.y = pos.y - m.grab_y;
                        m.moved = m.moved || resp.dragged();
                    }
                } else {
                    // let go: the chips whose centres are left of the dropped one's come before it
                    let centre = pos2(m.x, m.y) + r.size() / 2.0;
                    let to = rows::drop_index(&chips, *uid, centre);
                    let moved = m.moved;
                    self.board.moving = None;
                    if moved && b.index_of(*uid) != Some(to) {
                        self.move_block(st, *uid, to);
                        self.board_commit(st);
                    }
                }
            }
            match moving {
                Some(m) if m.uid == *uid && m.moved => {
                    // (lifted: drawn last, over its neighbours, with where it lands marked; its place a hollow)
                    ctx.set_cursor_icon(CursorIcon::Grabbing);
                    lifted = Some((Rect::from_min_size(pos2(m.x, m.y - px(4.0)), r.size()), blk, sel));
                    paint::inset(&p, *r, Some(px(6.0)), 1.0, Fill::Base);
                }
                _ => {
                    // (each unit drawn in its own place: a NAM or IR stamp, a selection ring, never over the next
                    // unit, P57.31; the ring's room kept round the selected one)
                    let mx = if sel { px(6.0) } else { (gk * 0.5).max(px(1.0)) };
                    let pm = p.with_clip_rect(r.expand2(vec2(mx, px(8.0))).intersect(p.clip_rect()));
                    if faces::silver::missing(&blk) {
                        empty_capture(&pm, *r, &blk, sel, hovered);
                    } else {
                        mini(&pm, *r, &blk, sel, hovered, !blk.on || self.board.dry);
                    }
                }
            }
            // the remove key (answered above, drawn over the unit)
            if show_x {
                let col = if on_x {
                    Color32::from_rgb(0xd2, 0x3a, 0x32)
                } else {
                    Color32::from_rgb(0x8e, 0x22, 0x1c)
                };
                p.circle_filled(xr.center(), xr.width() * 0.5, col);
                p.circle_stroke(
                    xr.center(),
                    xr.width() * 0.5,
                    Stroke::new(1.0, Color32::from_white_alpha(60)),
                );
                let s = xr.width() * 0.22;
                let st_ = Stroke::new(1.4, Color32::WHITE);
                let c = xr.center();
                p.line_segment([c + vec2(-s, -s), c + vec2(s, s)], st_);
                p.line_segment([c + vec2(-s, s), c + vec2(s, -s)], st_);
                if on_x {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                    self.tip = Some((
                        Tip::new(format!("Remove {}", blk.def().shown_name())).note("Ctrl Z brings it back"),
                        pos2(xr.center().x, xr.min.y - px(4.0)),
                        Align2::CENTER_BOTTOM,
                    ));
                }
            }
        }
        if let Some((lr, blk, sel)) = lifted {
            let at = lr.center() + vec2(0.0, px(4.0));
            if let Some((x, y)) = rows::drop_gap(&chips, blk.uid, at, gk) {
                drop_mark(&p, x, y);
            }
            paint::floating(&p, lr, Some(px(6.0)));
            mini(&p, lr, &blk, sel, true, !blk.on || self.board.dry);
        }
        let resp = interact(ui, add, ("tile", "add"), Sense::click());
        let hot = resp.hovered();
        p.rect_stroke(
            add,
            px(6.0),
            Stroke::new(
                1.5,
                if hot {
                    th.accent
                } else {
                    Color32::from_rgb(71, 89, 107)
                },
            ),
            egui::StrokeKind::Inside,
        );
        if hot {
            self.tip = Some((
                Tip::new("Add a unit after the one shown")
                    .note("Click a unit to show it, or drag one to reorder"),
                pos2(add.center().x, well.max.y + px(4.0)),
                Align2::CENTER_TOP,
            ));
        }
        widgets::draw_round_button(
            &p,
            Rect::from_center_size(add.center(), Vec2::splat(px(18.0))),
            Icon::Plus,
            9.0,
            RoundKind::Ivory,
            false,
            hot,
            false,
        );
        if hot {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() && !self.board.inert {
            let at = self
                .board
                .sel
                .and_then(|u| b.index_of(u))
                .map(|i| i + 1)
                .unwrap_or(b.blocks.len());
            self.board.picker = Some(Picker::Kinds { at });
        }
    }

    // -- the tile ---------------------------------------------------------------------------------------------------

    /// The Pedalboard tile at (x, y), `w` wide. Returns its bottom.
    pub(super) fn draw_board_tile(
        &mut self,
        ui: &Ui,
        st: &mut AppState,
        x: f32,
        y: f32,
        w: f32,
        lifting: bool,
    ) -> f32 {
        self.begin_frame(ui.ctx());
        self.board.tile_pass = ui.ctx().cumulative_pass_nr();
        let h = self.tile_body(ui, st, x, y, w, lifting);
        self.spots_end();
        // (a capture unit asks for its file: the amp room's gear has the captures)
        if self.board.choose.take().is_some() {
            self.board_commit(st);
            self.reqs.push(super::PlayerReq::Room);
        }
        h
    }

    fn tile_body(&mut self, ui: &Ui, st: &mut AppState, x: f32, y: f32, w: f32, lifting: bool) -> f32 {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let (pad_x, pad_y) = (px(10.0), px(12.0));
        let (head, tones_h, title_h, face_h, foot_h) = (px(24.0), px(30.0), px(22.0), px(178.0), px(32.0));
        // (the chain in the rows it needs, the same for all of a song's tones, P62.19)
        let now = self.board_now(st);
        let tones = match (self.source(st), &self.board.rig) {
            (Source::Song(_), Some(r)) => r.tones.as_slice(),
            _ => &[],
        };
        let boards = tones.iter().map(|t| &t.board).chain([&now]);
        let (rows, strip_h) = rows::shared(boards, w - 2.0 * pad_x);
        self.board.chain_rows = rows;
        // (P41.3: the line that says where the sound comes from, and the rig in plain words; P56.4: with its keys)
        let src_h = px(48.0);
        let gap = px(10.0);
        let mode = self.board_mode();
        // off (your tone isn't the rig): its header, a line and the key that turns it on, not a dimmed board under a
        // card (P57.19's jank J4: 500 px of an off state, the amp's name reading through the wash)
        let off_lines = if mode {
            Vec::new()
        } else {
            self.off_words(st, w - 2.0 * px(16.0))
        };
        let lh = text::line_height(&ctx, Style::new(13.0, 700, th.text_2));
        let two = !mode && self.sounds_open();
        let height = if two {
            pad_y + head + px(8.0) + self.two_tones_h(&ctx) + pad_y
        } else if mode {
            pad_y
                + head
                + px(8.0)
                + tones_h
                + src_h
                + gap
                + strip_h
                + gap
                + title_h
                + px(6.0)
                + face_h
                + gap
                + foot_h
                + pad_y
        } else {
            pad_y + head + px(10.0) + off_lines.len() as f32 * lh + px(10.0) + px(34.0) + pad_y
        };
        let card = Rect::from_min_size(pos2(x, y), vec2(w, height));
        self.board.tile_rect = card;
        super::tiles::tile_card(&p, card, lifting);
        let inner_x0 = card.min.x + pad_x;
        let inner_x1 = card.max.x - pad_x;
        // header: the title, what's playing, the expand key
        let hy = card.min.y + pad_y + head / 2.0;
        let tt = caps(
            &p,
            "RIG",
            pos2(card.min.x + px(16.0), hy),
            12.0,
            th.caption,
            Align2::LEFT_CENTER,
        );
        // (not playing: everything under the wash is drawn only, B5)
        let inert_was = self.board.inert;
        // the sound that's on, by name: the drop-down of your sounds (P56.4, D720)
        let plays = self.plays(st);
        let name = if mode {
            self.plays_name(st, &plays)
        } else {
            let tone = self.engine().map(|e| e.tone()).unwrap_or_default();
            format!("Tone: {}", crate::player::tone_label(&tone))
        };
        // the way to the amp room, in words (P63.7); fewer when the rig's name needs the room
        let kst = Style::new(12.0, 700, th.text_2);
        let key_w = |s: &str| text::width(&ctx, s, kst) + px(14.0);
        let name_w = text::width(&ctx, &name, Style::new(13.0, 800, th.text)) + px(46.0);
        let right = card.max.x - px(CLOSE_SLOT);
        let left = right - (tt.max.x + px(18.0)) - name_w;
        let to_room = if key_w(CHANGE[0]) <= left {
            CHANGE[0]
        } else {
            CHANGE[1]
        };
        let kd = px(26.0);
        let key = Rect::from_min_size(
            pos2(right - key_w(to_room), hy - kd / 2.0),
            vec2(key_w(to_room), kd),
        );
        // (as tall as its words with larger text)
        let words = text::line_height(&ctx, Style::new(12.0, 800, th.accent_ink));
        let chip_half = px(11.0).max(words / 2.0 + px(1.5));
        self.sound_chip(
            ui,
            Rect::from_min_max(
                pos2(tt.max.x + px(10.0), hy - chip_half),
                pos2(key.min.x - px(8.0), hy + chip_half),
            ),
            &name,
            mode,
            mode && plays.unsaved(),
        );
        self.board.inert = inert_was || !mode;
        // (the amp room in the song's context: one screen for the song's tone and yours, D102)
        let resp = interact(ui, key, "board-expand", Sense::click());
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            p.rect_filled(key, px(8.0), th.base_hi.gamma_multiply(0.6));
            self.tip = Some((
                Tip::new("Opens the amp room. The song waits at this bar").keys("F3"),
                pos2(key.max.x, key.max.y + px(4.0)),
                Align2::RIGHT_TOP,
            ));
        }
        let ink = if resp.hovered() { th.accent_ink } else { th.text_2 };
        let kst = Style { color: ink, ..kst };
        text::draw(&p, to_room, key.center(), Align2::CENTER_CENTER, kst, None);
        self.spot(&p, "change", key);
        if resp.clicked() {
            self.board_commit(st);
            self.reqs.push(super::PlayerReq::Room);
        }
        if !mode {
            self.board.inert = inert_was;
            if two {
                let top = card.min.y + pad_y + head + px(8.0);
                let area = Rect::from_min_max(pos2(inner_x0, top), pos2(inner_x1, card.max.y - pad_y));
                self.two_tones(ui, st, area);
                return card.max.y;
            }
            let mut ly = card.min.y + pad_y + head + px(10.0);
            for l in &off_lines {
                text::draw(
                    &p,
                    l,
                    pos2(card.min.x + px(16.0), ly),
                    Align2::LEFT_TOP,
                    Style::new(13.0, 700, th.text_2),
                    Some(w - 2.0 * px(16.0)),
                );
                ly += lh;
            }
            // (the way back to the song's own tone: a tone picked in Settings plays in songs too, D1112)
            let song = self.board.rig.is_some();
            let label = if song {
                "Play the song's tone"
            } else {
                "Use your sound"
            };
            let bw = widgets::button_width(&ctx, label, "", 13.0, true).min(w - 2.0 * px(16.0));
            let br = Rect::from_min_size(pos2(card.min.x + px(16.0), ly + px(10.0)), vec2(bw, px(34.0)));
            if widgets::button(ui, br, "board-use", label, "", widgets::ButtonStyle::primary()).clicked() {
                self.sounds_pick_row(st, sounds::Row::Own);
            }
            return card.max.y;
        }
        // the tones row
        let ty = card.min.y + pad_y + head + px(8.0);
        let song_w = follow_w(&ctx, inner_x1 - inner_x0);
        // (a song with no tones of its own on a sound: nothing to follow)
        let any = self.any_tone();
        let has_rig = self.board.rig.is_some() && !any;
        let follow = pb::follow(&st.config);
        let src = self.source(st);
        // (P57.13b: the tones, YOURS and FOLLOW one pill, FOLLOW its last option, a lamp and its word)
        let track_r = Rect::from_min_max(pos2(inner_x0, ty), pos2(inner_x1, ty + tones_h));
        let (labels, sel): (Vec<String>, Option<usize>) = match &self.board.rig {
            Some(rig) => {
                let mut l: Vec<String> = if any {
                    vec!["THIS SONG".into()]
                } else {
                    rig.tones.iter().map(|t| short_tone(&t.label)).collect()
                };
                // (P41.1: yours on every song says so, where there's room beside the lamp)
                let room = inner_x1 - inner_x0 - px(6.0) - px(26.0);
                let yours = yours_label(&ctx, &l, room, 9.0, px(16.0), pb::always_mine(&st.config));
                l.push(yours.into());
                let sel = match src {
                    Source::Song(i) => Some(i),
                    Source::Mine => Some(rig.tones.len()),
                    Source::Trying(_) => None,
                };
                (l, sel)
            }
            None => {
                // (a starting board put on from here is lit; YOURS reads BACK until yours is put back, B6)
                let loaded = self.board.tile_preset.filter(|_| !self.board.steps.is_empty());
                (
                    vec![
                        if loaded.is_some() { "BACK" } else { "YOURS" }.into(),
                        "CLEAN".into(),
                        "CRUNCH".into(),
                        "LEAD".into(),
                        "METAL".into(),
                        "MORE".into(),
                    ],
                    Some(loaded.unwrap_or(0)),
                )
            }
        };
        // (the song's tone names have their whole name in the tooltip below)
        let mut labels = labels;
        if has_rig {
            labels.push(String::new());
        }
        let named = self.board.rig.as_ref().map_or(0, |r| r.tones.len());
        let song_w = if has_rig {
            follow_fit(&ctx, inner_x1 - inner_x0, &labels[..labels.len() - 1], 9.0)
        } else {
            song_w
        };
        let mut rects = pills_with(&p, track_r, &labels, sel, 9.0, has_rig.then_some(song_w), named);
        let follow_r = if has_rig { rects.pop() } else { None };
        let loaded_none = self.board.tile_preset.is_none();
        for (i, r) in rects.iter().enumerate() {
            let resp = interact(ui, *r, ("board-tone", i), Sense::click());
            self.spot(&p, format!("tone-{i}"), *r);
            // (a tone changed and not saved carries a dot)
            let changed = match &self.board.rig {
                Some(rg) if i < rg.tones.len() => rg.tones[i].edited,
                Some(_) => matches!(src, Source::Mine) && plays.unsaved(),
                None => i == 0 && loaded_none && plays.unsaved(),
            };
            // (in the option's corner, above its word's caps: against the word it read as part of a "…", QA P57.28)
            if changed && mode {
                // (after its word, not on it: on a cut name it sat on the "...", P57.31)
                let lw = labels.get(i).map_or(0.0, |l| {
                    let shown = text::fit(&ctx, l, pill_style(9.0), r.width() - px(12.0));
                    text::width(&ctx, &shown, pill_style(9.0))
                });
                let dx = (r.center().x + lw / 2.0 + px(4.0)).min(r.max.x - px(3.5));
                p.circle_filled(pos2(dx, r.center().y - px(4.0)), px(2.5), th.accent);
            }
            if resp.hovered()
                && let Some(t) = self.board.rig.as_ref().and_then(|rg| rg.tones.get(i))
            {
                self.tip = Some((
                    Tip::new(match (&t.sound, t.edited) {
                        _ if any => format!("This song's sound: {}", t.sound.as_deref().unwrap_or("changed")),
                        (Some(s), false) => format!("The song's {} tone: {s}", t.label),
                        (Some(s), true) => format!("The song's {} tone: {s}, changed", t.label),
                        (None, true) => format!("The song's {} tone, changed by you", t.label),
                        (None, false) => format!("The song's {} tone", t.label),
                    }),
                    pos2(r.center().x, r.max.y + px(4.0)),
                    Align2::CENTER_TOP,
                ));
            }
            if resp.hovered()
                && let Some(n) = self.board.rig.as_ref().map(|rg| rg.tones.len())
                && i == n
            {
                let always = pb::always_mine(&st.config);
                self.tip = Some((
                    if always {
                        Tip::new("Your sound, on every song")
                            .how(&[(Gesture::Click, "keep it for this song only")])
                    } else if matches!(src, Source::Mine) {
                        Tip::new("Your sound, for this song")
                            .how(&[(Gesture::Click, "keep it on every song")])
                    } else {
                        Tip::new("Your own sound instead of the song's").note("FOLLOW goes back")
                    },
                    pos2(r.center().x, r.max.y + px(4.0)),
                    Align2::CENTER_TOP,
                ));
            }
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
            }
            if !resp.clicked() || self.board.inert {
                continue;
            }
            match self.board.rig.as_ref().map(|r| r.tones.len()) {
                Some(n) if i < n => self.pick_tone(st, Pick::Tone(i)),
                // (P41.1: a second click on YOURS keeps it on every song, a third for this song only)
                Some(_) if matches!(src, Source::Mine) => {
                    let on = !pb::always_mine(&st.config);
                    pb::set_always_mine(&mut st.config, on);
                    st.save_config();
                    self.say(
                        if on {
                            "Your sound on every song"
                        } else {
                            "Your sound for this song"
                        },
                        if any {
                            ""
                        } else {
                            "  \u{b7}  FOLLOW goes back to the song's tones"
                        },
                    );
                }
                Some(_) => self.pick_tone(st, Pick::Mine),
                None => match i {
                    0 => {
                        if self.board.tile_preset.is_some() {
                            self.pick_undo(st);
                        }
                    }
                    5 => {
                        self.board_commit(st);
                        self.reqs.push(super::PlayerReq::Room);
                    }
                    _ => {
                        // (the board before the first preset is what BACK puts back)
                        let again = self.board.tile_preset.is_some();
                        self.put_starter(st, sounds::STARTERS[i - 1]);
                        if again && self.board.steps.len() > 1 {
                            self.board.steps.pop();
                        }
                        self.board.tile_preset = Some(i);
                        self.said.pop();
                        self.say(
                            format!("{} is your sound now", sounds::STARTERS[i - 1]),
                            "  \u{b7}  BACK puts yours back",
                        );
                    }
                },
            }
        }
        if let Some(sr) = follow_r {
            let resp = interact(ui, sr, "board-follow", Sense::click());
            let on = follow && self.board.pick.is_none();
            let held = on && self.board.holding;
            let word: &[&str] = if held { &["HOLDING", "HOLD"] } else { &["FOLLOW"] };
            let ink = if on {
                th.accent_ink
            } else if resp.hovered() {
                th.text
            } else {
                th.caption
            };
            lamp_mark(&p, sr, word, on, ink);
            if resp.hovered() {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                self.tip = Some((
                    Tip::new(if held {
                        "Holding this tone while you change it: the song has moved on"
                    } else {
                        "Follow the song: its tones change as the song does"
                    }),
                    pos2(sr.center().x, sr.max.y + px(4.0)),
                    Align2::CENTER_TOP,
                ));
            }
            if resp.clicked() {
                self.set_follow(st, !on);
            }
        }
        // where the sound comes from, the keys that save it, and the rig in words (P41.3, P56.4)
        if mode {
            let lines = Rect::from_min_max(
                pos2(inner_x0, ty + tones_h + px(8.0)),
                pos2(inner_x1, ty + tones_h + src_h),
            );
            self.source_lines(ui, st, lines);
        }
        // the chain
        let sy = ty + tones_h + src_h + gap;
        let well = Rect::from_min_max(pos2(inner_x0, sy), pos2(inner_x1, sy + strip_h));
        paint::inset(&p, well, Some(12.0), 2.0, Fill::Base);
        let sel_before = self.board.sel;
        self.chain_ui(ui, st, well);
        // (a block clicked on the chain, or + for the browser: the list makes way)
        if self.board.picker.is_some() || (self.board.sel != sel_before && sel_before.is_some()) {
            self.board.sounds = None;
        }
        // the shown block (or the browser, or your sounds)
        let fy = sy + strip_h + gap;
        let area = Rect::from_min_max(
            pos2(inner_x0 + px(4.0), fy),
            pos2(inner_x1 - px(4.0), fy + title_h + px(6.0) + face_h),
        );
        if self.board.sounds.is_some() {
            self.sounds_ui(ui, st, area);
        } else if let Some(picker) = self.board.picker {
            self.picker_ui(ui, st, area, picker);
        } else {
            let b = self.board_now(st);
            match self.board.sel.and_then(|u| b.index_of(u)).map(|i| b.blocks[i]) {
                Some(blk) => {
                    let def = blk.def();
                    let tr = Rect::from_min_size(area.min, vec2(area.width(), title_h));
                    // ‹ KIND name › as one pill hugging the name (P57.13b, as the amp room's header): the chevrons
                    // a key's bright strokes, not ghost discs at the row's ends; what it is in plain words after it
                    let kind = def.kind.label().to_uppercase();
                    // (P41.3: a capture by its short name and the kind of amp it is, not "NAM capture after a
                    // Neural Amp Modeler..."; a model by its name and what it is in plain words)
                    let shown = match Rack::file_name(&blk) {
                        Some(n) if def.file && blk.asset != 0 => crate::room::plain::short_capture_name(&n),
                        _ if def.file => def.name.to_string(),
                        _ => def.shown_name(),
                    };
                    let name_st = Style::new(13.0, 800, th.text);
                    let kind_w = text::width(&ctx, &kind, Style::caps(10.0, th.caption));
                    let kw = px(26.0);
                    let most = (tr.width() - 2.0 * kw - px(6.0)).max(px(40.0));
                    let cell = (kind_w + px(8.0) + text::width(&ctx, &shown, name_st) + px(24.0)).min(most);
                    let pr = Rect::from_min_size(tr.min, vec2(2.0 * kw + cell + px(6.0), tr.height()));
                    let unit_labels = ["", "", ""];
                    let unit_on = [true, false, true];
                    let unit_seg = widgets::Segmented {
                        widths: Some(vec![kw, cell, kw]),
                        enabled: Some(&unit_on),
                        // (the › is drawn here: the pill's icons go one per option, in order)
                        icons: Some(&[Icon::Left]),
                        ..widgets::Segmented::actions(&unit_labels, widgets::PillSize::Compact)
                    };
                    let up = widgets::pill(ui, pr, ("board-unit", blk.uid), &unit_seg);
                    if let Some(r) = up.rects.get(2) {
                        qrs_ui::icons::icon(
                            &p,
                            Icon::Right,
                            r.center(),
                            widgets::PillSize::Compact.text() + 2.0,
                            th.text,
                        );
                    }
                    let nc = up.rects.get(1).copied().unwrap_or(pr);
                    let kr = caps(
                        &p,
                        &kind,
                        pos2(nc.min.x + px(12.0), tr.center().y),
                        10.0,
                        kind_ink(def.kind),
                        Align2::LEFT_CENTER,
                    );
                    let nr = text::draw(
                        &p,
                        &shown,
                        pos2(kr.max.x + px(8.0), tr.center().y),
                        Align2::LEFT_CENTER,
                        name_st,
                        Some((nc.max.x - px(10.0) - kr.max.x - px(8.0)).max(0.0)),
                    );
                    match up.hovered {
                        Some(i @ (0 | 2)) => {
                            let r = up.rects[i];
                            self.tip = Some((
                                Tip::new(if i == 0 {
                                    "The previous model of this kind"
                                } else {
                                    "The next model of this kind"
                                }),
                                pos2(r.center().x, r.max.y + px(4.0)),
                                Align2::CENTER_TOP,
                            ));
                        }
                        Some(_) if nr.width() + px(1.0) < text::width(&ctx, &shown, name_st) => {
                            self.tip = Some((
                                Tip::new(shown.clone()),
                                pos2(nc.center().x, nc.max.y + px(4.0)),
                                Align2::CENTER_TOP,
                            ));
                        }
                        _ => {}
                    }
                    match up.clicked {
                        Some(0) => self.cycle_model(st, blk.uid, -1),
                        Some(2) => self.cycle_model(st, blk.uid, 1),
                        _ => {}
                    }
                    // (what it is in plain words, losing whole words from its end, else left off: "Acoustic
                    // simulator", "Acoustic", P54.36)
                    let words_st = Style::new(11.0, 600, th.caption);
                    let room = tr.max.x - pr.max.x - px(10.0);
                    let words = crate::room::plain::unit_words(&blk);
                    if room > px(56.0)
                        && let Some(w) = word_prefixes(&words)
                            .into_iter()
                            .find(|w| text::width(&ctx, w, words_st) <= room + 1e-3)
                    {
                        text::draw(
                            &p,
                            &w,
                            pos2(pr.max.x + px(10.0), tr.center().y),
                            Align2::LEFT_CENTER,
                            words_st,
                            Some(room),
                        );
                    }
                    let fr =
                        Rect::from_min_size(pos2(area.min.x, tr.max.y + px(6.0)), vec2(area.width(), face_h));
                    self.unit_face(ui, st, blk, fr, "tile");
                    // (a dial with room to turn: not a switch, nor a capture's Gain, which steps through its captures)
                    let dial = self.board.wheel.iter().rev().find(|w| {
                        let k = blk.def().knobs.get(w.knob);
                        w.uid == blk.uid
                            && k.is_some_and(|k| k.hi - k.lo > 2.0 && !(blk.def().file && k.key == "gain"))
                    });
                    if let Some(w) = dial.copied() {
                        self.spot(&p, "knob", w.rect);
                    }
                }
                None => {
                    text::draw(
                        &p,
                        "An empty board: + adds a pedal, an amp, a cab\u{2026}",
                        area.center(),
                        Align2::CENTER_CENTER,
                        Style::new(13.0, 600, th.caption),
                        Some(area.width()),
                    );
                }
            }
        }
        self.board.inert = inert_was;
        // meters and DRY
        let my = area.max.y + gap;
        let (in_peak, out_peak, device) = match self.engine() {
            Some(e) => {
                let m = e.meters();
                let name = e
                    .status()
                    .input
                    .map(|i| short_device(&i.device_name))
                    .unwrap_or_else(|| "NO INPUT".into());
                (m.peak, m.tone_peak, name)
            }
            None => (0.0, 0.0, "NO INPUT".into()),
        };
        let dry_w = lamp_need(&ctx, "DRY").max(px(62.0));
        let mw = (inner_x1 - inner_x0 - dry_w - px(20.0)) / 2.0;
        meter(
            &p,
            Rect::from_min_size(pos2(inner_x0 + px(4.0), my), vec2(mw - px(4.0), foot_h - px(4.0))),
            &format!("IN \u{b7} {device}"),
            in_peak,
            true,
            self.clipping(),
        );
        meter(
            &p,
            Rect::from_min_size(
                pos2(inner_x0 + mw + px(10.0), my),
                vec2(mw - px(4.0), foot_h - px(4.0)),
            ),
            "OUT",
            out_peak,
            false,
            false,
        );
        // (P56.5: what drive match is doing, in the input meter's tooltip)
        let ir = Rect::from_min_size(pos2(inner_x0 + px(4.0), my), vec2(mw - px(4.0), foot_h - px(4.0)));
        if interact(ui, ir, "board-in-meter", Sense::hover()).hovered()
            && let Some(words) = crate::inputguard::tip(st)
        {
            self.tip = Some((
                Tip::new(words).note("Scoring isn't touched. Settings \u{203a} Sound changes it"),
                pos2(ir.min.x, ir.min.y - px(4.0)),
                Align2::LEFT_BOTTOM,
            ));
        }
        let dr = Rect::from_min_size(
            pos2(inner_x1 - dry_w, my + px(2.0)),
            vec2(dry_w, foot_h - px(6.0)),
        );
        let resp = interact(ui, dr, "board-dry", Sense::click());
        lamp_key(&p, dr, &["DRY"], self.board.dry, resp.hovered());
        if resp.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            self.tip = Some((
                Tip::new("Hear yourself dry (every block off) to compare"),
                pos2(dr.center().x, dr.max.y + px(4.0)),
                Align2::RIGHT_TOP,
            ));
        }
        if resp.clicked() {
            self.board.dry = !self.board.dry;
            self.board_send(st);
        }
        card.max.y
    }

    /// What the Rig says while it's off, wrapped to `w`: the tone that plays instead (P53.3's words).
    fn off_words(&self, st: &AppState, w: f32) -> Vec<String> {
        let th = t();
        // only an amp or modeller makes the sound itself; a microphone or a dry input is just heard as is
        let modeller = crate::calibrate::current_input(st)
            .is_some_and(|(id, name)| crate::calibrate::is_modeller_input(&st.config, &id, &name));
        let tone = self.engine().map(|e| e.tone()).unwrap_or_default();
        let name = crate::player::tone_label(&tone);
        let line = match (&tone, modeller) {
            (ToneSpec::AsIs, true) => "The amp modeller makes the sound.".to_string(),
            (ToneSpec::AsIs, false) => "Your input is heard as it comes in.".to_string(),
            _ if self.board.rig.is_some() => format!("{name} plays, not the song's own tone."),
            _ => format!("{name} plays, not your sound."),
        };
        let mut lines = text::wrap(&st.ctx, &line, Style::new(13.0, 700, th.text_2), w);
        lines.truncate(3);
        lines
    }

    // -- the browser ------------------------------------------------------------------------------------------------

    fn picker_ui(&mut self, ui: &Ui, st: &mut AppState, area: Rect, picker: Picker) {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        paint::display(&p, area, Some(12.0), 4.0);
        let inner = area.shrink(px(10.0));
        let title = match picker {
            Picker::Kinds { .. } => "ADD A BLOCK".to_string(),
            Picker::Models { kind, .. } => format!("ADD \u{b7} {}", kind.label().to_uppercase()),
        };
        caps(
            &p,
            &title,
            pos2(inner.min.x, inner.min.y + px(7.0)),
            10.0,
            th.caption,
            Align2::LEFT_CENTER,
        );
        let cancel = Rect::from_min_size(
            pos2(inner.max.x - px(60.0), inner.min.y),
            vec2(px(60.0), px(16.0)),
        );
        let cr = interact(ui, cancel, ("tile", "pick-cancel"), Sense::click());
        text::draw(
            &p,
            if matches!(picker, Picker::Models { .. }) {
                "\u{2039} Back"
            } else {
                "Cancel"
            },
            cancel.right_center(),
            Align2::RIGHT_CENTER,
            Style::new(11.0, 700, if cr.hovered() { th.accent_ink } else { th.caption }),
            None,
        );
        if cr.clicked() {
            self.board.picker = match picker {
                Picker::Models { at, .. } => Some(Picker::Kinds { at }),
                _ => None,
            };
            return;
        }
        let body = Rect::from_min_max(pos2(inner.min.x, inner.min.y + px(22.0)), inner.max);
        match picker {
            Picker::Kinds { at } => {
                // five across when the longest name fits at its size, else fewer, more rows ("MODULATION" and
                // "DYNAMICS" were squeezed to a smear in the tile, P37.4b)
                let need = Kind::ALL
                    .iter()
                    .map(|k| {
                        text::width(&ctx, &k.label().to_uppercase(), Style::new(12.0, 800, th.text)) * 1.1
                    })
                    .fold(0.0f32, f32::max)
                    + px(12.0);
                let cols = [5usize, 4, 3]
                    .into_iter()
                    .find(|&c| body.width() / c as f32 >= need)
                    .unwrap_or(3);
                let rows = Kind::ALL.len().div_ceil(cols);
                let cw = body.width() / cols as f32;
                let rh = body.height() / rows as f32;
                for (i, kind) in Kind::ALL.iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(
                            body.min.x + cw * (i % cols) as f32,
                            body.min.y + rh * (i / cols) as f32,
                        ),
                        vec2(cw, rh),
                    )
                    .shrink(px(3.0));
                    let resp = interact(ui, r, ("tile", "kind", i), Sense::click());
                    let col = kind.colour();
                    p.rect_filled(r.translate(vec2(0.0, 2.0)), 9.0, Color32::from_black_alpha(90));
                    p.rect_filled(r, 9.0, faces::rgb(col));
                    p.rect_filled(
                        Rect::from_min_size(r.min + vec2(3.0, 2.0), vec2(r.width() - 6.0, 2.0)),
                        1.0,
                        Color32::from_white_alpha(70),
                    );
                    let ink = faces::ink(col);
                    faces::print(
                        &p,
                        kind.label(),
                        r.center() - vec2(0.0, px(7.0)),
                        Align2::CENTER_CENTER,
                        12.0,
                        ink,
                        r.width() - 6.0,
                    );
                    let n = kind_models(*kind).len();
                    text::draw(
                        &p,
                        &format!("{n} models"),
                        r.center() + vec2(0.0, px(10.0)),
                        Align2::CENTER_CENTER,
                        Style::new(9.0, 700, ink.gamma_multiply(0.8)),
                        None,
                    );
                    if resp.hovered() {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                        p.rect_stroke(
                            r.expand(2.0),
                            10.0,
                            Stroke::new(1.5, th.accent),
                            egui::StrokeKind::Outside,
                        );
                    }
                    if resp.clicked() {
                        self.board.picker = Some(Picker::Models { at, kind: *kind });
                    }
                }
            }
            Picker::Models { at, kind } => {
                let models = kind_models(kind);
                let cols = if models.len() > 5 { 2 } else { 1 };
                let rows = models.len().div_ceil(cols);
                let cw = body.width() / cols as f32;
                let rh = (body.height() / rows.max(1) as f32).min(px(34.0));
                for (n, (i, m)) in models.iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(
                            body.min.x + cw * (n / rows) as f32,
                            body.min.y + rh * (n % rows) as f32,
                        ),
                        vec2(cw, rh),
                    )
                    .shrink2(vec2(px(2.0), px(1.0)));
                    let resp = interact(ui, r, ("tile", "model", *i), Sense::click());
                    if resp.hovered() {
                        p.rect_filled(r, 8.0, th.screen_hi);
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                        self.tip = Some((
                            Tip::new(m.blurb.to_string()),
                            pos2(r.center().x, r.max.y + 2.0),
                            Align2::CENTER_TOP,
                        ));
                    }
                    let sw = Rect::from_min_size(
                        pos2(r.min.x + px(4.0), r.center().y - px(10.0)),
                        vec2(px(14.0), px(20.0)),
                    );
                    p.rect_filled(sw, 3.0, faces::rgb(m.colour));
                    p.rect_stroke(
                        sw,
                        3.0,
                        Stroke::new(1.0, Color32::from_black_alpha(120)),
                        egui::StrokeKind::Inside,
                    );
                    text::draw(
                        &p,
                        m.name,
                        pos2(sw.max.x + px(8.0), r.center().y - px(6.0)),
                        Align2::LEFT_CENTER,
                        Style::new(12.0, 800, th.text),
                        Some(r.max.x - sw.max.x - px(10.0)),
                    );
                    text::draw(
                        &p,
                        &format!("after {}", m.after),
                        pos2(sw.max.x + px(8.0), r.center().y + px(7.0)),
                        Align2::LEFT_CENTER,
                        Style::new(9.5, 600, th.caption),
                        Some(r.max.x - sw.max.x - px(10.0)),
                    );
                    if resp.clicked() {
                        self.add_block(st, at, *i);
                    }
                }
            }
        }
    }
}

/// A capture unit with no file on the chain (P54.24): a narrow dashed tile saying so, not a grey slab.
fn empty_capture(p: &Painter, r: Rect, blk: &Block, sel: bool, hot: bool) {
    let th = t();
    let col = if sel || hot { th.accent } else { th.caption };
    let n = 9;
    let rr = r.shrink(px(2.0));
    let pts = [
        rr.left_top(),
        rr.right_top(),
        rr.right_bottom(),
        rr.left_bottom(),
        rr.left_top(),
    ];
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        for k in 0..n {
            let t0 = k as f32 / n as f32;
            let t1 = t0 + 0.5 / n as f32;
            p.line_segment([a + (b - a) * t0, a + (b - a) * t1], Stroke::new(1.2, col));
        }
    }
    let words: &[&str] = if blk.def().kind == Kind::Cab {
        &["IR"]
    } else {
        &["Capture", "NAM"]
    };
    // (whole words or none: at a larger text size "Capture" and "none" were cut to a bare "…", P54.32)
    let room = r.width() - px(4.0);
    let ctx = p.ctx();
    let top = Style::new(9.5, 800, col);
    let under = Style::new(9.5, 600, th.caption);
    let half = text::apart(ctx, top, under, px(14.0)) / 2.0;
    if let Some(word) = words.iter().find(|w| text::width(ctx, w, top) <= room) {
        text::draw(
            p,
            word,
            pos2(r.center().x, r.center().y - half),
            Align2::CENTER_CENTER,
            top,
            None,
        );
    }
    if text::width(ctx, "none", under) <= room {
        text::draw(
            p,
            "none",
            pos2(r.center().x, r.center().y + half),
            Align2::CENTER_CENTER,
            under,
            None,
        );
    }
}

/// A chain unit's remove key: small, and up above the unit's corner, so it doesn't hide the unit (P37.6c; the owner
/// found the bigger one over the pedal too much).
fn remove_key(r: Rect) -> Rect {
    Rect::from_center_size(pos2(r.max.x - px(2.0), r.min.y - px(5.0)), Vec2::splat(px(13.0)))
}

#[cfg(test)]
mod drag_tests {
    use super::*;

    #[test]
    fn a_click_on_the_remove_key_takes_the_unit_off() {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let dir = std::env::temp_dir().join(format!("qrs-chain-x-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = AppState::for_test(&ctx, dir.clone(), Default::default());
        let mut rack = Rack::new(None);
        rack.board.pick = Some(Pick::Mine);
        rack.board_edit(&mut st, |b| {
            *b = Board::new(
                ["green", "amp_crunch", "cab_4x12"]
                    .iter()
                    .map(|id| Block::of(id).unwrap())
                    .collect(),
            );
        });
        let target = rack.board_now(&st).blocks[1].uid;
        let well = Rect::from_min_size(pos2(20.0, 20.0), vec2(600.0, 120.0));
        let frame = |rack: &mut Rack, st: &mut AppState, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 400.0))),
                events,
                ..Default::default()
            };
            ctx.begin_pass(input);
            egui::Area::new(egui::Id::new("chain-test"))
                .fixed_pos(Pos2::ZERO)
                .show(&ctx, |ui| {
                    ui.set_min_size(vec2(800.0, 400.0));
                    rack.chain_ui(ui, st, well);
                });
            ctx.end_pass().textures_delta.clear();
        };
        frame(&mut rack, &mut st, Vec::new());
        let r = rack.board.chips.iter().find(|c| c.0 == target).unwrap().1;
        let x = remove_key(r).center();
        let press = |pressed| egui::Event::PointerButton {
            pos: x,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(&mut rack, &mut st, vec![egui::Event::PointerMoved(x)]);
        frame(&mut rack, &mut st, vec![press(true)]);
        frame(&mut rack, &mut st, vec![press(false)]);
        frame(&mut rack, &mut st, Vec::new());
        let b = rack.board_now(&st);
        assert_eq!(b.blocks.len(), 2, "the amp is off the chain");
        assert!(b.index_of(target).is_none());
        assert!(rack.board.moving.is_none(), "no drag started");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Drives a real egui drag on the chain strip: press on a unit, move past its neighbour, release (P38.1).
    fn drag_on_chain(from: usize, past: usize) -> (Vec<u32>, Vec<u32>) {
        let well = Rect::from_min_size(pos2(20.0, 20.0), vec2(600.0, 120.0));
        drag_chain(&["green", "amp_crunch", "cab_4x12"], well, from, |r| {
            let (a, b) = (r[from], r[past]);
            pos2(
                if past > from { b.max.x + 6.0 } else { b.min.x - 6.0 },
                a.center().y,
            )
        })
    }

    /// The same with any chain in any well: unit `from` let go where `to` says, given every unit's place. Returns the
    /// order before and after.
    pub(crate) fn drag_chain(
        ids: &[&str],
        well: Rect,
        from: usize,
        to: impl Fn(&[Rect]) -> Pos2,
    ) -> (Vec<u32>, Vec<u32>) {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let dir = std::env::temp_dir().join(format!(
            "qrs-chain-drag-{from}-{}-{}",
            ids.len(),
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = AppState::for_test(&ctx, dir.clone(), Default::default());
        let mut rack = Rack::new(None);
        // (as the player does each frame: board_update runs before the strip draws, and once first for the song)
        rack.board_update(&mut st);
        rack.board.pick = Some(Pick::Mine);
        rack.board_edit(&mut st, |b| {
            *b = Board::new(ids.iter().map(|id| Block::of(id).unwrap()).collect());
        });
        let before: Vec<u32> = rack.board_now(&st).blocks.iter().map(|b| b.uid).collect();
        let mut time = 0.0;
        let mut frame = |rack: &mut Rack, st: &mut AppState, events: Vec<egui::Event>| {
            time += 1.0 / 60.0;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 400.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            ctx.begin_pass(input);
            rack.board_update(st);
            egui::Area::new(egui::Id::new("chain-test"))
                .fixed_pos(Pos2::ZERO)
                .show(&ctx, |ui| {
                    ui.set_min_size(vec2(800.0, 400.0));
                    rack.chain_ui(ui, st, well);
                });
            ctx.end_pass().textures_delta.clear();
        };
        frame(&mut rack, &mut st, Vec::new());
        let places: Vec<Rect> = rack.board.chips.iter().map(|c| c.1).collect();
        let a = places[from].center();
        let to = to(&places);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(&mut rack, &mut st, vec![egui::Event::PointerMoved(a)]);
        frame(&mut rack, &mut st, vec![button(a, true)]);
        for k in 1..=12 {
            let q = a + (to - a) * (k as f32 / 12.0);
            frame(&mut rack, &mut st, vec![egui::Event::PointerMoved(q)]);
        }
        frame(&mut rack, &mut st, vec![button(to, false)]);
        frame(&mut rack, &mut st, Vec::new());
        let after: Vec<u32> = rack.board_now(&st).blocks.iter().map(|b| b.uid).collect();
        let _ = std::fs::remove_dir_all(&dir);
        (before, after)
    }

    #[test]
    fn dragging_a_unit_past_its_neighbour_reorders_the_chain() {
        let (b, a) = drag_on_chain(0, 1);
        assert_eq!(a, vec![b[1], b[0], b[2]], "the pedal moved after the amp");
        let (b, a) = drag_on_chain(2, 0);
        assert_eq!(a, vec![b[2], b[0], b[1]], "the cab moved to the front");
    }

    fn held(tag: &'static str) -> KnobDrag {
        KnobDrag {
            tag,
            uid: 7,
            knob: 0,
            start: pos2(100.0, 100.0),
            u0: 0.5,
            across: false,
            len: 160.0,
        }
    }

    #[test]
    fn a_second_face_with_another_tag_does_not_cancel_the_drag() {
        // the room holds the drag; the tile's copy of the same knob, drawn first, isn't pressed
        let d = held("room");
        let tile = drag_step(Some(&d), "tile", 7, 0, false, Some(pos2(100.0, 60.0)), true);
        assert_eq!(tile, DragAct::Idle);
        // the room's own copy turns it by how far the pointer went up
        let own = drag_step(Some(&d), "room", 7, 0, true, Some(pos2(100.0, 60.0)), true);
        assert_eq!(own, DragAct::Turn(40.0));
        // let go: only the owner ends it
        assert_eq!(
            drag_step(Some(&d), "tile", 7, 0, false, None, false),
            DragAct::Idle
        );
        assert_eq!(
            drag_step(Some(&d), "room", 7, 0, false, None, false),
            DragAct::End
        );
    }

    #[test]
    fn a_press_starts_a_drag_and_other_knobs_stay_idle() {
        assert_eq!(
            drag_step(None, "room", 7, 2, true, Some(pos2(5.0, 5.0)), true),
            DragAct::Start
        );
        assert_eq!(
            drag_step(None, "room", 7, 2, false, Some(pos2(5.0, 5.0)), true),
            DragAct::Idle
        );
        let d = held("room");
        assert_eq!(
            drag_step(Some(&d), "room", 7, 1, false, Some(pos2(5.0, 5.0)), true),
            DragAct::Idle
        );
        // the pointer outside the knob's rect still turns the knob that holds it
        assert_eq!(
            drag_step(Some(&d), "room", 7, 0, false, Some(pos2(400.0, 0.0)), true),
            DragAct::Turn(100.0)
        );
    }

    /// P57.31: the Needle Comp's ratio keys are a hidden dial under the art; one click on a key sets its ratio.
    #[test]
    fn a_click_on_a_needle_comp_ratio_key_sets_it() {
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let dir = std::env::temp_dir().join(format!("qrs-ratio-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = AppState::for_test(&ctx, dir.clone(), Default::default());
        let mut rack = Rack::new(None);
        rack.board.pick = Some(Pick::Mine);
        rack.board_edit(&mut st, |b| {
            *b = Board::new(vec![Block::of("studio_comp").unwrap()])
        });
        let uid = rack.board_now(&st).blocks[0].uid;
        let r = Rect::from_min_size(pos2(20.0, 20.0), vec2(700.0, 200.0));
        let blk = rack.board_now(&st).blocks[0];
        let k = blk.def().knob_index("ratio").unwrap();
        let l = faces::layout(&blk, r, Detail::Full);
        let &(_, c, d) = l.knobs.iter().find(|x| x.0 == k).expect("the ratio's place");
        let mut time = 0.0;
        let mut frame = |rack: &mut Rack, st: &mut AppState, events: Vec<egui::Event>| {
            time += 0.5;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 400.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            ctx.begin_pass(input);
            rack.begin_frame(&ctx);
            egui::Area::new(egui::Id::new("ratio-test"))
                .fixed_pos(Pos2::ZERO)
                .show(&ctx, |ui| {
                    ui.set_min_size(vec2(800.0, 400.0));
                    let b = rack.board_now(st).blocks[0];
                    rack.unit_face(ui, st, b, r, "test");
                });
            ctx.end_pass().textures_delta.clear();
        };
        frame(&mut rack, &mut st, Vec::new());
        let q = d * 0.25;
        for (dx, dy, want) in [(-q, -q, 4.0), (q, -q, 8.0), (-q, q, 12.0), (q, q, 20.0)] {
            let at = c + vec2(dx, dy);
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(&mut rack, &mut st, vec![egui::Event::PointerMoved(at)]);
            frame(&mut rack, &mut st, vec![button(true)]);
            frame(&mut rack, &mut st, vec![button(false)]);
            frame(&mut rack, &mut st, Vec::new());
            let b = rack.board_now(&st);
            let v = b.blocks[b.index_of(uid).unwrap()].v[k];
            assert!((v - want).abs() < 1e-3, "the {want}:1 key set {v}");
        }
        assert_eq!(ratio_key(pos2(0.0, 0.0), pos2(-1.0, 1.0)), 12.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_wheel_list_is_cleared_once_a_frame() {
        let ctx = egui::Context::default();
        let mut rack = Rack::new(None);
        for frame in 0..5 {
            ctx.begin_pass(Default::default());
            rack.begin_frame(&ctx);
            for k in 0..30 {
                rack.board.wheel.push(WheelSpot {
                    uid: 1,
                    knob: k,
                    rect: Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 10.0)),
                });
            }
            // (a second caller in the same frame keeps what the first pushed)
            rack.begin_frame(&ctx);
            assert_eq!(rack.wheel_len(), 30, "frame {frame}");
            ctx.end_pass().textures_delta.clear();
        }
    }
}

#[cfg(test)]
mod lamp_tests {
    use super::*;

    const ONE: &str = "player::board::lamp_tests::lamp_labels_fit_at_this_text_size";

    /// P54.32: a lamp key's words sit inside its box at every text size and window scale, whole or not at all. The
    /// text size is global (and other tests measure text at 100), so each size runs in a process of its own.
    #[test]
    fn lamp_labels_fit_their_keys_at_every_text_size() {
        let exe = std::env::current_exe().unwrap();
        for pct in qrs_ui::text::TEXT_SIZES {
            let out = std::process::Command::new(&exe)
                .args(["--ignored", "--exact", ONE, "--test-threads", "1"])
                .env("QRS_LAMP_TEXT_SIZE", pct.to_string())
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success() && said.contains("1 passed"),
                "{pct}%: {said}"
            );
        }
    }

    #[test]
    #[ignore = "run by lamp_labels_fit_their_keys_at_every_text_size, one process per text size"]
    fn lamp_labels_fit_at_this_text_size() {
        let pct: u32 = std::env::var("QRS_LAMP_TEXT_SIZE").unwrap().parse().unwrap();
        qrs_ui::text::set_text_size(pct);
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let layer = egui::LayerId::background();
        // (the window scales the app runs at: 980x574 to 4K)
        for scale in [0.7f32, 0.94, 1.0, 1.14, 1.32, 2.2] {
            qrs_ui::units::set_scale(scale as f64);
            ctx.set_pixels_per_point(scale);
            // (the tile's row from a narrow column to a wide one, then the other lamp keys at their widths)
            let mut keys: Vec<(f32, Vec<&str>)> = (150..=700)
                .step_by(10)
                .map(|row| (follow_w(&ctx, px(row as f32)), vec!["FOLLOW"]))
                .collect();
            keys.push((lamp_need(&ctx, "DRY").max(px(62.0)), vec!["DRY"]));
            keys.push((
                lamp_need(&ctx, "FOLLOW SONG").max(px(122.0)),
                vec!["FOLLOW SONG", "FOLLOW"],
            ));
            keys.push((px(30.0), vec!["FOLLOW"]));
            for (w, labels) in keys {
                for on in [false, true] {
                    ctx.begin_pass(egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 400.0))),
                        ..Default::default()
                    });
                    let r = Rect::from_min_size(pos2(40.0, 40.0), vec2(w, px(30.0)));
                    lamp_key(&ctx.layer_painter(layer), r, &labels, on, false);
                    let words: Vec<(String, Rect)> = ctx.graphics(|g| {
                        g.get(layer)
                            .map(|l| {
                                l.all_entries()
                                    .filter_map(|c| match &c.shape {
                                        egui::Shape::Text(t) => {
                                            Some((t.galley.job.text.clone(), t.visual_bounding_rect()))
                                        }
                                        _ => None,
                                    })
                                    .collect()
                            })
                            .unwrap_or_default()
                    });
                    ctx.end_pass().textures_delta.clear();
                    for (s, b) in &words {
                        let at = format!("{pct}% scale {scale} key {w:.1}: {s:?} {b:?} in {r:?}");
                        assert!(
                            labels.contains(&s.as_str()),
                            "{at}: not one of the key's labels (cut?)"
                        );
                        assert!(!s.contains('\u{2026}'), "{at}");
                        assert!(
                            b.min.x >= r.min.x && b.max.x <= r.max.x - px(4.0),
                            "{at}: out of its box"
                        );
                    }
                    // (the tile's key says FOLLOW whenever the row has a usual width; a narrow key shows the lamp)
                    if labels == ["FOLLOW"] && w >= lamp_need(&ctx, "FOLLOW") {
                        assert_eq!(
                            words.len(),
                            1,
                            "{pct}% scale {scale}: FOLLOW missing from a {w:.1} key"
                        );
                    }
                    if w <= px(30.0) {
                        assert!(
                            words.is_empty(),
                            "{pct}% scale {scale}: a 30-point key has no room for words"
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod pill_tests {
    use super::*;

    #[test]
    fn a_phrase_loses_whole_words() {
        assert_eq!(
            word_prefixes("real amp, captured"),
            ["real amp, captured", "real amp"]
        );
        assert_eq!(
            word_prefixes("Acoustic simulator"),
            ["Acoustic simulator", "Acoustic"]
        );
        assert!(word_prefixes("").is_empty());
    }

    #[test]
    fn yours_is_never_cut() {
        let ctx = egui::Context::default();
        text::install(&ctx);
        ctx.begin_pass(Default::default());
        let tones: Vec<String> = ["INTRO", "CLEAN", "MELODY", "LEAD"].map(String::from).into();
        let m = px(16.0);
        let whole: f32 = tones
            .iter()
            .map(String::as_str)
            .chain(["ALWAYS YOURS"])
            .map(|l| text::width(&ctx, l, pill_style(9.0)) + m)
            .sum();
        assert_eq!(
            yours_label(&ctx, &tones, whole + 1.0, 9.0, m, true),
            "ALWAYS YOURS"
        );
        assert_eq!(yours_label(&ctx, &tones, whole - 1.0, 9.0, m, true), "YOURS");
        assert_eq!(yours_label(&ctx, &tones, whole + 1.0, 9.0, m, false), "YOURS");
        ctx.end_pass().textures_delta.clear();
    }

    #[test]
    fn short_pills_keep_their_room_and_the_longest_give_it_up() {
        // room to spare: all grown alike
        assert_eq!(pill_widths(&[10.0, 30.0], 80.0), [20.0, 60.0]);
        // ACOUSTIC CLEAN YOURS in too little room: CLEAN and YOURS whole, ACOUSTIC takes what's left
        let w = pill_widths(&[60.0, 40.0, 42.0], 130.0);
        assert_eq!(&w[1..], [40.0, 42.0]);
        assert!((w[0] - 48.0).abs() < 1e-4);
        // nothing fits: all one width
        let w = pill_widths(&[60.0, 40.0, 42.0], 90.0);
        assert!(w.iter().all(|x| (x - 30.0).abs() < 1e-4));
        assert!((pill_widths(&[50.0, 50.0, 10.0], 70.0).iter().sum::<f32>() - 70.0).abs() < 1e-4);
    }

    /// ‹ › swaps a unit's model mid-frame, so the face is drawn as the board now is with a layout made from the block
    /// at the frame's start: a 4-knob pedal's layout drawing a 2-knob one indexed past its knobs and crashed (owner,
    /// 2026-12-17: the Xotic EP Booster, ‹ then ›). Every model drawn with the layout of every other of its kind.
    #[test]
    fn a_face_swapped_mid_frame_draws_with_its_own_layout() {
        use qrs_audio::board::catalog::MODELS;
        let ctx = egui::Context::default();
        qrs_ui::text::install(&ctx);
        let r = Rect::from_min_size(pos2(10.0, 10.0), vec2(380.0, 190.0));
        let mut stale = 0;
        for (i, a) in MODELS.iter().enumerate() {
            let blk = Block::new(i);
            let l = faces::layout(&blk, r, Detail::Full);
            for (j, b) in MODELS.iter().enumerate() {
                if j == i || b.kind != a.kind {
                    continue;
                }
                let shown = Block::new(j);
                let n = shown.def().knobs.len();
                let idx = l.knobs.iter().map(|k| k.0).chain(l.extra.iter().map(|k| k.0));
                let idx = idx
                    .chain(l.faders.iter().map(|k| k.0))
                    .chain(l.choices.iter().map(|k| k.0));
                if idx.into_iter().any(|k| k >= n) {
                    stale += 1;
                }
                let ls = shown_layout(&blk, &shown, l.clone(), r, Detail::Full);
                ctx.begin_pass(Default::default());
                let p = ctx.layer_painter(egui::LayerId::background());
                faces::draw(&p, r, &shown, &ls, Detail::Full, Hot::default());
                ctx.end_pass().textures_delta.clear();
            }
        }
        assert!(
            stale > 0,
            "no pair of models would have drawn with knobs past the end"
        );
    }
}
