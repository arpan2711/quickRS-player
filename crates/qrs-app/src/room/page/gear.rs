//! All your gear (P63.6): our own, on four shelves as people look for it, each on its small wall with what it does in a few
//! words, and the picked one beside it with what can be done. Open for a look, for a piece to put in, or for another in a
//! piece's place: then each can be heard there before it's chosen (`Rack::hear_piece`). Captures are apart (PLAN.md 15): a
//! tab of their own for somebody who has some, one quiet row at the end for somebody who hasn't.

use eframe::egui::{Align2, CursorIcon, Event, Key as K, Pos2, Rect, Sense, WidgetType, pos2, vec2};
use qrs_audio::board::{
    Block, Board, Kind as Of, MAX_BLOCKS, MODELS, ModelDef, catalog, gate_slot, loudness, presets,
};
use qrs_ui::icons::{self, Icon};
use qrs_ui::text;
use qrs_ui::tip::Tip;

use super::look::{self, Type, px};
use super::parts::{self, Key, Mark, St};
use super::places::PlaceKind;
use super::{Ask, Cx, Page, Picked, View, Want, bench, name, piece};
use crate::captures::{self, Kind as CKind};
use crate::pedalboard as pb;
use crate::pedalfaces::{Detail, Hot};
use crate::player::board::captures::{Dialog, Room, has_cab, heard_asset};
use crate::player::board::change::To;
use crate::player::gearinfo;
use crate::room::backdrop::{self, Kind, Place};
use crate::room::catalogue::{self, SHELVES};
use crate::room::{RoomView, rigs, stand};
use crate::state::AppState;
use crate::textfield::{Edit, Field};

/// Which of ours are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Shelf {
    #[default]
    All,
    /// One of `SHELVES`.
    Of(usize),
    Starred,
}

/// Where a piece goes when it's put in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Into {
    /// Where it belongs: an amp or a cab in the other's place, a pedal before the amp, an effect after the cab.
    Belongs,
    /// Before this one (None: at the end).
    Before(Option<u32>),
    /// In this one's place.
    Place(u32),
    /// In a rig of its own.
    NewRig,
}

/// A heading and the cards under it.
type Found = (&'static str, Vec<usize>);

/// What the gear page shows, from when it's opened until it's left.
#[derive(Default)]
pub struct Gear {
    /// "Your captures" is what's shown, or the page that gets the first ones.
    pub theirs: bool,
    pub shelf: Shelf,
    pub query: String,
    field: Field,
    /// What's typed goes in its search.
    pub finding: bool,
    /// The picked one of ours.
    pub sel: Option<usize>,
    scroll: f32,
    /// Bring the picked one into view.
    follow: bool,
    /// Where the cards are laid out, before they're scrolled; what they're seen through; how tall they are in all.
    cards: Vec<(usize, Rect)>,
    area: Option<Rect>,
    tall: f32,
    found: Vec<Found>,
    /// What `found` was made from.
    made: Option<(String, Shelf, bool, u64)>,
    /// The rigs the picked one is in.
    rigs: Option<(usize, u64, String)>,
    pub lib: Option<Dialog>,
}

impl Gear {
    pub fn find(&mut self) {
        self.finding = true;
        self.field = Field::default();
        self.field.select_all(&self.query);
    }

    /// Letters go in one of its boxes.
    pub fn typing(&self) -> bool {
        self.finding || (self.theirs && self.lib.as_ref().is_some_and(Dialog::typing))
    }

    /// Its last row is in view.
    #[cfg(any(test, feature = "shots"))]
    pub fn show_foot(&mut self) {
        (self.scroll, self.follow) = (f32::MAX, false);
    }

    fn pick(&mut self, m: usize) {
        self.sel = Some(m);
        self.follow = true;
    }

    fn all(&self) -> impl Iterator<Item = usize> + '_ {
        self.found.iter().flat_map(|g| g.1.iter().copied())
    }

    /// What's found, made again when something it's made from changed; something is always picked.
    fn make(&mut self, st: &AppState) {
        let bass = st.instrument().is_bass();
        let now = (
            self.query.trim().to_lowercase(),
            self.shelf,
            bass,
            st.userdata.version,
        );
        if self.made.as_ref() == Some(&now) {
            return;
        }
        let stars = stars(st);
        // (these words are for what isn't ours: `nothing` says where that is)
        let mut found = if not_ours(&now.0) {
            Vec::new()
        } else {
            catalogue::ours(bass, &now.0)
        };
        for g in &mut found {
            g.2.retain(|m| match self.shelf {
                Shelf::All => true,
                Shelf::Of(s) => s == g.0,
                Shelf::Starred => stars.iter().any(|s| s == MODELS[*m].id),
            });
        }
        self.found = found
            .into_iter()
            .filter(|g| !g.2.is_empty())
            .map(|g| (g.1, g.2))
            .collect();
        self.made = Some(now);
        if !self.sel.is_some_and(|s| self.all().any(|m| m == s)) {
            let first = self.all().next();
            self.sel = first;
        }
    }
}

// -- stars ----------------------------------------------------------------------------------------------------------------

/// The starred pieces, by their models' ids (userdata.json `gear_stars`).
fn stars(st: &AppState) -> Vec<String> {
    let a = st.userdata.other.get("gear_stars").and_then(|v| v.as_array());
    a.into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(String::from))
        .collect()
}

pub(super) fn set_star(st: &mut AppState, id: &str, on: bool) {
    let mut v = stars(st);
    v.retain(|s| s != id);
    if on {
        v.push(id.to_string());
    }
    st.userdata
        .other
        .insert("gear_stars".into(), serde_json::json!(v));
    st.userdata.save();
}

// -- opened, and left -----------------------------------------------------------------------------------------------------

fn kind_of(b: &Block) -> CKind {
    match b.def().kind {
        Of::Amp => CKind::Nam,
        Of::Cab => CKind::Ir,
        _ => CKind::Pedal,
    }
}

/// The view is another now: the gear is shown from what it's open for.
pub(super) fn opened(page: &mut Page, room: &mut RoomView, st: &AppState, v: View) {
    page.gear = Gear {
        follow: true,
        ..Gear::default()
    };
    let g = &mut page.gear;
    match v {
        View::Gear(Want::Add { kind: Some(k), .. }) => {
            g.shelf = Shelf::Of(match k {
                PlaceKind::Amp => 0,
                PlaceKind::Pedal => 1,
                PlaceKind::Cab => 2,
                PlaceKind::Effect => 3,
            });
        }
        View::Gear(Want::Change(uid)) => {
            let b = room.rack.board_now(st);
            let Some(x) = b.index_of(uid).map(|i| b.blocks[i]) else {
                return;
            };
            if x.def().file {
                g.theirs = true;
                g.lib = Some(Dialog::new(kind_of(&x), Some(uid)).at((x.asset != 0).then_some(x.asset), ""));
            } else {
                g.shelf = catalogue::shelf_of(x.def().id).map_or(Shelf::All, Shelf::Of);
                g.sel = Some(x.model);
            }
        }
        // (a rig with its amp in: what's added is nearly always a pedal)
        View::Gear(Want::Add { kind: None, .. }) if room.rack.board_now(st).first(Of::Amp).is_some() => {
            g.shelf = Shelf::Of(1);
        }
        _ => {}
    }
}

/// Where its way back goes.
pub(super) fn back(w: Want) -> View {
    match w {
        Want::Change(u) => View::Piece(u),
        _ => View::Rig,
    }
}

/// The side with the captures, on the kind of what's changed.
fn turn(page: &mut Page, want: Want, theirs: bool) {
    page.gear.theirs = theirs;
    page.gear.finding = false;
    if theirs && page.gear.lib.is_none() {
        let at = match want {
            Want::Change(u) => page.heard.index_of(u).map(|i| page.heard.blocks[i]),
            _ => None,
        };
        let kind = match (at, page.gear.shelf) {
            (Some(b), _) => kind_of(&b),
            (_, Shelf::Of(1)) => CKind::Pedal,
            (_, Shelf::Of(2)) => CKind::Ir,
            _ => CKind::Nam,
        };
        page.gear.lib = Some(Dialog::new(kind, at.map(|b| b.uid)));
    }
}

