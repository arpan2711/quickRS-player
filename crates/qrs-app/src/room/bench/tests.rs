//! The bench's rules, and nothing lost by them: every way a rig can leave the page, and the version before reading what
//! this one wrote (`previous`).

use std::cell::Cell;

use super::earlier::{self, Earlier};
use super::*;
use crate::pedalboard as pb;
use crate::soundlinks::CaptureFact;
use qrs_audio::board::{Block, level};
use qrs_formats::Arrangement;
use qrs_formats::rig::RigTone;

thread_local! {
    /// This PC has no captures: every one on a rig is gone. (The tests' library is never opened.)
    pub static NO_CAPTURES: Cell<bool> = const { Cell::new(false) };
}

const T: f64 = 1_800_000_000.0;
const SID: &str = "reptilia_p.psarc|Reptilia";

/// The version before P63, reading and writing (its code as it was; `scene_of`, `state_for` and `keep_scene` of its room).
mod previous {
    use qrs_audio::board::{Board, Kind};
    use qrs_library::{Config, UserData};
    use serde_json::{Map, Value, json};

    const SCENES: usize = 4;

    #[derive(Clone, Debug)]
    pub struct Rig {
        pub name: String,
        pub slot: u8,
        pub based_on: String,
        pub board: Board,
        pub scenes: [Option<Board>; SCENES],
        pub names: [String; SCENES],
        pub level_app: Option<f32>,
    }

    impl Rig {
        pub fn from_json(v: &Value) -> Option<Rig> {
            let name = v.get("name")?.as_str()?.trim().to_string();
            if name.is_empty() {
                return None;
            }
            let board = v.get("board").map(Board::from_json).unwrap_or_default();
            let noted = v.get("level_app").and_then(Value::as_f64).map(|l| l as f32);
            Some(Rig {
                name,
                slot: v
                    .get("slot")
                    .and_then(Value::as_u64)
                    .map(|s| s.min(4) as u8)
                    .unwrap_or(0),
                based_on: v
                    .get("based_on")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                scenes: scenes_from(v.get("scenes")),
                names: names_from(v.get("scene_names")),
                level_app: match v.get("level_by").and_then(Value::as_str) {
                    Some("quickrs") => Some(board.level_db),
                    Some(_) => None,
                    None if board.level_db.abs() < 0.006 => Some(0.0),
                    None => noted,
                },
                board,
            })
        }

        /// What it plays when it's put on.
        pub fn sound_board(&self) -> Board {
            match &self.scenes[0] {
                Some(s) => scene_board(&self.board, s),
                None => self.board.clone(),
            }
        }
    }

    fn names_from(v: Option<&Value>) -> [String; SCENES] {
        let mut n: [String; SCENES] = Default::default();
        if let Some(a) = v.and_then(Value::as_array) {
            for (i, x) in a.iter().take(SCENES).enumerate() {
                n[i] = x.as_str().unwrap_or("").chars().take(24).collect();
            }
        }
        n
    }

    fn scenes_from(v: Option<&Value>) -> [Option<Board>; SCENES] {
        let mut out: [Option<Board>; SCENES] = Default::default();
        if let Some(a) = v.and_then(Value::as_array) {
            for (i, x) in a.iter().take(SCENES).enumerate() {
                if x.is_object() {
                    out[i] = Some(Board::from_json(x));
                }
            }
        }
        out
    }

    fn scene_board(rig: &Board, scene: &Board) -> Board {
        let same = rig.blocks.len() == scene.blocks.len()
            && rig
                .blocks
                .iter()
                .zip(&scene.blocks)
                .all(|(x, y)| x.model == y.model && x.asset == y.asset);
        if !same {
            return scene.renewed();
        }
        let mut out = rig.clone();
        for (b, s) in out.blocks.iter_mut().zip(&scene.blocks) {
            b.on = s.on;
            b.v = s.v;
        }
        out
    }

    pub fn saved(ud: &UserData) -> Vec<Rig> {
        let a = ud.other.get("room_rigs").and_then(Value::as_array);
        a.map(|a| a.iter().filter_map(Rig::from_json).collect())
            .unwrap_or_default()
    }

    #[derive(Clone, Debug, Default)]
    pub struct RoomState {
        pub rig: Option<String>,
        pub based_on: String,
        pub scene: usize,
        pub scenes: [Option<Board>; SCENES],
        pub names: [String; SCENES],
    }

    impl RoomState {
        pub fn load(cfg: &Config) -> RoomState {
            let Some(v) = cfg.get("room") else {
                return RoomState::default();
            };
            RoomState {
                rig: v
                    .get("rig")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(String::from),
                based_on: v
                    .get("based_on")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                scene: v
                    .get("scene")
                    .and_then(Value::as_u64)
                    .map(|s| (s as usize).min(SCENES - 1))
                    .unwrap_or(0),
                scenes: scenes_from(v.get("scenes")),
                names: names_from(v.get("scene_names")),
            }
        }

        pub fn save(&self, cfg: &mut Config) {
            let mut m = Map::new();
            m.insert("rig".into(), json!(self.rig.clone().unwrap_or_default()));
            m.insert("based_on".into(), json!(self.based_on));
            m.insert("scene".into(), json!(self.scene));
            let s = self.scenes.iter();
            m.insert(
                "scenes".into(),
                s.map(|b| b.as_ref().map_or(Value::Null, Board::to_json))
                    .collect(),
            );
            m.insert("scene_names".into(), json!(self.names.to_vec()));
            cfg.set("room", Value::Object(m));
        }
    }

    pub fn board(cfg: &Config) -> Board {
        cfg.get("tone_board").map(Board::from_json).unwrap_or_default()
    }

    /// Its room opened and left: the scene playing kept, `room` written without what it doesn't know.
    pub fn visit(cfg: &mut Config) {
        let mut s = RoomState::load(cfg);
        s.scenes[s.scene] = Some(board(cfg));
        s.save(cfg);
    }

    /// A sound of the list put on in it.
    pub fn load(cfg: &mut Config, r: &Rig) {
        cfg.set("tone_board", r.sound_board().to_json());
        cfg.set("tone_board_level_app", json!(r.level_app));
        RoomState {
            rig: Some(r.name.clone()),
            based_on: r.based_on.clone(),
            scene: 0,
            scenes: r.scenes.clone(),
            names: r.names.clone(),
        }
        .save(cfg);
    }

    /// Ctrl S on the sound it's on (`save_now`, `store`: keys it doesn't know stay).
    pub fn save_now(ud: &mut UserData, cfg: &mut Config, t: f64) {
        visit(cfg);
        let s = RoomState::load(cfg);
        let name = s.rig.expect("on a sound");
        let list = ud.other["room_rigs"].as_array_mut().unwrap();
        let v = list
            .iter_mut()
            .find(|v| v["name"].as_str() == Some(name.as_str()))
            .unwrap();
        v["board"] = board(cfg).to_json();
        v["scenes"] = s
            .scenes
            .iter()
            .map(|b| b.as_ref().map_or(Value::Null, Board::to_json))
            .collect();
        v["saved"] = json!(t);
        ud.save();
    }

    pub fn amp(b: &Board) -> Option<&'static str> {
        let on = |x: &&qrs_audio::board::Block| x.on && x.def().kind == Kind::Amp;
        b.blocks.iter().find(on).map(|x| x.def().id)
    }
}

/// Someone's files, in a folder of their own.
struct Home {
    ud: UserData,
    cfg: Config,
}

impl Home {
    fn new(name: &str) -> Home {
        let id = (std::process::id(), qrs_audio::board::new_uid());
        let d = std::env::temp_dir().join(format!("qrs-bench-{name}-{}-{}", id.0, id.1));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Home {
            ud: UserData::load(d.join("userdata.json")),
            cfg: Config::load(d.join("config.json")),
        }
    }

    /// Both files written and read again.
    fn again(&mut self) {
        self.cfg.save().unwrap();
        self.ud = UserData::load(self.ud.path.clone());
        self.cfg = Config::load(self.cfg.path.clone());
    }

    fn open(&mut self) -> Bench {
        open(&mut self.ud, &mut self.cfg, T)
    }

    fn now(&self) -> Board {
        page(&self.cfg).0
    }

    /// A knob turned on the page, kept as the `Rack` keeps it.
    fn turn(&mut self, by: f32) -> Board {
        let mut b = self.now();
        turned(&mut b, by);
        pb::set_my_board(&mut self.cfg, &b);
        b
    }

