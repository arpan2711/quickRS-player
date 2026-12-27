//! One piece of a rig changed for another in its place (PLAN.md P63.4): `Rack::change_piece`, `switch_to` for the piece a
//! rig keeps beside the one that plays, and `without`, the rig as it is without a piece while a key is held. New code
//! (no Python source).
//!
//! A change is one edit and one undo step. The piece keeps its id, so the engine crosses over from the old one to the new
//! one in its place; when a cab goes on or off with the amp, the whole rig crosses over instead (`fade_for`). Knobs both
//! have keep their settings, and a piece that comes back has the ones it was left with.
//!
//! The rig stays as loud as it was, unless its level was set by hand (D922: that is never moved). At once by what is
//! known, then, if that turns out more than a dB off once both rigs are measured (off this thread), by one glide
//! (`even_piece`). None if anything was turned meanwhile.
//!
//! Heard before it's chosen (P63.6): `hear_piece` puts one in place with no step, as often as you like and always from the
//! rig you had; `hear_keep` makes one step of it, `hear_back` leaves nothing.

use std::time::{Duration, Instant};

use qrs_audio::board::played::Di;
use qrs_audio::board::{Block, Board, Kind, MAX_BLOCKS, MODELS, catalog, effective_asset, loudness, nam};
use qrs_audio::rt::ToneFade;

use super::captures::{self, cabs_follow, with_ir};
use super::{Rack, Source, pb};
use crate::captures::levels;
use crate::room::places;
use crate::room::rigs::{at_level, same_but_level};
use crate::state::AppState;

#[cfg(test)]
mod tests;

/// What a piece is changed for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum To {
    /// One of ours (its place in `MODELS`).
    Model(usize),
    /// A capture or an IR in your library.
    Capture(u32),
}

/// What a change did, for the page to say.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Changed {
    /// How far quickRS moved the rig's level to keep it as loud (dB; 0: it didn't).
    pub moved: f32,
    /// The cab IR the capture came with, left out because the rig has one of yours: "Use the cab IR it came with"
    /// (`use_own_ir`).
    pub own_ir: Option<u32>,
}

/// A piece as it was when it was changed for another, so it can come back as it was.
#[derive(Clone, Debug)]
pub(super) struct Left {
    uid: u32,
    /// The rig then.
    board: Board,
    /// The one that came in for it, as it came.
    next: Block,
    /// The cabs that came in with that one: they go with it.
    brought: Vec<Block>,
}

/// A rig waiting to be measured after a change, then its one glide.
#[derive(Clone, Debug)]
pub(super) struct Evening {
    /// The rig whose loudness is kept, and the one that plays, as they are.
    before: Board,
    now: Board,
    key: String,
    di: Di,
    since: Instant,
    /// `levels::heard_later` when the two were last asked for.
    asked: Option<usize>,
    to: Option<f32>,
    /// Where the glide started, and when.
    glide: Option<(f32, Instant)>,
}

/// A piece heard in another's place, not chosen yet.
#[derive(Clone, Debug)]
pub(super) struct Hearing {
    uid: u32,
    /// The rig you had: each one heard comes in to this, not to the one before it.
    before: Board,
    /// What to remember if it's kept (None: the piece you had is the one heard).
    left: Option<Left>,
    /// What Redo had, for if it isn't.
    redo: Vec<(Board, String)>,
}

/// How many changed pieces are remembered.
const LEFT_KEPT: usize = 24;
/// A level this little off is left (dB): at the change, and once it's measured.
const NEAR_DB: f32 = 0.25;
const OUT_DB: f32 = 1.0;
/// The level a rig can have (dB), and the most a change moves it by.
const LEVEL: (f32, f32) = (-24.0, 12.0);
const MOST_DB: f32 = 12.0;
/// A glide: slow enough for no step, short enough to belong to the change.
const GLIDE: Duration = Duration::from_millis(250);
/// Measured later than this after the change, the level waits for the guitar to rest.
const SOON: Duration = Duration::from_secs(1);
/// And later than this it's left alone.
const GIVE_UP: Duration = Duration::from_secs(20);
/// Quieter than this (LUFS) there's nothing to match.
const SILENT_LUFS: f32 = -60.0;
/// Over this much of a level step (dB) an old piece, still fading out in its place, would be heard at the new one's level.
const STEP_DB: f32 = 3.0;