// -- where a piece goes ---------------------------------------------------------------------------------------------------

/// What `to` is.
fn def_of(to: To) -> Option<&'static ModelDef> {
    match to {
        To::Model(m) => MODELS.get(m),
        To::Capture(a) => {
            let kind = captures::with(|l| l.get(a).map(|i| i.kind))?;
            catalog::find(kind.model()).map(|m| &MODELS[m])
        }
    }
}

fn name_of(to: To) -> String {
    match to {
        To::Model(m) => MODELS[m].name.to_string(),
        To::Capture(a) => captures::name_of(a).unwrap_or_default(),
    }
}

fn is(b: &Block, to: To) -> bool {
    match to {
        To::Model(m) => b.model == m,
        To::Capture(a) => b.def().file && b.asset == a,
    }
}

/// An amp goes in an amp's place, a cab in a cab's, and a pedal or an effect in either's.
fn fits(b: &Block, to: To) -> bool {
    let class = |d: &ModelDef| match d.kind {
        Of::Amp => 0,
        Of::Cab => 1,
        _ => 2,
    };
    def_of(to).is_some_and(|d| class(d) == class(b.def()))
}

/// The order pieces are used in, from the guitar.
fn rank(d: &ModelDef) -> usize {
    match d.kind {
        _ if d.id == "pedal_nam" => 3,
        Of::Filter if d.id != "acoustic" => 0,
        Of::Dynamics => 1,
        _ if d.id == "octaver" => 1,
        Of::Fuzz => 2,
        Of::Drive | Of::Filter => 3,
        Of::Amp => 4,
        Of::Cab => 5,
        Of::Eq => 6,
        Of::Modulation => 7,
        Of::Delay => 8,
        Of::Reverb => 9,
    }
}

/// Where a new piece belongs in a rig: the one whose place it takes, or its place in the row.
fn belongs(page: &Page, b: &Board, d: &ModelDef) -> Result<u32, usize> {
    if d.id == "gate" {
        return Err(gate_slot(b));
    }
    if matches!(d.kind, Of::Amp | Of::Cab) {
        let there = |on: bool| {
            let mut all = b.blocks.iter().filter(|x| page.drawn.index_of(x.uid).is_some());
            all.find(|x| x.def().kind == d.kind && (x.on || !on))
                .map(|x| x.uid)
        };
        if let Some(u) = there(true).or(there(false)) {
            return Ok(u);
        }
    }
    // (after the last that comes before it: a row somebody has put in their own order keeps it)
    let mine = rank(d);
    let last = b
        .blocks
        .iter()
        .rposition(|x| x.def().id != "gate" && rank(x.def()) <= mine);
    Err(last.map_or(0, |i| i + 1))
}

/// A piece of its own for a rig that's begun with it.
fn fresh(to: To, bass: bool) -> Option<Block> {
    let d = def_of(to)?;
    let mut b = Block::of(d.id)?;
    match to {
        To::Capture(a) => {
            b.set_asset(a);
        }
        To::Model(_) if bass => b = b.for_bass(),
        To::Model(_) => {}
    }
    Some(b)
}

/// A rig round one piece, plain enough to hear it by: a clean amp, a speaker and a little room.
fn round(x: Block, bass: bool) -> Board {
    let of = |id: &str| Block::of(id).into_iter();
    let kind = x.def().kind;
    let clean = if bass { "amp_bass_ss" } else { "amp_clean" };
    let amp = if kind == Of::Amp { x.def().id } else { clean };
    let whole = kind == Of::Amp && x.def().file && has_cab(x.asset) == Some(true);
    let mut v: Vec<Block> = Vec::new();
    let after = matches!(kind, Of::Eq | Of::Modulation | Of::Delay | Of::Reverb);
    if !after && !matches!(kind, Of::Amp | Of::Cab) {
        v.push(x);
    }
    v.extend(if kind == Of::Amp {
        vec![x]
    } else {
        of(amp).collect()
    });
    if kind == Of::Cab {
        v.push(x);
    } else if !whole {
        v.extend(of(loudness::home_cab(amp)));
    }
    if after {
        v.push(x);
    }
    if kind != Of::Reverb {
        v.extend(of("room").map(|b| b.with("mix", 10.0)));
    }
    Board::new(v)
}

impl Page {
    /// Put `to` in the rig, or in one of its own: one undo step, said, and the page goes where it is now.
    pub(super) fn put_in(&mut self, room: &mut RoomView, st: &mut AppState, to: To, into: Into) {
        self.hear_mine(room, st);
        let Some(d) = def_of(to) else { return };
        let n = name_of(to);
        let board = room.rack.board_now(st);
        let place = |b: &Board, u: u32| b.index_of(u).map(|i| b.blocks[i]);
        let at = match into {
            Into::Place(u) => Ok(u),
            Into::Belongs => belongs(self, &board, d),
            // (a rig plays one amp and one speaker: a second one put in beside the first would silence it, unsaid)
            Into::Before(_)
                if matches!(d.kind, Of::Amp | Of::Cab)
                    && let Ok(u) = belongs(self, &board, d) =>
            {
                Ok(u)
            }
            Into::Before(u) => Err(u.and_then(|u| board.index_of(u)).unwrap_or(board.blocks.len())),
            Into::NewRig => return self.rig_round(room, st, to, &n),
        };
        match at {
            Ok(u) => {
                // (the one that's been heard there is the one that's put in)
                let was = room.rack.hearing().map(|h| h.1).or(place(&board, u));
                room.rack.hear_piece(st, u, to);
                if room.rack.hear_keep(st) {
                    self.say(format!(
                        "{n} is in, in place of {}",
                        was.map(|b| name(&b)).unwrap_or_default()
                    ));
                }
                match into {
                    Into::Place(_) => self.show(room, st, View::Piece(u)),
                    _ => {
                        self.show(room, st, View::Rig);
                        self.sel = Some(u);
                    }
                }
            }
            Err(i) => {
                if board.blocks.len() >= MAX_BLOCKS {
                    self.say(format!(
                        "The rig is full: {MAX_BLOCKS} pieces at most. Take one out first"
                    ));
                    return;
                }
                let steps = room.rack.hist_len();
                match to {
                    To::Model(m) => room.rack.add_block(st, i, m),
                    To::Capture(a) => room.rack.add_capture(st, i, a),
                }
                room.rack.said.clear();
                let now = room.rack.board_now(st);
                let uid = now
                    .blocks
                    .iter()
                    .map(|b| b.uid)
                    .find(|u| board.index_of(*u).is_none());
                let mut said = format!("{n} is in");
                // (an amp of ours in a rig with no speaker brings its own, in the same step: an amp alone is a buzz)
                let bare = !now.blocks.iter().any(|b| b.def().kind == Of::Cab);
                if d.kind == Of::Amp
                    && !d.file
                    && bare
                    && let Some(m) = catalog::find(loudness::home_cab(d.id))
                {
                    room.rack.add_block(st, i + 1, m);
                    room.rack.step_as_one(st, steps, board, format!("Added {n}"));
                    room.rack.said.clear();
                    said = format!("{n} is in, with the speaker it's used with: {}", MODELS[m].name);
                }
                self.show(room, st, View::Rig);
                self.sel = uid;
                self.say(said);
            }
        }
    }