    fn put_on(&mut self, b: &mut Bench, p: Picked, t: f64) -> Option<Board> {
        put_on_page(&mut self.ud, &mut self.cfg, b, p, t)
    }

    fn save(&mut self, b: &mut Bench, named: Option<&Named>, t: f64) -> Result<String, NotSaved> {
        let now = self.now();
        let s = save(
            &list(&self.ud),
            b,
            Now {
                board: &now,
                level_app: pb::my_level_app(&self.cfg),
            },
            named,
            t,
        )?;
        write(&mut self.ud, &s.writes, t);
        *b = s.bench;
        keep_bench(&mut self.cfg, &list(&self.ud), b);
        Ok(s.name)
    }

    fn rig(&self, name: &str) -> Rig {
        find(&list(&self.ud), name)
            .unwrap_or_else(|| panic!("{name} is there"))
            .clone()
    }

    fn names(&self) -> Vec<String> {
        list(&self.ud).into_iter().map(|r| r.name).collect()
    }

    /// `b` is somewhere it can be had back from.
    fn has(&self, b: &Board, t: f64) -> bool {
        let is = |x: &Board| rigs::same_but_level(x, b);
        is(&self.now())
            || list(&self.ud).iter().any(|r| is(&rigs::scene_of(r, 0)))
            || earlier::kept(&self.ud, t).iter().any(|e| is(&e.rig.board))
    }
}

/// The first knob with a dial, moved (round its range, so it always moves).
fn turned(b: &mut Board, by: f32) {
    let x = &mut b.blocks[0];
    // (a dial: a switch turned a little is where it was)
    let dial = |k: &qrs_audio::board::KnobDef| !matches!(k.unit, qrs_audio::board::Unit::Choice(_));
    let i = x.def().knobs.iter().position(dial).unwrap();
    let k = &x.def().knobs[i];
    let span = k.hi - k.lo;
    x.v[i] = k.lo + (x.v[i] - k.lo + by / 10.0 * span).rem_euclid(span);
}

fn preset(name: &str) -> Board {
    starter(name).unwrap().1.clone()
}

fn mine(name: &str, board: Board) -> Rig {
    Rig {
        name: name.into(),
        level_app: Some(board.level_db),
        board,
        saved: T - 1000.0,
        ..Default::default()
    }
}

fn ready(name: &str) -> Picked {
    Picked::ready(name).unwrap()
}

/// A rig with two scenes of its own beside the first.
fn with_scenes(name: &str) -> Rig {
    let mut r = mine(name, preset("Crunch"));
    let (mut solo, mut soft) = (r.board.clone(), r.board.clone());
    solo.blocks[0].set("gain", 9.0);
    soft.blocks[0].set("gain", 2.0);
    r.scenes = [Some(r.board.clone()), Some(soft), Some(solo), None];
    r.names[2] = "Solo".into();
    r
}

// -- the bench ---------------------------------------------------------------------------------------------------------

#[test]
fn a_changed_rig_left_behind_is_in_mine_as_not_saved() {
    let mut h = Home::new("left");
    let mut b = h.open();
    assert_eq!(
        (&b.from, b.name.as_str()),
        (&From::Ready("Clean".into()), "Clean")
    );
    assert!(h.names().is_empty(), "nothing changed: nothing kept");
    h.put_on(&mut b, ready("Crunch"), T).unwrap();
    assert!(h.names().is_empty());
    assert_eq!(b.name, "Crunch");
    assert!(!b.changed(&h.now()));
    let changed = h.turn(2.0);
    assert!(b.changed(&h.now()));
    h.put_on(&mut b, ready("Lead"), T + 1.0).unwrap();
    assert_eq!(h.names(), ["Crunch (not saved)"]);
    assert!(!b.changed(&h.now()));
    h.again();
    let r = h.rig("Crunch (not saved)");
    assert!(rigs::same_sound(&r.board, &changed) && r.draft.is_some());
    assert_eq!(r.based_on, "Crunch");
    // it comes back changed, on what it came from, and leaves again without a second copy
    h.put_on(&mut b, Picked::mine(&r), T + 2.0).unwrap();
    assert_eq!(
        (b.name.as_str(), &b.from),
        ("Crunch", &From::Ready("Crunch".into()))
    );
    assert!(b.changed(&h.now()) && rigs::same_sound(&b.base, &preset("Crunch")));
    let before = h.ud.other["room_rigs"].clone();
    h.put_on(&mut b, ready("Metal"), T + 3.0).unwrap();
    assert_eq!(h.ud.other["room_rigs"], before);
    assert!(earlier::kept(&h.ud, T).is_empty());
}

#[test]
fn one_draft_per_origin() {
    let mut h = Home::new("one");
    let mut b = h.open();
    h.put_on(&mut b, ready("Crunch"), T);
    let one = h.turn(2.0);
    h.put_on(&mut b, ready("Crunch"), T + 1.0).unwrap();
    assert!(rigs::same_sound(&h.now(), &preset("Crunch")), "as we made it");
    let two = h.turn(4.0);
    h.put_on(&mut b, ready("Lead"), T + 2.0);
    assert_eq!(h.names(), ["Crunch (not saved)"]);
    assert!(rigs::same_sound(&h.rig("Crunch (not saved)").board, &two));
    // the one it took the place of is a click away
    let e = earlier::kept(&h.ud, T);
    assert_eq!(e.len(), 1);
    assert!(rigs::same_sound(&e[0].rig.board, &one));
    h.put_on(&mut b, Picked::earlier(&e[0]), T + 3.0).unwrap();
    assert!(rigs::same_sound(&h.now(), &one));
    assert_eq!(b.from, From::Ready("Crunch".into()));
    h.put_on(&mut b, ready("Lead"), T + 4.0);
    assert!(h.has(&one, T + 4.0) && h.has(&two, T + 4.0));
    assert_eq!(h.names(), ["Crunch (not saved)"]);
    // more work on the same draft isn't another change of it
    let r = h.rig("Crunch (not saved)");
    h.put_on(&mut b, Picked::mine(&r), T + 5.0);
    let n = earlier::kept(&h.ud, T).len();
    h.turn(1.0);
    h.put_on(&mut b, ready("Lead"), T + 6.0);
    assert_eq!(earlier::kept(&h.ud, T).len(), n);
}

/// Two rigs built from nothing are two rigs.
#[test]
fn rigs_built_from_nothing_never_take_each_others_place() {
    let mut h = Home::new("new");
    let mut b = h.open();
    let mut made = Vec::new();
    for (i, n) in ["Blues", "Fuzz", "Jangle"].iter().enumerate() {
        h.put_on(&mut b, Picked::empty(), T + i as f64).unwrap();
        assert_eq!((b.name.as_str(), b.changed(&Board::default())), (NEW_RIG, false));
        let own = preset(n);
        pb::set_my_board(&mut h.cfg, &own);
        made.push(own);
    }
    h.put_on(&mut b, ready("Clean"), T + 9.0);
    assert_eq!(
        h.names(),
        [
            "New rig (not saved)",
            "New rig (not saved) 2",
            "New rig (not saved) 3"
        ]
    );
    for (r, m) in list(&h.ud).iter().zip(&made) {
        assert!(rigs::same_sound(&r.board, m));
    }
    // an empty one is nothing to keep, and what plays after it is the first ready-made rig
    h.put_on(&mut b, Picked::empty(), T + 10.0);
    leave(&mut h.ud, &mut h.cfg, &mut b, T + 11.0);
    h.again();
    assert_eq!(h.names().len(), 3);
    let b = h.open();
    assert_eq!(b.from, From::Ready("Clean".into()));
    assert!(!b.changed(&pb::my_board(&h.cfg)));
    assert_eq!(h.names().len(), 3);
}

/// The draft's own row, clicked while it's on the page, isn't an older state of it.
#[test]
fn a_draft_clicked_while_it_is_on_keeps_its_last_changes() {
    let mut h = Home::new("own");
    let mut b = h.open();
    h.put_on(&mut b, ready("Crunch"), T);
    let kept = h.turn(2.0);
    leave(&mut h.ud, &mut h.cfg, &mut b, T);
    let r = h.rig(b.draft.as_ref().unwrap());
    let more = h.turn(1.0);
    assert!(h.put_on(&mut b, Picked::mine(&r), T).is_none(), "it's on");
    assert!(rigs::same_sound(&h.now(), &more));
    // but after Put back that row is the change again
    pb::set_my_board(&mut h.cfg, &put_back(&b));
    h.put_on(&mut b, Picked::mine(&r), T).unwrap();
    assert!(rigs::same_sound(&h.now(), &kept));
    assert_eq!(h.names(), ["Crunch (not saved)"]);
}

