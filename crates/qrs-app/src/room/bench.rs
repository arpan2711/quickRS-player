//! The amp room's bench (PLAN.md P63.1): the record beside the board that sounds, of where the rig on the page came from
//! and what it was when it was put on. New code (no Python source).
//!
//! The board itself stays where it was: config.json `tone_board` outside songs, the song part's tone in a song, the
//! rig being tried there in the `Rack` (P63.4). So nothing here plays or shows anything, and the rules take and return
//! boards and records: `put_on`, `park`, `save`, `put_back`, `use_in_song`. What they want written comes back as
//! `Writes`; `write` puts that in userdata.json, `keep_bench` puts the bench in config.json, and `open`, `leave` and
//! `put_on_page` do both for the rig outside songs.
//!
//! The one promise: no rig you made or changed goes away because you clicked something else. A changed rig that leaves
//! the page is a **draft**, an entry of userdata.json `room_rigs` with a `draft` key (a sound like any other to the
//! version before), one for each rig it can come from. What a draft was before it's written over, and a saved rig that's
//! saved over by something that didn't come from it, go on the **earlier list** (`earlier`).
//!
//! A rig whose capture isn't on this PC plays at once with our nearest piece (`soundlinks::fit`, `captures::heal`), says
//! so (`Picked::stand_ins`), and what's kept of it stays the capture: a change made meanwhile is kept beside it.
//!
//! New keys, all added beside what was there: config.json `room` {v: 2, name, from, base, level_app, draft};
//! userdata.json `room_rigs[]` {draft, star}, `rig_stars` (ready-made and song rigs), `room_scenes_split`,
//! `room_earlier`.

use qrs_audio::board::{Block, Board, Kind, effective_asset, nam};
use qrs_library::{Config, UserData};
use serde_json::{Map, Value, json};

use super::rigs::{self, Rig, RoomState};
use crate::captures;
use crate::pedalboard::{self as pb, SongRig};
use crate::soundlinks::{self, NAME_MAX, Origin, same_name};

pub mod earlier;
#[cfg(test)]
pub(super) mod tests;

use earlier::Earlier;

/// What the page calls a rig built from nothing.
pub const NEW_RIG: &str = "New rig";
/// A rig nobody ever named, from before P63.
const MY_RIG: &str = "My rig";
const NOT_SAVED: &str = " (not saved)";

/// Where the rig on the page came from.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum From {
    /// A song part's rig. `key` is its tone's, `title` "Reptilia · lead".
    Song {
        sid: String,
        part: String,
        key: String,
        title: String,
    },
    /// One of ours (`board::presets`), by name.
    Ready(String),
    /// A rig you saved (`room_rigs`), by name.
    Mine(String),
    /// Built from an empty rig.
    #[default]
    New,
}

impl From {
    pub fn to_json(&self) -> Value {
        match self {
            From::Song {
                sid,
                part,
                key,
                title,
            } => json!({"kind": "song", "sid": sid, "part": part, "key": key, "title": title}),
            From::Ready(n) => json!({"kind": "ready", "name": n}),
            From::Mine(n) => json!({"kind": "mine", "name": n}),
            From::New => json!({"kind": "new"}),
        }
    }

    /// (One this version doesn't know is `New`: kept whatever happens, and never written over.)
    pub fn from_json(v: &Value) -> From {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        match s("kind").as_str() {
            "song" => From::Song {
                sid: s("sid"),
                part: s("part"),
                key: s("key"),
                title: s("title"),
            },
            "ready" => From::Ready(s("name")),
            "mine" => From::Mine(s("name")),
            _ => From::New,
        }
    }

    /// The same rig (a song's by its tone, whatever the song is called now). Two rigs built from nothing never are.
    pub fn same(&self, o: &From) -> bool {
        match (self, o) {
            (From::Ready(a), From::Ready(b)) | (From::Mine(a), From::Mine(b)) => same_name(a, b),
            (
                From::Song { sid, part, key, .. },
                From::Song {
                    sid: s,
                    part: p,
                    key: k,
                    ..
                },
            ) => sid == s && part.eq_ignore_ascii_case(p) && key == k,
            _ => false,
        }
    }

    fn of_origin(o: Origin) -> From {
        From::Song {
            sid: o.sid,
            part: o.part,
            key: o.tone,
            title: o.title,
        }
    }

    fn origin(&self) -> Option<Origin> {
        match self {
            From::Song {
                sid,
                part,
                key,
                title,
            } => Some(Origin {
                sid: sid.clone(),
                part: part.clone(),
                tone: key.clone(),
                title: title.clone(),
            }),
            _ => None,
        }
    }

    /// Its line in `rig_stars` (None: a rig of yours keeps its own star).
    fn star_id(&self) -> Option<String> {
        match self {
            From::Ready(n) => Some(format!("ready:{n}")),
            From::Song { sid, part, key, .. } => Some(format!("song:{sid}|{}|{key}", part.to_lowercase())),
            From::Mine(_) | From::New => None,
        }
    }
}

/// The rig as it sounds now.
#[derive(Clone, Copy, Debug)]
pub struct Now<'a> {
    pub board: &'a Board,
    /// The level quickRS gave it (`pedalboard::my_level_app`, `ToneSlot::level_app`; None: set by hand, D922).
    pub level_app: Option<f32>,
}

impl Now<'_> {
    fn levelled_here(&self) -> bool {
        self.level_app.is_some_and(|l| rigs::at_level(self.board, l))
    }
}

/// The record beside the sounding board.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bench {
    pub from: From,
    /// What the top line shows.
    pub name: String,
    /// The rig as it was put on (its captures found, a missing one replaced): Compare, Put back and "changed" are
    /// against it.
    pub base: Board,
    /// The level quickRS gave `base` (None: set by hand). Put back gives it back too.
    pub level_app: Option<f32>,
    /// The draft (`room_rigs`, by name) that keeps this rig while it's off the page. It's this rig's row in the list.
    pub draft: Option<String>,
}