/// How the engine goes from the rig `was` to `now`: another rig, or one whose cab goes on or off with its amp, crosses over
/// whole, each side through its own cab and at its own level. (In place, the amp takes 25 ms and the cab 10: the amp was
/// heard bare between them.)
pub(super) fn fade_for(was: &Board, now: &Board) -> ToneFade {
    let there = |b: &&Block| was.index_of(b.uid).is_some();
    let kept = now.blocks.iter().filter(there).count();
    let another = kept * 2 < now.blocks.len() || (now.blocks.is_empty() && !was.blocks.is_empty());
    let on = |b: &Board, k: Kind| -> Vec<(u32, usize, u32)> {
        let on = b.blocks.iter().filter(|x| x.on && x.def().kind == k);
        on.map(|x| (x.uid, x.model, x.asset)).collect()
    };
    let moves = |k: Kind| on(was, k) != on(now, k);
    let replaced = now.blocks.iter().any(|b| {
        let o = was.index_of(b.uid).map(|i| was.blocks[i]);
        o.is_some_and(|o| (o.model, o.asset) != (b.model, b.asset))
    });
    let step = (was.level_db - now.level_db).abs() > STEP_DB;
    if another || (moves(Kind::Amp) && moves(Kind::Cab)) || (replaced && step) {
        ToneFade::Rig
    } else {
        ToneFade::Edit
    }
}

/// `To`, looked up.
#[derive(Clone, Copy, Debug)]
struct New {
    model: usize,
    asset: u32,
    /// The IR it goes with.
    ir: Option<u32>,
    /// How hard the capture it comes in for drives (0-10): where our amp's gain starts.
    drive: Option<f32>,
}

impl New {
    fn of(to: To, old: &Block) -> Option<New> {
        let (model, asset) = match to {
            To::Model(m) => (m, if MODELS.get(m)?.file { old.asset } else { 0 }),
            To::Capture(a) => {
                let kind = crate::captures::with(|l| l.get(a).map(|i| i.kind));
                // (one the library doesn't know: as what it stands in for)
                let id = match kind {
                    Some(k) => k.model(),
                    None if old.def().file => old.def().id,
                    None => match old.def().kind {
                        Kind::Amp => "amp_nam",
                        Kind::Cab => "cab_ir",
                        _ => "pedal_nam",
                    },
                };
                (catalog::find(id)?, a)
            }
        };
        let item = |id: u32| crate::captures::with(|l| l.get(id).cloned());
        Some(New {
            model,
            asset,
            ir: (asset != 0).then(|| item(asset)?.ir).flatten(),
            drive: (old.asset != 0)
                .then(|| item(effective_asset(old))?.drives())
                .flatten(),
        })
    }
}

/// The new piece as it comes in for `old`. `back`: the piece of the same kind that was here before, and what came in for it.
fn incoming(old: &Block, new: &New, back: Option<(&Block, &Block)>) -> Block {
    let mut n = old.changed_to(new.model);
    let file = n.def().file;
    if file {
        n.set_asset(new.asset);
    } else if old.def().file {
        // (a capture's Gain is a step of its unit, not a dial: ours starts where the capture drives)
        let gain = match n.def().kind {
            Kind::Amp => Some(loudness::gain_key(n.def())),
            _ => ["gain", "drive", "dist", "fuzz", "sustain"]
                .into_iter()
                .find(|k| n.get(k).is_some()),
        };
        if let Some(k) = gain
            && let Some(i) = n.def().knob_index(k)
        {
            n.v[i] = n.def().knobs[i].clamp(new.drive.unwrap_or(n.def().knobs[i].def));
        }
    }
    let Some((was, next)) = back else { return n };
    // (as it was left, but for what was turned since on the ones between)
    let carried = n.v;
    n.v = was.v;
    if old.def().file == file && next.def().file == file {
        for (i, k) in n.def().knobs.iter().enumerate() {
            let turned = next.get(k.key).is_some_and(|v| old.get(k.key) != Some(v));
            if turned && old.get(k.key).is_some() && !(file && k.key == "gain") {
                n.v[i] = carried[i];
            }
        }
    }
    n
}