#[test]
fn put_back_is_one_undo_step() {
    let mut h = Home::new("back");
    rigs::store(&mut h.ud, &mine("Lead one", preset("Lead")));
    let mut b = h.open();
    let r = h.rig("Lead one");
    h.put_on(&mut b, Picked::mine(&r), T);
    h.turn(3.0);
    leave(&mut h.ud, &mut h.cfg, &mut b, T);
    // (one board for the whole step, with ids of its own)
    let back = put_back(&b);
    assert!(rigs::same_sound(&back, &r.board) && !b.changed(&back));
    assert!(
        back.blocks
            .iter()
            .zip(&b.base.blocks)
            .all(|(x, y)| x.uid != y.uid)
    );
    // left like that, the draft goes, and its change is still to be had
    let draft = h.rig(b.draft.as_ref().unwrap());
    pb::set_my_board(&mut h.cfg, &back);
    h.put_on(&mut b, ready("Clean"), T);
    assert_eq!(h.names(), ["Lead one"]);
    assert!(h.has(&draft.board, T));
}

/// What a save writes over or drops, and isn't in what's saved, is on the earlier list.
#[test]
fn a_save_keeps_what_it_takes_the_place_of() {
    // a change put back, then the rig as it came saved under a name: the change
    let mut h = Home::new("save-back");
    let mut b = h.open();
    h.put_on(&mut b, ready("Crunch"), T);
    let change = h.turn(3.0);
    leave(&mut h.ud, &mut h.cfg, &mut b, T);
    pb::set_my_board(&mut h.cfg, &put_back(&b));
    let named = |replace| Named {
        name: "Mine A".into(),
        replace,
        ..Default::default()
    };
    h.save(&mut b, Some(&named(false)), T).unwrap();
    assert_eq!(h.names(), ["Mine A"]);
    assert!(h.has(&change, T));
    // another rig saved over, though it sounds as this one did when it was put on
    let was = h.rig("Mine A").board;
    h.put_on(&mut b, ready("Crunch"), T + 1.0);
    h.turn(5.0);
    h.save(&mut b, Some(&named(true)), T + 1.0).unwrap();
    assert_eq!(h.names(), ["Mine A"]);
    assert!(h.has(&was, T + 1.0));
}

#[test]
fn save_on_a_ready_made_rig_makes_a_mine_rig_and_leaves_ours_alone() {
    let mut h = Home::new("save");
    let mut b = h.open();
    h.put_on(&mut b, ready("Crunch"), T);
    h.turn(2.0);
    leave(&mut h.ud, &mut h.cfg, &mut b, T);
    let now = h.now();
    assert_eq!(h.save(&mut b, None, T), Err(NotSaved::NoName));
    let named = |name: &str, replace: bool| Named {
        name: name.into(),
        tags: vec!["Rock".into()],
        color: 4,
        star: true,
        replace,
    };
    assert_eq!(
        h.save(&mut b, Some(&named("  My crunch ", false)), T).unwrap(),
        "My crunch"
    );
    assert_eq!(h.names(), ["My crunch"], "and the draft is that rig now");
    let r = h.rig("My crunch");
    assert!(rigs::same_sound(&r.board, &now) && r.draft.is_none() && r.starred());
    assert_eq!(
        (r.based_on.as_str(), r.color, r.tags[0].as_str()),
        ("Crunch", 4, "Rock")
    );
    assert!(rigs::same_sound(&ready("Crunch").board, &preset("Crunch")));
    assert!(!b.changed(&h.now()) && b.from == From::Mine("My crunch".into()));
    // over itself, and never over another without being told to
    let two = h.turn(1.0);
    assert_eq!(h.save(&mut b, None, T).unwrap(), "My crunch");
    assert!(rigs::same_sound(&h.rig("my CRUNCH").board, &two));
    h.put_on(&mut b, ready("Blues"), T);
    let taken = h.save(&mut b, Some(&named("MY crunch", false)), T);
    assert_eq!(taken, Err(NotSaved::Taken("My crunch".into())));
    h.save(&mut b, Some(&named("MY crunch", true)), T).unwrap();
    assert!(rigs::same_sound(&h.rig("My crunch").board, &preset("Blues")));
    assert!(h.has(&two, T), "the one that was saved over");
    // nothing in it: nothing to save
    let on = put_on(&[], None, Picked::empty(), T).unwrap();
    let none = Now {
        board: &on.board,
        level_app: None,
    };
    let e = save(&[], &on.bench, none, Some(&named("Air", false)), T);
    assert_eq!(e.err(), Some(NotSaved::Empty));
}

/// The rig was saved from somewhere else (a song, another draft of it) since this one was taken from it.
#[test]
fn saving_an_old_change_over_a_newer_rig_keeps_the_newer_one() {
    let mut h = Home::new("newer");
    rigs::store(&mut h.ud, &mine("L", preset("Lead")));
    let mut b = h.open();
    let r = h.rig("L");
    h.put_on(&mut b, Picked::mine(&r), T);
    h.turn(2.0);
    h.put_on(&mut b, Picked::mine(&r), T);
    let newer = h.turn(5.0);
    h.save(&mut b, None, T).unwrap();
    assert_eq!(h.names(), ["L", "L (not saved)"], "the other change stays");
    let old = h.rig("L (not saved)");
    h.put_on(&mut b, Picked::mine(&old), T);
    h.save(&mut b, None, T).unwrap();
    assert_eq!(h.names(), ["L"]);
    assert!(h.has(&newer, T));
    // deleted while its change is on the page: Ctrl S asks for a name, and nothing of it is lost
    h.turn(1.0);
    soundlinks::delete(&mut h.ud, "L");
    assert_eq!(h.save(&mut b, None, T), Err(NotSaved::NoName));
    let now = h.now();
    h.put_on(&mut b, ready("Clean"), T);
    assert!(h.has(&now, T));
    assert_eq!(h.names(), ["L (not saved)"]);
}

/// The version before cuts a name to 40 letters when it saves over it: a longer one would be another rig's.
#[test]
fn a_drafts_name_is_never_too_long_or_anybody_elses() {
    let long = "The long name of a rig that fills it all";
    assert_eq!(long.chars().count(), NAME_MAX);
    let mut list = vec![
        mine(long, preset("Lead")),
        mine("Crunch (not saved)", preset("Blues")),
    ];
    let now = {
        let mut b = preset("Fuzz");
        turned(&mut b, 1.0);
        b
    };
    for i in 0..12 {
        for from in [From::New, From::Mine(long.into()), From::Ready("Crunch".into())] {
            let b = Bench {
                name: if let From::Ready(n) = &from {
                    n.clone()
                } else {
                    long.into()
                },
                from,
                base: preset("Lead"),
                ..Default::default()
            };
            let mut now = now.clone();
            now.blocks[0].v[0] = i as f32 / 4.0;
            let now = Now {
                board: &now,
                level_app: None,
            };
            let (name, w) = park(&list, &b, now, T);
            let name = name.unwrap();
            assert!(name.chars().count() <= NAME_MAX, "{name}");
            let r = w.store.unwrap();
            match list.iter_mut().find(|o| o.name == r.name) {
                Some(o) => {
                    assert!(o.draft.is_some(), "{name} is a rig of theirs");
                    *o = r;
                }
                None => list.push(r),
            }
        }
    }
    assert!(rigs::same_sound(&list[0].board, &preset("Lead")));
    assert!(rigs::same_sound(&list[1].board, &preset("Blues")));
}

/// A song on a draft: the draft is that song's sound now, and a rig like any other.
#[test]
fn a_draft_a_song_plays_is_never_written_over_or_dropped() {
    let mut h = Home::new("song-draft");
    let mut b = h.open();
    h.put_on(&mut b, ready("Crunch"), T);
    let one = h.turn(2.0);
    leave(&mut h.ud, &mut h.cfg, &mut b, T);
    soundlinks::link(&mut h.ud, SID, "lead", "Rep_dist", "Crunch (not saved)");
    let b0 = b.clone();
    // changed further, left
    let two = h.turn(1.0);
    h.put_on(&mut b, ready("Lead"), T);
    assert_eq!(h.names(), ["Crunch (not saved)", "Crunch (not saved) 2"]);
    assert!(rigs::same_sound(&h.rig("Crunch (not saved)").board, &one));
    assert!(rigs::same_sound(&h.rig("Crunch (not saved) 2").board, &two));
    // put back, left
    let base = put_back(&b0);
    let now = Now {
        board: &base,
        level_app: b0.level_app,
    };
    let (_, w) = park(&list(&h.ud), &b0, now, T);
    assert!(w.drop.is_none() && w.store.is_none());
}

