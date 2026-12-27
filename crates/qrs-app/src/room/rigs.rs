//! The amp room's sounds and scenes (PLAN.md P22.2, D47). New code (no Python source).
//!
//! - userdata.json `room_rigs`: the sounds you saved, a list of {name, tags, color, slot, based_on, board, scenes,
//!   scene_names, saved}, and since P56.3 lufs, captures and from (`soundlinks`, where songs' links to them are). (`rigs` is a song's tones as you changed them, D26.) Kept with the playlists, so it goes where they go.
//! - config.json `tone_board` is the rig in the room (your own board: the player's MINE is the same board), and
//!   `room` = {rig, based_on, scene, scenes} what the room had when you left it: the saved sound it is (its name),
//!   what it was based on, the scene playing and the four scenes. The last rig reopens when you come back.
//! - P63.1 (the new room, `bench`): a sound with a `draft` is a rig that was changed and never saved, waiting in the
//!   list; `star` is its star. `room` gains `v: 2` and where the rig came from (`bench::keep_bench`); written by
//!   anything else (`RoomState::save`: the player's list; the version before) those are gone again, and
//!   the new room works them out afresh.
//!
//! A scene keeps which blocks are on and their knobs (as a board's JSON). Scenes of the same chain switch in place:
//! the settings go onto the rig block by block, the uids stay, and the engine changes knobs and bypasses (no gap). A
//! sound loaded into a scene brings its own chain; switching to it is a new board (the engine's 30 ms crossfade).

use qrs_audio::board::{self, Board};
use qrs_library::{Config, UserData};
use serde_json::{Map, Value, json};

use super::bench::Draft;
use crate::soundlinks::{self, CaptureFact, Origin};

pub const SCENES: usize = 4;
/// A scene's name when the user hasn't named it (B9: fixed "Clean / Crunch / Lead / Ambient" promised sounds that
/// weren't there).
pub fn scene_label(names: &[String; SCENES], i: usize) -> String {
    match names.get(i).map(|s| s.trim()) {
        Some(n) if !n.is_empty() => n.to_string(),
        _ => format!("Scene {}", i + 1),
    }
}
/// A sound's colour choices (the save sheet's swatches).
pub const COLOURS: [[u8; 3]; 8] = [
    [74, 139, 224],
    [62, 196, 109],
    [242, 181, 60],
    [240, 100, 90],
    [138, 107, 224],
    [63, 182, 201],
    [232, 106, 166],
    [232, 226, 210],
];
/// A saved sound.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rig {
    pub name: String,
    pub tags: Vec<String>,
    /// Index into `COLOURS`.
    pub color: usize,
    /// Favourite slot 1-4 (0: none).
    pub slot: u8,
    pub based_on: String,
    pub board: Board,
    pub scenes: [Option<Board>; SCENES],
    /// The scenes' names as the user gave them ("" = not named; P53.6: they were the room's, so every sound loaded
    /// took the last one's).
    pub names: [String; SCENES],
    pub saved: f64,
    /// How loud its board played when it was saved (LUFS on the reference DI; None: not measured).
    pub lufs: Option<f32>,
    /// The level quickRS gave its board (P61, D922; None: the level is yours). A board still at it was never set by hand.
    /// Kept as `level_by` ("quickrs" or "you", round 3: said, not read off the number); a sound saved before that is
    /// quickRS's at this level, or at 0 (`level_app_from`).
    pub level_app: Option<f32>,
    /// What its captures are (`store` fills them in).
    pub captures: Vec<CaptureFact>,
    /// The song's tone it was saved from.
    pub from: Option<Origin>,
    /// It was changed and never saved: where it came from (P63.1; None: a rig you saved).
    pub draft: Option<Draft>,
    /// Its star, as you set it (P63.1; None: never set, and a favourite slot reads as one: `starred`).
    pub star: Option<bool>,
}