impl Bench {
    /// A song part's rig, as the room opened from a song has it: `base` is what the song plays without your change.
    pub fn of_song(rig: &SongRig, i: usize, title: &str) -> Option<Bench> {
        let t = rig.tones.get(i)?;
        let o = rig.origin(i, title)?;
        let base = t.came_from().clone();
        Some(Bench {
            name: o.title.clone(),
            from: From::of_origin(o),
            level_app: t.level_app.filter(|l| rigs::at_level(&base, *l)),
            base,
            draft: None,
        })
    }

    /// It sounds different from when it was put on.
    pub fn changed(&self, now: &Board) -> bool {
        !rigs::same_sound(now, &self.base)
    }

    /// The saved rig it came from, while that's there.
    pub fn mine<'a>(&self, list: &'a [Rig]) -> Option<&'a Rig> {
        match &self.from {
            From::Mine(n) => find(list, n).filter(|r| r.draft.is_none()),
            _ => None,
        }
    }

    /// Its draft, while that's there.
    fn kept<'a>(&self, list: &'a [Rig]) -> Option<&'a Rig> {
        find(list, self.draft.as_ref()?).filter(|r| r.draft.is_some())
    }

    /// What a rig saved from it is based on.
    fn made_from(&self, list: &[Rig]) -> String {
        match &self.from {
            From::Ready(n) => n.clone(),
            From::Song { title, .. } => title.clone(),
            From::Mine(n) => match self.mine(list).map(|r| r.based_on.as_str()) {
                Some(b) if !b.is_empty() => b.to_string(),
                _ => n.clone(),
            },
            From::New => String::new(),
        }
    }

    /// The bench as a draft keeps it.
    fn draft_at(&self, t: f64) -> Draft {
        Draft {
            name: self.name.clone(),
            from: self.from.clone(),
            base: self.base.clone(),
            level_app: self.level_app,
            at: t,
        }
    }
}

/// A saved entry that is a changed rig nobody saved: the bench it had.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub name: String,
    pub from: From,
    pub base: Board,
    pub level_app: Option<f32>,
    /// When it was put aside: the entry's own `saved`. Another one there says somebody saved it since (`list`).
    pub at: f64,
}

impl Draft {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "from": self.from.to_json(),
            "base": self.base.to_json(),
            "level_app": self.level_app.map(rigs::level_json),
            "at": self.at,
        })
    }

    pub fn from_json(v: &Value) -> Option<Draft> {
        v.is_object().then(|| Draft {
            name: v.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
            from: v.get("from").map(From::from_json).unwrap_or_default(),
            base: v.get("base").map(Board::from_json).unwrap_or_default(),
            level_app: level_of(v),
            at: v.get("at").and_then(Value::as_f64).unwrap_or(0.0),
        })
    }
}

fn level_of(v: &Value) -> Option<f32> {
    v.get("level_app").and_then(Value::as_f64).map(|l| l as f32)
}

/// What a step wants written in userdata.json (`write`).
#[derive(Clone, Debug, Default)]
pub struct Writes {
    /// Onto the earlier list.
    pub earlier: Vec<Earlier>,
    pub store: Option<Rig>,
    /// A draft that isn't one any more, by name.
    pub drop: Option<String>,
}

/// Your rigs as the new room reads them: drafts are only those nobody made anything of. One that's saved over by hand
/// (in the version before, or in the player's list) is a rig, and so is one a song plays: neither may be written over
/// or dropped by itself.
pub fn list(ud: &UserData) -> Vec<Rig> {
    let mut out = rigs::saved(ud);
    for r in &mut out {
        let used = |r: &Rig| !soundlinks::users(ud, &r.name).is_empty();
        if r.draft
            .as_ref()
            .is_some_and(|d| (d.at - r.saved).abs() > 0.001 || used(r))
        {
            r.draft = None;
        }
    }
    out
}

fn find<'a>(list: &'a [Rig], name: &str) -> Option<&'a Rig> {
    list.iter().find(|r| same_name(&r.name, name))
}

/// A name nobody has: `base` and `tail`, `base` cut so that all of it fits (the version before cuts a longer name when
/// it saves over it, and would hit another rig).
pub fn free_name(list: &[Rig], base: &str, tail: &str) -> String {
    let cut = |n: usize| {
        let b: String = base.trim().chars().take(n.max(1)).collect();
        format!("{}{tail}", b.trim_end())
    };
    let room = NAME_MAX.saturating_sub(tail.chars().count());
    let whole = cut(room);
    if find(list, &whole).is_none() {
        return whole;
    }
    rigs::fresh_name(list, &cut(room.saturating_sub(4)))
}

// -- captures that aren't on this PC -----------------------------------------------------------------------------------

/// A rig as it plays here (`soundlinks::fit`).
fn fit(r: &Rig) -> Rig {
    #[cfg(test)]
    if tests::NO_CAPTURES.get() {
        return soundlinks::fit_with(r, &|_| None);
    }
    soundlinks::fit(r)
}

/// A capture still missing on `b` gives way to a model of ours (`captures::heal`).
fn heal(b: &mut Board) {
    #[cfg(test)]
    if tests::NO_CAPTURES.get() {
        captures::heal_with(b, |_| true, |_| None);
        return;
    }
    captures::heal(b);
}

/// A capture that's on in `b` isn't on this PC: the guitar would go through it dry. (Not known while the library opens.)
pub fn dry(b: &Board) -> bool {
    let on = |x: &&Block| x.on && x.def().file && x.asset != 0;
    #[cfg(test)]
    if tests::NO_CAPTURES.get() {
        return b.blocks.iter().any(|x| on(&x));
    }
    let known = !captures::ON || captures::is_ready();
    known
        && b.blocks
            .iter()
            .filter(on)
            .any(|x| !nam::runnable(effective_asset(x)))
}