#[test]
fn undo_comes_back_with_a_draft() {
    let mut h = Home::new("undo");
    let mut b = h.open();
    h.put_on(&mut b, ready("Crunch"), T);
    let before = h.now();
    let now = h.turn(2.0);
    let mut undos = Undos::default();
    h.put_on(&mut b, ready("Lead"), T);
    let steps = Undo {
        board: now.clone(),
        undo: vec![(before.clone(), "Gain".into())],
        redo: Vec::new(),
    };
    undos.leave("Crunch (not saved)", steps.clone());
    let r = h.rig("Crunch (not saved)");
    let mut back = h.put_on(&mut b, Picked::mine(&r), T).unwrap();
    let u = undos.back(b.draft.as_ref().unwrap(), &mut back).unwrap();
    assert!(rigs::same_sound(&u.undo[0].0, &before));
    let uids = |b: &Board| b.blocks.iter().map(|x| x.uid).collect::<Vec<_>>();
    assert_eq!(
        uids(&back),
        uids(&now),
        "undo changes that board, it doesn't swap it"
    );
    assert!(undos.back("Crunch (not saved)", &mut back).is_none(), "once");
    // saved over in the version before since: those steps are another rig's
    undos.leave("Crunch (not saved)", steps);
    turned(&mut back, 1.0);
    assert!(undos.back("crunch (NOT saved)", &mut back).is_none());
}

#[test]
fn stars_are_the_slots_of_before_and_then_your_own() {
    let mut h = Home::new("stars");
    let mut r = mine("Slotted", preset("Lead"));
    r.slot = 2;
    rigs::store(&mut h.ud, &r);
    rigs::store(&mut h.ud, &mine("Plain", preset("Blues")));
    let of = |n: &str| From::Mine(n.into());
    let song = |title: &str| From::Song {
        sid: SID.into(),
        part: "Lead".into(),
        key: "Rep_dist".into(),
        title: title.into(),
    };
    assert!(starred(&h.ud, &of("slotted")) && !starred(&h.ud, &of("Plain")));
    let before = h.ud.other.clone();
    set_star(&mut h.ud, &of("Slotted"), true);
    assert_eq!(h.ud.other, before, "nothing to write");
    for f in [
        of("Plain"),
        From::Ready("Clean".into()),
        song("Reptilia \u{b7} dist"),
    ] {
        assert!(!starred(&h.ud, &f));
        set_star(&mut h.ud, &f, true);
        assert!(starred(&h.ud, &f));
    }
    assert!(starred(&h.ud, &song("another title")));
    assert_eq!(
        h.ud.other["rig_stars"],
        json!(["ready:Clean", format!("song:{SID}|lead|Rep_dist")])
    );
    h.again();
    set_star(&mut h.ud, &From::Ready("Clean".into()), false);
    set_star(&mut h.ud, &of("Slotted"), false);
    h.again();
    assert!(!starred(&h.ud, &From::Ready("Clean".into())) && !starred(&h.ud, &of("Slotted")));
    assert!(starred(&h.ud, &of("Plain")));
    assert_eq!(h.rig("Slotted").slot, 2, "the version before still has its slot");
    // a star stays through a save
    let mut p = h.rig("Plain");
    p.board = preset("Fuzz");
    rigs::store(&mut h.ud, &p);
    assert!(starred(&h.ud, &of("Plain")));
    // and nothing is starred by being new
    set_star(&mut h.ud, &From::New, true);
    assert!(!starred(&h.ud, &From::New));
}

#[test]
fn a_mine_rig_is_linked_to_the_song_and_any_other_copied() {
    let list = vec![mine("L", preset("Lead"))];
    let p = Picked::mine(&list[0]);
    let now = |b| Now {
        board: b,
        level_app: None,
    };
    assert_eq!(
        use_in_song(&list, &p.bench, now(&p.board)),
        InSong::Link("L".into())
    );
    let mut b = p.board.clone();
    turned(&mut b, 1.0);
    assert_eq!(
        use_in_song(&list, &p.bench, now(&b)),
        InSong::Copy(b.clone(), None)
    );
    let c = ready("Clean");
    assert!(matches!(
        use_in_song(&list, &c.bench, now(&c.board)),
        InSong::Copy(..)
    ));
    assert!(
        matches!(use_in_song(&[], &p.bench, now(&p.board)), InSong::Copy(..)),
        "deleted since"
    );
}

/// Trying rigs in a song (P63.4 calls it so): the song's own rig isn't put aside, a changed trial is.
#[test]
fn a_changed_trial_is_kept_and_the_songs_rig_is_not_the_rooms_to_keep() {
    let h = Home::new("trying");
    let mut arr = Arrangement::new("Lead");
    let v = r#"{"Key":"Rep_dist","ToneDescriptors":["$[1]DISTORTION"],
        "GearList":{"Amp":{"Key":"Amp_MarshallJCM800","KnobValues":{}}}}"#;
    arr.rig = vec![RigTone::from_json(&serde_json::from_str(v).unwrap()).unwrap()];
    let song = SongRig::new(&arr, SID, "Lead", &h.ud).unwrap();
    let b = Bench::of_song(&song, 0, "Reptilia").unwrap();
    assert!(b.name.starts_with("Reptilia \u{b7} ") && !b.changed(&song.tones[0].board));
    assert!(matches!(&b.from, From::Song { key, .. } if key == "Rep_dist"));
    let rigs = list(&h.ud);
    let on = put_on(&rigs, None, ready("Lead"), T).unwrap();
    assert!(on.writes.store.is_none() && on.writes.earlier.is_empty() && on.writes.drop.is_none());
    let mut trial = on.board.clone();
    turned(&mut trial, 2.0);
    let now = Now {
        board: &trial,
        level_app: on.level_app,
    };
    let (draft, w) = park(&rigs, &on.bench, now, T);
    assert_eq!(draft.as_deref(), Some("Lead (not saved)"));
    assert!(rigs::same_sound(&w.store.unwrap().board, &trial));
    // another song's rig, changed and saved, says where it's from
    let r = Rig {
        board: song.tones[0].own.clone(),
        ..Default::default()
    };
    let on = put_on(&rigs, None, Picked::song(b.from.clone(), &r), T).unwrap();
    let mut changed = on.board.clone();
    turned(&mut changed, 2.0);
    let now = Now {
        board: &changed,
        level_app: None,
    };
    let r = park(&rigs, &on.bench, now, T).1.store.unwrap();
    assert_eq!(
        (r.based_on.as_str(), r.from.unwrap().sid.as_str()),
        (b.name.as_str(), SID)
    );
}

// -- nothing is lost ---------------------------------------------------------------------------------------------------

#[test]
fn nothing_is_lost_walking_every_row_of_every_tab() {
    let mut h = Home::new("walk");
    rigs::store(&mut h.ud, &with_scenes("Scenes"));
    rigs::store(&mut h.ud, &mine("Two", preset("Blues")));
    let mut b = h.open();
    let song = Rig {
        board: preset("Fuzz"),
        ..Default::default()
    };
    let songs = ["a", "b"].map(|k| From::Song {
        sid: SID.into(),
        part: "lead".into(),
        key: k.into(),
        title: format!("Reptilia \u{b7} {k}"),
    });
    let mut rows: Vec<Picked> = rigs::starters().iter().map(|s| ready(s.0)).collect();
    rows.extend(songs.iter().map(|f| Picked::song(f.clone(), &song)));
    rows.extend(list(&h.ud).iter().map(Picked::mine));
    let mine_before = list(&h.ud);
    let n = rows.len();
    let mut made = Vec::new();
    for (i, p) in rows.into_iter().enumerate() {
        h.put_on(&mut b, p, T + i as f64).unwrap();
        made.push(h.turn(1.0 + i as f32 * 0.1));
    }
    h.put_on(&mut b, ready("Clean"), T);
    h.again();
    let rigs = list(&h.ud);
    for m in &made {
        assert!(
            rigs.iter()
                .any(|r| r.draft.is_some() && rigs::same_sound(&r.board, m))
        );
    }
    assert_eq!(rigs.iter().filter(|r| r.draft.is_some()).count(), n);
    for r in &mine_before {
        assert_eq!(&h.rig(&r.name).to_json(), &r.to_json(), "yours are as they were");
    }
    assert!(earlier::kept(&h.ud, T).is_empty(), "nothing had to give way");
}