/// What an amp wants after it.
#[derive(PartialEq)]
enum Speaker {
    Ours,
    None,
    Ir,
}

/// The rig `b` with its piece `uid` changed, and what was there to remember. None: it's that already. `on`: switched on
/// with it; else it stays on or off as it was.
fn swapped(
    b: &Board,
    uid: u32,
    new: &New,
    on: bool,
    left: &[Left],
    cab_of: &dyn Fn(u32) -> Option<bool>,
) -> Option<(Board, Left)> {
    let old = b.blocks[b.index_of(uid)?];
    let on = on || old.on;
    let is_new = |x: &Block| (x.model, x.asset) == (new.model, new.asset);
    if is_new(&old) && old.on == on {
        return None;
    }
    let mine = || left.iter().rev().filter(|l| l.uid == uid);
    let there = |l: &Left| l.board.index_of(uid).map(|i| l.board.blocks[i]);
    let back = mine().find_map(|l| there(l).filter(is_new).map(|x| (l, x)));
    let mut n = incoming(&old, new, back.as_ref().map(|(l, x)| (x, &l.next)));
    n.on = on;

    let mut out = b.clone();
    let mut brought = mine().next().map(|l| l.brought.clone()).unwrap_or_default();
    let had = out.blocks.len();
    if old.def().file || n.def().file {
        // (untouched since: one you turned a knob of is yours)
        let same = |x: &Block, k: &Block| Block { on: k.on, ..*x } == *k;
        out.blocks.retain(|x| !brought.iter().any(|k| same(x, k)));
        brought.clear();
    }
    let gone = out.blocks.len() < had;
    let i = out.index_of(uid)?;
    out.blocks[i] = n;

    let speaker = |x: &Block| match (x.def().file, cab_of(x.asset)) {
        (false, _) => Speaker::Ours,
        (true, Some(true)) => Speaker::None,
        (true, _) => Speaker::Ir,
    };
    let kind = n.def().kind;
    if kind == Kind::Amp {
        if let Some(ir) = new.ir {
            with_ir(&mut out, uid, ir);
        }
        // (the capture had its cab in it, or took one along: this amp isn't left without)
        let bare = !out.blocks.iter().any(|x| x.def().kind == Kind::Cab);
        let wants = !n.def().file || cab_of(n.asset) == Some(false);
        if bare && wants && (gone || old.def().file) && out.blocks.len() < MAX_BLOCKS {
            let like = match n.def().file {
                true => captures::skin_of(n.asset).unwrap_or_default(),
                false => n.def().id.to_string(),
            };
            out.blocks
                .splice(i + 1..i + 1, Block::of(loudness::home_cab(&like)));
        }
    }
    let ids = |b: &Board| b.blocks.iter().map(|x| x.uid).collect::<Vec<_>>();
    let cabs_move = match kind {
        Kind::Amp => {
            old.def().kind != kind || speaker(&old) != speaker(&n) || old.on != on || ids(&out) != ids(b)
        }
        Kind::Cab => old.def().kind != kind || old.def().file != n.def().file || old.on != on,
        _ => false,
    };
    // (else a cab you switched off stays off)
    if on && cabs_move {
        cabs_follow(&mut out, uid, cab_of);
        // (the piece that was here before, with the cabs it had: on as they were)
        let cabs = |b: &Board| -> Vec<(u32, usize, u32)> {
            let c = b.blocks.iter().filter(|x| x.def().kind == Kind::Cab);
            c.map(|x| (x.uid, x.model, x.asset)).collect()
        };
        if let Some((l, _)) = back.filter(|(l, x)| x.on && cabs(&l.board) == cabs(&out)) {
            for x in out.blocks.iter_mut().filter(|x| x.def().kind == Kind::Cab) {
                x.on = l.board.blocks[l.board.index_of(x.uid)?].on;
            }
        }
    }
    brought.extend(out.blocks.iter().filter(|x| b.index_of(x.uid).is_none()));
    let left = Left {
        uid,
        board: b.clone(),
        next: n,
        brought,
    };
    Some((out, left))
}