/// `b` with a piece of ours playing for each capture that's gone, and their names (`stand_in_line`).
pub fn mended(b: &Board) -> (Board, Vec<String>) {
    let mut to = b.clone();
    heal(&mut to);
    let was_on = |u: u32| b.blocks.iter().any(|x| x.uid == u && x.on);
    let new = |cab: bool| -> Vec<String> {
        let it = to.blocks.iter().filter(|x| x.on && !was_on(x.uid));
        it.filter(|x| (x.def().kind == Kind::Cab) == cab)
            .map(|x| x.def().shown_name())
            .collect()
    };
    // (a cab that only came along with the amp isn't worth a word)
    let names = match new(false) {
        v if v.is_empty() => new(true),
        v => v,
    };
    (to, names)
}

/// What `r` is heard as when it's put on, but for the level (nothing is measured).
fn heard(r: &Rig) -> Board {
    let one = Rig {
        board: rigs::scene_of(r, 0),
        scenes: Default::default(),
        ..r.clone()
    };
    #[cfg(test)]
    if tests::NO_CAPTURES.get() {
        let mut b = fit(&Rig { lufs: None, ..one }).board;
        heal(&mut b);
        return b;
    }
    let mut b = soundlinks::shown(&one);
    heal(&mut b);
    b
}

/// The pieces of ours that play because a capture of `r` isn't on this PC, by name (none: it's all here).
pub fn stand_ins(r: &Rig) -> Vec<String> {
    let one = Rig {
        board: rigs::scene_of(r, 0),
        scenes: Default::default(),
        ..r.clone()
    };
    let on: Vec<u32> = one.board.blocks.iter().filter(|x| x.on).map(|x| x.uid).collect();
    if !one
        .board
        .blocks
        .iter()
        .any(|x| x.on && x.def().file && x.asset != 0)
    {
        return Vec::new();
    }
    let plays = heard(&one);
    let new = |cab: bool| -> Vec<String> {
        let of = |k: Kind| match k {
            Kind::Cab => cab,
            Kind::Amp | Kind::Drive | Kind::Fuzz => !cab,
            _ => false,
        };
        let b = plays.blocks.iter();
        b.filter(|x| x.on && !x.def().file && of(x.def().kind) && !on.contains(&x.uid))
            .map(|x| x.def().shown_name())
            .collect()
    };
    // (a cab that only came along with the amp isn't worth a word)
    match new(false) {
        v if v.is_empty() => new(true),
        v => v,
    }
}

/// `stand_ins` in one line for the page ("" when there are none).
pub fn stand_in_line(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [n] => format!("That capture isn't on this PC: playing our {n}"),
        [first @ .., last] => format!(
            "Captures that aren't on this PC: playing our {} and {last}",
            first.join(", ")
        ),
    }
}

// -- putting a rig on --------------------------------------------------------------------------------------------------

/// A rig to put on, ready to play here.
#[derive(Clone, Debug, Default)]
pub struct Picked {
    pub board: Board,
    pub level_app: Option<f32>,
    /// The bench it goes on with.
    pub bench: Bench,
    /// Our pieces that play for captures that aren't on this PC (`stand_in_line`).
    pub stand_ins: Vec<String>,
}

impl Picked {
    /// The rig `r` as it was made, from `from`: its captures found in this library, at the loudness every rig has.
    fn fresh(from: From, name: &str, r: &Rig) -> Picked {
        let f = fit(r);
        let mut board = rigs::scene_of(&f, 0).renewed();
        heal(&mut board);
        Picked {
            level_app: f.level_app,
            bench: Bench {
                from,
                name: name.to_string(),
                base: board.clone(),
                level_app: f.level_app,
                draft: None,
            },
            board,
            stand_ins: stand_ins(r),
        }
    }

    /// One of our ready-made rigs.
    pub fn ready(name: &str) -> Option<Picked> {
        let (n, b) = starter(name)?;
        let r = Rig {
            board: b.clone(),
            level_app: Some(b.level_db),
            ..Default::default()
        };
        Some(Picked::fresh(From::Ready(n.to_string()), n, &r))
    }

    /// A rig of yours, a draft too.
    pub fn mine(r: &Rig) -> Picked {
        let mut p = Picked::fresh(From::Mine(r.name.clone()), &r.name, r);
        if let Some(d) = &r.draft {
            let base = fit(&Rig {
                board: d.base.clone(),
                captures: r.captures.clone(),
                ..Default::default()
            });
            p.bench = Bench {
                from: d.from.clone(),
                name: d.name.clone(),
                base: base.board,
                level_app: d.level_app,
                draft: Some(r.name.clone()),
            };
            heal(&mut p.bench.base);
        }
        p
    }

    /// A song's rig outside its song, or in another one: `r` is its board, with what its captures are and the level
    /// quickRS gave it (as userdata.json `rigs` keeps them).
    pub fn song(from: From, r: &Rig) -> Picked {
        let name = match &from {
            From::Song { title, .. } => title.clone(),
            _ => r.name.clone(),
        };
        Picked::fresh(from, &name, r)
    }

    /// One of the earlier list: as it was, and still from what it came from.
    pub fn earlier(e: &Earlier) -> Picked {
        let mut p = Picked::mine(&e.rig);
        p.bench.draft = None;
        p
    }

    /// An empty rig.
    pub fn empty() -> Picked {
        let r = Rig {
            level_app: Some(0.0),
            ..Default::default()
        };
        Picked::fresh(From::New, NEW_RIG, &r)
    }
}

/// A rig put on: the board to play, its bench, and what to write **before** the board that was there is written over.
#[derive(Clone, Debug)]
pub struct On {
    pub board: Board,
    pub level_app: Option<f32>,
    pub bench: Bench,
    pub writes: Writes,
}

