//! Saved sounds on songs (P56.3, D715): which of your sounds a song's tone plays. New code (no Python source).
//!
//! userdata.json:
//! - `rig_sounds` = {song id: {part: {tone key: sound name}}}: the tone plays that sound of `room_rigs` (matched in
//!   any case). With an entry in `rigs` for the same tone, the sound as you changed it in that song. A link to a
//!   sound that isn't there plays RS's own tone.
//! - `room_rigs[]` also keeps `lufs` (how loud the sound was when saved), `captures` (what each capture on it is, so
//!   another computer finds its own copy of the file, or plays our model of it) and `from` (the song it was saved
//!   from).
//!
//! The tone key `ANY_TONE` is a whole part of a song that has no tones of its own.

use qrs_audio::board::{Block, Board, Kind, level};
use qrs_library::UserData;
use serde_json::{Map, Value, json};

use crate::captures::{self, Item, auto};
use crate::room::rigs::{self, Rig};

/// The tone key of a part whose song has no tone data.
pub const ANY_TONE: &str = "*";

/// A sound's name is at most this long.
pub const NAME_MAX: usize = 40;

/// The song's tone a sound was saved from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Origin {
    pub sid: String,
    pub part: String,
    pub tone: String,
    /// "Reptilia · lead", to show.
    pub title: String,
}

impl Origin {
    pub fn to_json(&self) -> Value {
        json!({"sid": self.sid, "part": self.part, "tone": self.tone, "title": self.title})
    }

    pub fn from_json(v: &Value) -> Option<Origin> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let o = Origin {
            sid: s("sid"),
            part: s("part"),
            tone: s("tone"),
            title: s("title"),
        };
        (!o.sid.is_empty()).then_some(o)
    }
}

/// A sound of that name is there already (its name as kept): ask, then save with `replace`.
#[derive(Clone, Debug, PartialEq)]
pub struct Taken(pub String);

// -- the links --------------------------------------------------------------------------------------------------------

/// What `root` (`rigs`, `rig_sounds`) keeps for a song's tone.
pub fn entry<'a>(ud: &'a UserData, root: &str, sid: &str, part: &str, tone: &str) -> Option<&'a Value> {
    ud.other.get(root)?.get(sid)?.get(part.to_lowercase())?.get(tone)
}

/// `m[key]` as an object, made when it isn't one.
fn child<'a>(m: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let v = m.entry(key.to_string()).or_insert(Value::Null);
    if !v.is_object() {
        *v = Value::Object(Map::new());
    }
    match v {
        Value::Object(o) => o,
        _ => unreachable!("made an object above"),
    }
}

/// Keep `v` for a song's tone in `root` (not saved yet).
pub(crate) fn put(ud: &mut UserData, root: &str, sid: &str, part: &str, tone: &str, v: Value) {
    let songs = child(&mut ud.other, root);
    child(child(songs, sid), &part.to_lowercase()).insert(tone.to_string(), v);
}

/// Forget a song's tone in `root` (not saved yet); what it was.
pub(crate) fn take(ud: &mut UserData, root: &str, sid: &str, part: &str, tone: &str) -> Option<Value> {
    ud.other
        .get_mut(root)?
        .get_mut(sid)?
        .get_mut(part.to_lowercase())?
        .as_object_mut()?
        .remove(tone)
}

/// The sound a song's tone is on, by the name kept (it may be gone: see `sound`).
pub fn linked(ud: &UserData, sid: &str, part: &str, tone: &str) -> Option<String> {
    entry(ud, "rig_sounds", sid, part, tone)?
        .as_str()
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty())
}

/// Put a song's tone on a sound; a change made to the tone before goes.
pub fn link(ud: &mut UserData, sid: &str, part: &str, tone: &str, sound: &str) {
    put(ud, "rig_sounds", sid, part, tone, json!(sound));
    take(ud, "rigs", sid, part, tone);
    ud.save();
}

/// RS's own tone again: the link and the change go.
pub fn unlink(ud: &mut UserData, sid: &str, part: &str, tone: &str) {
    let a = take(ud, "rig_sounds", sid, part, tone).is_some();
    let b = take(ud, "rigs", sid, part, tone).is_some();
    if a || b {
        ud.save();
    }
}

pub(crate) fn same_name(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Every song's tone on this sound: (song id, part, tone key).
pub fn users(ud: &UserData, sound: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let Some(songs) = ud.other.get("rig_sounds").and_then(Value::as_object) else {
        return out;
    };
    for (sid, parts) in songs {
        for (part, tones) in parts.as_object().into_iter().flatten() {
            for (tone, name) in tones.as_object().into_iter().flatten() {
                if name.as_str().is_some_and(|n| same_name(n, sound)) {
                    out.push((sid.clone(), part.clone(), tone.clone()));
                }
            }
        }
    }
    out
}

/// How many songs have a tone on this sound, the one `but` is about aside.
pub fn songs_on(ud: &UserData, sound: &str, but: Option<&Origin>) -> usize {
    let mut sids: Vec<String> = users(ud, sound).into_iter().map(|u| u.0).collect();
    sids.dedup();
    sids.iter().filter(|s| but.is_none_or(|b| b.sid != **s)).count()
}

/// A saved sound by name (any case).
pub fn sound(ud: &UserData, name: &str) -> Option<Rig> {
    rigs::saved(ud).into_iter().find(|r| same_name(&r.name, name))
}

/// `sound` is about to be deleted: every tone on it keeps a copy of it as its own change, and the links go. A tone
/// changed since keeps its change.
pub fn forget(ud: &mut UserData, sound: &Rig) {
    let used = users(ud, &sound.name);
    if used.is_empty() {
        return;
    }
    let copy = rigs::scene_of(sound, 0);
    // (whose level it is goes with it, D922)
    let by_app = sound.levelled_here().then(|| rigs::level_json(copy.level_db));
    let mut copy = copy.to_json();
    if let Value::Object(m) = &mut copy {
        m.insert("level_app".into(), json!(by_app));
        m.insert("level_by".into(), json!(rigs::level_by(by_app.is_some())));
        // (with what its captures are, so the copy plays here as the sound did)
        if !sound.captures.is_empty() {
            m.insert("captures".into(), facts_json(&sound.captures));
            if let Some(l) = sound.lufs {
                m.insert("lufs".into(), json!(l));
            }
        }
    }
    for (sid, part, tone) in used {
        take(ud, "rig_sounds", &sid, &part, &tone);
        if entry(ud, "rigs", &sid, &part, &tone).is_none() {
            put(ud, "rigs", &sid, &part, &tone, copy.clone());
        }
    }
    ud.save();
}

/// Delete a sound, leaving the songs that use it their own copy.
pub fn delete(ud: &mut UserData, name: &str) {
    if let Some(r) = sound(ud, name) {
        forget(ud, &r);
    }
    rigs::delete(ud, name);
}

/// A change kept in `rigs`, as it plays here (a copy `forget` left has what its captures are with it).
pub fn kept_board(v: &Value) -> Board {
    fit_captures(&Rig {
        board: Board::from_json(v),
        captures: facts_from(v.get("captures")),
        lufs: lufs_from(v),
        ..Default::default()
    })
    .board
}

/// A tone's short name from its key ("Rep_cleanlead": "clean lead"), as `RigTone::label` has it.
pub fn tone_label(key: &str) -> String {
    if key == ANY_TONE {
        return "whole song".into();
    }
    let t = qrs_formats::rig::RigTone {
        key: key.to_string(),
        name: key.to_string(),
        descriptors: Vec::new(),
        volume_db: 0.0,
        gear: Vec::new(),
        played: None,
    };
    t.label()
}

/// A song not in the library (or not yet) by its id, "file|song key": the key, else the title in the file's name
/// ("Artist - Title.feedpak": "Title"), never an extension.
fn unread_title(sid: &str) -> String {
    let (file, key) = sid.split_once('|').unwrap_or((sid, ""));
    if !key.is_empty() {
        return key.to_string();
    }
    let stem = std::path::Path::new(file)
        .file_stem()
        .map_or_else(|| file.to_string(), |s| s.to_string_lossy().into_owned());
    let stem = stem.strip_suffix("_p").unwrap_or(&stem);
    stem.split_once(" - ")
        .map_or(stem, |(_, title)| title)
        .to_string()
}

/// The titles of the songs `rigs` and `rig_sounds` name, by id (`unread_title` for one not in the library now).
pub fn titles(ud: &UserData, songs: &[qrs_library::SongEntry]) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for m in ["rigs", "rig_sounds"]
        .iter()
        .filter_map(|r| ud.other.get(*r).and_then(Value::as_object))
    {
        for sid in m.keys() {
            out.insert(sid.clone(), unread_title(sid));
        }
    }
    if !out.is_empty() {
        for e in songs {
            if let Some(t) = out.get_mut(&e.id()) {
                *t = e.display_title();
            }
        }
    }
    out
}