impl Rig {
    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "name": self.name,
            "tags": self.tags,
            "color": self.color,
            "slot": self.slot,
            "based_on": self.based_on,
            "board": self.board.to_json(),
            "scenes": scenes_json(&self.scenes),
            "scene_names": self.names.to_vec(),
            "saved": self.saved,
        });
        if let Some(l) = self.lufs {
            v["lufs"] = json!(soundlinks::tenths(l));
        }
        if let Some(l) = self.level_app {
            v["level_app"] = json!(level_json(l));
        }
        v["level_by"] = json!(level_by(self.levelled_here()));
        if !self.captures.is_empty() {
            v["captures"] = soundlinks::facts_json(&self.captures);
        }
        if let Some(f) = &self.from {
            v["from"] = f.to_json();
        }
        if let Some(d) = &self.draft {
            v["draft"] = d.to_json();
        }
        if let Some(s) = self.star {
            v["star"] = json!(s);
        }
        v
    }

    pub fn from_json(v: &Value) -> Option<Rig> {
        let name = v.get("name")?.as_str()?.trim().to_string();
        if name.is_empty() {
            return None;
        }
        Some(Rig {
            name,
            tags: v
                .get("tags")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|t| t.as_str().map(String::from)).collect())
                .unwrap_or_default(),
            color: v
                .get("color")
                .and_then(Value::as_u64)
                .map(|c| (c as usize).min(COLOURS.len() - 1))
                .unwrap_or(0),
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
            board: v.get("board").map(Board::from_json).unwrap_or_default(),
            scenes: scenes_from(v.get("scenes")),
            names: names_from(v.get("scene_names")),
            saved: v.get("saved").and_then(Value::as_f64).unwrap_or(0.0),
            lufs: soundlinks::lufs_from(v),
            level_app: level_app_from(
                v,
                v.get("board").map(Board::from_json).unwrap_or_default().level_db,
            ),
            captures: soundlinks::facts_from(v.get("captures")),
            from: v.get("from").and_then(Origin::from_json),
            draft: v.get("draft").and_then(Draft::from_json),
            star: v.get("star").and_then(Value::as_bool),
        })
    }

    /// It has a star: set, or one of the favourite slots of before P63.
    pub fn starred(&self) -> bool {
        self.star.unwrap_or(self.slot > 0)
    }

    /// Nobody set its level by hand: it goes to the loudness every sound has (`soundlinks::fit`, D922).
    pub fn levelled_here(&self) -> bool {
        self.level_app.is_some_and(|l| at_level(&self.board, l))
    }

    /// Its blocks in order, as names: "Squeeze › Mean Green › Perspex 100".
    pub fn chain(&self) -> String {
        chain_text(&self.board)
    }
}

/// Whose a kept board's level is, as its JSON says it (`level_by`).
pub fn level_by(quickrs: bool) -> &'static str {
    if quickrs { "quickrs" } else { "you" }
}

/// What a kept board's JSON says of whose its level is (None: kept before round 3, it doesn't say).
pub fn level_by_of(v: &Value) -> Option<bool> {
    v.get("level_by").and_then(Value::as_str).map(|b| b == "quickrs")
}

/// The level quickRS gave a saved sound whose board is at `level`: as it says (`level_by`); one saved before that is
/// quickRS's at the level it noted, or at 0, where nobody had set one. (Round 3 L1: a level set by hand to exactly 0 was
/// taken for quickRS's on every reading; now it's said when it's saved.)
fn level_app_from(v: &Value, level: f32) -> Option<f32> {
    let noted = v.get("level_app").and_then(Value::as_f64).map(|l| l as f32);
    match level_by_of(v) {
        Some(true) => Some(level),
        Some(false) => None,
        None if level.abs() < 0.006 => Some(0.0),
        None => noted,
    }
}

/// A level as a board's JSON has it.
pub fn level_json(l: f32) -> f64 {
    (l as f64 * 100.0).round() / 100.0
}