    /// "Start a new rig with it": the one on the page is kept as any that's left, and what's put on plays at once.
    fn rig_round(&mut self, room: &mut RoomView, st: &mut AppState, to: To, n: &str) {
        let bass = st.instrument().is_bass();
        let (Some(x), Some(as_loud)) = (
            fresh(to, bass),
            Picked::ready(if bass { "Bass" } else { "Clean" }),
        ) else {
            return;
        };
        self.put_on(room, st, Picked::empty());
        let empty = room.rack.board_now(st);
        let steps = room.rack.hist_len();
        let mut b = round(x, bass);
        b.level_db = as_loud.board.level_db;
        // (as loud as a ready-made one: it takes that one's level, then goes on from it as any change does)
        let start = as_loud.board;
        pb::set_my_level_app(&mut st.config, Some(start.level_db));
        room.rack.board_edit(st, |x| *x = start);
        let label = format!("A rig with {n}");
        room.rack.rig_step(st, b, &label);
        room.rack.step_as_one(st, steps, empty, label);
        self.show(room, st, View::Rig);
        self.sel = Some(x.uid);
        self.say(format!("A new rig with {n} in it. Save keeps it"));
    }

    /// Hear `to` in the place of `uid`, before it's chosen.
    pub(super) fn hear_in_place(&mut self, room: &mut RoomView, st: &mut AppState, uid: u32, to: To) {
        self.hear_mine(room, st);
        room.rack.hear_piece(st, uid, to);
        self.sel = Some(uid);
    }

    /// Files of theirs, picked from the empty-handed row: from then on they've a tab of their own.
    pub(super) fn add_files(&mut self, want: Want) {
        let picked = crate::dialogs::pick_capture_files();
        if picked.is_empty() {
            return;
        }
        let rep = captures::add_files(&picked, None);
        self.say(rep.words());
        if let Some(it) = rep.added.first() {
            turn(self, want, true);
            self.gear.lib = Some(Dialog::new(it.kind, None).at(Some(it.id), ""));
        }
    }
}

// -- the keys and the wheel -------------------------------------------------------------------------------------------------

/// A box of the gear's that's being typed in takes the event: true, it did.
pub(super) fn typed(page: &mut Page, st: &AppState, ev: &Event) -> bool {
    let g = &mut page.gear;
    if g.theirs {
        return g
            .lib
            .as_mut()
            .is_some_and(|d| d.typing() && d.room_event(&st.ctx, ev));
    }
    if !g.finding {
        return false;
    }
    match g.field.event(&st.ctx, &mut g.query, ev, 40) {
        Some(Edit::Changed) => {
            (g.scroll, g.sel) = (0.0, None);
            true
        }
        Some(_) => true,
        None => match ev {
            Event::Key {
                key: K::Escape,
                pressed: true,
                ..
            } => {
                g.finding = false;
                g.query.clear();
                g.follow = true;
                true
            }
            Event::Key {
                key: K::Enter,
                pressed: true,
                ..
            } => {
                g.finding = false;
                true
            }
            Event::Key {
                key: K::ArrowUp | K::ArrowDown | K::PageUp | K::PageDown,
                ..
            } => false,
            Event::Key { modifiers, .. } => !modifiers.command,
            Event::Text(_) => true,
            _ => false,
        },
    }
}

/// The arrows go from one to the next (and it's heard at once in the place that's being changed), Enter puts it in.
pub(super) fn key(page: &mut Page, st: &AppState, want: Want, ev: &Event) -> Option<Option<Ask>> {
    let Event::Key {
        key,
        pressed: true,
        modifiers,
        ..
    } = ev
    else {
        return None;
    };
    if modifiers.any() {
        return None;
    }
    let was = picked(page);
    if *key == K::Enter {
        let to = was?;
        return Some(main_of(page, want, to).map(|m| m.1));
    }
    if page.gear.theirs {
        let used = page.gear.lib.as_mut()?.room_event(&st.ctx, ev);
        let now = picked(page);
        return used.then(|| (now != was).then(|| heard(page, want, now)).flatten());
    }
    let g = &mut page.gear;
    let all = &g.cards;
    let at = all.iter().position(|c| Some(c.0) == g.sel)?;
    let c = all[at].1;
    // (up and down: the nearest card of the next row, whatever heading it's under)
    let row = |y: f32| {
        let near = |r: &Rect| (r.center().x - c.center().x).abs();
        let in_row = all.iter().filter(|x| (x.1.min.y - y).abs() < 1.0);
        in_row
            .min_by(|a, b| near(&a.1).total_cmp(&near(&b.1)))
            .map(|x| x.0)
    };
    let below = |n: f32| {
        all.iter()
            .map(|x| x.1.min.y)
            .filter(|y| *y > c.min.y + n)
            .fold(f32::INFINITY, f32::min)
    };
    let above = |n: f32| {
        all.iter()
            .map(|x| x.1.min.y)
            .filter(|y| *y < c.min.y - n)
            .fold(f32::NEG_INFINITY, f32::max)
    };
    let page_h = (g.area.map_or(0.0, |a| a.height()) - c.height()).max(1.0);
    let to = match key {
        K::ArrowLeft => all.get(at.wrapping_sub(1)).map(|x| x.0),
        K::ArrowRight => all.get(at + 1).map(|x| x.0),
        K::ArrowUp => row(above(1.0)),
        K::ArrowDown => row(below(1.0)),
        K::PageUp => row(above(page_h)).or(all.first().map(|x| x.0)),
        K::PageDown => row(below(page_h)).or(all.last().map(|x| x.0)),
        K::Home => all.first().map(|x| x.0),
        K::End => all.last().map(|x| x.0),
        _ => return None,
    };
    let Some(m) = to else { return Some(None) };
    g.pick(m);
    Some(heard(page, want, Some(To::Model(m))))
}

/// The picked one, heard in the place that's being changed (None: there's none, or it isn't for there).
fn heard(page: &Page, want: Want, to: Option<To>) -> Option<Ask> {
    let Want::Change(u) = want else { return None };
    let to = to?;
    let b = page.heard.index_of(u).map(|i| page.heard.blocks[i])?;
    (fits(&b, to) && !is(&b, to)).then_some(Ask::Hear(u, to))
}

fn picked(page: &Page) -> Option<To> {
    let g = &page.gear;
    match g.theirs {
        true => g.lib.as_ref()?.picked().map(To::Capture),
        false => g.sel.map(To::Model),
    }
}

/// Esc with nothing being typed: the way back from here.
pub(super) fn escape(page: &mut Page, st: &AppState, want: Want) -> Option<Ask> {
    let g = &mut page.gear;
    if g.theirs {
        let ev = Event::Key {
            key: K::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        if g.lib.as_mut().is_some_and(|d| d.room_event(&st.ctx, &ev)) {
            return None;
        }
        if !super::any_captures() {
            g.theirs = false;
            return None;
        }
    } else if !g.query.is_empty() {
        g.query.clear();
        g.follow = true;
        return None;
    }
    Some(Ask::View(back(want)))
}

pub(super) fn wheel(page: &mut Page, at: Pos2, notches: f32) {
    let g = &mut page.gear;
    match &mut g.lib {
        Some(d) if g.theirs => d.wheel(at, notches),
        _ if g.area.is_some_and(|a| a.contains(at)) => g.scroll -= notches * px(70.0),
        _ => {}
    }
}

// -- the page -----------------------------------------------------------------------------------------------------------------

/// Everything you can put in a rig, in `r`.
pub(super) fn draw(page: &mut Page, cx: &mut Cx, r: Rect, want: Want) -> Option<Ask> {
    // (the rig stays in sight where there's room: what's put in is seen in it)
    let (chain, r) = if cx.narrow {
        (None, r)
    } else {
        // (in a low window the gear has the room: under the rig its list was two lines high)
        let (a, b) = piece::cut(cx, r);
        if b.height() < px(380.0) * look::text_room().max(1.0) {
            (None, r)
        } else {
            (Some(a), b)
        }
    };
    let of = if let Want::Change(u) = want { u } else { 0 };
    let ask = chain.and_then(|c| piece::small(page, cx, c, of));
    parts::panel(&cx.p, r);
    let k = parts::key_h();
    let head = Rect::from_min_size(r.min, vec2(r.width(), k + cx.n(14.0, 20.0)));
    let ask = ask.or(heading(page, cx, head, want));
    let m = cx.n(10.0, 14.0);
    let body = Rect::from_min_max(pos2(r.min.x + m, head.max.y), r.max - vec2(m, m));
    ask.or(if page.gear.theirs {
        theirs(page, cx, body, want)
    } else {
        ours(page, cx, body, want)
    })
}

fn a_piece(k: Option<PlaceKind>) -> &'static str {
    match k {
        Some(PlaceKind::Amp) => "An amp",
        Some(PlaceKind::Pedal) => "A pedal",
        Some(PlaceKind::Cab) => "A cab",
        Some(PlaceKind::Effect) => "An effect",
        None => "A piece",
    }
}