/// How loud an amp plays by itself, as far as it's known without measuring (LUFS, on one scale: `loudness::AMP_LUFS` for
/// ours, the library's word for a capture).
fn amp_lufs(b: &Block) -> Option<f32> {
    if b.def().id != "amp_nam" {
        return loudness::block_lufs(b);
    }
    let l = crate::captures::with(|l| l.get(effective_asset(b)).and_then(|i| i.lufs))?;
    Some(l + b.get("output").unwrap_or(0.0))
}

fn tenth(db: f32) -> f32 {
    ((db * 10.0).round() / 10.0).clamp(LEVEL.0, LEVEL.1)
}

/// The level that makes `now` as loud as `before` is. None: one of them isn't measured yet (it's being done, off this
/// thread).
fn even_level(before: &Board, now: &Board, di: &Di) -> Option<f32> {
    let (a, b) = (levels::known(before, di), levels::known(now, di));
    let (a, b) = (a?.lufs, b?.lufs);
    // (neither is silent: else there's nothing to match)
    if a.min(b) <= SILENT_LUFS {
        return Some(now.level_db);
    }
    Some(tenth(before.level_db + (a - b).clamp(-MOST_DB, MOST_DB)))
}

/// A piece's name, for the undo step.
fn name(b: &Block) -> String {
    let file = b.def().file.then(|| crate::captures::name_of(b.asset)).flatten();
    file.unwrap_or_else(|| b.def().name.to_string())
}

impl Rack {
    /// Change the piece `uid` for another, in its place: one edit, one undo step. It stays on or off as it was. None:
    /// nothing changed (it's that already, or not on the rig).
    pub(crate) fn change_piece(&mut self, st: &mut AppState, uid: u32, to: To) -> Option<Changed> {
        self.swap_piece(st, uid, to, false)
    }

    /// `change_piece`; `on`: the new one is switched on.
    pub(super) fn swap_piece(&mut self, st: &mut AppState, uid: u32, to: To, on: bool) -> Option<Changed> {
        self.board_commit(st);
        let before = self.board_now(st);
        let old = before.blocks[before.index_of(uid)?];
        let new = New::of(to, &old)?;
        let (after, left) = swapped(&before, uid, &new, on, &self.board.left, &captures::has_cab)?;
        let next = after.blocks[after.index_of(uid)?];
        self.remember_left(left);
        let moved = self.piece_in(st, before, after, (old, next));
        let own_ir = captures::own_ir(&self.board_now(st), uid);
        Some(Changed { moved, own_ir })
    }

    fn remember_left(&mut self, left: Left) {
        self.board.left.push(left);
        if self.board.left.len() > LEFT_KEPT {
            self.board.left.remove(0);
        }
    }

    // -- heard before it's chosen ------------------------------------------------------------------------------------