/// The board's level is `l` (as kept: to 0.01 dB).
pub fn at_level(b: &Board, l: f32) -> bool {
    (b.level_db - l).abs() < 0.006
}

pub fn chain_text(b: &Board) -> String {
    b.blocks
        .iter()
        .map(|x| {
            if x.on {
                x.def().name.to_string()
            } else {
                format!("{} (off)", x.def().name)
            }
        })
        .collect::<Vec<_>>()
        .join(" \u{203a} ")
}

/// What a rig is found by besides its name: its pieces, what each is modelled on, its captures' own names.
pub fn found_by(b: &Board) -> String {
    let mut s = chain_text(b);
    for x in &b.blocks {
        s.push(' ');
        s.push_str(&match crate::player::board::Rack::file_name(x) {
            Some(n) if x.asset != 0 => n,
            _ => x.def().after.to_string(),
        });
    }
    s
}

pub fn scenes_json(s: &[Option<Board>; SCENES]) -> Value {
    Value::Array(
        s.iter()
            .map(|b| b.as_ref().map(Board::to_json).unwrap_or(Value::Null))
            .collect(),
    )
}

/// Scene names from JSON (24 characters at most each).
pub fn names_from(v: Option<&Value>) -> [String; SCENES] {
    let mut n: [String; SCENES] = Default::default();
    if let Some(a) = v.and_then(Value::as_array) {
        for (i, x) in a.iter().take(SCENES).enumerate() {
            n[i] = x.as_str().unwrap_or("").chars().take(24).collect();
        }
    }
    n
}

pub fn scenes_from(v: Option<&Value>) -> [Option<Board>; SCENES] {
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

/// The sounds you saved (in the order saved; ones this version can't read are kept in the file as they were).
pub fn saved(ud: &UserData) -> Vec<Rig> {
    ud.other
        .get("room_rigs")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Rig::from_json).collect())
        .unwrap_or_default()
}

/// Keep a sound (replacing one of the same name, any case); a favourite slot it takes is freed on the others. What
/// its captures are is written with it; keys the stored one has that this version doesn't know stay (P56.3).
pub fn store(ud: &mut UserData, rig: &Rig) {
    put(ud, rig);
    ud.save();
}

/// What the captures on a rig are: from the library, else as it already says. A draft's base has some of its own (Put
/// back and Compare play it, on another computer too).
pub fn facts(rig: &Rig) -> Vec<CaptureFact> {
    crate::captures::with(|l| {
        let mut out = soundlinks::facts_of(rig, &l.items, &rig.captures);
        if let Some(d) = &rig.draft {
            let base = Rig {
                board: d.base.clone(),
                ..Default::default()
            };
            for f in soundlinks::facts_of(&base, &l.items, &rig.captures) {
                if !out.iter().any(|o| o.asset == f.asset) {
                    out.push(f);
                }
            }
        }
        out
    })
}

/// `store`, not saved yet (several at once).
pub fn put(ud: &mut UserData, rig: &Rig) {
    let mut list: Vec<Value> = ud
        .other
        .get("room_rigs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let same = |v: &Value| {
        v.get("name")
            .and_then(Value::as_str)
            .is_some_and(|n| n.trim().eq_ignore_ascii_case(rig.name.trim()))
    };
    if rig.slot > 0 {
        for v in list.iter_mut() {
            if !same(v) && v.get("slot").and_then(Value::as_u64) == Some(rig.slot as u64) {
                v["slot"] = json!(0);
            }
        }
    }
    let at = list.iter().position(same);
    let old = at.and_then(|i| Rig::from_json(&list[i]));
    let mut rig = rig.clone();
    rig.captures = facts(&rig);
    // (another board than the one measured: its loudness is measured again, `soundlinks::measure_later`)
    if old.as_ref().is_some_and(|o| !same_sound(&o.board, &rig.board)) {
        rig.lufs = None;
    }
    let new = rig.to_json();
    match at.and_then(|i| list.get_mut(i)) {
        Some(Value::Object(m)) => {
            m.remove("lufs");
            m.remove("level_app");
            m.remove("level_by");
            m.remove("captures");
            m.remove("draft");
            m.remove("star");
            if let Value::Object(new) = new {
                m.extend(new);
            }
        }
        _ => list.push(new),
    }
    ud.other.insert("room_rigs".into(), Value::Array(list));
}