/// The way back, what the page is open for, and the two sides for somebody who has both.
fn heading(page: &mut Page, cx: &mut Cx, r: Rect, want: Want) -> Option<Ask> {
    let ctx = cx.ctx().clone();
    let h = parts::key_h();
    let y = r.center().y;
    let any = super::any_captures();
    let first = page.gear.theirs && !any;
    let mark = Mark::Icon(Icon::Left);
    let (to, says) = match back(want) {
        _ if first => ("All your gear", "Back to all your gear"),
        View::Piece(_) => ("Back", "Back to the piece you had"),
        _ => ("Whole rig", "Back to the whole rig"),
    };
    let kr = Rect::from_min_size(
        pos2(r.min.x + cx.n(10.0, 14.0), y - 0.5 * h),
        vec2(parts::key_w(&ctx, to, mark), h),
    );
    let resp = page.key(cx, kr, "gear-back", to, mark, Key::Main, None, says);
    cx.tip(&resp, false, || Tip::new(says).keys("Esc"));
    let mut ask = None;
    if resp.clicked() {
        if first {
            page.gear.theirs = false;
        } else {
            ask = Some(Ask::View(back(want)));
        }
    }
    let mut right = r.max.x - cx.n(10.0, 14.0);
    if any {
        let words = ["quickRS gear", "Your captures"];
        let st = Type::Key.style(look::TEXT);
        let w = words
            .iter()
            .map(|w| text::width(&ctx, w, st) + px(26.0))
            .sum::<f32>();
        let tr = Rect::from_min_size(pos2(right - w, y - 0.5 * h), vec2(w, h));
        let on = usize::from(page.gear.theirs);
        let mut sts = [St::default(); 2];
        for (i, b) in parts::tab_rects(&ctx, tr, &words).into_iter().enumerate() {
            let resp = page.control(
                cx.ui,
                b,
                ("gear-side", i),
                words[i],
                Sense::click(),
                (WidgetType::RadioButton, Some(on == i)),
            );
            sts[i] = St::of(&resp);
            if resp.clicked() {
                turn(page, want, i == 1);
            }
        }
        parts::tabs(&cx.p, tr, &words, on, |i| sts[i]);
        right = tr.min.x - px(12.0);
    }
    let at = |u: u32| page.drawn.index_of(u).map(|i| name(&page.drawn.blocks[i]));
    let hearing = cx.room.rack.hearing();
    let (what, more) = match want {
        _ if first => (crate::player::board::captures::MORE.to_string(), String::new()),
        Want::Look => ("All your gear".into(), String::new()),
        Want::Add { before, kind } => match before.and_then(at) {
            Some(n) => (format!("{} to go in before {n}", a_piece(kind)), String::new()),
            None => (format!("{} to put in", a_piece(kind)), String::new()),
        },
        Want::Change(u) => match hearing {
            Some((_, was)) => (
                format!("You're hearing {}", at(u).unwrap_or_default()),
                format!("in place of {}", name(&was)),
            ),
            None => (
                format!("In place of {}", at(u).unwrap_or_default()),
                String::new(),
            ),
        },
    };
    let x = kr.max.x + px(12.0);
    let st = Type::Head.style(look::TEXT);
    let small = Type::Key.style(look::CAPTION);
    let end = text::draw(
        &cx.p,
        &text::fit_tipped(&ctx, &what, st, right - x),
        pos2(x, y),
        Align2::LEFT_CENTER,
        st,
        None,
    )
    .max
    .x;
    let x = end + px(10.0);
    if !more.is_empty() && x + text::width(&ctx, &more, small) <= right {
        text::draw(&cx.p, &more, pos2(x, y), Align2::LEFT_CENTER, small, None);
    }
    ask
}

/// How wide the side card is.
fn side_w(cx: &Cx) -> f32 {
    // (with bigger words in a window that isn't wide, no wider than the cards beside it can spare: their names were cut)
    let big = look::text_room().clamp(1.0, 1.2);
    let close = big > 1.05 && cx.ctx().content_rect().width() < px(1500.0);
    cx.n(214.0, if close { 250.0 } else { 300.0 }) * big
}

fn ours(page: &mut Page, cx: &mut Cx, r: Rect, want: Want) -> Option<Ask> {
    page.gear.make(cx.st);
    let ctx = cx.ctx().clone();
    let k = look::text_room().max(1.0);
    let gap = cx.n(10.0, 12.0);
    let side = Rect::from_min_max(pos2(r.max.x - side_w(cx), r.min.y), r.max);
    let left = Rect::from_min_max(r.min, pos2(side.min.x - gap, r.max.y));
    let h = parts::key_h();
    let row = Rect::from_min_size(left.min, vec2(left.width(), h));
    // the search, and the shelves: beside it in a narrow window, else down the left
    let star = "\u{2605}";
    let mut grid = Rect::from_min_max(pos2(left.min.x, row.max.y + px(9.0)), left.max);
    if cx.narrow {
        let words: Vec<&str> = ["All"].into_iter().chain(SHELVES).chain([star]).collect();
        let st = Type::Key.style(look::TEXT);
        let w = words
            .iter()
            .map(|w| text::width(&ctx, w, st) + px(if k > 1.1 { 10.0 } else { 16.0 }))
            .sum::<f32>();
        let tr = Rect::from_min_size(pos2(row.max.x - w, row.min.y), vec2(w, h));
        let on = SHELF_ORDER
            .iter()
            .position(|s| *s == page.gear.shelf)
            .unwrap_or(0);
        let mut sts = [St::default(); 6];
        for (i, b) in parts::tab_rects(&ctx, tr, &words).into_iter().enumerate() {
            let said = if words[i] == star { "Starred" } else { words[i] };
            let resp = page.control(
                cx.ui,
                b,
                ("gear-shelf", i),
                said,
                Sense::click(),
                (WidgetType::RadioButton, Some(on == i)),
            );
            sts[i] = St::of(&resp);
            if resp.clicked() {
                to_shelf(page, SHELF_ORDER[i]);
            }
        }
        parts::tabs(&cx.p, tr, &words, on, |i| sts[i]);
        find(
            page,
            cx,
            Rect::from_min_max(row.min, pos2(tr.min.x - px(8.0), row.max.y)),
        );
    } else {
        find(page, cx, row);
        let w = px(138.0) * k;
        shelves(page, cx, Rect::from_min_size(grid.min, vec2(w, grid.height())));
        grid.min.x += w + px(10.0);
    }
    let ask = cards(page, cx, grid, want);
    ask.or(beside(page, cx, side, want))
}

const SHELF_ORDER: [Shelf; 6] = [
    Shelf::All,
    Shelf::Of(0),
    Shelf::Of(1),
    Shelf::Of(2),
    Shelf::Of(3),
    Shelf::Starred,
];

fn to_shelf(page: &mut Page, s: Shelf) {
    (page.gear.shelf, page.gear.scroll) = (s, 0.0);
    page.gear.sel = None;
}