/// Put `picked` on. `page` is the rig that leaves the page (None: a song's own rig, which the song keeps), put aside
/// first. None: it's on already (the draft of the rig on the page is that rig's own row).
pub fn put_on(rigs: &[Rig], page: Option<(&Bench, Now)>, picked: Picked, t: f64) -> Option<On> {
    let mut bench = picked.bench;
    let mut writes = Writes::default();
    if let Some((was, now)) = page {
        let own = bench.draft.is_some() && was.kept(rigs).map(|r| &r.name) == bench.draft.as_ref();
        if own && worth_keeping(was, now.board) {
            return None;
        }
        // (its own draft picked after Put back: that draft is what goes on, so it stays)
        if !own {
            writes = park(rigs, was, now, t).1;
        }
        // (the rig that leaves is from the same one, and took the draft's place: this one has none now)
        if writes.store.as_ref().map(|r| &r.name) == bench.draft.as_ref() {
            bench.draft = None;
        }
    }
    Some(On {
        board: picked.board,
        level_app: picked.level_app,
        bench,
        writes,
    })
}

/// There's something on the page that is nowhere else.
fn worth_keeping(b: &Bench, now: &Board) -> bool {
    !now.blocks.is_empty() && (b.from == From::New || b.changed(now))
}

/// The page's rig put aside, for when another goes on or the room is left: the draft that keeps it (None: it's as it
/// came, or empty, and needs none) and what to write.
pub fn park(rigs: &[Rig], b: &Bench, now: Now, t: f64) -> (Option<String>, Writes) {
    let mut w = Writes::default();
    let own = b.kept(rigs);
    if !worth_keeping(b, now.board) {
        // (as it came: its draft was a change that has been put back. It isn't gone yet)
        if let Some(r) = own.filter(|r| stand_ins(r).is_empty()) {
            w.earlier.push(Earlier::of_rig(r, t));
            w.drop = Some(r.name.clone());
        }
        // (the rig it is was deleted while it was on the page)
        if matches!(b.from, From::Mine(_)) && b.mine(rigs).is_none() && !now.board.blocks.is_empty() {
            w.earlier.push(Earlier::of_page(b, now, t));
        }
        return (None, w);
    }
    let there = own.or_else(|| {
        rigs.iter().find(|r| {
            r.draft.as_ref().is_some_and(|d| match b.from {
                From::New => d.from == From::New && untouched(r, now),
                _ => d.from.same(&b.from) && stand_ins(r).is_empty(),
            })
        })
    });
    if let Some(r) = there
        && untouched(r, now)
    {
        return (Some(r.name.clone()), w);
    }
    // (one whose captures aren't here stays what it is: the change goes beside it)
    let there = there.filter(|r| stand_ins(r).is_empty());
    if own.is_none()
        && let Some(r) = there
    {
        // (another change of the same rig)
        w.earlier.push(Earlier::of_rig(r, t));
    }
    let from = b.mine(rigs);
    let mut rig = there.cloned().unwrap_or_else(|| Rig {
        name: free_name(rigs, &b.name, NOT_SAVED),
        tags: from
            .map(|r| r.tags.clone())
            .unwrap_or_else(|| vec![soundlinks::character(now.board).into()]),
        color: from.map_or(2, |r| r.color),
        based_on: b.made_from(rigs),
        captures: own.or(from).map(|r| r.captures.clone()).unwrap_or_default(),
        from: b.from.origin(),
        ..Default::default()
    });
    sounds_as(&mut rig, now, t);
    rig.draft = Some(b.draft_at(t));
    let name = rig.name.clone();
    w.store = Some(rig);
    (Some(name), w)
}

/// `rig` plays `now` from here on, in the version before too: that plays a sound's first scene, not its board.
fn sounds_as(rig: &mut Rig, now: Now, t: f64) {
    rig.board = now.board.clone();
    if rig.scenes.iter().any(Option::is_some) {
        rig.scenes[0] = Some(now.board.clone());
    }
    rig.saved = t;
    rig.level_app = now.level_app;
}

/// The page plays the draft `r` as it is kept: put on and not touched since. (A capture that isn't here plays as a model
/// of ours, brought to its loudness, and a level quickRS chose may have moved by itself.)
fn untouched(r: &Rig, now: Now) -> bool {
    let b = heard(r);
    rigs::same_but_level(&b, now.board)
        && (rigs::at_level(&b, now.board.level_db)
            || (now.levelled_here() && r.levelled_here())
            || !stand_ins(r).is_empty())
}

/// The rig as it was put on, to go on the page as one undo step (its level is quickRS's when `Bench::level_app` says so).
pub fn put_back(b: &Bench) -> Board {
    b.base.renewed()
}

// -- saving ------------------------------------------------------------------------------------------------------------