pub fn delete(ud: &mut UserData, name: &str) {
    if let Some(a) = ud.other.get_mut("room_rigs").and_then(Value::as_array_mut) {
        a.retain(|v| {
            !v.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.trim().eq_ignore_ascii_case(name.trim()))
        });
        ud.save();
    }
}

/// A sound matches a search: every word is in its name, tags, what it's based on or its chain (`words`
/// lower case).
pub fn matches(r: &Rig, words: &[&str]) -> bool {
    let hay = format!("{} {} {} {}", r.name, r.tags.join(" "), r.based_on, r.chain()).to_lowercase();
    words.iter().all(|w| hay.contains(w))
}

/// Your sounds as a list shows them: the favourite slots 1-4 first (in slot order), then the rest in the order
/// saved; only those matching `query` (see `matches`). Indices into `list`.
pub fn listed(list: &[Rig], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut out: Vec<usize> = (0..list.len()).filter(|&i| matches(&list[i], &words)).collect();
    // (a stable sort: slot 0 after 1-4, the saved order kept within)
    out.sort_by_key(|&i| match list[i].slot {
        0 => u8::MAX,
        s => s,
    });
    out
}

/// What a saved sound plays when it's put on: its board, its first scene's settings on it when it has one (as the
/// room loads a sound).
pub fn sound_board(r: &Rig) -> Board {
    scene_sound(r, 0)
}

/// What a saved sound plays here on scene `scene`: its board with that scene's settings on it, when it has the scene
/// (its captures found in this library, or our models of them: `soundlinks::fit`).
pub fn scene_sound(r: &Rig, scene: usize) -> Board {
    scene_of(&soundlinks::fit(r), scene)
}

/// `scene_sound` of the sound as it's saved.
pub fn scene_of(r: &Rig, scene: usize) -> Board {
    match r.scenes.get(scene).and_then(Option::as_ref) {
        Some(s) => scene_board(&r.board, s),
        None => r.board.clone(),
    }
}

/// The rig `now`, on scene `scene`, is the saved sound as saved (P53.6: the room's EDITED compared with the board of
/// whichever scene it was saved on, so a sound saved on scene 2 read as edited when loaded on scene 1). A scene the
/// sound doesn't have keeps what was playing, so any of its scenes counts there.
pub fn unedited(r: &Rig, scene: usize, now: &Board) -> bool {
    // (or as it's kept: one put on before its level was evened, D922)
    if same_sound(&scene_sound(r, scene), now) || same_sound(&scene_of(r, scene), now) {
        return true;
    }
    r.scenes.get(scene).is_some_and(Option::is_none)
        && (0..SCENES).any(|i| r.scenes[i].is_some() && same_sound(&scene_sound(r, i), now))
}

/// The room's state with a saved sound put on (at its first scene).
pub fn state_for(r: &Rig) -> RoomState {
    let r = &soundlinks::fit(r);
    RoomState {
        rig: Some(r.name.clone()),
        based_on: r.based_on.clone(),
        scene: 0,
        scenes: r.scenes.clone(),
        names: r.names.clone(),
    }
}