    /// Hear another piece where `uid` is, switched on and as loud, with no step to undo: until `hear_keep` or `hear_back`.
    /// None: it's the one heard already (or there's no such piece).
    pub(crate) fn hear_piece(&mut self, st: &mut AppState, uid: u32, to: To) -> Option<Changed> {
        if self.board.hearing.as_ref().is_none_or(|h| h.uid != uid) {
            self.hear_back(st);
            self.board_commit(st);
            self.history_here(st);
            let before = self.board_now(st);
            before.index_of(uid)?;
            self.board.hearing = Some(Hearing {
                uid,
                before,
                left: None,
                redo: self.board.redo.clone(),
            });
        }
        let had = self.board.hearing.as_ref()?.before.clone();
        let now = self.board_now(st);
        let at = |b: &Board| b.index_of(uid).map(|i| b.blocks[i]);
        let old = at(&had)?;
        let new = New::of(to, &old)?;
        let own = (new.model, new.asset) == (old.model, old.asset);
        let (mut after, left) = match swapped(&had, uid, &new, true, &self.board.left, &captures::has_cab) {
            // (the piece you had, as you had it: off if it was off)
            Some((b, l)) if !own => (b, Some(l)),
            _ => (had, None),
        };
        after.level_db = now.level_db;
        if after == now {
            return None;
        }
        let pieces = (at(&now)?, at(&after)?);
        let steps = std::mem::take(&mut self.board.hist);
        let moved = self.piece_in(st, now, after, pieces);
        self.board.hist = steps;
        if let Some(h) = self.board.hearing.as_mut() {
            h.left = left;
        }
        let own_ir = captures::own_ir(&self.board_now(st), uid);
        Some(Changed { moved, own_ir })
    }

    /// The piece that's being tried in another's place: its id, and the one you had there.
    pub(crate) fn hearing(&self) -> Option<(u32, Block)> {
        let h = self.board.hearing.as_ref().filter(|h| h.left.is_some())?;
        Some((h.uid, h.before.blocks[h.before.index_of(h.uid)?]))
    }

    /// The piece that's heard is the one: a single step to undo. False: nothing was being tried.
    pub(crate) fn hear_keep(&mut self, st: &mut AppState) -> bool {
        let Some(h) = self.board.hearing.take() else {
            return false;
        };
        let Some(left) = h.left else { return false };
        self.board_commit(st);
        let was = h.before.index_of(h.uid).map(|i| name(&h.before.blocks[i]));
        let label = format!("{} \u{2192} {}", was.unwrap_or_default(), name(&left.next));
        self.remember_left(left);
        let steps = self.hist_len();
        self.step_as_one(st, steps, h.before, label);
        true
    }

    /// The piece you had is back, and nothing's left of the ones you heard. False: nothing was being tried.
    pub(crate) fn hear_back(&mut self, st: &mut AppState) -> bool {
        let Some(h) = self.board.hearing.take() else {
            return false;
        };
        if h.left.is_none() {
            return false;
        }
        (self.board.evening, self.board.like) = (None, None);
        self.board.kept = Some(h.before.clone());
        self.board_edit(st, |b| *b = h.before);
        self.board_commit(st);
        self.board.redo = h.redo;
        true
    }

    /// "Switch to it": the piece `uid`, kept in the rig beside the one that plays (`places::Place::kept`), plays instead.
    /// One undo step.
    pub(crate) fn switch_to(&mut self, st: &mut AppState, uid: u32) -> Option<Changed> {
        self.board_commit(st);
        let before = self.board_now(st);
        let all = places::places(&before, captures::has_cab, nam::is_registered);
        let shown = all.iter().find(|p| p.kept.contains(&uid))?.shown;
        let mut after = before.clone();
        if !places::switch_to(&mut after, uid, captures::has_cab, nam::is_registered) {
            return None;
        }
        let at = |b: &Board, u: u32| b.index_of(u).map(|i| b.blocks[i]);
        let pieces = (at(&before, shown)?, at(&after, uid)?);
        self.board.sel = Some(uid);
        let moved = self.piece_in(st, before, after, pieces);
        Some(Changed { moved, own_ir: None })
    }