/// The shelves down the left, with how many are on each.
fn shelves(page: &mut Page, cx: &mut Cx, r: Rect) {
    let h = px(33.0) * look::text_room().max(1.0);
    let stars = stars(cx.st);
    for (i, s) in SHELF_ORDER.into_iter().enumerate() {
        let (words, n) = match s {
            Shelf::All => ("Everything", MODELS.iter().filter(|m| !m.file).count()),
            Shelf::Of(k) => (
                SHELVES[k],
                MODELS
                    .iter()
                    .filter(|m| catalogue::shelf_of(m.id) == Some(k))
                    .count(),
            ),
            Shelf::Starred => ("Starred", stars.len()),
        };
        let c = Rect::from_min_size(
            pos2(r.min.x, r.min.y + (h + px(2.0)) * i as f32),
            vec2(r.width(), h),
        );
        let on = page.gear.shelf == s;
        let resp = page.control(
            cx.ui,
            c,
            ("gear-shelf", i),
            words,
            Sense::click(),
            (WidgetType::RadioButton, Some(on)),
        );
        parts::row(&cx.p, c, St::of(&resp).on(on));
        let ink = if on { look::TEXT } else { look::TEXT_2 };
        let y = c.center().y;
        text::draw(
            &cx.p,
            words,
            pos2(c.min.x + px(11.0), y),
            Align2::LEFT_CENTER,
            Type::Key.style(ink),
            None,
        );
        let at = pos2(c.max.x - px(11.0), y);
        text::draw(
            &cx.p,
            &n.to_string(),
            at,
            Align2::RIGHT_CENTER,
            Type::Scale.style(look::CAPTION),
            None,
        );
        if resp.clicked() {
            to_shelf(page, s);
        }
    }
}

fn find(page: &mut Page, cx: &mut Cx, r: Rect) {
    let ctx = cx.ctx().clone();
    let said = "Find gear: a name, a player, a song";
    let resp = page.control(
        cx.ui,
        r,
        "gear-find",
        said,
        Sense::click(),
        (WidgetType::TextEdit, None),
    );
    cx.tip(&resp, false, || {
        Tip::new("A name, a sound (\u{201c}fuzz\u{201d}), who played one, or a song").keys("Ctrl F")
    });
    if resp.hovered() {
        ctx.set_cursor_icon(CursorIcon::Text);
    }
    if resp.clicked() {
        page.gear.find();
    } else if ctx.input(|i| i.pointer.any_pressed()) && !resp.contains_pointer() {
        page.gear.finding = false;
    }
    let g = &page.gear;
    let (typing, empty) = (g.finding, g.query.is_empty());
    let st = St {
        focus: typing || resp.has_focus(),
        ..St::of(&resp)
    };
    let hint = if cx.narrow { "Find gear" } else { said };
    let at = parts::field(
        &cx.p,
        r,
        Some(Icon::Search),
        (empty && !typing).then_some(hint),
        st,
    );
    if empty && !typing {
        return;
    }
    let style = Type::Key.style(look::TEXT);
    let mut room = at.width();
    if !empty {
        let c = Rect::from_center_size(pos2(r.max.x - px(16.0), r.center().y), vec2(px(26.0), px(26.0)));
        let resp = page.control(
            cx.ui,
            c,
            "gear-find-clear",
            "Clear what's typed",
            Sense::click(),
            (WidgetType::Button, None),
        );
        let ink = if resp.hovered() { look::TEXT } else { look::CAPTION };
        icons::icon(&cx.p, Icon::X, c.center(), px(10.0), ink);
        if resp.clicked() {
            page.gear.query.clear();
            page.gear.follow = true;
        }
        room -= px(24.0);
    }
    let g = &page.gear;
    if typing {
        g.field
            .paint(&cx.p, &g.query, style, at.min.x, at.center().y, 15.0, room);
    }
    text::draw(
        &cx.p,
        &g.query,
        pos2(at.min.x, at.center().y),
        Align2::LEFT_CENTER,
        style,
        Some(room),
    );
}

// -- the cards ----------------------------------------------------------------------------------------------------------------

fn cards(page: &mut Page, cx: &mut Cx, r: Rect, want: Want) -> Option<Ask> {
    let k = look::text_room().max(1.0);
    let gap = cx.n(8.0, 10.0);
    let bar = px(8.0);
    let w = r.width() - bar;
    let least = cx.n(142.0, 178.0) * k.min(1.15);
    let cols = ((w + gap) / (least + gap)).floor().max(2.0);
    let cw = (w - gap * (cols - 1.0)) / cols;
    let pic = (cw * 0.52).round();
    let size = vec2(cw, pic + px(45.0) * k);
    let head = px(27.0) * k;
    // where everything is, from the top of what's scrolled
    let mut cells = Vec::new();
    let mut heads = Vec::new();
    let mut y = 0.0;
    for (words, all) in &page.gear.found {
        heads.push((*words, y));
        y += head;
        for (i, m) in all.iter().enumerate() {
            let c = i % cols as usize;
            if i > 0 && c == 0 {
                y += size.y + gap;
            }
            cells.push((*m, Rect::from_min_size(pos2(c as f32 * (cw + gap), y), size)));
        }
        y += size.y + px(14.0);
    }
    let nothing = cells.is_empty();
    if nothing {
        y = px(118.0) * k;
    }
    // (the way to more, for somebody who has none of their own)
    let more = (captures::ON && !super::any_captures()).then_some(y);
    if more.is_some() {
        let wide = if nothing {
            w + bar + cx.n(10.0, 12.0) + side_w(cx)
        } else {
            w
        };
        y += more_words(cx.ctx(), wide).2;
    }
    let g = &mut page.gear;
    (g.tall, g.area) = (y, Some(r));
    let most = (g.tall - r.height()).max(0.0);
    if std::mem::take(&mut g.follow)
        && let Some(c) = cells.iter().find(|c| Some(c.0) == g.sel).map(|c| c.1)
    {
        let edge = head + px(4.0);
        g.scroll = g
            .scroll
            .clamp((c.max.y + edge - r.height()).min(c.min.y - edge), c.min.y - edge);
    }
    g.scroll = g.scroll.clamp(0.0, most);
    let up = g.scroll;
    g.cards = cells.clone();
    let to = vec2(r.min.x, r.min.y - up);
    crate::layoutcheck::scroll_view(cx.ctx(), r);
    let whole = cx.p.clone();
    cx.p = whole.with_clip_rect(r.intersect(whole.clip_rect()));
    let mut ask = None;
    for (words, y) in heads {
        let at = pos2(r.min.x + px(2.0), r.min.y - up + y + 0.5 * head);
        if at.y > r.min.y - head && at.y < r.max.y + head {
            parts::caps(&cx.p, &words.to_uppercase(), at, Align2::LEFT_CENTER);
        }
    }
    let starred = stars(cx.st);
    for (m, c) in cells {
        let c = c.translate(to);
        if c.intersect(r).is_positive() {
            let on = starred.iter().any(|s| s == MODELS[m].id);
            ask = card(page, cx, m, c, r, pic, on, want).or(ask);
        }
    }
    // (with no card there's none beside them either: what's said has the whole width)
    let (mut clip, mut to_x) = (r, r.min.x + w);
    if nothing {
        to_x = r.max.x + cx.n(10.0, 12.0) + side_w(cx);
        clip.max.x = to_x;
        cx.p = whole.with_clip_rect(clip.intersect(whole.clip_rect()));
        none(
            page,
            cx,
            Rect::from_min_max(r.min, pos2(to_x, r.min.y + px(110.0) * k)),
            want,
        );
    }
    if let Some(y) = more {
        let c = Rect::from_min_max(
            pos2(r.min.x, r.min.y - up + y),
            pos2(to_x, r.min.y - up + page.gear.tall),
        );
        ask = ask.or(get_more(page, cx, c, clip, want));
    }
    cx.p = whole;
    parts::soft_edges(&cx.p, r, up > 0.5, up < most - 0.5, look::PANEL);
    if most > 0.0 {
        let k = r.height() / page.gear.tall;
        let b = Rect::from_min_size(
            pos2(r.max.x - px(3.0), r.min.y + up * k),
            vec2(px(3.0), r.height() * k),
        );
        cx.p.rect_filled(b, px(1.5), look::white(0x38));
    }
    ask
}