/// "used in Reptilia (lead), Last Nite (clean) + 2" ("" when no song uses it).
pub fn used_line(ud: &UserData, sound: &str, titles: &std::collections::HashMap<String, String>) -> String {
    let mut all: Vec<String> = Vec::new();
    for (sid, _, tone) in users(ud, sound) {
        let w = format!(
            "{} ({})",
            titles.get(&sid).map_or(sid.as_str(), String::as_str),
            tone_label(&tone)
        );
        if !all.contains(&w) {
            all.push(w);
        }
    }
    match all.len() {
        0 => String::new(),
        n if n <= 2 => format!("used in {}", all.join(", ")),
        n => format!("used in {} + {}", all[..2].join(", "), n - 2),
    }
}

/// The boards saved before the amp room had a list (config.json `tone_boards`) into your sounds, once; a name that's
/// there already is left as it is, and `tone_boards` stays. How many came in.
pub fn import_old(cfg: &mut qrs_library::Config, ud: &mut UserData) -> usize {
    let old = crate::pedalboard::saved(cfg);
    if old.is_empty() || cfg.bool("tone_boards_imported", false) || ud.unreadable.is_some() {
        return 0;
    }
    let mut n = 0;
    for (name, board) in old {
        if !board.blocks.is_empty() && !name.trim().is_empty() && sound(ud, &name).is_none() {
            let r = Rig {
                name: name.trim().to_string(),
                tags: vec![character(&board).into()],
                board,
                ..Default::default()
            };
            rigs::store(ud, &r);
            n += 1;
        }
    }
    cfg.set("tone_boards_imported", json!(true));
    n
}

// -- saving -----------------------------------------------------------------------------------------------------------

/// A name to offer for a tone's sound: "Reptilia lead", numbered when it's taken, `NAME_MAX` characters at most.
pub fn default_name(ud: &UserData, title: &str, label: &str) -> String {
    let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>().trim().to_string();
    let base = match cut(&format!("{} {}", title.trim(), label.trim()), NAME_MAX) {
        b if b.is_empty() => "My sound".to_string(),
        b => b,
    };
    let list = rigs::saved(ud);
    let name = rigs::fresh_name(&list, &base);
    if name.chars().count() <= NAME_MAX {
        return name;
    }
    rigs::fresh_name(&list, &cut(&base, NAME_MAX - 4))
}

/// Keep `board` as the sound `name`. With `from`, that song's tone is on the sound from now on. A name that is taken
/// needs `replace`: the sound keeps its tags, colour, favourite slot and other scenes, and every song on it changes
/// with it. (`Taken` has the name as it's kept.)
pub fn save_sound(
    ud: &mut UserData,
    name: &str,
    board: &Board,
    from: Option<Origin>,
    replace: bool,
) -> Result<Rig, Taken> {
    let name: String = name.trim().chars().take(NAME_MAX).collect();
    let name = match name.trim() {
        "" => rigs::fresh_name(&rigs::saved(ud), "My sound"),
        n => n.to_string(),
    };
    let r = match sound(ud, &name) {
        Some(r) if !replace => return Err(Taken(r.name)),
        Some(mut old) => {
            old.board = board.clone();
            // (a sound plays its first scene: left as it was, it would hide the change)
            if old.scenes[0].is_some() {
                old.scenes[0] = Some(board.clone());
            }
            old.saved = now_secs();
            old
        }
        None => Rig {
            name,
            tags: vec![character(board).into()],
            color: 2,
            based_on: from.as_ref().map(|f| f.title.clone()).unwrap_or_default(),
            board: board.clone(),
            saved: now_secs(),
            from: from.clone(),
            ..Default::default()
        },
    };
    rigs::store(ud, &r);
    if let Some(f) = &from {
        link(ud, &f.sid, &f.part, &f.tone, &r.name);
    }
    measure_later(ud, &r.name);
    Ok(sound(ud, &r.name).unwrap_or(r))
}

/// Note the level quickRS gave the sound `name` when it was made (None: not known), for `Rig::levelled_here`.
pub fn note_level(ud: &mut UserData, name: &str, level_app: Option<f32>) {
    let Some(mut r) = sound(ud, name) else { return };
    if r.level_app != level_app {
        r.level_app = level_app;
        rigs::store(ud, &r);
    }
}

/// A first tag for a board: "Crunch" with a drive or fuzz on, else "Clean".
pub fn character(b: &Board) -> &'static str {
    let drive = b
        .blocks
        .iter()
        .any(|b| b.on && matches!(b.def().kind, Kind::Drive | Kind::Fuzz));
    if drive { "Crunch" } else { "Clean" }
}

pub(crate) fn now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

// -- how loud a sound is (measured off the UI thread: a capture takes a third of a second) ----------------------------