    /// The rig with the piece `old` changed for `new`: as loud, heard, kept, one undo step. How far the level moved (dB).
    pub(super) fn piece_in(
        &mut self,
        st: &mut AppState,
        before: Board,
        mut after: Board,
        (old, new): (Block, Block),
    ) -> f32 {
        self.history_here(st);
        let key = self.source_key(st);
        self.board.evening = None;
        // (one change after another: they're all made as loud as the rig before the first, so being a little off never
        // adds up)
        let first = self.board.like.take().filter(|(now, _)| *now == before);
        let from = first.map_or_else(|| before.clone(), |(_, was)| was);
        let level = self.level_app(st).filter(|l| at_level(&before, *l));
        let mut wait = None;
        if level.is_some() && (old.on || new.on) {
            let di = self.measured_on(st);
            let known = even_level(&from, &after, &di);
            // (a rig that was here a moment ago has the level it had, not one a tenth off)
            let again = self.board.evened.iter().rev().find(|b| same_but_level(b, &after));
            let again = again.map(|b| b.level_db);
            let to = match (known, again) {
                (Some(k), Some(l)) if (k - l).abs() > OUT_DB => k,
                (_, Some(l)) => l,
                (Some(k), None) => k,
                (None, None) => match (amp_lufs(&old), amp_lufs(&new)) {
                    (Some(a), Some(b)) => tenth(before.level_db + (a - b).clamp(-MOST_DB, MOST_DB)),
                    _ => before.level_db,
                },
            };
            if again.is_some() || (to - before.level_db).abs() >= NEAR_DB {
                after.level_db = to;
            }
            wait = known.is_none().then(|| Evening {
                before: from.clone(),
                now: after.clone(),
                key,
                di,
                since: Instant::now(),
                asked: None,
                to: None,
                glide: None,
            });
        }
        if level.is_some() {
            self.board.like = Some((after.clone(), from));
            self.board.evened.push(before.clone());
            if self.board.evened.len() > LEFT_KEPT {
                self.board.evened.remove(0);
            }
        }
        // (they knew the piece that was there)
        let moved = after.level_db - before.level_db;
        let from = self.hist_len();
        self.board_edit(st, |b| *b = after);
        if level.is_some() {
            self.give_level(st, before.level_db);
            self.give_level(st, before.level_db + moved);
        }
        self.board.kept = None;
        let label = format!("{} \u{2192} {}", name(&old), name(&new));
        self.step_as_one(st, from, before, label);
        self.board.evening = wait;
        moved
    }

    /// What the rig is measured on: what the song plays on its tone, else the reference.
    fn measured_on(&self, st: &AppState) -> Di {
        match self.source(st) {
            Source::Song(i) => self
                .board
                .rig
                .as_ref()
                .and_then(|r| r.tones.get(i))
                .map(|t| t.di.clone()),
            _ => None,
        }
        .unwrap_or_else(|| Di::Reference(st.instrument().is_bass()))
    }

    // -- the level quickRS gave --------------------------------------------------------------------------------------

    /// The level quickRS gave the rig (D922). A rig at another one had it set by hand. (Read after `board_commit`.)
    pub(crate) fn level_app(&self, st: &AppState) -> Option<f32> {
        match self.source(st) {
            Source::Song(i) => self.board.rig.as_ref()?.tones.get(i)?.level_app,
            Source::Mine => pb::my_level_app(&st.config),
            Source::Trying(_) => self.board.trying.as_ref()?.level_app,
        }
    }

    /// The rig is at `l`, and quickRS put it there. (Kept with the board.)
    fn give_level(&mut self, st: &mut AppState, l: f32) {
        self.set_level_app(st, Some(l));
        if !self.board.gave.contains(&l) {
            self.board.gave.push(l);
        }
    }

    /// Before a board is kept: Undo (or Redo) went back to a level quickRS gave it, so it's still quickRS's.
    pub(super) fn level_still_given(&mut self, st: &mut AppState) {
        if self.board.gave.is_empty() {
            return;
        }
        let b = self.board_now(st);
        if let Some(l) = self.board.gave.iter().copied().find(|l| at_level(&b, *l)) {
            self.give_level(st, l);
        }
    }