/// The starting rigs (`board::presets`), built once (P53.6: the Sounds list built all 18 for every row it drew,
/// every frame).
pub fn starters() -> &'static [(&'static str, Board)] {
    static S: std::sync::OnceLock<Vec<(&'static str, Board)>> = std::sync::OnceLock::new();
    S.get_or_init(board::presets)
}

/// A name not taken yet ("Glass clean", "Glass clean 2", ...).
pub fn fresh_name(list: &[Rig], base: &str) -> String {
    let taken = |n: &str| list.iter().any(|r| r.name.eq_ignore_ascii_case(n));
    if !taken(base) {
        return base.to_string();
    }
    (2..)
        .map(|i| format!("{base} {i}"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| base.to_string())
}

/// Two boards sound the same: the same blocks, on or off, knobs and level (uids aside).
pub fn same_sound(a: &Board, b: &Board) -> bool {
    a.to_json() == b.to_json()
}

/// `same_sound` but for the level (quickRS moves that by itself, D922).
pub fn same_but_level(a: &Board, b: &Board) -> bool {
    a.blocks.len() == b.blocks.len()
        && a.blocks
            .iter()
            .zip(&b.blocks)
            .all(|(x, y)| x.model == y.model && x.to_json() == y.to_json())
}

/// The room as you left it (config.json `room`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoomState {
    /// The saved sound the rig is (its name), if any.
    pub rig: Option<String>,
    pub based_on: String,
    /// The scene playing (0-3).
    pub scene: usize,
    pub scenes: [Option<Board>; SCENES],
    /// The scenes' names as the user gave them ("" = not named: "Scene 2").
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
        m.insert("scenes".into(), scenes_json(&self.scenes));
        m.insert("scene_names".into(), json!(self.names.to_vec()));
        cfg.set("room", Value::Object(m));
    }
}

/// The same models with the same captures in the same order (a scene of this chain: switching to it is in place). A
/// different capture on a block is another chain: the engine crossfades to it (B9).
pub fn same_chain(a: &Board, b: &Board) -> bool {
    a.blocks.len() == b.blocks.len()
        && a.blocks
            .iter()
            .zip(&b.blocks)
            .all(|(x, y)| x.model == y.model && x.asset == y.asset)
}

/// What playing scene `scene` makes of the rig `rig`: the same chain, its settings put on in place (the rig's
/// uids: the engine changes knobs and bypasses, no gap); another chain (a sound loaded into the scene), that board
/// (the engine crossfades over 30 ms).
pub fn scene_board(rig: &Board, scene: &Board) -> Board {
    if same_chain(rig, scene) {
        apply_scene(rig, scene)
    } else {
        scene.renewed()
    }
}