/// A sound being measured: (its userdata.json, its name, its board, the loudness when it comes).
type Measuring = (std::path::PathBuf, String, Board, std::sync::mpsc::Receiver<f32>);
static MEASURING: std::sync::Mutex<Vec<Measuring>> = std::sync::Mutex::new(Vec::new());

/// Measure a sound just saved, in the background; `settle` writes its `lufs`.
pub fn measure_later(ud: &UserData, name: &str) {
    if let Some(r) = sound(ud, name) {
        measure_all(ud, vec![r]);
    }
}

/// The saved sounds nobody has measured (from before P56.3, or scenes made rigs of their own): on a level of
/// quickRS's one of those can't be evened till its loudness is known (`fit`), so it would jump out of the list.
pub fn measure_missing(ud: &UserData) {
    let mut v = rigs::saved(ud);
    // (nor one on a capture that isn't loaded here: what's left of it isn't how loud it is)
    let whole = |b: &Board| {
        let mut on = b.blocks.iter().filter(|x| x.on && x.def().file);
        on.all(|x| qrs_audio::board::nam::is_registered(x.asset))
    };
    v.retain(|r| r.lufs.is_none() && !r.board.blocks.is_empty() && whole(&r.board));
    if !v.is_empty() {
        measure_all(ud, v);
    }
}

/// One after the other, on a thread.
fn measure_all(ud: &UserData, sounds: Vec<Rig>) {
    let mut q = MEASURING.lock().unwrap_or_else(|e| e.into_inner());
    let mut todo = Vec::new();
    for r in sounds {
        let bass = is_bass(&r.board, &r.captures);
        let (tx, rx) = std::sync::mpsc::channel();
        todo.push((r.board.clone(), bass, tx));
        q.retain(|m| !(m.0 == ud.path && same_name(&m.1, &r.name)));
        q.push((ud.path.clone(), r.name, r.board, rx));
    }
    drop(q);
    std::thread::spawn(move || {
        for (b, bass, tx) in todo {
            let _ = tx.send(level::board_lufs(&b, bass) + b.level_db);
        }
    });
}

/// Every frame, wherever sounds are saved: the loudness of sounds measured since goes into userdata.json (a sound
/// saved over or deleted meanwhile is left alone). True when something was written.
pub fn settle(ud: &mut UserData) -> bool {
    use std::sync::mpsc::TryRecvError;
    let mut done: Vec<(String, Board, f32)> = Vec::new();
    {
        let mut q = MEASURING.lock().unwrap_or_else(|e| e.into_inner());
        q.retain(|m| {
            if m.0 != ud.path {
                return true;
            }
            match m.3.try_recv() {
                Ok(l) => {
                    done.push((m.1.clone(), m.2.clone(), l));
                    false
                }
                Err(TryRecvError::Empty) => true,
                Err(TryRecvError::Disconnected) => false,
            }
        });
    }
    if done.is_empty() {
        return false;
    }
    let mut wrote = false;
    let list = ud.other.get_mut("room_rigs").and_then(Value::as_array_mut);
    for v in list.into_iter().flatten() {
        let Some((_, _, l)) = done.iter().find(|(n, b, _)| {
            v.get("name")
                .and_then(Value::as_str)
                .is_some_and(|x| same_name(x, n))
                && v.get("board")
                    .is_some_and(|x| rigs::same_sound(&Board::from_json(x), b))
        }) else {
            continue;
        };
        if l.is_finite() && *l > -69.0 {
            v["lufs"] = json!(tenths(*l));
            wrote = true;
        }
    }
    if wrote {
        ud.save();
    }
    wrote
}

pub fn tenths(v: f32) -> f64 {
    (v as f64 * 10.0).round() / 10.0
}

// -- captures on another computer ---------------------------------------------------------------------------------------

/// What a capture on a sound is, so it can be found again in another library, or played by our model of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CaptureFact {
    /// Its number in the library the sound was saved with (the block's `asset`).
    pub asset: u32,
    /// "nam", "pedal" or "ir".
    pub kind: String,
    pub name: String,
    pub file: String,
    pub tone_id: Option<u64>,
    /// Our model it stands in for.
    pub model: Option<String>,
    pub gain: Option<f32>,
    /// It has its cab in it.
    pub cab: Option<bool>,
    pub bass: bool,
}

impl CaptureFact {
    pub fn of(i: &Item) -> CaptureFact {
        CaptureFact {
            asset: i.id,
            kind: i.kind.key().into(),
            name: i.name.clone(),
            file: i.file.clone(),
            tone_id: i.tone_id,
            model: i.skin.clone(),
            gain: i.gain,
            cab: i.cab,
            bass: i.bass,
        }
    }

    fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("asset".into(), json!(self.asset));
        m.insert("kind".into(), json!(self.kind));
        m.insert("name".into(), json!(self.name));
        m.insert("file".into(), json!(self.file));
        let mut opt = |k: &str, v: Option<Value>| {
            if let Some(v) = v {
                m.insert(k.into(), v);
            }
        };
        opt("tone_id", self.tone_id.map(|t| json!(t)));
        opt("model", self.model.as_ref().map(|s| json!(s)));
        opt(
            "gain",
            self.gain.map(|g| json!((g as f64 * 100.0).round() / 100.0)),
        );
        opt("cab", self.cab.map(|c| json!(c)));
        opt("bass", self.bass.then(|| json!(true)));
        Value::Object(m)
    }

    fn from_json(v: &Value) -> Option<CaptureFact> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        Some(CaptureFact {
            asset: v.get("asset")?.as_u64()? as u32,
            kind: s("kind").unwrap_or_default(),
            name: s("name").unwrap_or_default(),
            file: s("file").unwrap_or_default(),
            tone_id: v.get("tone_id").and_then(Value::as_u64),
            model: s("model"),
            gain: v.get("gain").and_then(Value::as_f64).map(|g| g as f32),
            cab: v.get("cab").and_then(Value::as_bool),
            bass: v.get("bass").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    /// This capture in a library: the same file name (the number quickRS puts before it aside: it differs between
    /// libraries) and, when both say, the same TONE3000 tone. The same number first, when several match.
    pub fn find<'a>(&self, items: &'a [Item]) -> Option<&'a Item> {
        items
            .iter()
            .filter(|i| {
                i.kind.key() == self.kind
                    && bare_file(&i.file).eq_ignore_ascii_case(bare_file(&self.file))
                    && (i.tone_id.is_none() || self.tone_id.is_none() || i.tone_id == self.tone_id)
            })
            .min_by_key(|i| (i.tone_id != self.tone_id, i.id != self.asset, i.id))
    }
}

/// A library file's name without the number before it ("12 Plexi.nam": "Plexi.nam").
fn bare_file(f: &str) -> &str {
    match f.split_once(' ') {
        Some((n, rest)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => rest,
        _ => f,
    }
}

pub fn facts_json(f: &[CaptureFact]) -> Value {
    Value::Array(f.iter().map(CaptureFact::to_json).collect())
}

pub fn facts_from(v: Option<&Value>) -> Vec<CaptureFact> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().filter_map(CaptureFact::from_json).collect())
        .unwrap_or_default()
}