    /// Every frame: the level after a change put right once both rigs are measured, at most once, and not at all when
    /// anything was turned, undone or put on since.
    pub(super) fn even_piece(&mut self, st: &mut AppState) {
        let Some(mut e) = self.board.evening.take() else {
            return;
        };
        if e.key != self.source_key(st) || e.now != self.board_now(st) {
            // (a glide under way stops where it is, and that is kept)
            if e.glide.is_some() && self.board.drag.is_none() {
                self.board_commit(st);
            }
            return;
        }
        if e.to.is_none() {
            let heard = levels::heard_later();
            if e.asked != Some(heard) {
                e.asked = Some(heard);
                e.to = even_level(&e.before, &e.now, &e.di);
                if e.to.is_some_and(|to| (to - e.now.level_db).abs() <= OUT_DB) {
                    return;
                }
            }
        }
        let late = e.since.elapsed();
        let again = match e.to {
            None => Some(Duration::from_millis(100)),
            // (compared with another just now: nobody hears it move)
            Some(_) if e.glide.is_some() || self.board.audition.is_some() => None,
            Some(_) if late > SOON && !self.resting(st, false) => Some(Duration::from_millis(100)),
            Some(_) => None,
        };
        if let Some(t) = again {
            if late < GIVE_UP {
                st.ctx.request_repaint_after(t);
                self.board.evening = Some(e);
            }
            return;
        }
        let Some(to) = e.to else { return };
        let (from, began) = *e.glide.get_or_insert((e.now.level_db, Instant::now()));
        let w = match self.board.audition {
            Some(_) => 1.0,
            None => (began.elapsed().as_secs_f32() / GLIDE.as_secs_f32()).min(1.0),
        };
        let l = if w < 1.0 { from + (to - from) * w } else { to };
        e.now.level_db = l;
        self.put_level(st, l);
        if w < 1.0 {
            st.ctx.request_repaint();
            self.board.evening = Some(e);
        } else {
            self.give_level(st, l);
            self.board_commit(st);
        }
    }

    /// The rig at level `l`, which is quickRS's: no step of its own to undo.
    fn put_level(&mut self, st: &mut AppState, l: f32) {
        match self.source(st) {
            Source::Song(i) => {
                if let Some(t) = self.board.rig.as_mut().and_then(|r| r.tones.get_mut(i)) {
                    (t.board.level_db, t.level_app) = (l, Some(l));
                }
            }
            Source::Mine => {
                self.mine(st).level_db = l;
                pb::set_my_level_app(&mut st.config, Some(l));
            }
            Source::Trying(_) => {
                if let Some(t) = self.board.trying.as_mut() {
                    (t.board.level_db, t.level_app) = (l, Some(l));
                }
            }
        }
        let like = self.board.like.as_mut().map(|(now, _)| now);
        for b in self.board.kept.as_mut().into_iter().chain(like) {
            b.level_db = l;
        }
        self.board.dirty = true;
    }

    // -- the cab IR a capture came with -------------------------------------------------------------------------------

    /// "Use the cab IR it came with" (offered while `captures::own_ir` says there is one): in place of the IR that plays,
    /// one undo step.
    pub(crate) fn use_own_ir(&mut self, st: &mut AppState, uid: u32) -> Option<Changed> {
        let b = self.board_now(st);
        let ir = captures::own_ir(&b, uid)?;
        let irs = || b.blocks.iter().filter(|x| x.def().id == "cab_ir");
        match irs().find(|x| x.on).or(irs().next()) {
            Some(cab) => self.swap_piece(st, cab.uid, To::Capture(ir), true),
            None => {
                self.add_capture(st, b.index_of(uid)? + 1, ir);
                Some(Changed::default())
            }
        }
    }

    // -- the rig without a piece --------------------------------------------------------------------------------------

    /// Hold W: the rig is heard without the piece `uid` (None: whole again), switched as its own switch does. Nothing is
    /// edited or kept. Call it every frame with what the key says, so a key let go somewhere else can't stay down.
    pub(crate) fn without(&mut self, st: &AppState, uid: Option<u32>) {
        if self.board.without != uid {
            self.board.without = uid;
            self.board_send(st);
        }
    }
}