/// Whatever is clicked in whatever order, with the version before opened in between: what was on the page, every rig and
/// every draft can still be had, and no saved rig changes unless it's saved over.
#[test]
fn nothing_is_lost_in_any_order() {
    // (600 of them pass; 152 found a rig saved over that wasn't kept)
    for seed in (1..=12u64).chain([152]) {
        let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut dice = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 20) as usize % n
        };
        let mut h = Home::new("dice");
        rigs::store(&mut h.ud, &with_scenes("Scenes"));
        rigs::store(&mut h.ud, &mine("Two", preset("Blues")));
        let mut b = h.open();
        for step in 0..40 {
            let t = T + step as f64 * 30.0;
            let page = h.now();
            let was = b.clone();
            let before = list(&h.ud);
            let mut over: Option<String> = None;
            let what = match dice(12) {
                0..=2 => {
                    let n = ["Clean", "Crunch", "Lead"][dice(3)];
                    h.put_on(&mut b, ready(n), t);
                    format!("put on {n}")
                }
                3..=5 => {
                    let r = &before[dice(before.len())];
                    h.put_on(&mut b, Picked::mine(r), t);
                    format!("put on {}", r.name)
                }
                6 => {
                    let e = earlier::kept(&h.ud, t);
                    if !e.is_empty() {
                        h.put_on(&mut b, Picked::earlier(&e[dice(e.len())]), t);
                    }
                    "an earlier one".into()
                }
                7 => {
                    h.put_on(&mut b, Picked::empty(), t);
                    pb::set_my_board(&mut h.cfg, &preset(["Jangle", "Metal"][dice(2)]));
                    "a new one".into()
                }
                8 => {
                    over = h.save(&mut b, None, t).ok();
                    format!("save {over:?}")
                }
                9 => {
                    let n = Named {
                        name: ["Mine A", "Two"][dice(2)].into(),
                        replace: dice(2) == 0,
                        ..Default::default()
                    };
                    over = h.save(&mut b, Some(&n), t).ok();
                    format!("save as {over:?}")
                }
                10 => {
                    pb::set_my_board(&mut h.cfg, &put_back(&b));
                    pb::set_my_level_app(&mut h.cfg, b.level_app);
                    // (a step you can undo: the page isn't left)
                    continue;
                }
                _ => {
                    // the room left; the version before puts something on, or only looks; back here
                    leave(&mut h.ud, &mut h.cfg, &mut b, t);
                    h.again();
                    let old = previous::saved(&h.ud);
                    if dice(2) == 0 && !old.is_empty() {
                        previous::load(&mut h.cfg, &old[dice(old.len())]);
                    } else {
                        previous::visit(&mut h.cfg);
                    }
                    b = open(&mut h.ud, &mut h.cfg, t);
                    "the version before".into()
                }
            };
            let say = || format!("seed {seed} step {step}: {what}");
            if worth_keeping(&was, &page) {
                assert!(h.has(&page, t), "{} lost the page", say());
            }
            // (a draft that was on the page and is changed further is that change now)
            let grew = |r: &Rig| was.draft.as_ref() == Some(&r.name) && worth_keeping(&was, &page);
            // (and a rig of yours you change and save is the one you saved)
            let saved = |r: &Rig| {
                over.as_deref() == Some(&r.name)
                    && was.from == From::Mine(r.name.clone())
                    && rigs::same_but_level(&was.base, &r.board)
            };
            for r in before.iter().filter(|r| !grew(r) && !saved(r)) {
                assert!(h.has(&rigs::scene_of(r, 0), t), "{} lost {}", say(), r.name);
                if r.draft.is_none() && over.as_deref() != Some(&r.name) {
                    assert_eq!(h.rig(&r.name).to_json(), r.to_json(), "{} {}", say(), r.name);
                }
            }
            if dice(3) > 0 && !h.now().blocks.is_empty() {
                h.turn(0.5 + dice(90) as f32 / 10.0);
            }
        }
        let mut names = h.names();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), h.names().len(), "no two of one name");
    }
}

// -- the version before, and back --------------------------------------------------------------------------------------

/// Files as someone's are: keys at every depth that nobody knows, a rig with scenes, one changed on its third scene.
fn like_theirs(name: &str) -> (Home, Value, Value) {
    let mut h = Home::new(name);
    let mut r = with_scenes("Reptilia lead, warmer").to_json();
    r["from_the_future"] = json!({"a": [1, {"b": null}]});
    let mut slotted = mine("Glass clean", preset("Clean"));
    slotted.slot = 1;
    let ud = json!({
        "favorites": ["a.psarc|A"],
        "playlists": {"Sunday": ["a.psarc|A"]},
        "scores": {},
        "recent": {"a.psarc|A": 1700000000.0},
        "rigs": {SID: {"lead": {"T1": preset("Fuzz").to_json()}}},
        "rig_sounds": {SID: {"lead": {"T2": "Glass clean"}}},
        "room_rigs": [r, slotted.to_json(), {"no_name": true}],
        "something_else": {"kept": [1, 2.5, "x", null]}
    });
    let s = with_scenes("Reptilia lead, warmer");
    let mut now = s.scenes[2].clone().unwrap();
    now.blocks[0].set("treble", 9.0);
    let mut old = previous::RoomState {
        rig: Some(s.name.clone()),
        based_on: "Crunch".into(),
        scene: 2,
        scenes: s.scenes.clone(),
        names: s.names.clone(),
    };
    old.scenes[2] = Some(now.clone());
    let mut cfg = Config {
        doc: json!({"library_dirs": ["x"], "board_follow": false, "tone_boards": {"Old": preset("Blues").to_json()}})
            .as_object()
            .unwrap()
            .clone(),
        ..Default::default()
    };
    cfg.set("tone_board", now.to_json());
    cfg.set("tone_board_level_app", json!(0.0));
    old.save(&mut cfg);
    std::fs::write(&h.ud.path, ud.to_string()).unwrap();
    std::fs::write(&h.cfg.path, Value::Object(cfg.doc.clone()).to_string()).unwrap();
    h.ud = UserData::load(h.ud.path.clone());
    h.cfg = Config::load(h.cfg.path.clone());
    (h, ud, Value::Object(cfg.doc))
}

#[test]
fn a_file_like_the_owners_opens_in_the_new_room_and_saves_every_key() {
    let (mut h, ud, cfg) = like_theirs("owner");
    let mut b = h.open();
    leave(&mut h.ud, &mut h.cfg, &mut b, T);
    h.again();
    let now = h.ud.to_json();
    for (k, v) in ud.as_object().unwrap().iter().filter(|(k, _)| *k != "room_rigs") {
        assert_eq!(now.get(k), Some(v), "{k}");
    }
    for (i, v) in ud["room_rigs"].as_array().unwrap().iter().enumerate() {
        assert_eq!(&now["room_rigs"][i], v, "rig {i}");
    }
    for (k, v) in cfg.as_object().unwrap().iter().filter(|(k, _)| *k != "room") {
        assert_eq!(h.cfg.get(k), Some(v), "{k}");
    }
    // the third scene was on, and changed: it's that scene's own rig, and Save goes there, not over the first scene
    assert_eq!(b.from, From::Mine("Reptilia lead, warmer \u{b7} Solo".into()));
    assert!(b.changed(&h.now()));
    h.save(&mut b, None, T).unwrap();
    let r = h.rig("Reptilia lead, warmer");
    assert_eq!(r.to_json(), with_scenes("Reptilia lead, warmer").to_json());
    // opened again, and again: nothing more
    let (u, c) = (h.ud.to_json(), h.cfg.doc.clone());
    for _ in 0..3 {
        h.again();
        let mut b = h.open();
        leave(&mut h.ud, &mut h.cfg, &mut b, T);
        assert_eq!(h.ud.to_json(), u);
        assert_eq!(h.cfg.doc, c);
    }
}

