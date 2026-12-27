//! "Earlier tonight" (PLAN.md P63.1): the rigs that sounded a while and were left, or written over, a click away for a
//! week. New code (no Python source).
//!
//! userdata.json `room_earlier` = [{label, at, rig}], newest first, `MOST` at most, no two that sound the same. `rig` is
//! an entry as `room_rigs` has them, with the `draft` that says what it came from: put on again (`Picked::earlier`) it
//! compares with that and goes back to it. `label` is what differs from it: "Crunch: Dartford 30, Treble 7".

use qrs_audio::board::{Block, Board, Kind, Unit};
use qrs_library::UserData;
use serde_json::{Value, json};

use super::{Bench, Now, worth_keeping};
use crate::captures;
use crate::room::rigs::{self, Rig};
use crate::soundlinks::CaptureFact;

pub const MOST: usize = 12;
/// How long one stays (seconds).
pub const WEEK: f64 = 7.0 * 86_400.0;
/// How long a rig has to sound to go on the list by itself (the page's clock, P63.8; seconds).
pub const SOUNDED: f64 = 20.0;

/// A rig of the earlier list.
#[derive(Clone, Debug, PartialEq)]
pub struct Earlier {
    pub label: String,
    /// When it was left (epoch seconds).
    pub at: f64,
    pub rig: Rig,
}

impl Earlier {
    /// The page's rig, for the list (None: it's as it came, or empty; it's where it came from).
    pub fn of(b: &Bench, now: Now, t: f64) -> Option<Earlier> {
        worth_keeping(b, now.board).then(|| Earlier::of_page(b, now, t))
    }

    pub(super) fn of_page(b: &Bench, now: Now, t: f64) -> Earlier {
        let rig = Rig {
            name: b.name.clone(),
            tags: vec![crate::soundlinks::character(now.board).into()],
            color: 2,
            board: now.board.clone(),
            saved: t,
            level_app: now.level_app,
            draft: Some(b.draft_at(t)),
            ..Default::default()
        };
        Earlier::of_rig(&rig, t)
    }

    /// A kept rig, as it plays (its first scene).
    pub(super) fn of_rig(r: &Rig, t: f64) -> Earlier {
        let mut rig = Rig {
            board: rigs::scene_of(r, 0),
            scenes: Default::default(),
            names: Default::default(),
            slot: 0,
            star: None,
            ..r.clone()
        };
        rig.captures = rigs::facts(&rig);
        let (name, base) = match &rig.draft {
            Some(d) => (d.name.as_str(), d.base.clone()),
            None => (rig.name.as_str(), rig.board.clone()),
        };
        Earlier {
            label: label(name, &base, &rig),
            at: t,
            rig,
        }
    }

    fn to_json(&self) -> Value {
        json!({"label": self.label, "at": self.at, "rig": self.rig.to_json()})
    }

    fn from_json(v: &Value) -> Option<Earlier> {
        Some(Earlier {
            label: v.get("label")?.as_str()?.to_string(),
            at: v.get("at")?.as_f64()?,
            rig: v.get("rig").and_then(Rig::from_json)?,
        })
    }
}

/// `list` without what is older than a week, or past the first `MOST`.
pub fn pruned(mut list: Vec<Earlier>, t: f64) -> Vec<Earlier> {
    list.retain(|e| t - e.at <= WEEK);
    list.truncate(MOST);
    list
}

/// `e` at the top of `list`; one that sounds the same gives way to it.
pub fn added(mut list: Vec<Earlier>, e: Earlier, t: f64) -> Vec<Earlier> {
    list.retain(|o| !rigs::same_sound(&o.rig.board, &e.rig.board));
    list.insert(0, e);
    pruned(list, t)
}

/// The list as it's kept, newest first.
pub fn kept(ud: &UserData, t: f64) -> Vec<Earlier> {
    let a = ud.other.get("room_earlier").and_then(Value::as_array);
    pruned(
        a.into_iter().flatten().filter_map(Earlier::from_json).collect(),
        t,
    )
}

/// The rows to show: not what is on the page, or in your rigs (a draft is).
pub fn rows(list: Vec<Earlier>, rigs: &[Rig], page: &Board) -> Vec<Earlier> {
    let there = |b: &Board| {
        rigs::same_sound(b, page) || rigs.iter().any(|r| rigs::same_sound(&rigs::scene_of(r, 0), b))
    };
    list.into_iter().filter(|e| !there(&e.rig.board)).collect()
}

/// `e` onto the list in userdata.json (not saved yet).
pub(super) fn put(ud: &mut UserData, e: &Earlier, t: f64) {
    let list = added(kept(ud, t), e.clone(), t);
    let v = list.iter().map(Earlier::to_json).collect();
    ud.other.insert("room_earlier".into(), Value::Array(v));
}

/// `e` onto the list (saves).
pub fn remember(ud: &mut UserData, e: &Earlier, t: f64) {
    put(ud, e, t);
    ud.save();
}

// -- its words ---------------------------------------------------------------------------------------------------------

/// How many differences a label names.
const NAMED: usize = 3;