/// What the save sheet says of a rig.
#[derive(Clone, Debug, Default)]
pub struct Named {
    pub name: String,
    pub tags: Vec<String>,
    pub color: usize,
    pub star: bool,
    /// The name is taken, and that rig is to be saved over.
    pub replace: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum NotSaved {
    /// It has no name yet: open the sheet (`Named`).
    NoName,
    /// Another rig has the name, as it's kept. (Or the page's own, and a capture of it isn't on this PC: saving over it
    /// would lose that. Open the sheet; `Named::replace` does it all the same.)
    Taken(String),
    /// There's nothing in it.
    Empty,
}

#[derive(Clone, Debug)]
pub struct Saved {
    pub name: String,
    pub bench: Bench,
    pub writes: Writes,
}

/// Save the page's rig: over the one of yours it came from (`named` None: Ctrl S), or as `named`. What it came from is
/// never written when that isn't yours, and another rig only with `replace`. The page's draft goes: it's saved now.
/// (A song's rig is saved by `SongRig::save_as`, D715.)
pub fn save(rigs: &[Rig], b: &Bench, now: Now, named: Option<&Named>, t: f64) -> Result<Saved, NotSaved> {
    if now.board.blocks.is_empty() {
        return Err(NotSaved::Empty);
    }
    let mine = b.mine(rigs);
    let own = b.kept(rigs);
    let name = match named {
        Some(n) => n.name.trim().chars().take(NAME_MAX).collect(),
        None => mine.map(|r| r.name.clone()).unwrap_or_default(),
    };
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err(NotSaved::NoName);
    }
    let there = find(rigs, &name);
    let its_own = |r: &Rig| [mine, own].iter().flatten().any(|o| o.name == r.name) && stand_ins(r).is_empty();
    let mut writes = Writes::default();
    if let Some(r) = there {
        if !its_own(r) && !named.is_some_and(|n| n.replace) {
            return Err(NotSaved::Taken(r.name.clone()));
        }
        // (what's written over is no older state of this rig: another rig, or this one saved from elsewhere since)
        let was = rigs::scene_of(r, 0);
        let older = its_own(r) && rigs::same_but_level(&was, &b.base);
        if !older && !rigs::same_but_level(&was, now.board) {
            let mut r = r.clone();
            r.draft.get_or_insert_with(|| Draft {
                name: r.name.clone(),
                from: From::Mine(r.name.clone()),
                base: now.board.clone(),
                level_app: now.level_app,
                at: t,
            });
            writes.earlier.push(Earlier::of_rig(&r, t));
        }
    }
    let mut rig = there.cloned().unwrap_or_else(|| Rig {
        name: name.clone(),
        tags: vec![soundlinks::character(now.board).into()],
        color: 2,
        based_on: b.made_from(rigs),
        from: b.from.origin(),
        ..Default::default()
    });
    // (what the captures are that this library doesn't have)
    for f in [own, mine].iter().flatten().flat_map(|r| &r.captures) {
        if !rig.captures.iter().any(|c| c.asset == f.asset) {
            rig.captures.push(f.clone());
        }
    }
    sounds_as(&mut rig, now, t);
    rig.draft = None;
    if let Some(n) = named {
        rig.tags = n.tags.clone();
        rig.color = n.color;
        if n.star != rig.starred() {
            rig.star = Some(n.star);
        }
    }
    // (after Put back the draft is a change that isn't in what's saved)
    if let Some(r) = own.filter(|r| !worth_keeping(b, now.board) && stand_ins(r).is_empty()) {
        writes.earlier.push(Earlier::of_rig(r, t));
    }
    writes.drop = own
        .filter(|r| stand_ins(r).is_empty() && !same_name(&r.name, &rig.name))
        .map(|r| r.name.clone());
    let bench = Bench {
        from: From::Mine(rig.name.clone()),
        name: rig.name.clone(),
        base: now.board.clone(),
        level_app: now.level_app,
        draft: None,
    };
    writes.store = Some(rig);
    Ok(Saved {
        name: bench.name.clone(),
        bench,
        writes,
    })
}

/// How a rig tried in a song goes to the song (P63.4, P63.7).
#[derive(Clone, Debug, PartialEq)]
pub enum InSong {
    /// Yours, as it is: the song plays that rig from now on (`SongRig::use_sound`).
    Link(String),
    /// Anything else is copied: the part's own change (`SongRig::own_again`, its tone's `level_app` set, then `keep`).
    Copy(Board, Option<f32>),
}

pub fn use_in_song(rigs: &[Rig], b: &Bench, now: Now) -> InSong {
    match b.mine(rigs) {
        Some(r) if !b.changed(now.board) => InSong::Link(r.name.clone()),
        _ => InSong::Copy(now.board.clone(), now.level_app),
    }
}

// -- the files ---------------------------------------------------------------------------------------------------------

/// Write what a step wants written (one save).
pub fn write(ud: &mut UserData, w: &Writes, t: f64) {
    if w.earlier.is_empty() && w.store.is_none() && w.drop.is_none() {
        return;
    }
    for e in &w.earlier {
        earlier::put(ud, e, t);
    }
    if let Some(r) = &w.store {
        rigs::put(ud, r);
    }
    if let Some(n) = &w.drop {
        drop_draft(ud, n);
    }
    ud.save();
    // (on a thread; the tests' walks would start hundreds)
    if let Some(r) = w.store.as_ref().filter(|_| !cfg!(test)) {
        soundlinks::measure_later(ud, &r.name);
    }
}

/// A rig of yours gets another name, one nobody else has: the songs that play it, its unsaved changes, what's under
/// "Earlier" and the page `b` go with it. False: there's no such rig.
pub fn rename(ud: &mut UserData, b: &mut Bench, was: &str, name: &str) -> bool {
    let name = name.trim().chars().take(NAME_MAX).collect::<String>();
    let rigs = list(ud);
    let other = |r: &&Rig| same_name(&r.name, &name) && !same_name(&r.name, was);
    if name.is_empty()
        || rigs.iter().any(|r| other(&r))
        || !rigs.iter().any(|r| r.draft.is_none() && same_name(&r.name, was))
    {
        return false;
    }
    let to = |v: &mut Value| {
        if v.as_str().is_some_and(|n| same_name(n, was)) {
            *v = json!(name);
        }
    };
    for key in ["room_rigs", "room_earlier"] {
        for v in ud
            .other
            .get_mut(key)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let v = if key == "room_earlier" && v.get("rig").is_some() {
                &mut v["rig"]
            } else {
                v
            };
            let drafts = v.get("draft").is_some_and(Value::is_object);
            if !drafts {
                to(&mut v["name"]);
            }
            if v.get("based_on").is_some() {
                to(&mut v["based_on"]);
            }
            if drafts
                && v["draft"]["from"]["kind"] == "mine"
                && v["draft"]["from"]["name"]
                    .as_str()
                    .is_some_and(|n| same_name(n, was))
            {
                v["draft"]["from"]["name"] = json!(name);
                to(&mut v["draft"]["name"]);
            }
        }
    }
    let songs = ud.other.get_mut("rig_sounds").and_then(Value::as_object_mut);
    let parts = songs.into_iter().flat_map(|s| s.values_mut());
    for tones in parts
        .filter_map(Value::as_object_mut)
        .flat_map(|p| p.values_mut())
    {
        for v in tones.as_object_mut().into_iter().flat_map(|t| t.values_mut()) {
            to(v);
        }
    }
    // (its scenes were split under its old name: they'd come again)
    if let Some(m) = ud
        .other
        .get_mut("room_scenes_split")
        .and_then(Value::as_object_mut)
        && let Some(k) = m.keys().find(|k| same_name(k, was)).cloned()
        && let Some(v) = m.remove(&k)
    {
        m.insert(name.clone(), v);
    }
    if matches!(&b.from, From::Mine(n) if same_name(n, was)) {
        b.from = From::Mine(name.clone());
        if same_name(&b.name, was) {
            b.name = name;
        }
    }
    ud.save();
    true
}