/// A scene's on/off and knobs on the rig: a block takes the scene's settings from the block at the same place when
/// it's the same model (else the first unused one of that model); blocks the scene doesn't have keep theirs. The
/// uids, the chain and the level stay the rig's.
pub fn apply_scene(rig: &Board, scene: &Board) -> Board {
    let mut out = rig.clone();
    let mut used = vec![false; scene.blocks.len()];
    for (i, b) in out.blocks.iter_mut().enumerate() {
        let same = |s: &board::Block| s.model == b.model && s.asset == b.asset;
        let at = if scene.blocks.get(i).is_some_and(same) && !used[i] {
            Some(i)
        } else {
            (0..scene.blocks.len()).find(|&j| !used[j] && same(&scene.blocks[j]))
        };
        if let Some(j) = at {
            used[j] = true;
            b.on = scene.blocks[j].on;
            b.v = scene.blocks[j].v;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Round 3 L1: a level set by hand to exactly 0 dB was quickRS's on every reading. A sound says whose its level is when
    /// it's saved; one saved before that reads as it did.
    #[test]
    fn a_sound_says_whose_its_level_is() {
        let of = |level: f32, extra: Value| {
            let mut b = Board::new(Vec::new());
            b.level_db = level;
            let mut v = json!({"name": "A", "board": b.to_json()});
            v.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            Rig::from_json(&v).unwrap()
        };
        // saved before: at 0, or at the level quickRS noted, it's quickRS's
        assert!(of(0.0, json!({})).levelled_here());
        assert!(of(-2.3, json!({"level_app": -2.3})).levelled_here());
        assert!(!of(-2.5, json!({"level_app": -2.3})).levelled_here());
        assert!(!of(-2.5, json!({})).levelled_here());
        // a hand on the knob, to 0: yours, said so, and still yours read again
        let mut r = of(-2.3, json!({"level_app": -2.3}));
        r.board.level_db = 0.0;
        assert!(!r.levelled_here());
        let v = r.to_json();
        assert_eq!(v["level_by"], "you");
        assert!(!Rig::from_json(&v).unwrap().levelled_here());
        // ... and quickRS's own says so too
        let v = of(-2.3, json!({"level_app": -2.3})).to_json();
        assert_eq!(v["level_by"], "quickrs");
        assert!(Rig::from_json(&v).unwrap().levelled_here());
    }

    #[test]
    fn a_scene_with_another_capture_is_another_chain() {
        let mut a = Board::new(vec![
            board::Block::of("amp_nam").unwrap(),
            board::Block::of("cab_ir").unwrap(),
        ]);
        a.blocks[0].asset = 1;
        let mut b = a.clone();
        assert!(same_chain(&a, &b));
        b.blocks[0].asset = 2;
        // (B9: capture B in a scene used to play capture A)
        assert!(!same_chain(&a, &b));
        let out = scene_board(&a, &b);
        assert_eq!(out.blocks[0].asset, 2);
        assert_eq!(scene_label(&Default::default(), 1), "Scene 2");
        let mut names: [String; SCENES] = Default::default();
        names[0] = "Verse".into();
        assert_eq!(scene_label(&names, 0), "Verse");
    }

    fn ud() -> UserData {
        let dir = std::env::temp_dir().join(format!("qrs-room-{}", board::new_uid()));
        std::fs::create_dir_all(&dir).unwrap();
        UserData::load(dir.join("userdata.json"))
    }

    fn rig(name: &str) -> Rig {
        let (_, b) = board::presets().swap_remove(1);
        let mut scenes: [Option<Board>; SCENES] = Default::default();
        let mut s = b.clone();
        s.blocks[0].on = false;
        scenes[2] = Some(s);
        Rig {
            name: name.into(),
            tags: vec!["Indie".into(), "Lead".into()],
            color: 2,
            slot: 2,
            based_on: "Reptilia · Lead".into(),
            board: b,
            scenes,
            names: [String::new(), String::new(), "Solo".into(), String::new()],
            saved: 1_700_000_000.0,
            ..Default::default()
        }
    }

    #[test]
    fn rigs_round_trip_through_userdata() {
        let mut u = ud();
        let r = rig("Reptilia lead, warmer");
        store(&mut u, &r);
        let back = UserData::load(u.path.clone());
        let got = saved(&back);
        assert_eq!(got.len(), 1);
        let g = &got[0];
        assert_eq!(g.name, r.name);
        assert_eq!(g.tags, r.tags);
        assert_eq!((g.color, g.slot), (2, 2));
        assert_eq!(g.based_on, r.based_on);
        assert!(same_sound(&g.board, &r.board));
        assert!(g.scenes[0].is_none() && g.scenes[2].is_some());
        assert!(same_sound(
            g.scenes[2].as_ref().unwrap(),
            r.scenes[2].as_ref().unwrap()
        ));
        // the same name again replaces it; a slot taken moves
        let mut r2 = rig("Other");
        r2.slot = 2;
        store(&mut u, &r2);
        let mut r3 = r.clone();
        r3.tags = vec!["Rock".into()];
        r3.name = "reptilia lead, WARMER".into();
        store(&mut u, &r3);
        let got = saved(&UserData::load(u.path.clone()));
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].tags, vec!["Rock".to_string()]);
        assert_eq!(got[0].slot, 2);
        assert_eq!(got[1].slot, 0, "the other sound gave up slot 2");
        delete(&mut u, "Other");
        assert_eq!(saved(&UserData::load(u.path.clone())).len(), 1);
    }

    #[test]
    fn an_old_userdata_file_loads_and_saves_unchanged() {
        // a userdata.json from before the room: every key it had comes back as it was, and nothing is added
        let dir = std::env::temp_dir().join(format!("qrs-room-old-{}", board::new_uid()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("userdata.json");
        let old = json!({
            "favorites": ["a.psarc|A"],
            "playlists": {"Sunday": ["a.psarc|A"]},
            "scores": {},
            "recent": {"a.psarc|A": 1700000000.0},
            "rigs": {"a.psarc|A": {"lead": {"T1": {"blocks": [], "level": 0.0}}}},
            "something_else": {"kept": true}
        });
        std::fs::write(&path, old.to_string()).unwrap();
        let mut u = UserData::load(&path);
        assert!(saved(&u).is_empty());
        u.save();
        let again: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        for (k, v) in old.as_object().unwrap() {
            assert_eq!(again.get(k), Some(v), "{k} kept as it was");
        }
        assert!(again.get("room_rigs").is_none());
        // a sound saved later leaves the song tones (`rigs`) alone
        store(&mut u, &rig("New"));
        let again: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(again.get("rigs"), old.get("rigs"));
        assert_eq!(again["room_rigs"].as_array().map(Vec::len), Some(1));
    }

    #[test]
    fn a_scene_sets_on_and_knobs_and_keeps_the_rig() {
        let (_, b) = board::presets().swap_remove(1);
        let rig = b.renewed();
        let mut scene = rig.clone();
        scene.blocks[0].on = !scene.blocks[0].on;
        let k = scene.blocks[1].def().knobs.len() - 1;
        scene.blocks[1].v[k] = scene.blocks[1].def().knobs[k].clamp(scene.blocks[1].v[k] + 1.0);
        let scene = scene.renewed(); // (saved and read back: other uids)
        let out = apply_scene(&rig, &scene);
        // the rig's uids: the engine sees knob and bypass changes, not a new board
        let uids: Vec<u32> = out.blocks.iter().map(|x| x.uid).collect();
        assert_eq!(uids, rig.blocks.iter().map(|x| x.uid).collect::<Vec<_>>());
        assert_eq!(out.blocks[0].on, scene.blocks[0].on);
        assert_eq!(out.blocks[1].v, scene.blocks[1].v);
        let cmds = board::diff(&rig, &out, 48_000).expect("an in-place change");
        // (a switch, a Choice knob, crossfades to a pedal made with it in the same block: P58.8)
        assert!(cmds.iter().all(|c| match c {
            board::BoardCmd::Knob { .. } | board::BoardCmd::Bypass { .. } => true,
            board::BoardCmd::Replace { block, .. } => rig.blocks.iter().any(|b| b.uid == block.uid),
            _ => false,
        }));
        // a block the scene doesn't have keeps its settings
        let mut more = rig.clone();
        more.blocks.push(board::Block::of("plate").unwrap());
        let out = apply_scene(&more, &scene);
        assert_eq!(out.blocks.last().unwrap().v, more.blocks.last().unwrap().v);
        // a scene of the same chain plays in place; another chain is its own board
        assert!(same_chain(&rig, &scene));
        assert_eq!(scene_board(&rig, &scene).blocks[0].uid, rig.blocks[0].uid);
        assert!(!same_chain(&more, &scene));
        let other = scene_board(&more, &scene);
        assert!(same_sound(&other, &scene));
    }

    #[test]
    fn sounds_list_slots_first_then_as_saved() {
        let mk = |name: &str, slot: u8| {
            let mut r = rig(name);
            r.slot = slot;
            r.tags = vec![if slot == 0 { "Crunch" } else { "Clean" }.into()];
            r
        };
        let list = vec![
            mk("Strokes rhythm", 0),
            mk("Shimmer pad", 4),
            mk("Glass clean", 1),
            mk("Dry blues", 0),
            mk("Warm lead", 2),
        ];
        assert_eq!(listed(&list, ""), vec![2, 4, 1, 0, 3]);
        // the search: every word, in the name, tags, based on or chain, any case
        assert_eq!(listed(&list, "  GLASS "), vec![2]);
        assert_eq!(listed(&list, "crunch"), vec![0, 3]);
        assert_eq!(listed(&list, "pad clean"), vec![1]);
        assert!(listed(&list, "nothing like it").is_empty());
        let chain_word = list[0].board.blocks[0].def().name.to_lowercase();
        assert_eq!(listed(&list, &chain_word).len(), list.len());
    }

    #[test]
    fn a_sound_put_on_plays_its_first_scene() {
        let r = rig("Lead");
        // no first scene: the board as saved
        assert!(same_sound(&sound_board(&r), &r.board));
        let mut with = r.clone();
        let mut s = r.board.clone();
        s.blocks[0].on = !s.blocks[0].on;
        with.scenes[0] = Some(s.clone());
        let b = sound_board(&with);
        assert_eq!(b.blocks[0].on, s.blocks[0].on);
        assert_eq!(b.blocks.len(), r.board.blocks.len());
        let st = state_for(&with);
        assert_eq!(st.names[2], "Solo", "the sound's own scene names");
        assert_eq!(st.rig.as_deref(), Some("Lead"));
        assert_eq!((st.scene, st.based_on.as_str()), (0, "Reptilia · Lead"));
        assert!(st.scenes[0].is_some() && st.scenes[2].is_some());
    }

    #[test]
    fn a_sound_saved_on_another_scene_is_not_edited_when_loaded() {
        // (saved on scene 2: its board is scene 2's; loaded, it plays scene 1)
        let r0 = rig("Lead");
        let mut s1 = r0.board.clone();
        s1.blocks[1].v[0] = (s1.blocks[1].v[0] + 1.5).min(10.0);
        let mut r = r0.clone();
        r.scenes = [Some(s1.clone()), Some(r0.board.clone()), None, None];
        let loaded = sound_board(&r);
        assert!(!same_sound(&loaded, &r.board), "the scenes differ");
        assert!(unedited(&r, 0, &loaded), "as loaded");
        assert!(unedited(&r, 1, &r.board), "on the scene it was saved on");
        // a scene it doesn't have keeps what was playing
        assert!(unedited(&r, 2, &loaded));
        let mut turned = loaded.clone();
        turned.blocks[1].v[0] = (turned.blocks[1].v[0] - 3.0).max(0.0);
        assert!(!unedited(&r, 0, &turned));
        assert!(!unedited(&r, 2, &turned));
    }

    #[test]
    fn scene_names_go_with_the_sound() {
        let r = rig("Lead");
        let back = Rig::from_json(&r.to_json()).unwrap();
        assert_eq!(back.names, r.names);
        // (a sound saved before names were kept: none)
        let mut v = r.to_json();
        v.as_object_mut().unwrap().remove("scene_names");
        assert_eq!(Rig::from_json(&v).unwrap().names, <[String; SCENES]>::default());
    }

    #[test]
    fn room_state_round_trips() {
        let mut cfg = Config::default();
        assert_eq!(RoomState::load(&cfg), RoomState::default());
        let (_, b) = board::presets().swap_remove(0);
        let mut s = RoomState {
            rig: Some("Glass clean".into()),
            based_on: "Clean".into(),
            scene: 2,
            ..Default::default()
        };
        s.scenes[1] = Some(b);
        s.save(&mut cfg);
        let back = RoomState::load(&cfg);
        assert_eq!(back.rig, s.rig);
        assert_eq!(back.scene, 2);
        assert!(back.scenes[1].is_some() && back.scenes[0].is_none());
    }
}