/// Words for recordings of real gear, which aren't on these shelves.
fn not_ours(q: &str) -> bool {
    const WORDS: [&str; 11] = [
        "nam", "nams", ".nam", "ir", "irs", ".wav", "cab ir", "cab irs", "impulse", "tone3000", "capture",
    ];
    captures::ON && WORDS.contains(&q)
}

/// Nothing's found, or nothing's starred: why, and the way out.
fn none(page: &mut Page, cx: &mut Cx, r: Rect, want: Want) {
    let ctx = cx.ctx().clone();
    let q = page.gear.query.trim().to_string();
    let elsewhere = not_ours(&q.to_lowercase());
    let (a, b, key) = if elsewhere && super::any_captures() {
        (
            "Those are on a page of their own".to_string(),
            "NAM files and cab IRs, yours and ones to get.",
            "Go to them",
        )
    } else if elsewhere {
        (
            "Those are recordings of real gear".to_string(),
            "NAM files and cab IRs: add files you have, or get some here.",
            "Get some\u{2026}",
        )
    } else if q.is_empty() {
        (
            "Nothing starred yet".to_string(),
            "The star on a card keeps it here.",
            "Show everything",
        )
    } else if page.gear.shelf == Shelf::All {
        (
            format!("Nothing here for \u{201c}{q}\u{201d}"),
            "Try a sound, like fuzz or echo, or one word of a name.",
            "Show everything",
        )
    } else {
        (
            format!("Nothing here for \u{201c}{q}\u{201d}"),
            "It may be on another shelf.",
            "Look on every shelf",
        )
    };
    let c = r.center().x;
    let (n, s) = (Type::Name.style(look::TEXT), Type::Small.style(look::CAPTION));
    text::draw(
        &cx.p,
        &a,
        pos2(c, r.min.y + px(14.0)),
        Align2::CENTER_TOP,
        n,
        Some(r.width()),
    );
    let y = r.min.y + px(14.0) + text::line_height(&ctx, n) + px(3.0);
    text::draw(&cx.p, b, pos2(c, y), Align2::CENTER_TOP, s, Some(r.width()));
    let (w, h) = (parts::key_w(&ctx, key, Mark::None), parts::key_h());
    let kr = Rect::from_min_size(
        pos2(c - 0.5 * w, y + text::line_height(&ctx, s) + px(9.0)),
        vec2(w, h),
    );
    if page
        .key(cx, kr, "gear-all", key, Mark::None, Key::Main, None, "")
        .clicked()
    {
        if elsewhere {
            page.gear.query.clear();
            turn(page, want, true);
            return;
        }
        if page.gear.shelf == Shelf::All || q.is_empty() {
            page.gear.query.clear();
        }
        to_shelf(page, Shelf::All);
    }
}

/// The keys of the last row: each one's id, its words, and what it's for.
const MORE_KEYS: [(&str, &str, &str); 2] = [
    ("gear-files", "Add files", "Add files you have: .nam or .wav"),
    (
        "gear-more",
        "Get some\u{2026}",
        "Get some: more amps and pedals, and how",
    ),
];

/// What the last row says in a row `w` wide, beside its keys: the line, what it needs, and how tall the row is.
fn more_words(ctx: &eframe::egui::Context, w: f32) -> (Vec<String>, Vec<String>, f32) {
    let keys: f32 = MORE_KEYS
        .iter()
        .map(|k| parts::key_w(ctx, k.1, Mark::None) + px(8.0))
        .sum();
    let w = w - keys - px(8.0);
    let (a, b) = (Type::Key.style(look::TEXT_2), Type::Small.style(look::CAPTION));
    let one = text::wrap(
        ctx,
        "More amps and pedals: recordings of real gear, free to download",
        a,
        w,
    );
    let two = text::wrap(
        ctx,
        "NAM files and cab IRs: each plays like the one that was recorded. It needs a free TONE3000 account.",
        b,
        w,
    );
    let h = text::line_height(ctx, a) * one.len() as f32 + text::line_height(ctx, b) * two.len() as f32;
    (one, two, h + px(30.0))
}

/// The one quiet row for somebody with none of their own.
fn get_more(page: &mut Page, cx: &mut Cx, r: Rect, clip: Rect, want: Want) -> Option<Ask> {
    if !r.intersect(clip).is_positive() {
        return None;
    }
    let ctx = cx.ctx().clone();
    parts::rule(&cx.p, r.left_top(), r.right_top());
    let h = parts::key_h();
    let y = r.center().y;
    let mut x = r.max.x;
    let mut ask = None;
    for (id, words, says) in MORE_KEYS {
        let w = parts::key_w(&ctx, words, Mark::None);
        x -= w;
        let kr = Rect::from_min_size(pos2(x, y - 0.5 * h), vec2(w, h));
        x -= px(8.0);
        if !clip.intersects(kr) {
            continue;
        }
        let resp = page.key(cx, kr, id, words, Mark::None, Key::Quiet, None, says);
        cx.tip(&resp, true, || Tip::new(says));
        if resp.clicked() {
            if id == "gear-more" {
                turn(page, want, true);
            } else {
                ask = Some(Ask::AddFiles);
            }
        }
    }
    let (one, two, _) = more_words(&ctx, r.width());
    let (a, b) = (Type::Key.style(look::TEXT_2), Type::Small.style(look::CAPTION));
    let (la, lb) = (text::line_height(&ctx, a), text::line_height(&ctx, b));
    let mut y = y - 0.5 * (la * one.len() as f32 + px(3.0) + lb * two.len() as f32);
    for l in &one {
        text::draw(&cx.p, l, pos2(r.min.x + px(2.0), y), Align2::LEFT_TOP, a, None);
        y += la;
    }
    y += px(3.0);
    for l in &two {
        text::draw(&cx.p, l, pos2(r.min.x + px(2.0), y), Align2::LEFT_TOP, b, None);
        y += lb;
    }
    ask
}