/// The page's draft goes from the list, because what it kept is under "Earlier" (saves). One whose captures aren't on this
/// PC stays: what's heard isn't all of it.
pub fn let_draft_go(ud: &mut UserData, b: &mut Bench) {
    let rigs = list(ud);
    if let Some(r) = b.kept(&rigs).filter(|r| stand_ins(r).is_empty()) {
        drop_draft(ud, &r.name);
        ud.save();
        b.draft = None;
    }
}

/// Take a draft out (not saved yet). Only ever a draft: a rig of that name stays.
fn drop_draft(ud: &mut UserData, name: &str) {
    if let Some(a) = ud.other.get_mut("room_rigs").and_then(Value::as_array_mut) {
        a.retain(|v| !(is_named(v, name) && v.get("draft").is_some_and(Value::is_object)));
    }
}

fn is_named(v: &Value, name: &str) -> bool {
    v.get("name")
        .and_then(Value::as_str)
        .is_some_and(|n| same_name(n, name))
}

/// The bench as config.json `room` has it (None: written by something that knows no bench, see `open`).
pub fn load_bench(cfg: &Config) -> Option<Bench> {
    let v = cfg.get("room")?;
    if v.get("v").and_then(Value::as_u64)? < 2 {
        return None;
    }
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    Some(Bench {
        from: v.get("from").map(From::from_json)?,
        name: s("name"),
        base: v.get("base").map(Board::from_json)?,
        level_app: level_of(v),
        draft: Some(s("draft")).filter(|d| !d.is_empty()),
    })
}

/// The bench into config.json `room` (not saved to the file yet). The keys of before stay true, for the version before
/// and the player's list: the saved rig it is, else what it was made from. A saved rig's scenes are written with it,
/// never the ones that were there: that version saves them into the rig.
pub fn keep_bench(cfg: &mut Config, rigs: &[Rig], b: &Bench) {
    let was = RoomState::load(cfg);
    let state = match b.mine(rigs) {
        Some(r) => rigs::state_for(r),
        None if was.rig.is_none() && was.based_on == b.name => was,
        None => RoomState {
            based_on: b.name.clone(),
            ..Default::default()
        },
    };
    state.save(cfg);
    let Some(Value::Object(mut m)) = cfg.get("room").cloned() else {
        return;
    };
    m.insert("v".into(), json!(2));
    m.insert("name".into(), json!(b.name));
    m.insert("from".into(), b.from.to_json());
    m.insert("base".into(), b.base.to_json());
    m.insert("level_app".into(), json!(b.level_app.map(rigs::level_json)));
    m.insert("draft".into(), json!(b.draft.as_deref().unwrap_or("")));
    cfg.set("room", Value::Object(m));
}

/// The rig on the page outside songs, and the level quickRS gave it. (`my_board` plays the first ready-made rig for an
/// empty one: here it's empty.)
fn page(cfg: &Config) -> (Board, Option<f32>) {
    let board = match cfg.get("tone_board") {
        Some(v) => Board::from_json(v),
        None => pb::my_board(cfg),
    };
    (board, pb::my_level_app(cfg))
}

/// Put a rig on the page outside songs, in both files (config.json isn't saved yet). Returns the board to play; None:
/// it's on already.
pub fn put_on_page(
    ud: &mut UserData,
    cfg: &mut Config,
    b: &mut Bench,
    picked: Picked,
    t: f64,
) -> Option<Board> {
    let (board, level_app) = page(cfg);
    let now = Now {
        board: &board,
        level_app,
    };
    let on = put_on(&list(ud), Some((b, now)), picked, t)?;
    // (the rig that leaves is kept before its board is written over)
    write(ud, &on.writes, t);
    pb::set_my_board(cfg, &on.board);
    pb::set_my_level_app(cfg, on.level_app);
    *b = on.bench;
    keep_bench(cfg, &list(ud), b);
    Some(on.board)
}

/// The room is left with the rig on the page (outside songs): a changed one goes in the list now, because the player's
/// own list, or the version before, can put another over it. config.json isn't saved yet.
pub fn leave(ud: &mut UserData, cfg: &mut Config, b: &mut Bench, t: f64) {
    let (board, level_app) = page(cfg);
    let now = Now {
        board: &board,
        level_app,
    };
    let (draft, w) = park(&list(ud), b, now, t);
    b.draft = draft;
    write(ud, &w, t);
    keep_bench(cfg, &list(ud), b);
}

/// The room opens outside songs: the bench as it was left. The first time, and each time the version before (or the
/// player's list) put something on since, it's worked out from what that wrote; scenes that aren't rigs yet become
/// rigs (`split_scenes`). `tone_board` is never touched, and doing it twice changes nothing. config.json isn't saved
/// yet.
pub fn open(ud: &mut UserData, cfg: &mut Config, t: f64) -> Bench {
    // (userdata.json couldn't be read: nothing is known of your rigs, so nothing is worked out for good)
    if ud.unreadable.is_some() {
        return load_bench(cfg).unwrap_or_else(|| made_out(&list(ud), cfg));
    }
    scenes_to_rigs(ud, cfg, t);
    let rigs = list(ud);
    // (an empty rig left on the page: what plays is the first ready-made one, `my_board`)
    let empty = cfg.get("tone_board").is_none() || page(cfg).0.blocks.is_empty();
    if let Some(mut b) = load_bench(cfg).filter(|_| !empty) {
        b.draft = b.kept(&rigs).map(|r| r.name.clone());
        return b;
    }
    let mut b = if empty { first() } else { made_out(&rigs, cfg) };
    leave(ud, cfg, &mut b, t);
    b
}