pub fn lufs_from(v: &Value) -> Option<f32> {
    v.get("lufs").and_then(Value::as_f64).map(|l| l as f32)
}

/// What every capture on a sound is: from the library, else (one it doesn't have) as it was in `old`.
pub fn facts_of(r: &Rig, items: &[Item], old: &[CaptureFact]) -> Vec<CaptureFact> {
    let mut out: Vec<CaptureFact> = Vec::new();
    for b in std::iter::once(&r.board).chain(r.scenes.iter().flatten()) {
        for x in b.blocks.iter().filter(|x| x.def().file && x.asset != 0) {
            if out.iter().any(|f| f.asset == x.asset) {
                continue;
            }
            let f = items
                .iter()
                .find(|i| i.id == x.asset)
                .map(CaptureFact::of)
                .or_else(|| old.iter().find(|f| f.asset == x.asset).cloned());
            out.extend(f);
        }
    }
    out
}

/// The capture here, when its file is loaded.
fn here(f: &CaptureFact) -> Option<u32> {
    captures::with(|l| f.find(&l.items).map(|i| i.id)).filter(|id| qrs_audio::board::nam::is_registered(*id))
}

/// Whether what the library has can be told yet (it opens on a thread at start). A build without NAM has none.
fn library_known() -> bool {
    !captures::ON || captures::is_ready()
}

/// How many of a sound's captures this computer doesn't have (0 while the library is still opening).
pub fn needs(r: &Rig) -> usize {
    if r.captures.is_empty() || !library_known() {
        return 0;
    }
    r.captures.iter().filter(|f| here(f).is_none()).count()
}

/// A sound's board as `fit` makes it but for its level (nothing is measured): to draw.
pub fn shown(r: &Rig) -> Board {
    let mut b = r.board.clone();
    if !r.captures.is_empty() && library_known() {
        let ids: Vec<Option<u32>> = r.captures.iter().map(here).collect();
        place(&mut b, &r.captures, &ids);
    }
    b
}

/// "needs 1 capture you don't have · playing the modelled amp" (None: it has them all).
pub fn needs_line(r: &Rig) -> Option<String> {
    let n = needs(r);
    (n > 0).then(|| {
        format!(
            "needs {n} capture{} you don't have \u{b7} playing the modelled amp",
            if n == 1 { "" } else { "s" }
        )
    })
}

/// A sound as this computer plays it (D718): each capture found again by its file, not its number; one that isn't
/// here gives way to our model of it at its gain, with our cab, and the sound is brought back to the loudness it was
/// saved at. The saved sound isn't touched. (P61, D922) A sound whose level nobody set by hand comes at the loudness of
/// the song tones and the starting rigs, so stepping through sounds doesn't jump; a level set by hand stays.
pub fn fit(r: &Rig) -> Rig {
    let mut out = fit_captures(r);
    if r.levelled_here()
        && let Some(l) = r.lufs
    {
        let was = out.board.level_db;
        out.board.level_db = rigs::level_json(was + level::TARGET_LUFS - l) as f32;
        out.board.level_db = out.board.level_db.clamp(LEVEL.0, LEVEL.1);
        shift_scenes(&mut out, was);
        out.level_app = Some(out.board.level_db);
        out.lufs = Some(l + out.board.level_db - was);
    }
    out
}

/// A sound's scenes moved as its board's level was, from `was`.
fn shift_scenes(r: &mut Rig, was: f32) {
    let by = r.board.level_db - was;
    for s in r.scenes.iter_mut().flatten() {
        s.level_db = (s.level_db + by).clamp(LEVEL.0, LEVEL.1);
    }
}

/// `fit` but for the level.
fn fit_captures(r: &Rig) -> Rig {
    if r.captures.is_empty() {
        return r.clone();
    }
    captures::ready();
    if !library_known() {
        return r.clone();
    }
    fit_with(r, &here)
}

/// `fit`, with where a capture is (None: not here).
pub fn fit_with(r: &Rig, at: &dyn Fn(&CaptureFact) -> Option<u32>) -> Rig {
    let ids: Vec<Option<u32>> = r.captures.iter().map(at).collect();
    let mut out = r.clone();
    let missing = place(&mut out.board, &r.captures, &ids);
    for s in out.scenes.iter_mut().flatten() {
        place(s, &r.captures, &ids);
    }
    if missing && let Some(want) = r.lufs {
        let was = out.board.level_db;
        relevel(&mut out.board, is_bass(&r.board, &r.captures), want);
        shift_scenes(&mut out, was);
    }
    out
}

/// Stands for a missing capture while a board is mended (never a library's number).
const GONE: u32 = u32::MAX - 4096;

/// The board's captures put on the numbers they have here; the ones that aren't here on our models. True when one
/// that was on is missing.
fn place(b: &mut Board, facts: &[CaptureFact], ids: &[Option<u32>]) -> bool {
    let mut lost = false;
    for x in b.blocks.iter_mut().filter(|x| x.def().file && x.asset != 0) {
        let Some(k) = facts.iter().position(|f| f.asset == x.asset) else {
            continue;
        };
        match ids[k] {
            Some(id) => x.asset = id,
            None => {
                lost |= x.on;
                x.asset = GONE + k as u32;
            }
        }
    }
    let fact = |id: u32| id.checked_sub(GONE).and_then(|k| facts.get(k as usize));
    if lost {
        let old: Vec<u32> = b.blocks.iter().map(|x| x.uid).collect();
        let mut gone: Vec<&CaptureFact> = b
            .blocks
            .iter()
            .filter(|x| x.on)
            .filter_map(|x| fact(x.asset))
            .collect();
        captures::heal_with(
            b,
            |x| x.asset >= GONE,
            |id| {
                let f = fact(id)?;
                f.model
                    .clone()
                    .or_else(|| (f.bass && f.kind == "nam").then(|| "amp_bass".to_string()))
            },
        );
        // (a model put in, not one that was beside the capture already: at the capture's gain)
        for x in b.blocks.iter_mut().filter(|x| !old.contains(&x.uid)) {
            let kind = match x.def().kind {
                Kind::Amp => "nam",
                Kind::Drive | Kind::Fuzz => "pedal",
                _ => "ir",
            };
            let Some(i) = gone.iter().position(|f| f.kind == kind) else {
                continue;
            };
            if let Some(g) = gone.remove(i).gain {
                set_gain(x, g);
            }
        }
    }
    for x in b.blocks.iter_mut().filter(|x| x.asset >= GONE) {
        x.asset = 0;
    }
    lost
}

/// Turn the knob that says how hard a block drives.
fn set_gain(b: &mut Block, g: f32) {
    // (the knobs `auto::gain_of` reads, in its order)
    let k = ["gain", "drive", "dist", "fuzz", "sustain", "volume"]
        .into_iter()
        .find(|k| b.get(k).is_some());
    if let Some(k) = k {
        b.set(k, g);
    }
}