#[test]
fn the_previous_version_reads_what_the_new_room_wrote() {
    let (mut h, ..) = like_theirs("old-reads");
    let mut b = h.open();
    // a saved rig, changed: "rig X, edited", with X's own scenes and nobody else's
    h.put_on(&mut b, Picked::mine(&h.rig("Glass clean")), T);
    let now = h.turn(1.0);
    leave(&mut h.ud, &mut h.cfg, &mut b, T);
    h.again();
    let s = previous::RoomState::load(&h.cfg);
    assert_eq!((s.rig.as_deref(), s.scene), (Some("Glass clean"), 0));
    assert!(s.scenes.iter().all(Option::is_none));
    assert!(rigs::same_sound(&previous::board(&h.cfg), &now));
    let with = h.rig("Reptilia lead, warmer");
    h.put_on(&mut b, Picked::mine(&with), T);
    let s = previous::RoomState::load(&h.cfg);
    assert!(rigs::same_sound(
        s.scenes[2].as_ref().unwrap(),
        with.scenes[2].as_ref().unwrap()
    ));
    assert_eq!(s.names[2], "Solo");
    // one of ours, changed: not saved, based on it
    h.put_on(&mut b, ready("Crunch"), T);
    h.turn(1.0);
    leave(&mut h.ud, &mut h.cfg, &mut b, T);
    let s = previous::RoomState::load(&h.cfg);
    assert_eq!((s.rig, s.based_on.as_str()), (None, "Crunch"));
    // every entry this one lists, it lists too, and plays the same
    let (new, old) = (list(&h.ud), previous::saved(&h.ud));
    assert_eq!(new.len(), old.len());
    for (n, o) in new.iter().zip(&old) {
        assert_eq!((&n.name, n.slot, &n.names), (&o.name, o.slot, &o.names));
        assert!(rigs::same_sound(&rigs::scene_of(n, 0), &o.sound_board()));
        assert!(!o.name.is_empty() && previous::amp(&o.board).is_some());
    }
}

#[test]
fn a_draft_is_a_sound_to_the_previous_version() {
    let mut h = Home::new("draft-old");
    let mut b = h.open();
    h.put_on(&mut b, ready("Crunch"), T);
    let changed = h.turn(2.0);
    h.put_on(&mut b, ready("Lead"), T);
    h.again();
    let old = previous::saved(&h.ud);
    assert_eq!(old.len(), 1);
    assert_eq!(
        (old[0].name.as_str(), old[0].based_on.as_str()),
        ("Crunch (not saved)", "Crunch")
    );
    assert!(rigs::same_sound(&old[0].sound_board(), &changed));
    // put on there, and back here: it's still that draft
    previous::load(&mut h.cfg, &old[0]);
    h.again();
    let b = h.open();
    assert_eq!(b.from, From::Ready("Crunch".into()));
    assert_eq!(b.draft.as_deref(), Some("Crunch (not saved)"));
    assert_eq!(h.names().len(), 1);
    // saved over there: a rig, by its name, that nothing here writes over or drops
    let more = h.turn(1.0);
    previous::load(
        &mut h.cfg,
        &previous::Rig {
            board: more.clone(),
            ..old[0].clone()
        },
    );
    previous::save_now(&mut h.ud, &mut h.cfg, T + 50.0);
    h.again();
    let mut b = h.open();
    assert_eq!(b.from, From::Mine("Crunch (not saved)".into()));
    assert!(!b.changed(&h.now()));
    h.put_on(&mut b, ready("Crunch"), T);
    h.turn(4.0);
    h.put_on(&mut b, ready("Clean"), T);
    assert_eq!(h.names(), ["Crunch (not saved)", "Crunch (not saved) 2"]);
    assert!(rigs::same_sound(&h.rig("Crunch (not saved)").board, &more));
}

#[test]
fn scenes_become_rigs_once_and_stay_in_their_sound() {
    let mut h = Home::new("scenes");
    let r = with_scenes("Lead");
    rigs::store(&mut h.ud, &r);
    h.open();
    assert_eq!(h.names(), ["Lead", "Lead \u{b7} Scene 2", "Lead \u{b7} Solo"]);
    for (n, i) in [("Lead \u{b7} Scene 2", 1), ("Lead \u{b7} Solo", 2)] {
        let x = h.rig(n);
        assert!(rigs::same_sound(&x.board, &rigs::scene_of(&r, i)));
        assert_eq!((x.based_on.as_str(), x.draft.is_none()), ("Lead", true));
        assert!(x.scenes.iter().all(Option::is_none));
    }
    assert_eq!(h.rig("Lead").to_json(), r.to_json());
    let before = h.ud.to_json();
    h.again();
    h.open();
    assert_eq!(h.ud.to_json(), before);
    // the rig saved here: its other scenes are the ones they were, and don't come again
    let mut b = h.open();
    h.put_on(&mut b, Picked::mine(&h.rig("Lead")), T);
    h.turn(1.0);
    h.save(&mut b, None, T).unwrap();
    assert!(rigs::same_sound(
        h.rig("Lead").scenes[2].as_ref().unwrap(),
        r.scenes[2].as_ref().unwrap()
    ));
    h.open();
    assert_eq!(h.names().len(), 3);
    // a scene saved in the version before after that does come
    let list = h.ud.other["room_rigs"].as_array_mut().unwrap();
    list[0]["scenes"][3] = preset("Fuzz").to_json();
    list[0]["saved"] = json!(T + 99.0);
    h.open();
    assert_eq!(h.names()[3..], ["Lead \u{b7} Scene 4"]);
}

#[test]
fn a_deleted_scene_rig_does_not_come_back() {
    let mut h = Home::new("deleted");
    rigs::store(&mut h.ud, &with_scenes("Lead"));
    h.open();
    soundlinks::delete(&mut h.ud, "Lead \u{b7} Solo");
    h.again();
    h.open();
    assert_eq!(h.names(), ["Lead", "Lead \u{b7} Scene 2"]);
    // nor when the version before saves its rig again
    let r = previous::saved(&h.ud)[0].clone();
    previous::load(&mut h.cfg, &r);
    previous::save_now(&mut h.ud, &mut h.cfg, T + 5.0);
    h.again();
    h.open();
    assert_eq!(h.names(), ["Lead", "Lead \u{b7} Scene 2"]);
}

/// Scenes of a rig nobody saved, and scenes changed in the room and not saved: kept as drafts.
#[test]
fn the_scenes_being_worked_on_become_drafts_once() {
    let mut h = Home::new("working");
    let r = with_scenes("x");
    let [one, two, three, _] = r.scenes.clone();
    h.cfg.set("tone_board", two.clone().unwrap().to_json());
    previous::RoomState {
        rig: None,
        based_on: "Crunch".into(),
        scene: 1,
        scenes: [one, two.clone(), three.clone(), None],
        names: r.names.clone(),
    }
    .save(&mut h.cfg);
    let b = h.open();
    assert_eq!(b.from, From::Ready("Crunch".into()));
    let names = [
        "Crunch \u{b7} Scene 1 (not saved)",
        "Crunch \u{b7} Solo (not saved)",
        "Crunch (not saved)",
    ];
    assert_eq!(h.names(), names);
    assert!(rigs::same_sound(&h.rig(names[1]).board, &three.unwrap()));
    assert!(list(&h.ud).iter().all(|r| r.draft.is_some()));
    for _ in 0..3 {
        previous::visit(&mut h.cfg);
        h.again();
        h.open();
        assert_eq!(h.names(), names);
    }
    soundlinks::delete(&mut h.ud, names[1]);
    previous::visit(&mut h.cfg);
    h.open();
    assert_eq!(h.names(), [names[0], names[2]]);
}

#[test]
fn coming_back_from_the_previous_version_rebuilds_the_bench() {
    let mut h = Home::new("back-old");
    rigs::store(&mut h.ud, &mine("Mine", preset("Lead")));
    let mut b = h.open();
    // one after the other: what's on the page, and the bench that comes of it after a visit there
    let song = From::Song {
        sid: SID.into(),
        part: "lead".into(),
        key: "k".into(),
        title: "Reptilia \u{b7} k".into(),
    };
    let r = Rig {
        board: preset("Fuzz"),
        ..Default::default()
    };
    let rows = [
        ready("Crunch"),
        Picked::mine(&h.rig("Mine")),
        Picked::song(song, &r),
        Picked::empty(),
    ];
    for (i, p) in rows.into_iter().enumerate() {
        for turn in [false, true] {
            let new = p.bench.from == From::New;
            h.put_on(&mut b, p.clone(), T);
            if new {
                pb::set_my_board(&mut h.cfg, &preset("Jangle"));
            }
            if turn {
                h.turn(2.0 + i as f32);
            }
            leave(&mut h.ud, &mut h.cfg, &mut b, T);
            let now = h.now();
            let n = h.names().len();
            for _ in 0..3 {
                previous::visit(&mut h.cfg);
                h.again();
                assert!(load_bench(&h.cfg).is_none());
                let back = h.open();
                assert!(rigs::same_sound(&h.now(), &now), "what plays is never touched");
                assert_eq!(back.name, b.name);
                if turn || !matches!(b.from, From::Song { .. }) {
                    assert_eq!((&back.from, &back.draft), (&b.from, &b.draft));
                    assert_eq!(back.changed(&now), b.changed(&now));
                } else {
                    // (an unchanged song's rig: nobody says any more which song's, so it's kept as it is)
                    assert_eq!(back.from, From::New);
                }
                assert!(h.names().len() <= n + 1);
            }
            b = h.open();
        }
    }
    // something else put on there
    let r = previous::saved(&h.ud)[0].clone();
    previous::load(&mut h.cfg, &r);
    let b = h.open();
    assert_eq!(b.from, From::Mine("Mine".into()));
    assert!(!b.changed(&h.now()));
    // its rig deleted there, a name nobody knows, and files with nothing in them
    let mut h = Home::new("back-odd");
    h.cfg.set("tone_board", preset("Metal").to_json());
    previous::RoomState {
        rig: Some("Gone".into()),
        ..Default::default()
    }
    .save(&mut h.cfg);
    let b = h.open();
    assert_eq!((&b.from, b.name.as_str()), (&From::New, "Gone"));
    assert_eq!(h.names(), ["Gone (not saved)"]);
    let mut h = Home::new("back-bare");
    h.cfg.set("tone_board", preset("Metal").to_json());
    h.open();
    assert_eq!(h.names(), ["My rig (not saved)"]);
}