fn starter(name: &str) -> Option<&'static (&'static str, Board)> {
    rigs::starters().iter().find(|(n, _)| same_name(n, name))
}

/// The first ready-made rig's bench: what `my_board` plays when there's no board.
fn first() -> Bench {
    let (n, b) = &rigs::starters()[0];
    Bench {
        from: From::Ready(n.to_string()),
        name: n.to_string(),
        base: b.clone(),
        level_app: Some(b.level_db),
        draft: None,
    }
}

/// The bench of a rig that has none written: what the version before says it is.
fn made_out(rigs: &[Rig], cfg: &Config) -> Bench {
    let (room, board) = (RoomState::load(cfg), pb::my_board(cfg));
    let level_app = pb::my_level_app(cfg);
    let now = Now {
        board: &board,
        level_app,
    };
    let as_it_is = |from: From, name: &str| Bench {
        from,
        name: name.to_string(),
        base: board.clone(),
        level_app,
        draft: None,
    };
    if let Some(r) = room.rig.as_ref().and_then(|n| find(rigs, n)) {
        if r.draft.is_some() {
            return Picked::mine(r).bench;
        }
        // (on another scene than the first: that scene is a rig of its own by now, and saving must go over that one)
        let played = rigs::scene_of(r, room.scene);
        let own = |x: &&Rig| x.draft.is_none() && rigs::same_but_level(&rigs::scene_of(x, 0), &played);
        let scene = (!own(&r)).then(|| rigs.iter().find(own)).flatten();
        if rigs::unedited(r, room.scene, &board) {
            let n = &scene.unwrap_or(r).name;
            return as_it_is(From::Mine(n.clone()), n);
        }
        if let Some(d) = adopted(rigs, now, None) {
            return d;
        }
        return match scene {
            Some(x) => Picked::mine(x).bench,
            None => {
                let mut one = r.clone();
                one.scenes = Default::default();
                one.board = played;
                Picked::fresh(From::Mine(r.name.clone()), &r.name, &one).bench
            }
        };
    }
    let ready = starter(&room.based_on).filter(|_| room.rig.is_none());
    if let Some((n, _)) = ready.filter(|(_, b)| rigs::same_sound(b, &board)) {
        return as_it_is(From::Ready(n.to_string()), n);
    }
    let name = room.rig.unwrap_or(room.based_on);
    if let Some(d) = adopted(rigs, now, ready.is_none().then_some(name.as_str())) {
        return d;
    }
    match ready.and_then(|(n, _)| Picked::ready(n)) {
        Some(p) => p.bench,
        // (nobody knows what it was: as it is, and kept as a draft)
        None => as_it_is(From::New, if name.is_empty() { MY_RIG } else { &name }),
    }
}

/// The draft the page's rig is: it sounds the same, or (changed since, in the version before) it has its name.
fn adopted(rigs: &[Rig], now: Now, name: Option<&str>) -> Option<Bench> {
    let named = |r: &&Rig| {
        let d = r.draft.as_ref();
        name.is_some_and(|n| !n.is_empty() && d.is_some_and(|d| same_name(&d.name, n)))
    };
    let mut drafts = rigs.iter().filter(|r| r.draft.is_some());
    let same = drafts.clone().find(|r| untouched(r, now));
    Some(Picked::mine(same.or_else(|| drafts.find(named))?).bench)
}

// -- scenes, once ------------------------------------------------------------------------------------------------------