/// A sound for bass (its amp, or one of its captures, is a bass one): measured on a bass line.
pub fn is_bass(b: &Board, facts: &[CaptureFact]) -> bool {
    facts.iter().any(|f| f.bass)
        || b.blocks
            .iter()
            .any(|x| x.def().id.starts_with("amp_bass") || x.def().id == "amp_b15")
}

/// A board's level range (dB).
const LEVEL: (f32, f32) = (-24.0, 12.0);

/// Bring a board to `want` LUFS with its level; a clean amp too quiet for that is turned up first.
fn relevel(b: &mut Board, bass: bool, want: f32) {
    for _ in 0..10 {
        let l = level::board_lufs(b, bass);
        if !l.is_finite() || l <= -69.0 {
            return;
        }
        let need = want - l;
        b.level_db = (tenths(need) as f32).clamp(LEVEL.0, LEVEL.1);
        if need <= LEVEL.1 + 1.0 {
            return;
        }
        let Some(amp) = b.blocks.iter_mut().find(|x| x.on && x.def().kind == Kind::Amp) else {
            return;
        };
        match auto::gain_of(amp) {
            Some(g) if g < 9.5 => set_gain(amp, g + 1.0),
            _ => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pedalboard::{SlotState, SongRig};
    use qrs_audio::board::nam;
    use qrs_formats::Arrangement;
    use qrs_formats::model::ToneChange;
    use qrs_formats::rig::RigTone;

    const SID: &str = "reptilia_p.psarc|Reptilia";

    fn folder(name: &str) -> std::path::PathBuf {
        let id = (std::process::id(), qrs_audio::board::new_uid());
        let d = std::env::temp_dir().join(format!("qrs-links-{name}-{}-{}", id.0, id.1));
        // (a folder left by an earlier run would bring its sounds along)
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn ud(name: &str) -> UserData {
        UserData::load(folder(name).join("userdata.json"))
    }

    fn again(u: &UserData) -> UserData {
        UserData::load(u.path.clone())
    }

    fn on_disk(u: &UserData) -> Value {
        serde_json::from_str(&std::fs::read_to_string(&u.path).unwrap()).unwrap()
    }

    fn models(gain: f32) -> Board {
        Board::new(vec![
            Block::of("green").unwrap(),
            Block::of("amp_crunch").unwrap().with("gain", gain),
            Block::of("cab_4x12").unwrap(),
        ])
    }

    /// A pedal capture and an amp capture with its cab in it, our cab off.
    fn on_captures(amp: u32, pedal: u32) -> Board {
        let mut b = Board::new(vec![
            Block::of("pedal_nam").unwrap(),
            Block::of("amp_nam").unwrap(),
            Block::of("cab_2x12").unwrap(),
        ]);
        b.blocks[0].asset = pedal;
        b.blocks[1].asset = amp;
        b.blocks[2].on = false;
        b
    }

    fn arr() -> Arrangement {
        let tone = |key: &str, desc: &str, amp: &str| {
            let v: Value = serde_json::from_str(&format!(
                r#"{{"Key":"{key}","ToneDescriptors":["$[1]{desc}"],"GearList":{{"Amp":{{"Key":"{amp}","KnobValues":{{}}}},"Cabinet":{{"Key":"Cab_Marshall1960a_57_Edge"}}}}}}"#
            ))
            .unwrap();
            RigTone::from_json(&v).unwrap()
        };
        let mut a = Arrangement::new("Lead");
        a.title = "Reptilia".into();
        a.rig = vec![
            tone("Rep_clean", "CLEAN", "Amp_TW22"),
            tone("Rep_dist", "DISTORTION", "Amp_MarshallJCM800"),
        ];
        a.base_tone = "Rep_clean".into();
        a.tones = vec![ToneChange {
            time: 30.0,
            name: "Rep_dist".into(),
        }];
        a
    }

    fn item(id: u32, kind: captures::Kind, file: &str, tone: Option<u64>, skin: &str, gain: f32) -> Item {
        let mut i = captures::blank(kind);
        i.id = id;
        i.file = file.into();
        i.name = file.into();
        i.tone_id = tone;
        i.skin = Some(skin.into());
        i.gain = Some(gain);
        i
    }

    #[test]
    fn sounds_come_at_one_loudness_but_for_a_level_set_by_hand() {
        // (P61, D922/D923)
        let mut r = Rig {
            name: "Loud".into(),
            board: models(6.0),
            ..Default::default()
        };
        let mut at = |level: f32, by_app: Option<f32>| {
            r.board.level_db = level;
            r.scenes[1] = Some(r.board.clone());
            r.level_app = by_app;
            r.lufs = Some(level::board_lufs(&r.board, false) + level);
            let f = fit(&r);
            assert!((f.scenes[1].as_ref().unwrap().level_db - f.board.level_db).abs() < 0.01);
            f.board.level_db + level::board_lufs(&f.board, false)
        };
        for (level, by_app) in [(0.0, Some(0.0)), (7.3, Some(7.3)), (-9.0, Some(-9.0))] {
            let l = at(level, by_app);
            assert!((l - level::TARGET_LUFS).abs() < 0.2, "{level}: {l}");
        }
        let theirs = at(-4.0, Some(2.0)) - at(4.0, None);
        assert!((theirs + 8.0).abs() < 0.01, "{theirs}");
        // (round 3 L1: a level set by hand to exactly 0 is theirs too, and stays)
        r.board.level_db = 0.0;
        r.level_app = None;
        r.lufs = Some(level::board_lufs(&r.board, false));
        assert_eq!(fit(&r).board.level_db, 0.0);
    }

    #[test]
    fn a_file_like_the_owners_keeps_every_key_and_value() {
        // one sound, twelve changed tones in ten songs, and keys this version doesn't know at every depth
        let path = folder("owner").join("userdata.json");
        let mut rigs = Map::new();
        for n in 0..12 {
            let b = if n % 6 == 0 {
                models(n as f32 / 2.0).to_json()
            } else {
                on_captures(100 + n, 7).to_json()
            };
            let song = child(&mut rigs, &format!("song{}_p.psarc|Song{}", n % 10, n % 10));
            child(song, "lead").insert(format!("tone_{n}"), b);
        }
        rigs["song3_p.psarc|Song3"]["lead"]["tone_3"]["note"] = json!("kept");
        let mut one = json!({
            "name": "Glass clean", "tags": ["Pop"], "color": 3, "slot": 1, "based_on": "Clean",
            "board": on_captures(41, 7).to_json(), "scenes": [null, models(3.0).to_json(), null, null],
            "scene_names": ["", "Solo", "", ""], "saved": 1765000000.25
        });
        one["from_the_future"] = json!({"a": [1, 2, {"b": null}]});
        let old = json!({
            "favorites": ["a.psarc|A"],
            "playlists": {"Sunday": ["a.psarc|A"]},
            "recent": {"a.psarc|A": 1700000000.0},
            "rigs": rigs,
            "room_rigs": [one, {"no_name": true}],
            "something_else": {"kept": [1, 2.5, "x", null]}
        });
        std::fs::write(&path, old.to_string()).unwrap();
        let mut u = UserData::load(&path);
        assert_eq!(rigs::saved(&u).len(), 1);
        u.save();
        let now = on_disk(&u);
        for (k, v) in old.as_object().unwrap() {
            assert_eq!(now.get(k), Some(v), "{k}");
        }
        assert!(now.get("rig_sounds").is_none());
        // a song on a changed tone opened and left: nothing written
        let v = entry(&u, "rigs", "song0_p.psarc|Song0", "Lead", "tone_0").unwrap();
        assert!(rigs::same_sound(&kept_board(v), &models(0.0)));
        // another sound saved, a tone linked: what was there is as it was
        save_sound(&mut u, "New one", &models(4.0), None, false).unwrap();
        link(&mut u, SID, "Lead", "Rep_clean", "Glass clean");
        let now = on_disk(&u);
        assert_eq!(now["rigs"], old["rigs"]);
        assert_eq!(now["room_rigs"][0], old["room_rigs"][0]);
        assert_eq!(now["room_rigs"][1], old["room_rigs"][1]);
        // saved over: the keys this version doesn't know stay, so do its tags, colour and slot
        save_sound(&mut u, "glass CLEAN", &models(8.0), None, true).unwrap();
        let g = &on_disk(&u)["room_rigs"][0];
        for k in [
            "from_the_future",
            "tags",
            "color",
            "slot",
            "based_on",
            "scene_names",
        ] {
            assert_eq!(g[k], old["room_rigs"][0][k], "{k}");
        }
        assert_eq!(g["scenes"][1], old["room_rigs"][0]["scenes"][1]);
        assert!(rigs::same_sound(&Board::from_json(&g["board"]), &models(8.0)));
    }

    #[test]
    fn a_tone_goes_on_a_sound_and_back() {
        for mut board in [models(6.0), on_captures(41, 7)] {
            // (a level set by hand: it stays, D922)
            board.level_db = 2.0;
            let mut u = ud("link");
            let r = save_sound(&mut u, "Glass", &board, None, false).unwrap();
            let mut s = SongRig::new(&arr(), SID, "Lead", &u).unwrap();
            assert_eq!(s.state(1), SlotState::Own);
            let own = s.tones[1].own.clone();
            let was = s.use_sound(1, &r, &mut u).unwrap();
            assert_eq!(s.state(1), SlotState::Sound { edited: false });
            assert!(rigs::same_sound(&s.tones[1].board, &board));
            // (opened again: still on it, and only that tone)
            let mut s = SongRig::new(&arr(), SID, "LEAD", &again(&u)).unwrap();
            assert_eq!(s.tones[1].sound.as_deref(), Some("Glass"));
            assert!(rigs::same_sound(&s.tones[1].board, &board));
            assert_eq!(s.state(0), SlotState::Own);
            assert_eq!(linked(&u, SID, "lead", "Rep_dist").as_deref(), Some("Glass"));
            // changed in the song: the sound itself isn't
            let mut b = s.tones[1].board.clone();
            b.level_db = -3.0;
            s.keep(1, &b, &mut u);
            assert_eq!(s.state(1), SlotState::Sound { edited: true });
            assert!(rigs::same_sound(&sound(&u, "Glass").unwrap().board, &board));
            let s2 = SongRig::new(&arr(), SID, "Lead", &again(&u)).unwrap();
            assert_eq!(s2.state(1), SlotState::Sound { edited: true });
            assert_eq!(s2.tones[1].board.level_db, -3.0);
            // turned back by hand: no change left
            b.level_db = 2.0;
            s.keep(1, &b, &mut u);
            assert_eq!(s.state(1), SlotState::Sound { edited: false });
            assert!(entry(&u, "rigs", SID, "Lead", "Rep_dist").is_none());
            b.level_db = -3.0;
            s.keep(1, &b, &mut u);
            // RS's own again, and Undo
            let was2 = s.own_again(1, &mut u).unwrap();
            assert_eq!(was2.board.level_db, -3.0);
            assert_eq!(s.state(1), SlotState::Own);
            assert!(rigs::same_sound(&s.tones[1].board, &own));
            assert!(linked(&u, SID, "Lead", "Rep_dist").is_none());
            s.put_back(1, &was2, &mut u);
            assert_eq!(s.state(1), SlotState::Sound { edited: true });
            assert_eq!(s.tones[1].board.level_db, -3.0);
            s.put_back(1, &was, &mut u);
            assert_eq!(s.state(1), SlotState::Own);
            let s = SongRig::new(&arr(), SID, "Lead", &again(&u)).unwrap();
            assert_eq!(s.state(1), SlotState::Own);
        }
    }

    #[test]
    fn saving_from_a_tone_makes_it_the_tones_sound_and_saving_over_changes_every_song() {
        for board in [models(6.0), on_captures(41, 7)] {
            let mut u = ud("save");
            let mut s = SongRig::new(&arr(), SID, "Lead", &u).unwrap();
            s.keep(0, &board, &mut u);
            assert_eq!(s.state(0), SlotState::Changed);
            let name = default_name(&u, "Reptilia", &s.tones[0].label);
            assert_eq!(name, "Reptilia clean");
            let r = s.save_as(0, &name, "Reptilia", false, &mut u).unwrap();
            assert_eq!(s.state(0), SlotState::Sound { edited: false });
            assert_eq!(r.from.as_ref().unwrap().title, "Reptilia \u{b7} clean");
            assert!(entry(&u, "rigs", SID, "Lead", "Rep_clean").is_none());
            assert_eq!(default_name(&u, "Reptilia", "clean"), "Reptilia clean 2");
            // taken, in any case
            assert_eq!(
                s.save_as(0, "reptilia CLEAN", "Reptilia", false, &mut u),
                Err(Taken("Reptilia clean".into()))
            );
            // another song on it
            link(&mut u, "other|X", "rhythm", "T", "reptilia clean");
            assert_eq!(users(&u, "Reptilia Clean").len(), 2);
            let mut b = board.clone();
            b.level_db = -5.0;
            s.keep(0, &b, &mut u);
            s.save_as(0, "Reptilia clean", "Reptilia", true, &mut u).unwrap();
            assert_eq!(s.state(0), SlotState::Sound { edited: false });
            assert_eq!(rigs::saved(&u).len(), 1);
            let other = linked(&u, "other|X", "Rhythm", "T").unwrap();
            assert_eq!(sound(&u, &other).unwrap().board.level_db, -5.0);
            assert_eq!(users(&u, "Reptilia clean").len(), 2);
        }
    }

    #[test]
    fn saving_over_a_sound_with_scenes_is_what_plays() {
        let mut u = ud("scenes");
        let mut r = save_sound(&mut u, "S", &models(3.0), None, false).unwrap();
        r.scenes = [Some(models(2.0)), Some(models(9.0)), None, None];
        rigs::store(&mut u, &r);
        save_sound(&mut u, "S", &models(7.0), None, true).unwrap();
        let r = sound(&u, "S").unwrap();
        assert!(rigs::same_sound(&rigs::sound_board(&r), &models(7.0)));
        assert!(rigs::same_sound(r.scenes[1].as_ref().unwrap(), &models(9.0)));
    }

    #[test]
    fn deleting_a_sound_leaves_its_songs_a_copy() {
        for mut board in [models(6.0), on_captures(41, 7)] {
            // (a level set by hand: it stays, D922)
            board.level_db = 2.0;
            let mut u = ud("forget");
            let r = save_sound(&mut u, "Glass", &board, None, false).unwrap();
            let mut s = SongRig::new(&arr(), SID, "Lead", &u).unwrap();
            s.use_sound(0, &r, &mut u);
            s.use_sound(1, &r, &mut u);
            let mut b = board.clone();
            b.level_db = -4.0;
            s.keep(1, &b, &mut u);
            delete(&mut u, "glass");
            let u = again(&u);
            assert!(rigs::saved(&u).is_empty() && users(&u, "Glass").is_empty());
            let s = SongRig::new(&arr(), SID, "Lead", &u).unwrap();
            assert_eq!((s.state(0), s.state(1)), (SlotState::Changed, SlotState::Changed));
            assert!(rigs::same_sound(&s.tones[0].board, &board), "the copy");
            assert!(rigs::same_sound(&s.tones[1].board, &b), "its own change");
        }
    }

    #[test]
    fn a_link_to_a_sound_that_isnt_there_plays_rss_own_tone() {
        for board in [models(6.0), on_captures(41, 7)] {
            let mut u = ud("dangling");
            link(&mut u, SID, "Lead", "Rep_dist", "Gone");
            let mut s = SongRig::new(&arr(), SID, "Lead", &u).unwrap();
            assert_eq!(s.state(1), SlotState::Own);
            assert!(rigs::same_sound(&s.tones[1].board, &s.tones[1].own));
            // a change is kept all the same, and the sound coming back is played with it
            s.keep(1, &board, &mut u);
            assert_eq!(s.state(1), SlotState::Changed);
            save_sound(&mut u, "Gone", &models(1.0), None, false).unwrap();
            s.resolve(&u);
            assert_eq!(s.state(1), SlotState::Sound { edited: true });
            // (not a string: no link, and left alone)
            put(&mut u, "rig_sounds", SID, "Lead", "Rep_clean", json!(7));
            assert!(linked(&u, SID, "Lead", "Rep_clean").is_none());
        }
    }

    #[test]
    fn a_song_with_no_tones_of_its_own_keeps_one_sound() {
        let mut u = ud("any");
        let a = Arrangement::new("Lead");
        assert!(SongRig::new(&a, SID, "Lead", &u).is_none());
        save_sound(&mut u, "Glass", &models(6.0), None, false).unwrap();
        link(&mut u, SID, "Lead", ANY_TONE, "Glass");
        let mut s = SongRig::new(&a, SID, "Lead", &u).unwrap();
        assert_eq!(s.tones.len(), 1);
        assert_eq!((s.at(50.0), s.state(0)), (0, SlotState::Sound { edited: false }));
        assert!(rigs::same_sound(&s.tones[0].board, &models(6.0)));
        s.own_again(0, &mut u);
        assert!(SongRig::new(&a, SID, "Lead", &u).is_none());
    }

    #[test]
    fn names_are_offered_short_and_free() {
        let mut u = ud("names");
        assert_eq!(default_name(&u, " ", ""), "My sound");
        let long = "A very long song title that goes on and on and on";
        let n = default_name(&u, long, "lead");
        assert!(n.chars().count() <= NAME_MAX);
        save_sound(&mut u, &n, &models(5.0), None, false).unwrap();
        let m = default_name(&u, long, "lead");
        assert!(m != n && m.chars().count() <= NAME_MAX, "{m}");
        assert_eq!(
            save_sound(&mut u, "  ", &models(5.0), None, false).unwrap().name,
            "My sound"
        );
        assert_eq!(sound(&u, " my SOUND ").unwrap().name, "My sound");
    }

    #[test]
    fn captures_are_found_by_file_and_tone_not_by_number() {
        use captures::Kind::{Ir, Nam};
        let f = CaptureFact::of(&item(5, Nam, "5 Plexi edge.nam", Some(900), "amp_crunch", 6.0));
        let same = item(31, Nam, "31 plexi edge.nam", Some(900), "amp_crunch", 6.0);
        let mut other = item(5, Nam, "5 Deluxe.nam", Some(12), "amp_clean", 2.0);
        assert_eq!(f.find(&[other.clone(), same.clone()]).map(|i| i.id), Some(31));
        assert!(
            f.find(&[other.clone()]).is_none(),
            "the same number, another file"
        );
        other.file = "5 Plexi edge.nam".into();
        assert!(f.find(&[other]).is_none(), "another TONE3000 tone");
        assert!(
            f.find(&[item(5, Ir, "5 Plexi edge.nam", Some(900), "", 0.0)])
                .is_none()
        );
        // facts go through JSON, and one the library lacks is kept from before
        let back = facts_from(Some(&facts_json(std::slice::from_ref(&f))));
        assert_eq!(back, vec![f.clone()]);
        let r = Rig {
            board: on_captures(5, 8),
            ..Default::default()
        };
        assert_eq!(facts_of(&r, &[], std::slice::from_ref(&f)), vec![f.clone()]);
        assert_eq!(facts_of(&r, &[same], &[f]).len(), 1);
    }

    /// A one-layer capture that makes sound (as qrs-audio's own tests use).
    const TINY: &str = r#"{"version":"0.5.4","architecture":"WaveNet","config":{"layers":[{"input_size":1,
        "condition_size":1,"channels":1,"head_size":1,"kernel_size":1,"dilations":[1],"activation":"ReLU",
        "gated":false,"head_bias":false}],"head":null,"head_scale":1.0},
        "weights":[1.0,2.0,0.0,0.0,1.0,0.0,1.0,1.0],"sample_rate":48000}"#;

    #[test]
    fn a_sound_on_captures_plays_our_models_where_they_are_missing() {
        use captures::Kind::{Nam, Pedal};
        for (id, skin, gain) in [(910_001u32, "amp_lead", 7.5f32), (910_011, "amp_clean", 1.0)] {
            let pedal = id + 1;
            nam::register_nam(id, TINY).unwrap();
            nam::register_nam(pedal, TINY).unwrap();
            let mut lib = vec![
                item(id, Nam, &format!("{id} Big amp.nam"), Some(77), skin, gain),
                item(
                    pedal,
                    Pedal,
                    &format!("{pedal} Screamer.nam"),
                    Some(78),
                    "green",
                    3.5,
                ),
            ];
            lib[0].cab = Some(true);
            let mut r = Rig {
                name: "Two captures".into(),
                board: on_captures(id, pedal),
                ..Default::default()
            };
            r.board.level_db = 2.0;
            // (as loud as a song tone)
            let l0 = level::board_lufs(&r.board, false);
            r.board.level_db = (level::TARGET_LUFS - l0).clamp(-24.0, 12.0);
            r.captures = facts_of(&r, &lib, &[]);
            assert_eq!(r.captures.len(), 2);
            let want = l0 + r.board.level_db;
            r.lufs = Some(want);
            r.scenes[0] = Some(r.board.clone());
            let raw = r.to_json();
            let here: &dyn Fn(&CaptureFact) -> Option<u32> = &|f| f.find(&lib).map(|i| i.id);
            assert!(
                rigs::same_sound(&fit_with(&r, here).board, &r.board),
                "as saved here"
            );
            // no captures at all, and a library where those numbers are other files
            let others = vec![
                item(id, Nam, "1 Other amp.nam", Some(5), "amp_modern", 9.0),
                item(pedal, Pedal, "2 Other pedal.nam", None, "big_pi", 9.0),
            ];
            for l in [Vec::new(), others] {
                let got = fit_with(&r, &|f| f.find(&l).map(|i| i.id));
                for b in [&got.board, got.scenes[0].as_ref().unwrap()] {
                    let on: Vec<&Block> = b.blocks.iter().filter(|x| x.on).collect();
                    assert!(on.iter().all(|x| !x.def().file), "only models play");
                    assert_eq!(
                        on.iter().map(|x| x.def().id).collect::<Vec<_>>(),
                        ["green", skin, "cab_2x12"]
                    );
                    assert_eq!(on[0].get("drive"), Some(3.5));
                    if skin == "amp_lead" {
                        assert_eq!(on[1].get("gain"), Some(7.5));
                    }
                    assert!(
                        b.blocks.iter().all(|x| x.asset == 0),
                        "no stranger's capture left on it"
                    );
                }
                let plays = level::board_lufs(&got.board, false) + got.board.level_db;
                assert!((plays - want).abs() < 1.5, "{skin}: {plays} for {want}");
                assert_eq!(raw, r.to_json(), "the sound itself isn't touched");
            }
            // the same files under other numbers: those captures
            let moved = vec![
                item(id + 20, Nam, "3 Big amp.nam", Some(77), skin, gain),
                item(id + 21, Pedal, "4 Screamer.nam", Some(78), "green", 3.5),
            ];
            let got = fit_with(&r, &|f| f.find(&moved).map(|i| i.id));
            assert_eq!(
                (got.board.blocks[1].asset, got.board.blocks[0].asset),
                (id + 20, id + 21)
            );
            assert_eq!(got.board.level_db, r.board.level_db);
            nam::unregister(id);
            nam::unregister(pedal);
        }
    }

    #[test]
    fn a_song_the_library_has_not_read_is_named_without_its_file() {
        assert_eq!(
            unread_title("3 Doors Down - Here Without You.feedpak|"),
            "Here Without You"
        );
        assert_eq!(unread_title("aerolove_p.psarc|"), "aerolove");
        assert_eq!(unread_title("lastnite_p.psarc|LastNite"), "LastNite");
    }

    #[test]
    fn sounds_say_where_they_are_used() {
        let mut u = ud("used");
        save_sound(&mut u, "Glass", &models(6.0), None, false).unwrap();
        assert_eq!(used_line(&u, "Glass", &titles(&u, &[])), "");
        link(&mut u, SID, "lead", "Rep_lead", "Glass");
        link(&mut u, "lastnite_p.psarc|LastNite", "rhythm", "LN_clean", "glass");
        let t = titles(&u, &[]);
        assert_eq!(
            used_line(&u, "Glass", &t),
            "used in Reptilia (lead), LastNite (clean)"
        );
        link(&mut u, "x.psarc|X", "rhythm", ANY_TONE, "Glass");
        link(&mut u, "y.psarc|Y", "rhythm", "a_solo", "Glass");
        assert!(used_line(&u, "Glass", &titles(&u, &[])).ends_with(" + 2"));
    }

    #[test]
    fn the_old_saved_boards_come_in_once() {
        let mut u = ud("import");
        let mut cfg = qrs_library::Config::load(u.path.with_file_name("config.json"));
        assert_eq!(import_old(&mut cfg, &mut u), 0);
        assert!(
            cfg.get("tone_boards_imported").is_none(),
            "nothing written for nothing"
        );
        crate::pedalboard::save_as(&mut cfg, "Crunchy", &models(6.0));
        crate::pedalboard::save_as(&mut cfg, "glass", &models(2.0));
        let boards = cfg.get("tone_boards").cloned();
        save_sound(&mut u, "Glass", &models(9.0), None, false).unwrap();
        assert_eq!(import_old(&mut cfg, &mut u), 1);
        assert_eq!(cfg.get("tone_boards").cloned(), boards);
        assert!(rigs::same_sound(&sound(&u, "Glass").unwrap().board, &models(9.0)));
        assert!(rigs::same_sound(
            &sound(&u, "Crunchy").unwrap().board,
            &models(6.0)
        ));
        // deleted later: it doesn't come back
        delete(&mut u, "Crunchy");
        assert_eq!(import_old(&mut cfg, &mut u), 0);
        assert!(sound(&u, "Crunchy").is_none());
    }

    #[test]
    fn a_saved_sounds_loudness_comes_a_moment_later() {
        let mut u = ud("lufs");
        save_sound(&mut u, "Loud", &models(6.0), None, false).unwrap();
        let t = std::time::Instant::now();
        while !settle(&mut u) {
            assert!(t.elapsed().as_secs() < 120, "never measured");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let l = sound(&again(&u), "Loud").unwrap().lufs.unwrap();
        assert!((l - level::board_lufs(&models(6.0), false)).abs() < 0.1);
        // saved over with another board: measured again, the old figure gone meanwhile
        save_sound(&mut u, "Loud", &models(1.0), None, true).unwrap();
        assert!(sound(&u, "Loud").unwrap().lufs.is_none());
        // saved over while it's measured: the late figure isn't written to the new board
        let mut r = sound(&u, "Loud").unwrap();
        r.board = models(9.0);
        rigs::store(&mut u, &r);
        std::thread::sleep(std::time::Duration::from_millis(50));
        while MEASURING.lock().unwrap().iter().any(|m| m.0 == u.path) {
            assert!(!settle(&mut u));
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(sound(&u, "Loud").unwrap().lufs.is_none());
    }
}