fn label(name: &str, base: &Board, rig: &Rig) -> String {
    let mut d = differences(base, rig);
    if d.is_empty() {
        // (built from nothing, or as it came: the pieces themselves)
        let on = rig.board.blocks.iter().filter(|x| x.on);
        d = on.filter_map(|x| piece(x, &rig.captures)).collect();
    }
    let more = d.len().saturating_sub(NAMED);
    d.truncate(NAMED);
    let tail = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    if d.is_empty() {
        return name.to_string();
    }
    format!("{name}: {}{tail}", d.join(", "))
}

/// A piece by its name: ours, or the capture's (None: a capture nobody knows, or none in it).
fn piece(b: &Block, facts: &[CaptureFact]) -> Option<String> {
    if !b.def().file {
        return Some(b.def().name.to_string());
    }
    let fact = || facts.iter().find(|f| f.asset == b.asset).map(|f| f.name.clone());
    captures::name_of(b.asset).or_else(fact).filter(|n| !n.is_empty())
}

/// What `rig` has other than `base`, what matters most first. The boards needn't share block ids (they're read from
/// files): pieces are matched in order by what they are, and one that came where another of its kind went is a change.
fn differences(base: &Board, rig: &Rig) -> Vec<String> {
    let (old, new) = (&base.blocks, &rig.board.blocks);
    if old.is_empty() {
        return Vec::new();
    }
    let same = |a: &Block, b: &Block| a.model == b.model && a.asset == b.asset;
    // the longest run of pieces in the same order
    let mut len = vec![vec![0usize; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            len[i][j] = if same(&old[i], &new[j]) {
                len[i + 1][j + 1] + 1
            } else {
                len[i + 1][j].max(len[i][j + 1])
            };
        }
    }
    // (new piece: the old one it was)
    let mut was: Vec<Option<usize>> = vec![None; new.len()];
    let (mut i, mut j) = (0, 0);
    while i < old.len() && j < new.len() {
        if same(&old[i], &new[j]) {
            was[j] = Some(i);
            i += 1;
            j += 1;
        } else if len[i + 1][j] >= len[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    let family = |b: &Block| match b.def().kind {
        Kind::Fuzz => Kind::Drive,
        k => k,
    };
    let mut left: Vec<usize> = (0..old.len()).filter(|i| !was.contains(&Some(*i))).collect();
    let mut out: Vec<(u8, String)> = Vec::new();
    let rank = |b: &Block| match b.def().kind {
        Kind::Amp => 0,
        Kind::Cab => 1,
        _ => 2,
    };
    let name = |b: &Block| piece(b, &rig.captures);
    for (_, b) in new.iter().enumerate().filter(|(j, _)| was[*j].is_none()) {
        let mut take = |f: &dyn Fn(&Block) -> bool| {
            let k = left.iter().position(|&i| f(&old[i]))?;
            Some(left.remove(k))
        };
        if let Some(i) = take(&|o| same(o, b)) {
            out.extend(name(b).map(|n| (6, format!("{n} moved"))));
            knobs(&mut out, &old[i], b, name(b));
        } else if let Some(i) = take(&|o| family(o) == family(b)) {
            out.extend(name(b).map(|n| (rank(b), n)));
            if !b.def().file {
                knobs(&mut out, &old[i].changed_to(b.model), b, name(b));
            }
        } else {
            out.extend(name(b).map(|n| (rank(b), format!("{n} added"))));
        }
    }
    out.extend(
        left.iter()
            .filter_map(|&i| Some((2, format!("no {}", name(&old[i])?)))),
    );
    for (j, b) in new.iter().enumerate() {
        let Some(i) = was[j] else { continue };
        let one_of = matches!(b.def().kind, Kind::Amp | Kind::Cab);
        if old[i].on != b.on {
            // (an amp, or a cab, that gave way to another: the other says it)
            let gave_way = one_of && !b.on && new.iter().any(|x| x.on && x.def().kind == b.def().kind);
            if one_of && b.on {
                out.extend(name(b).map(|n| (rank(b), n)));
            } else if !gave_way {
                let w = if b.on { "on" } else { "off" };
                out.extend(name(b).map(|n| (3, format!("{n} {w}"))));
            }
        }
        knobs(&mut out, &old[i], b, name(b));
    }
    // (a level quickRS chose moves by itself: only one set by hand is a difference)
    let by = rig.board.level_db - base.level_db;
    if !rig.levelled_here() && by.abs() >= 0.05 {
        out.push((7, format!("Level {by:+.1} dB")));
    }
    out.sort_by_key(|d| d.0);
    out.into_iter().map(|d| d.1).collect()
}

/// The knobs of `b` that are turned otherwise than on `was` (the same model): an amp's by their own name, another
/// piece's with its.
fn knobs(out: &mut Vec<(u8, String)>, was: &Block, b: &Block, name: Option<String>) {
    let d = b.def();
    for (k, kd) in d.knobs.iter().enumerate() {
        let mut v = kd.text(b.v[k]);
        if v == kd.text(was.v[k]) {
            continue;
        }
        if kd.unit == Unit::Dial
            && let Some(whole) = v.strip_suffix(".0")
        {
            v = whole.to_string();
        }
        match (d.kind, &name) {
            (Kind::Amp, _) => out.push((4, format!("{} {v}", kd.label))),
            (_, Some(n)) => out.push((5, format!("{n} {} {v}", kd.label))),
            _ => {}
        }
    }
}