/// A scene as `room_scenes_split` remembers it: its blocks (FNV-1a: the same in every version and on every computer).
fn print(b: &Board) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for x in b.blocks.iter().flat_map(|x| x.to_json().to_string().into_bytes()) {
        h = (h ^ x as u64).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The new room has no scenes: scenes 2-4 of your rigs that sound different become rigs of their own, "Lead · Solo", and
/// the ones being worked on in the room (`room`, on the rig `now`) drafts. `done` is what was split before, {rig:
/// {saved, scenes}}: each scene is copied out once, so a copy you delete stays deleted, and a scene the version before
/// saves later still comes. Nothing is taken out of the rigs. Returns the new entries and `done` as it is after.
pub fn split_scenes(
    rigs: &[Rig],
    room: &RoomState,
    now: &Board,
    done: &Map<String, Value>,
    t: f64,
) -> (Vec<Rig>, Map<String, Value>) {
    let mut all = rigs.to_vec();
    let mut done = done.clone();
    let seen = |v: Option<&Value>| -> Vec<String> {
        let a = v.and_then(|v| v.get("scenes")).and_then(Value::as_array);
        let a = a.into_iter().flatten();
        a.filter_map(|x| x.as_str().map(String::from)).collect()
    };
    let known = |all: &[Rig], b: &Board| all.iter().any(|x| rigs::same_but_level(&rigs::scene_of(x, 0), b));
    for r in rigs {
        if r.scenes[1..].iter().all(Option::is_none) {
            continue;
        }
        let key = r.name.trim().to_lowercase();
        let rec = done.get(&key);
        let at = rec.and_then(|v| v.get("saved")).and_then(Value::as_f64);
        if at.is_some_and(|s| (s - r.saved).abs() < 0.001) {
            continue;
        }
        let mut prints = seen(rec);
        for (i, s) in r.scenes.iter().enumerate().skip(1) {
            let Some(p) = s.as_ref().map(print).filter(|p| !prints.contains(p)) else {
                continue;
            };
            prints.push(p);
            let board = rigs::scene_of(r, i);
            if board.blocks.is_empty() || known(&all, &board) {
                continue;
            }
            let label = rigs::scene_label(&r.names, i);
            let name = free_name(&all, &r.name, &format!(" \u{b7} {}", label.trim()));
            all.push(Rig {
                name,
                tags: r.tags.clone(),
                color: r.color,
                based_on: r.name.clone(),
                level_app: r.levelled_here().then_some(board.level_db),
                board,
                saved: r.saved,
                captures: r.captures.clone(),
                ..Default::default()
            });
        }
        done.insert(key, json!({"saved": r.saved, "scenes": prints}));
    }
    // (the one playing is the board on the page)
    let mut all_prints: Vec<String> = done.values().flat_map(|v| seen(Some(v))).collect();
    let mut prints = seen(done.get(""));
    let before = prints.len();
    let title = match (&room.rig, room.based_on.as_str()) {
        (Some(n), _) => n.as_str(),
        (None, "") => MY_RIG,
        (None, n) => n,
    };
    for (i, s) in room.scenes.iter().enumerate().filter(|(i, _)| *i != room.scene) {
        let Some((s, p)) = s
            .as_ref()
            .map(|s| (s, print(s)))
            .filter(|(_, p)| !all_prints.contains(p))
        else {
            continue;
        };
        prints.push(p.clone());
        all_prints.push(p);
        let board = rigs::scene_board(now, s);
        if board.blocks.is_empty() || rigs::same_but_level(&board, now) || known(&all, &board) {
            continue;
        }
        let label: String = rigs::scene_label(&room.names, i).chars().take(14).collect();
        let tail = format!(" \u{b7} {}", label.trim());
        let name = free_name(&all, title, &format!("{tail}{NOT_SAVED}"));
        let bench = Bench {
            name: free_name(&[], title, &tail),
            base: board.clone(),
            level_app: Some(board.level_db),
            ..Default::default()
        };
        all.push(Rig {
            name,
            tags: vec![soundlinks::character(&board).into()],
            color: 2,
            based_on: title.to_string(),
            level_app: bench.level_app,
            board,
            saved: t,
            draft: Some(bench.draft_at(t)),
            ..Default::default()
        });
    }
    if prints.len() > before {
        done.insert(String::new(), json!({"scenes": prints}));
    }
    (all.split_off(rigs.len()), done)
}

/// `split_scenes` in userdata.json. The new rigs aren't measured (`soundlinks::measure_missing`, when the room opens).
fn scenes_to_rigs(ud: &mut UserData, cfg: &Config, t: f64) {
    let done = ud.other.get("room_scenes_split").and_then(Value::as_object);
    let done = done.cloned().unwrap_or_default();
    let room = RoomState::load(cfg);
    let (new, now) = split_scenes(&list(ud), &room, &pb::my_board(cfg), &done, t);
    if now == done {
        return;
    }
    for r in &new {
        rigs::put(ud, r);
    }
    ud.other.insert("room_scenes_split".into(), Value::Object(now));
    ud.save();
}

// -- stars -------------------------------------------------------------------------------------------------------------

/// The rig has a star. (Yours keep it on the rig, `Rig::starred`; the others are listed in `rig_stars`.)
pub fn starred(ud: &UserData, from: &From) -> bool {
    match from {
        From::Mine(n) => soundlinks::sound(ud, n).is_some_and(|r| r.starred()),
        _ => from.star_id().is_some_and(|id| {
            let a = ud.other.get("rig_stars").and_then(Value::as_array);
            a.into_iter().flatten().any(|s| s.as_str() == Some(id.as_str()))
        }),
    }
}

/// Star a rig, or take its star away (saves). A favourite slot of before stays as it was.
pub fn set_star(ud: &mut UserData, from: &From, on: bool) {
    if starred(ud, from) == on {
        return;
    }
    if let From::Mine(n) = from {
        let list = ud.other.get_mut("room_rigs").and_then(Value::as_array_mut);
        for v in list.into_iter().flatten().filter(|v| is_named(v, n)) {
            v["star"] = json!(on);
        }
    } else {
        let Some(id) = from.star_id() else { return };
        let now = ud.other.get("rig_stars").and_then(Value::as_array);
        let mut now = now.cloned().unwrap_or_default();
        now.retain(|v| v.as_str() != Some(id.as_str()));
        if on {
            now.push(json!(id));
        }
        ud.other.insert("rig_stars".into(), Value::Array(now));
    }
    ud.save();
}

// -- undo --------------------------------------------------------------------------------------------------------------

/// Undo steps as the `Rack` has them: the board before, what the step was, the room's mark on it.
pub type Steps = Vec<(Board, String)>;

/// A rig's undo list.
#[derive(Clone, Debug, Default)]
pub struct Undo {
    /// The board they end on, with the block ids they know.
    pub board: Board,
    pub undo: Steps,
    pub redo: Steps,
}

/// The undo list of each draft, while the app runs: it comes back with its rig.
#[derive(Clone, Debug, Default)]
pub struct Undos(Vec<(String, Undo)>);

impl Undos {
    /// How many rigs' lists are kept.
    const MOST: usize = 12;

    /// The rig is put aside as `draft`.
    pub fn leave(&mut self, draft: &str, u: Undo) {
        self.0.retain(|(n, _)| !same_name(n, draft));
        self.0.push((draft.to_string(), u));
        if self.0.len() > Self::MOST {
            self.0.remove(0);
        }
    }

    /// The rig `draft` is back, as `board`: its undo list, `board` taking the ids it knows. None when it isn't the rig
    /// they were made on any more.
    pub fn back(&mut self, draft: &str, board: &mut Board) -> Option<Undo> {
        let i = self.0.iter().position(|(n, _)| same_name(n, draft))?;
        let u = self.0.remove(i).1;
        if !rigs::same_but_level(&u.board, board) {
            return None;
        }
        for (b, o) in board.blocks.iter_mut().zip(&u.board.blocks) {
            b.uid = o.uid;
        }
        Some(u)
    }
}