/// One piece of ours: on its small wall, its name, what it does.
#[allow(clippy::too_many_arguments)]
fn card(
    page: &mut Page,
    cx: &mut Cx,
    m: usize,
    c: Rect,
    clip: Rect,
    pic: f32,
    starred: bool,
    want: Want,
) -> Option<Ask> {
    let d = &MODELS[m];
    let few = catalogue::few_words(d.id);
    let on = page.gear.sel == Some(m);
    let here = page.drawn.blocks.iter().find(|b| b.model == m).copied();
    let place = match want {
        Want::Change(u) => page.heard.index_of(u).map(|i| page.heard.blocks[i]),
        _ => None,
    };
    let hearing = cx.room.rack.hearing().is_some() && place.is_some_and(|b| b.model == m);
    let said = format!(
        "{}: {few}{}",
        d.name,
        if here.is_some() { ". In this rig" } else { "" }
    );
    let hit = c.intersect(clip);
    let resp = page.control(
        cx.ui,
        hit,
        ("gear-card", m),
        &said,
        Sense::click(),
        (WidgetType::RadioButton, Some(on)),
    );
    parts::well(&cx.p, c);
    let wall = Rect::from_min_size(c.min, vec2(c.width(), pic)).shrink(px(1.0));
    let lamps = crate::room::light::Lamps::still();
    let at = Place::new(wall, Kind::Card, cx.narrow, false);
    let p = cx.p.with_clip_rect(wall.intersect(cx.p.clip_rect()));
    let mut b = Block::new(m);
    b.on = true;
    backdrop::draw(&p, &at, &lamps);
    let face = stand::alone(&at, &b, Detail::Board);
    stand::shadow(&p, &at, face, &lamps);
    stand::piece(&p, face, &b, &lamps, 1.0, Detail::Board, Hot::default());
    backdrop::corners(&p, wall, px(look::RADIUS_KEY - 1.0), false, look::PANEL);
    parts::around(&cx.p, c, St::of(&resp).on(on));
    if resp.has_focus() {
        parts::focus(&cx.p, c.shrink(px(3.0)));
    }
    let tag = if hearing {
        "You're hearing it"
    } else if here.is_some() {
        "In this rig"
    } else {
        ""
    };
    if !tag.is_empty() {
        parts::tag(&cx.p, tag, c.right_top() + vec2(-px(5.0), px(5.0)), look::TEXT);
    }
    let k = look::text_room().max(1.0);
    let x = c.min.x + px(11.0);
    let w = c.width() - px(20.0);
    let name = Type::Name.style(look::TEXT);
    text::draw(
        &cx.p,
        d.name,
        pos2(x, c.min.y + pic + px(6.0)),
        Align2::LEFT_TOP,
        name,
        Some(w - px(18.0)),
    );
    let small = Type::Small.style(look::CAPTION);
    let few_s = text::fit_tipped(cx.ctx(), few, small, w);
    text::draw(
        &cx.p,
        &few_s,
        pos2(x, c.min.y + pic + px(6.0) + px(18.0) * k),
        Align2::LEFT_TOP,
        small,
        None,
    );
    if few_s != few {
        cx.tip(&resp, false, || Tip::new(d.name).note(few));
    }
    let mut ask = None;
    let mut taken = false;
    // the star
    let sc = pos2(c.max.x - px(16.0), c.min.y + pic + px(15.0));
    let sr = Rect::from_center_size(sc, vec2(px(24.0), px(24.0))).intersect(clip);
    if sr.is_positive() {
        let words = if starred {
            format!("Take the star off {}", d.name)
        } else {
            format!("Give {} a star", d.name)
        };
        let resp = page.control(
            cx.ui,
            sr,
            ("gear-star", m),
            &words,
            Sense::click(),
            (WidgetType::Checkbox, Some(starred)),
        );
        parts::star(&cx.p, sc, St::of(&resp).on(starred));
        cx.tip(&resp, false, || {
            Tip::new(if starred {
                "Starred"
            } else {
                "Star it: it's kept under Starred"
            })
        });
        if resp.clicked() {
            taken = true;
            ask = Some(Ask::StarGear(d.id, !starred));
        }
    }
    // and its play key, in the place that's being changed
    let can = place.is_some_and(|b| fits(&b, To::Model(m)));
    let shown = resp.hovered() || resp.contains_pointer() || on || resp.has_focus();
    if let Want::Change(u) = want
        && can
        && !hearing
        && shown
        && place.is_some_and(|b| b.model != m)
    {
        let pc = pos2(c.max.x - px(20.0), c.min.y + pic - px(19.0));
        let pr = Rect::from_center_size(pc, vec2(px(28.0), px(28.0))).intersect(clip);
        if pr.is_positive() {
            let words = format!("Hear {} in its place", d.name);
            let resp = page.control(
                cx.ui,
                pr,
                ("gear-hear", m),
                &words,
                Sense::click(),
                (WidgetType::Button, None),
            );
            let hot = resp.hovered() || resp.has_focus();
            cx.p.circle_filled(pc, px(13.0), if hot { look::KEY_HOT } else { look::WELL });
            cx.p.circle_stroke(
                pc,
                px(13.0),
                (px(1.0), if hot { look::LINE_3 } else { look::LINE_2 }),
            );
            icons::icon(&cx.p, Icon::Play, pc + vec2(px(1.0), 0.0), px(11.0), look::TEXT);
            cx.tip(&resp, false, || {
                Tip::new("Hear it in its place, as loud").note("Esc has yours back.")
            });
            if resp.clicked() {
                taken = true;
                page.gear.sel = Some(m);
                ask = Some(Ask::Hear(u, To::Model(m)));
            }
        }
    }
    if taken {
        return ask;
    }
    if resp.double_clicked() {
        page.gear.sel = Some(m);
        return main_of(page, want, To::Model(m)).map(|m| m.1);
    }
    if resp.clicked() {
        page.gear.sel = Some(m);
        // (from the keyboard: the arrows go on from it)
        resp.surrender_focus();
    }
    None
}

// -- the picked one -------------------------------------------------------------------------------------------------------------

/// What Enter, a double click and the first key do with `to`: the words, and what's asked. None: there's nothing to do.
fn main_of(page: &Page, want: Want, to: To) -> Option<(String, Ask)> {
    let d = def_of(to)?;
    if let Want::Change(u) = want
        && let Some(b) = page.heard.index_of(u).map(|i| page.heard.blocks[i])
        && fits(&b, to)
    {
        // (heard there already: it stays. The one that was there before anything was: it's back)
        return Some(match (is(&b, to), page.was_there) {
            (true, None) => ("Back to its knobs".into(), Ask::View(View::Piece(u))),
            (true, Some(_)) => ("Keep it".into(), Ask::Put(to, Into::Place(u))),
            (false, was) => {
                let n = was.map_or_else(|| name(&b), |w| name(&w));
                (
                    format!("Put it in, in place of {n}"),
                    Ask::Put(to, Into::Place(u)),
                )
            }
        });
    }
    if let Want::Add { before, .. } = want {
        return Some(("Put it in here".into(), Ask::Put(to, Into::Before(before))));
    }
    if let Some(x) = page.drawn.blocks.iter().find(|b| is(b, to)) {
        return Some(("Open it: its knobs".into(), Ask::View(View::Piece(x.uid))));
    }
    let words = match belongs(page, &page.heard, d) {
        Ok(u) => {
            let n = page
                .heard
                .index_of(u)
                .map(|i| name(&page.heard.blocks[i]))
                .unwrap_or_default();
            format!("Put it in, in place of {n}")
        }
        Err(_) => "Put it in".into(),
    };
    Some((words, Ask::Put(to, Into::Belongs)))
}

/// Every key for `to`: its id, its words, how it looks, what it asks.
fn keys_of(page: &Page, want: Want, to: To) -> Vec<(&'static str, String, Key, Ask)> {
    let mut v = Vec::new();
    if let Some((w, a)) = main_of(page, want, to) {
        v.push(("gear-main", w, Key::Main, a));
    }
    if let Want::Change(u) = want
        && let Some(b) = page.heard.index_of(u).map(|i| page.heard.blocks[i])
        && fits(&b, to)
    {
        match page.was_there {
            Some(was) if is(&b, to) => v.push((
                "gear-hear",
                format!("Hear {} again", name(&was)),
                Key::Quiet,
                Ask::HearBack,
            )),
            _ if !is(&b, to) => v.push((
                "gear-hear",
                "Hear it there first".into(),
                Key::Quiet,
                Ask::Hear(u, to),
            )),
            _ => {}
        }
    } else if want == Want::Look
        && def_of(to).is_some_and(|d| !matches!(d.kind, Of::Amp | Of::Cab))
        && page.drawn.blocks.iter().any(|b| is(b, to))
    {
        v.push((
            "gear-hear",
            "Put in another".into(),
            Key::Quiet,
            Ask::Put(to, Into::Belongs),
        ));
    }
    v.push((
        "gear-new",
        "Start a new rig with it".into(),
        Key::Quiet,
        Ask::Put(to, Into::NewRig),
    ));
    v
}

fn keys_h(n: usize) -> f32 {
    (parts::key_h() + px(7.0)) * n as f32 - px(7.0)
}