#[test]
fn a_rig_saved_here_plays_the_same_in_the_previous_version() {
    let mut h = Home::new("same");
    rigs::store(&mut h.ud, &with_scenes("Lead"));
    rigs::store(&mut h.ud, &mine("Plain", preset("Blues")));
    let mut b = h.open();
    for n in ["Lead", "Plain"] {
        h.put_on(&mut b, Picked::mine(&h.rig(n)), T);
        let now = h.turn(3.0);
        h.save(&mut b, None, T).unwrap();
        h.again();
        let old = previous::saved(&h.ud).into_iter().find(|r| r.name == n).unwrap();
        assert!(rigs::same_sound(&old.sound_board(), &now), "{n}");
        assert!(rigs::same_sound(&Picked::mine(&h.rig(n)).board, &now), "{n}");
    }
    // and a whole other chain, saved over it
    h.put_on(&mut b, ready("Fuzz"), T);
    let over = Named {
        name: "Lead".into(),
        replace: true,
        ..Default::default()
    };
    h.save(&mut b, Some(&over), T).unwrap();
    let old = previous::saved(&h.ud)[0].sound_board();
    assert!(rigs::same_sound(&old, &preset("Fuzz")));
}

/// userdata.json couldn't be read (another program had it): nothing is worked out from rigs that aren't there.
#[test]
fn an_unreadable_file_changes_nothing() {
    let (mut h, ..) = like_theirs("unreadable");
    h.ud = UserData {
        path: h.ud.path.clone(),
        unreadable: Some("in use".into()),
        ..Default::default()
    };
    let cfg = h.cfg.doc.clone();
    let b = h.open();
    assert!(!b.changed(&h.now()));
    assert_eq!(h.cfg.doc, cfg);
    assert!(h.ud.other.is_empty());
}

#[test]
fn what_nobody_knows_is_kept_and_never_written_over() {
    let d = Draft::from_json(&json!({"from": {"kind": "from the future"}})).unwrap();
    assert_eq!(d.from, From::New);
    assert!(Draft::from_json(&json!(true)).is_none());
    for f in [
        From::New,
        From::Ready("Clean".into()),
        From::Mine("A".into()),
        From::Song {
            sid: SID.into(),
            part: "lead".into(),
            key: "k".into(),
            title: "t".into(),
        },
    ] {
        assert_eq!(From::from_json(&f.to_json()), f);
        assert_eq!(f.same(&f), f != From::New);
    }
}

// -- no captures on this PC --------------------------------------------------------------------------------------------

/// A rig on captures: a pedal and an amp with its cab in it, each with (or without) the song's own piece beside it.
fn on_captures(own: bool) -> Rig {
    let file = |id: &str, asset: u32| {
        let mut b = Block::of(id).unwrap();
        b.asset = asset;
        b
    };
    let off = |id: &str| {
        let mut b = Block::of(id).unwrap();
        b.on = false;
        b
    };
    let mut v = vec![file("pedal_nam", 940_001)];
    if own {
        v.push(off("rodent"));
    }
    v.push(file("amp_nam", 940_002));
    if own {
        v.push(off("amp_lead").with("gain", 8.0));
    }
    v.push(off("cab_4x12"));
    v.push(Block::of("plate").unwrap());
    let fact = |asset: u32, kind: &str, model: &str| CaptureFact {
        asset,
        kind: kind.into(),
        name: format!("Their {kind}"),
        file: format!("{asset} x.nam"),
        model: Some(model.into()),
        ..Default::default()
    };
    Rig {
        captures: vec![
            fact(940_001, "pedal", "green"),
            fact(940_002, "nam", "amp_crunch"),
        ],
        lufs: Some(level::TARGET_LUFS),
        ..mine("On captures", Board::new(v))
    }
}

#[test]
fn a_rig_whose_capture_is_gone_still_plays() {
    NO_CAPTURES.set(true);
    for (own, facts, plays) in [
        (true, true, ["rodent", "amp_lead"]),
        (false, true, ["green", "amp_crunch"]),
        // (saved before what its captures are was kept)
        (true, false, ["rodent", "amp_lead"]),
        (false, false, ["green", "amp_clean"]),
    ] {
        let mut h = Home::new("gone");
        let mut r = on_captures(own);
        if !facts {
            r.captures.clear();
        }
        rigs::store(&mut h.ud, &r);
        let kept = h.ud.other["room_rigs"].clone();
        let r = h.rig("On captures");
        let mut b = h.open();
        let whole = |p: &Picked| {
            let on: Vec<&Block> = p.board.blocks.iter().filter(|x| x.on).collect();
            assert!(on.iter().all(|x| !x.def().file));
            let ids: Vec<&str> = on.iter().map(|x| x.def().id).collect();
            assert_eq!(ids[..2], plays);
            assert!(ids.contains(&"plate") && ids.iter().any(|i| i.starts_with("cab_")));
            let l = level::board_lufs(&p.board, false);
            assert!(l.is_finite() && l > -60.0, "it sounds: {l}");
            assert_eq!(p.stand_ins.len(), 2);
            assert!(!p.bench.changed(&p.board), "and that isn't a change of yours");
            let line = stand_in_line(&p.stand_ins);
            assert!(line.contains("aren't on this PC: playing our "), "{line}");
        };
        // yours, a song's, an earlier one
        whole(&Picked::mine(&r));
        let song = From::Song {
            sid: SID.into(),
            part: "lead".into(),
            key: "k".into(),
            title: "Reptilia \u{b7} k".into(),
        };
        whole(&Picked::song(song, &r));
        // put on and left: nothing written anywhere
        h.put_on(&mut b, Picked::mine(&r), T).unwrap();
        leave(&mut h.ud, &mut h.cfg, &mut b, T);
        h.put_on(&mut b, ready("Clean"), T).unwrap();
        assert_eq!(h.ud.other["room_rigs"], kept);
        // changed: the change is kept beside it, and Ctrl S doesn't write our pieces over the captures
        h.put_on(&mut b, Picked::mine(&r), T).unwrap();
        let now = h.turn(1.0);
        assert_eq!(
            h.save(&mut b, None, T),
            Err(NotSaved::Taken("On captures".into()))
        );
        h.put_on(&mut b, ready("Clean"), T).unwrap();
        assert_eq!(h.ud.other["room_rigs"][0], kept[0]);
        assert!(rigs::same_sound(&h.rig("On captures (not saved)").board, &now));
        assert!(stand_ins(&h.rig("On captures (not saved)")).is_empty());
    }
    // all here: nothing to say
    assert!(stand_ins(&mine("x", preset("Lead"))).is_empty());
    assert_eq!(stand_in_line(&[]), "");
    assert_eq!(
        stand_in_line(&["JCM 800".into()]),
        "That capture isn't on this PC: playing our JCM 800"
    );
    NO_CAPTURES.set(false);
}

#[test]
fn a_draft_on_captures_that_are_gone_stays_as_it_is() {
    let mut h = Home::new("gone-draft");
    let r = on_captures(true);
    // (made where the captures are)
    let b = Bench {
        from: From::Ready("Lead".into()),
        name: "Lead".into(),
        base: preset("Lead"),
        ..Default::default()
    };
    let now = Now {
        board: &r.board,
        level_app: None,
    };
    let mut rig = park(&[], &b, now, T).1.store.unwrap();
    rig.captures = r.captures.clone();
    let e = Earlier::of_rig(&rig, T);
    rigs::store(&mut h.ud, &rig);
    NO_CAPTURES.set(true);
    let kept = h.ud.other["room_rigs"][0].clone();
    let d = h.rig("Lead (not saved)");
    let mut b = h.open();
    // put on, looked at, left
    h.put_on(&mut b, Picked::mine(&d), T).unwrap();
    h.put_on(&mut b, ready("Clean"), T).unwrap();
    // put on and put back
    h.put_on(&mut b, Picked::mine(&d), T).unwrap();
    pb::set_my_board(&mut h.cfg, &put_back(&b));
    h.put_on(&mut b, ready("Clean"), T).unwrap();
    // changed; and another change of the same rig
    h.put_on(&mut b, Picked::mine(&d), T).unwrap();
    let one = h.turn(1.0);
    h.put_on(&mut b, ready("Lead"), T).unwrap();
    let two = h.turn(2.0);
    h.put_on(&mut b, ready("Clean"), T).unwrap();
    assert_eq!(h.names(), ["Lead (not saved)", "Lead (not saved) 2"]);
    assert_eq!(h.ud.other["room_rigs"][0], kept);
    assert!(h.has(&one, T) && h.has(&two, T));
    // the same one from the earlier list
    let p = Picked::earlier(&e);
    assert!(p.board.blocks.iter().filter(|x| x.on).all(|x| !x.def().file));
    assert_eq!(p.stand_ins.len(), 2);
    assert_eq!(e.rig.captures, r.captures, "it still knows what they were");
    NO_CAPTURES.set(false);
}

/// Every row there is, on a PC with no captures: ours only, and no word of them in any name or line.
#[test]
fn with_no_captures_every_rig_is_our_gear_and_no_line_says_capture() {
    NO_CAPTURES.set(true);
    let mut h = Home::new("none");
    rigs::store(&mut h.ud, &with_scenes("Lead"));
    let mut b = h.open();
    let mut words: Vec<String> = Vec::new();
    for (i, (n, _)) in rigs::starters().iter().enumerate() {
        let p = ready(n);
        assert!(p.stand_ins.is_empty());
        assert!(p.board.blocks.iter().all(|x| !x.def().file), "{n}");
        h.put_on(&mut b, p, T);
        let was = h.now();
        h.turn(1.0 + i as f32 / 5.0);
        let now = h.now();
        let now = Now {
            board: &now,
            level_app: None,
        };
        let e = Earlier::of(&b, now, T).unwrap();
        assert!(!e.label.is_empty() && !rigs::same_sound(&was, &e.rig.board));
        words.push(e.label);
    }
    leave(&mut h.ud, &mut h.cfg, &mut b, T);
    words.extend(
        list(&h.ud)
            .iter()
            .flat_map(|r| [r.name.clone(), r.based_on.clone()]),
    );
    assert!(words.len() > 40);
    for w in words {
        let l = w.to_lowercase();
        assert!(!l.contains("capture") && !w.contains("NAM"), "{w}");
    }
    NO_CAPTURES.set(false);
}

// -- the earlier list --------------------------------------------------------------------------------------------------

fn sounded(from: &str, f: impl FnOnce(&mut Board), t: f64) -> Option<Earlier> {
    let p = ready(from);
    let mut now = p.board.clone();
    f(&mut now);
    Earlier::of(
        &p.bench,
        Now {
            board: &now,
            level_app: p.level_app,
        },
        t,
    )
}

fn swap(b: &mut Board, from: &str, to: &str) {
    let i = b.blocks.iter().position(|x| x.def().id == from).unwrap();
    b.blocks[i] = b.blocks[i].changed_to(qrs_audio::board::catalog::find(to).unwrap());
}

#[test]
fn an_earlier_rig_says_what_differs_from_the_one_it_came_from() {
    let name = |id: &str| Block::of(id).unwrap().def().name;
    let label = |from: &str, f: &dyn Fn(&mut Board)| sounded(from, f, T).unwrap().label;
    let got = label("Crunch", &|b| {
        b.blocks[0].set("treble", 7.0);
        swap(b, "amp_crunch", "amp_chime");
    });
    assert_eq!(got, format!("Crunch: {}, Treble 7", name("amp_chime")));
    // a pedal's knob with its name, one that's off, one that came, one that went
    let got = label("Lead", &|b| {
        b.blocks[0].set("drive", 5.5);
        let i = b.blocks.iter().position(|x| x.def().id == "plate").unwrap();
        b.blocks[i].on = false;
    });
    let want = format!("Lead: {} off, {} Drive 5.5", name("plate"), name("green"));
    assert_eq!(got, want);
    let got = label("Lead", &|b| {
        b.blocks.remove(0);
        b.blocks.push(Block::of("hall").unwrap());
    });
    assert_eq!(got, format!("Lead: {} added, no {}", name("hall"), name("green")));
    // moved, the level, and more than fits
    let got = label("Lead", &|b| {
        let x = b.blocks.pop().unwrap();
        b.blocks.insert(0, x);
    });
    assert_eq!(got, format!("Lead: {} moved", name("plate")));
    assert_eq!(label("Lead", &|b| b.level_db += 3.0), "Lead: Level +3.0 dB");
    let got = label("Crunch", &|b| {
        for (k, v) in [
            ("gain", 1.0),
            ("bass", 1.0),
            ("mid", 1.0),
            ("treble", 1.0),
            ("presence", 1.0),
        ] {
            b.blocks[0].set(k, v);
        }
    });
    assert!(
        got.starts_with("Crunch: Gain 1, Bass 1, ") && got.ends_with(" and 2 more"),
        "{got}"
    );
    // built from nothing: what's in it
    let now = Board::new(vec![
        Block::of("amp_clean").unwrap(),
        Block::of("cab_2x12").unwrap(),
    ]);
    let e = Earlier::of(
        &Picked::empty().bench,
        Now {
            board: &now,
            level_app: None,
        },
        T,
    );
    let want = format!("New rig: {}, {}", name("amp_clean"), name("cab_2x12"));
    assert_eq!(e.unwrap().label, want);
    // as it came: it's where it came from
    assert!(sounded("Crunch", |_| {}, T).is_none());
    assert!(sounded("Crunch", |b| *b = Board::default(), T).is_none());
}

#[test]
fn the_earlier_list_is_twelve_a_week_newest_first_and_no_two_alike() {
    let mut h = Home::new("earlier");
    let e = |i: usize, t: f64| sounded("Crunch", |b| turned(b, 0.5 + i as f32 * 0.3), t).unwrap();
    for i in 0..15 {
        earlier::remember(&mut h.ud, &e(i, T + i as f64), T + i as f64);
    }
    h.again();
    let got = earlier::kept(&h.ud, T + 20.0);
    assert_eq!(got.len(), earlier::MOST);
    assert_eq!(got[0], {
        let mut x = e(14, T + 14.0);
        // (read from a file: other block ids)
        x.rig = got[0].rig.clone();
        x
    });
    assert!(got.windows(2).all(|w| w[0].at > w[1].at));
    // one that's there already comes to the top
    earlier::remember(&mut h.ud, &e(5, T + 30.0), T + 30.0);
    let got = earlier::kept(&h.ud, T + 30.0);
    assert_eq!((got.len(), got[0].at), (earlier::MOST, T + 30.0));
    let same = |x: &&Earlier| rigs::same_sound(&x.rig.board, &got[0].rig.board);
    assert_eq!(got.iter().filter(same).count(), 1);
    // a week on
    let late = T + 13.5 + earlier::WEEK;
    assert_eq!(earlier::kept(&h.ud, late).len(), 2);
    assert!(earlier::kept(&h.ud, T + 31.0 + earlier::WEEK).is_empty());
    // the rows: not the one on the page, nor one that is a rig of yours
    let rigs = [mine("x", got[1].rig.board.clone())];
    let rows = earlier::rows(got.clone(), &rigs, &got[0].rig.board);
    assert_eq!(rows, got[2..]);
    // put on, it plays as it did and goes back to what it came from
    let mut b = h.open();
    h.put_on(&mut b, Picked::earlier(&got[2]), T).unwrap();
    assert!(rigs::same_sound(&h.now(), &got[2].rig.board));
    assert!(b.changed(&h.now()) && rigs::same_sound(&put_back(&b), &preset("Crunch")));
}