/// Its keys, one under the other in `r`.
fn acts(page: &mut Page, cx: &mut Cx, r: Rect, keys: Vec<(&'static str, String, Key, Ask)>) -> Option<Ask> {
    let ctx = cx.ctx().clone();
    let mut y = r.min.y;
    let mut ask = None;
    for (id, words, look_, a) in keys {
        let kr = Rect::from_min_size(pos2(r.min.x, y), vec2(r.width(), parts::key_h()));
        y = kr.max.y + px(7.0);
        // (a long name is left to the tip where the key can't hold it)
        let fits = parts::key_w(&ctx, &words, Mark::None) <= kr.width();
        let short = match words.split_once(", in place of") {
            Some((a, _)) if !fits => format!("{a} instead"),
            _ if !fits && words.starts_with("Hear ") => "Hear yours again".into(),
            _ => words.clone(),
        };
        let resp = page.key(cx, kr, id, &short, Mark::None, look_, None, &words);
        let enter = id == "gear-main";
        if enter || short != words {
            cx.tip(&resp, true, || {
                let t = Tip::new(words.clone());
                if enter { t.keys("Enter") } else { t }
            });
        }
        if resp.clicked() {
            ask = Some(a);
        }
    }
    ask
}

/// The rigs of theirs and the ready-made ones a model is in.
fn in_rigs(page: &mut Page, cx: &Cx, m: usize) -> String {
    let at = cx.st.userdata.version;
    if let Some((_, _, s)) = page.gear.rigs.as_ref().filter(|r| (r.0, r.1) == (m, at)) {
        return s.clone();
    }
    let has = |b: &Board| b.blocks.iter().any(|x| x.model == m);
    let mine = bench::list(&cx.st.userdata)
        .into_iter()
        .filter(|r| r.draft.is_none());
    let mut v: Vec<String> = mine
        .filter(|r| has(&rigs::scene_of(r, 0)))
        .map(|r| r.name)
        .collect();
    v.extend(
        presets()
            .into_iter()
            .filter(|p| has(&p.1))
            .map(|p| p.0.to_string()),
    );
    let n = v.len();
    v.truncate(3);
    let mut s = v.join(", ");
    if n > 3 {
        s += &format!(" and {} more", n - 3);
    }
    page.gear.rigs = Some((m, at, s.clone()));
    s
}

/// The picked one of ours beside the cards.
fn beside(page: &mut Page, cx: &mut Cx, r: Rect, want: Want) -> Option<Ask> {
    let m = page.gear.sel?;
    parts::well(&cx.p, r);
    let ctx = cx.ctx().clone();
    let d = &MODELS[m];
    let pad = cx.n(12.0, 15.0);
    let r = r.shrink(pad);
    let keys = keys_of(page, want, To::Model(m));
    let kh = keys_h(keys.len());
    let at = Rect::from_min_max(pos2(r.min.x, r.max.y - kh), r.max);
    let ask = acts(page, cx, at, keys);
    let foot = at.min.y - px(10.0);
    let mut y = r.min.y;
    let head = Type::Head.style(look::TEXT);
    for l in text::wrap_max(&ctx, d.name, head, r.width(), 2) {
        text::draw(&cx.p, &l, pos2(r.min.x, y), Align2::LEFT_TOP, head, None);
        y += text::line_height(&ctx, head);
    }
    let small = Type::Small.style(look::CAPTION);
    let what = crate::room::plain::cap(&crate::room::plain::model_words(d.id));
    text::draw(
        &cx.p,
        &what,
        pos2(r.min.x, y),
        Align2::LEFT_TOP,
        small,
        Some(r.width()),
    );
    let step = text::line_height(&ctx, small);
    y += step + px(8.0);
    let Some(a) = gearinfo::about(d.id) else {
        return ask;
    };
    // (the rows it ends with, whole, under as much of the paragraph as there's room for)
    let mut rows = vec![("THE REAL ONE", gearinfo::real_unit(a).to_string())];
    let rigs = in_rigs(page, cx, m);
    if !rigs.is_empty() {
        rows.push(("IN RIGS", rigs));
    }
    let body = Type::Small.style(look::TEXT_2);
    let ink = Type::Small.style(look::TEXT);
    let rows: Vec<(&str, Vec<String>)> = rows
        .into_iter()
        .map(|(w, s)| (w, text::wrap_max(&ctx, &s, ink, r.width(), 2)))
        .collect();
    let caps_h = px(17.0) * look::text_room().max(1.0);
    let tall = |r: &(&str, Vec<String>)| caps_h + step * r.1.len() as f32 + px(7.0);
    let room = foot - y;
    let want_rows: f32 = rows.iter().map(tall).sum();
    let lines = text::wrap(&ctx, a.what, body, r.width());
    // (at least three lines of it; then a row goes, last first)
    let mut n = rows.len();
    let mut rh = want_rows;
    while n > 0 && room - rh < step * 3.0 {
        n -= 1;
        rh -= tall(&rows[n]);
    }
    let most = (((room - rh - px(6.0)) / step).floor().max(1.0) as usize).min(lines.len());
    // (whole sentences where they fit, so it never stops in the middle of one)
    let shown = sentences(&ctx, a.what, body, r.width(), most);
    for l in &shown {
        text::draw(&cx.p, l, pos2(r.min.x, y), Align2::LEFT_TOP, body, None);
        y += step;
    }
    y += px(9.0);
    for (w, ls) in &rows[..n] {
        parts::caps(&cx.p, w, pos2(r.min.x, y), Align2::LEFT_TOP);
        y += caps_h;
        for l in ls {
            text::draw(&cx.p, l, pos2(r.min.x, y), Align2::LEFT_TOP, ink, None);
            y += step;
        }
        y += px(7.0);
    }
    ask
}

/// As many of the sentences of `s` as fit in `most` lines; its first, cut, if not even that does.
pub(super) fn sentences(
    ctx: &eframe::egui::Context,
    s: &str,
    st: text::Style,
    w: f32,
    most: usize,
) -> Vec<String> {
    let mut best = None;
    for (i, _) in s.match_indices(". ").chain([(s.len().saturating_sub(1), "")]) {
        let l = text::wrap(ctx, &s[..=i], st, w);
        if l.len() <= most {
            best = Some(l);
        }
    }
    best.unwrap_or_else(|| text::wrap_max(ctx, s, st, w, most))
}

// -- their captures --------------------------------------------------------------------------------------------------------------

/// The captures page in the room, with the room's keys for the picked one.
fn theirs(page: &mut Page, cx: &mut Cx, r: Rect, want: Want) -> Option<Ask> {
    let mut lib = page
        .gear
        .lib
        .take()
        .unwrap_or_else(|| Dialog::new(CKind::Nam, None));
    let keys = lib
        .picked()
        .map(|id| keys_of(page, want, To::Capture(id)))
        .unwrap_or_default();
    let playing = match want {
        Want::Change(u) => page
            .heard
            .index_of(u)
            .map(|i| page.heard.blocks[i])
            .filter(|b| b.def().file)
            .map(|b| heard_asset(&b)),
        _ => None,
    };
    let of = Room {
        keys: keys_h(keys.len().max(1)),
        playing,
    };
    let at = cx.room.rack.captures_in(cx.ui, cx.st, r, &mut lib, of);
    page.focused |= lib.focused;
    #[cfg(test)]
    page.controls.extend(lib.controls.iter().cloned());
    let same = lib.picked();
    page.gear.lib = Some(lib);
    let at = at?;
    // (picked just now: its keys are another's until the next frame)
    let of_it = keys_of(page, want, To::Capture(same?));
    if of_it.len() != keys.len() {
        cx.ctx().request_repaint();
        return None;
    }
    acts(page, cx, at, of_it)
}

/// The capture that was asked for by its name (the downloads card's way in), on its side of the page.
pub(super) fn show_capture(page: &mut Page, name: &str) {
    let it = captures::with(|l| l.items.iter().find(|i| i.name == name).map(|i| (i.kind, i.id)));
    let (kind, id) = it.map_or((CKind::Nam, None), |i| (i.0, Some(i.1)));
    page.gear.theirs = true;
    page.gear.lib = Some(Dialog::new(kind, None).at(id, name));
}
