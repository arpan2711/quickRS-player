//! Your NAM captures and IRs (new in quickRS, P31, D80): the files the board's file blocks run (`Kind::model`). They
//! live in the folder the player picks (`folder`: used where they are, found again when moved) or, for anyone who
//! hasn't picked one and for files added before there was one, in quickRS's own `captures/` in the data folder. What
//! quickRS knows about them is an index there, `captures.json` (not config.json: that keeps the Python app's shape).
//! At start every file is registered with the audio side (`qrs_audio::board::nam`) by its id, which a block keeps
//! (`Block::asset`), so a board saved with a capture finds it again. In NAM builds (the `nam` feature, `ON`).
//!
//! captures.json: {"next": id, "items": [{id, kind ("nam" | "ir"), name, file (in captures/), added (s since
//! 1970), source ("file" | "tone3000"), creator, licence, tone_id, tone_url, gear, cab (true/false/absent),
//! size, songs (titles it's set up for, lower case), ir (the IR it goes with, for a capture without its cab)}]};
//! kind "pedal" is a NAM capture of a pedal (the board's NAM pedal, before the amp). `what` ("studio" | "space")
//! says more than `kind` could before: an older quickRS reads those as "pedal" and "ir". `path` is where the file is
//! in the player's folder and `sum` its SHA-256; `file` is quickRS's own copy ("" for none). `about`, `image`, `tone`
//! and `tags` are TONE3000's words and picture.
//! The file is read again when it changes on disk (`sync`), so a set put there from outside shows up.

pub mod auto;
pub mod folder;
pub mod pictures;
pub mod suggest;
pub use suggest::suggested_captures;
pub mod tone3000;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use qrs_audio::board::nam;
use serde_json::{Map, Value, json};

/// NAM captures and TONE3000 in this build (the owner's and, from 0.5.4, the shared one: D179).
pub const ON: bool = cfg!(feature = "nam");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A NAM capture of an amp (or a whole rig).
    Nam,
    /// A NAM capture of a pedal.
    Pedal,
    /// A speaker cab's impulse response.
    Ir,
    /// A NAM capture of studio gear (a compressor, a preamp, a tape machine).
    Studio,
    /// A reverb's or an echo's impulse response.
    Space,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Nam, Kind::Pedal, Kind::Ir, Kind::Space, Kind::Studio];

    /// The kind a board model plays.
    pub fn of_model(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.model() == id)
    }

    /// Plays an impulse response (a .wav), not a NAM capture.
    pub fn is_ir(self) -> bool {
        matches!(self, Kind::Ir | Kind::Space)
    }

    /// What one is called ("Amp"), and the shelf of them ("Amps").
    pub fn one(self) -> &'static str {
        match self {
            Kind::Nam => "Amp",
            Kind::Pedal => "Pedal",
            Kind::Ir => "Cab",
            Kind::Space => "Reverb or echo",
            Kind::Studio => "Studio gear",
        }
    }

    pub fn shelf(self) -> &'static str {
        match self {
            Kind::Nam => "Amps",
            Kind::Pedal => "Pedals",
            Kind::Ir => "Cabs",
            Kind::Space => "Reverbs",
            Kind::Studio => "Studio",
        }
    }

    /// The kind as an older quickRS reads it.
    fn old_key(self) -> &'static str {
        match self {
            Kind::Studio => "pedal",
            Kind::Space => "ir",
            k => k.key(),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Kind::Nam => "nam",
            Kind::Pedal => "pedal",
            Kind::Ir => "ir",
            Kind::Studio => "studio",
            Kind::Space => "space",
        }
    }

    /// The board model that plays it.
    pub fn model(self) -> &'static str {
        match self {
            Kind::Nam => "amp_nam",
            Kind::Pedal => "pedal_nam",
            Kind::Ir => "cab_ir",
            Kind::Studio => "studio_nam",
            Kind::Space => "space_ir",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u32,
    pub kind: Kind,
    pub name: String,
    pub file: String,
    pub added: f64,
    pub source: String,
    pub creator: Option<String>,
    pub licence: Option<String>,
    pub tone_id: Option<u64>,
    pub tone_url: Option<String>,
    pub gear: Option<String>,
    /// A capture with its cab in it (no cab after it), when it says.
    pub cab: Option<bool>,
    pub size: Option<String>,
    /// The songs it's set up for (titles, lower case): NAM on a song's board picks one of these first.
    pub songs: Vec<String>,
    /// The IR it goes with (a capture without its cab): put on the board's IR cab with it.
    pub ir: Option<u32>,
    /// Our model it stands in for (P33): drawn as it, and picked for songs whose tone has it.
    pub skin: Option<String>,
    /// The RS gear it is the real unit of (amp and pedal keys, cab bodies): picked first for them.
    pub rs: Vec<String>,
    /// Its gain, 0-10 (a capture is one setting of the real knobs): the picker takes the nearest.
    pub gain: Option<f32>,
    /// Bass gear.
    pub bass: bool,
    /// Its level trim, dB (measured against the model it stands in for: `calibrate`).
    pub trim: Option<f32>,
    /// How its trim was measured (`TRIM_V`: 2 also levels a gain ladder's steps against each other, P37.6c).
    pub trim_v: u32,
    /// Where its file is in the player's folder (`/` between the parts), and the file's SHA-256.
    pub path: Option<String>,
    pub sum: Option<String>,
    /// TONE3000's words: the tone's title, its description, its makes and tags.
    pub tone: Option<String>,
    pub about: Option<String>,
    pub tags: Option<String>,
    /// Its picture: a file in the player's folder, or ("@name") one in captures/pictures.
    pub image: Option<String>,
    /// Its kind was told by the rules of `folder::sort`; `kind_set`: the player said what it is.
    pub sorted: bool,
    pub kind_set: bool,
    /// Its file as found at the last look (not saved; None: not there now).
    pub at: Option<PathBuf>,
}

/// The trim measurement's version: a capture trimmed by an older one is measured again at start.
pub const TRIM_V: u32 = 2;

impl Item {
    fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), json!(self.id));
        m.insert("kind".into(), json!(self.kind.old_key()));
        if self.kind.old_key() != self.kind.key() {
            m.insert("what".into(), json!(self.kind.key()));
        }
        m.insert("name".into(), json!(self.name));
        m.insert("file".into(), json!(self.file));
        m.insert("added".into(), json!(self.added));
        m.insert("source".into(), json!(self.source));
        let opt = |m: &mut Map<String, Value>, k: &str, v: &Option<String>| {
            if let Some(v) = v {
                m.insert(k.into(), json!(v));
            }
        };
        opt(&mut m, "creator", &self.creator);
        opt(&mut m, "licence", &self.licence);
        opt(&mut m, "tone_url", &self.tone_url);
        opt(&mut m, "gear", &self.gear);
        opt(&mut m, "size", &self.size);
        opt(&mut m, "path", &self.path);
        opt(&mut m, "sum", &self.sum);
        opt(&mut m, "tone", &self.tone);
        opt(&mut m, "about", &self.about);
        opt(&mut m, "tags", &self.tags);
        opt(&mut m, "image", &self.image);
        for (k, on) in [("sorted", self.sorted), ("kind_set", self.kind_set)] {
            if on {
                m.insert(k.into(), json!(true));
            }
        }
        if let Some(t) = self.tone_id {
            m.insert("tone_id".into(), json!(t));
        }
        if let Some(c) = self.cab {
            m.insert("cab".into(), json!(c));
        }
        if !self.songs.is_empty() {
            m.insert("songs".into(), json!(self.songs));
        }
        if let Some(i) = self.ir {
            m.insert("ir".into(), json!(i));
        }
        if let Some(k) = &self.skin {
            m.insert("skin".into(), json!(k));
        }
        if !self.rs.is_empty() {
            m.insert("rs".into(), json!(self.rs));
        }
        if let Some(g) = self.gain {
            m.insert("gain".into(), json!(g));
        }
        if self.bass {
            m.insert("bass".into(), json!(true));
        }
        if let Some(t) = self.trim {
            m.insert("trim".into(), json!((t * 10.0).round() / 10.0));
            if self.trim_v > 0 {
                m.insert("trim_v".into(), json!(self.trim_v));
            }
        }
        Value::Object(m)
    }

    /// Its words as the notes beside its file (`folder::NOTES`).
    pub fn notes(&self) -> folder::Notes {
        folder::Notes {
            title: self.tone.clone().unwrap_or_else(|| self.name.clone()),
            creator: self.creator.clone(),
            licence: self.licence.clone(),
            gear: Some(
                match (self.kind, self.cab) {
                    (Kind::Nam, Some(true)) => "amp-cab",
                    (Kind::Nam, _) => "amp",
                    (Kind::Pedal, _) => "pedal",
                    (Kind::Ir, _) => "cab",
                    (Kind::Studio, _) => "outboard",
                    (Kind::Space, _) => "space",
                }
                .into(),
            ),
            makes: None,
            tags: self.tags.clone(),
            url: self.tone_url.clone(),
            tone_id: self.tone_id,
            about: self.about.clone(),
        }
    }

    /// The model of ours a capture "sounds like", made consistent across a unit's captures (P37.6c, D141): a
    /// channel-switching Fender (the Hot Rods) is our clean Twin on its clean captures and our 800 on its drive
    /// channel, whichever list harvested it (older captures said Twin for all, newer ones 800 for all).
    pub fn fix_skin(&mut self) {
        if self.kind != Kind::Nam {
            return;
        }
        let hay = format!("{} {}", self.name, self.gear.as_deref().unwrap_or("")).to_lowercase();
        if hay.contains("hot rod") {
            let clean = hay.contains("clean") || self.gain.is_some_and(|g| g <= 4.5);
            self.skin = Some(if clean { "amp_clean" } else { "amp_lead" }.into());
            return;
        }
        // (P41.1, D165, the tech's #8) an Ampeg B-18 or B-15 is a Portaflex: our B-15, not the SVT
        if self.bass
            && ["b-18", "b18", "b-15", "b15", "portaflex"]
                .iter()
                .any(|w| hay.contains(w))
        {
            self.skin = Some("amp_b15".into());
            return;
        }
        // the clean channel of a channel-switching high-gain amp (a Bogner, a Mark IV or V, a DSL, a JCM900 or 2000) is
        // a clean amp: our Twin, not our 800 at gain 2. A single-channel amp turned down (a JCM800, a Plexi) stays
        if self
            .skin
            .as_deref()
            .is_some_and(|s| s == "amp_lead" || s == "amp_modern")
            && hay.contains("clean")
            && self.gain.is_some_and(|g| g <= 3.0)
            && ![
                "jcm800",
                "jcm 800",
                "plexi",
                "super lead",
                "jmp",
                "jubilee",
                "crunch",
                " od",
                "overdrive",
            ]
            .iter()
            .any(|w| hay.contains(w))
        {
            self.skin = Some("amp_clean".into());
            return;
        }
        // (P41.6) a Mark, an SLO or 5150, an Orange or a Hiwatt has its own voice of ours since P41.2: a capture of one
        // sounds like it (and flips to it), not like the 800 or the Rectifier
        if self
            .skin
            .as_deref()
            .is_some_and(|s| s == "amp_lead" || s == "amp_modern" || s == "amp_crunch")
        {
            let has = |ws: &[&str]| ws.iter().any(|w| hay.contains(w));
            let voice = if has(&[
                "mark ii",
                "mark iv",
                "mark v",
                "mark i ",
                "iic+",
                "boogie mark",
                "mesa mark",
            ]) {
                Some("amp_cali")
            } else if has(&["soldano", "slo-100", "slo 100", "slo100", "5150", "6505", "evh"]) {
                Some("amp_snake")
            } else if has(&["orange", "rockerverb", "tiny terror", "or50", "or100", "ad30"]) {
                Some("amp_tangerine")
            } else if has(&["hiwatt", "dr103", "dr 103"]) {
                Some("amp_surrey")
            } else {
                None
            };
            if let Some(v) = voice {
                self.skin = Some(v.into());
            }
        }
    }

    fn from_json(v: &Value) -> Option<Item> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        Some(Item {
            id: v.get("id")?.as_u64()? as u32,
            kind: v
                .get("what")
                .or(v.get("kind"))
                .and_then(Value::as_str)
                .and_then(|w| Kind::ALL.into_iter().find(|k| k.key() == w))?,
            name: s("name").unwrap_or_default(),
            file: s("file")?,
            added: v.get("added").and_then(Value::as_f64).unwrap_or(0.0),
            source: s("source").unwrap_or_else(|| "file".into()),
            creator: s("creator"),
            licence: s("licence"),
            tone_id: v.get("tone_id").and_then(Value::as_u64),
            tone_url: s("tone_url"),
            gear: s("gear"),
            cab: v.get("cab").and_then(Value::as_bool),
            size: s("size"),
            songs: v
                .get("songs")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_lowercase)
                        .collect()
                })
                .unwrap_or_default(),
            ir: v.get("ir").and_then(Value::as_u64).map(|i| i as u32),
            skin: s("skin"),
            rs: v
                .get("rs")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default(),
            gain: v.get("gain").and_then(Value::as_f64).map(|g| g as f32),
            bass: v.get("bass").and_then(Value::as_bool).unwrap_or(false),
            trim: v.get("trim").and_then(Value::as_f64).map(|t| t as f32),
            trim_v: v.get("trim_v").and_then(Value::as_u64).unwrap_or(0) as u32,
            path: s("path"),
            sum: s("sum"),
            tone: s("tone"),
            about: s("about"),
            tags: s("tags"),
            image: s("image"),
            sorted: v.get("sorted").and_then(Value::as_bool).unwrap_or(false),
            kind_set: v.get("kind_set").and_then(Value::as_bool).unwrap_or(false),
            at: None,
        })
    }

    /// The line under its name: who made it, the gear, where it came from.
    pub fn detail(&self) -> String {
        let mut bits: Vec<String> = Vec::new();
        if let Some(g) = &self.gear
            && !self.name.to_lowercase().contains(&g.to_lowercase())
        {
            bits.push(g.clone());
        }
        if let Some(c) = &self.creator {
            bits.push(format!("by {c}"));
        }
        if let Some(s) = &self.size {
            bits.push(s.clone());
        }
        if self.kind == Kind::Nam {
            match self.cab {
                Some(true) => bits.push("cab included".into()),
                Some(false) => bits.push("no cab: add an IR".into()),
                None => {}
            }
        }
        if self.source == "tone3000" || self.tone_url.is_some() {
            bits.push(match &self.licence {
                Some(l) => format!("TONE3000 \u{b7} {}", licence_name(l)),
                None => "TONE3000".into(),
            });
        }
        bits.join(" \u{b7} ")
    }
}

/// A TONE3000 licence key as people say it.
pub fn licence_name(l: &str) -> String {
    match l {
        "t3k" => "T3K licence".into(),
        "cco" | "cc0" => "CC0".into(),
        other => other.to_uppercase().replace("CC-", "CC "),
    }
}

#[derive(Default)]
pub struct Library {
    dir: PathBuf,
    next: u32,
    pub items: Vec<Item>,
    /// captures.json's time when last read or written (`sync` reads it again when it differs).
    stamp: Option<std::time::SystemTime>,
    /// captures.json was there but couldn't be read (locked by OneDrive or an antivirus, no permission): nothing is
    /// saved over it and no loose file adopted this session, or every saved tone's capture ids would be lost
    /// (P54.13, D410).
    locked: Option<String>,
    /// captures.json was broken (kept as `captures.json.bad`): loose files aren't adopted this session (D410).
    was_bad: bool,
    /// The SHA-256 of each file in the library, by file name (worked out once, not on every add).
    sums: std::collections::HashMap<String, [u8; 32]>,
    /// The player's NAM folder (config.json `nam_folder`), and whether it couldn't be reached at the last look.
    pub folder: Option<PathBuf>,
    pub offline: bool,
    /// Files in it taken off the list (SHA-256): a look doesn't bring them back.
    hidden: Vec<String>,
}

/// The largest .nam taken from disk (TONE3000's own cap) and the largest .wav (a long plate in four channels is
/// 20 MB; a bigger WAV is a recording dropped by mistake, P54.13: so is one longer than `nam::IR_FILE_MAX_S`).
pub const MAX_NAM_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_IR_BYTES: u64 = 48 * 1024 * 1024;

/// Why a file is too big to add, by its size on disk (None: fine).
pub fn too_big(path: &Path) -> Option<String> {
    let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let wav = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
    if wav && len > MAX_IR_BYTES {
        Some(format!(
            "too long to be an impulse response ({:.0} MB: it looks like a recording)",
            mb(len)
        ))
    } else if !wav && len > MAX_NAM_BYTES {
        Some(format!("too big for a NAM capture ({:.0} MB)", mb(len)))
    } else {
        None
    }
}

/// Captures' metadata by file (`<data>/.quickrs-cache/nam-info.json`: "file|size|mtime" -> name, gear, rate,
/// loudness...), so a start registers every capture without parsing it (P54.39c, D602). Entries of files not seen
/// at the last open go.
struct InfoCache {
    path: PathBuf,
    old: Map<String, Value>,
    new: Map<String, Value>,
}

impl InfoCache {
    fn load(captures_dir: &Path) -> InfoCache {
        let path = captures_dir
            .parent()
            .unwrap_or(captures_dir)
            .join(".quickrs-cache")
            .join("nam-info.json");
        let old = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        InfoCache {
            path,
            old,
            new: Map::new(),
        }
    }

    fn key(file: &Path) -> String {
        let m = std::fs::metadata(file).ok();
        let len = m.as_ref().map_or(0, |m| m.len());
        let secs = m
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!("{name}|{len}|{secs}")
    }

    fn get(&self, key: &str) -> Option<nam::CaptureInfo> {
        let v = self.old.get(key)?;
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(String::from);
        let f = |k: &str| v.get(k).and_then(Value::as_f64).map(|x| x as f32);
        Some(nam::CaptureInfo {
            rate: v.get("rate")?.as_f64()?,
            name: s("name"),
            modeled_by: s("modeled_by"),
            gear: s("gear"),
            includes_cab: v.get("includes_cab").and_then(Value::as_bool),
            loudness: f("loudness"),
            input_dbu: f("input_dbu"),
            architecture: s("architecture")?,
        })
    }

    fn put(&mut self, key: String, i: &nam::CaptureInfo) {
        self.new.insert(
            key,
            json!({"rate": i.rate, "name": i.name, "modeled_by": i.modeled_by, "gear": i.gear,
                "includes_cab": i.includes_cab, "loudness": i.loudness, "input_dbu": i.input_dbu,
                "architecture": i.architecture}),
        );
    }

    /// Keep the entries of captures not registered this time (a look registers only what changed).
    fn keep(&mut self) {
        self.new = self.old.clone();
    }

    /// Written when it changed (a capture added, changed or gone).
    fn save(self) {
        if self.new != self.old {
            let _ = qrs_library::paths::write_atomic(&self.path, &Value::Object(self.new).to_string());
        }
    }
}

fn lib() -> &'static Mutex<Library> {
    static L: OnceLock<Mutex<Library>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(Library::default()))
}

/// The library, to read or change.
pub fn with<R>(f: impl FnOnce(&mut Library) -> R) -> R {
    f(&mut lib().lock().unwrap_or_else(|e| e.into_inner()))
}

/// Goes up with every change to the library: lists made from it are made again when it does.
static REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn revision() -> u64 {
    REV.load(std::sync::atomic::Ordering::Relaxed)
}

/// How many tones lack a picture or a description TONE3000 could give (counted once a change).
pub fn lacking_words() -> usize {
    static N: Mutex<(u64, usize)> = Mutex::new((0, 0));
    let mut n = N.lock().unwrap_or_else(|e| e.into_inner());
    if n.0 != revision() {
        *n = (revision(), tone3000::lacking().len());
    }
    n.1
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

#[cfg(feature = "shots")]
/// A file name from a name (for the checker's WAVs).
pub fn safe_name(name: &str) -> String {
    safe(name)
}

/// A file name from a name: letters, digits, spaces and dashes, short.
fn safe(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' {
                c
            } else {
                ' '
            }
        })
        .collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s: String = s.chars().take(60).collect();
    if s.is_empty() { "capture".into() } else { s }
}

impl Library {
    /// The library in `data_root/captures`, every file registered for the board (off the UI thread is better: a
    /// big library parses for a moment).
    #[cfg(test)]
    pub fn open(data_root: &Path) -> Library {
        Library::open_in(data_root, None)
    }

    /// `open`, with the player's NAM folder.
    pub fn open_in(data_root: &Path, folder: Option<PathBuf>) -> Library {
        let dir = data_root.join("captures");
        // (told apart like config.json, D199/D410: a locked file must never be taken for an empty one)
        let (mut locked, mut was_bad) = (None, false);
        let v = match qrs_library::paths::read_json_file(&dir.join("captures.json")) {
            qrs_library::paths::JsonFile::Object(m) => Value::Object(m),
            qrs_library::paths::JsonFile::Missing => Value::Null,
            qrs_library::paths::JsonFile::Bad => {
                crate::applog::write("captures: captures.json was broken: kept as captures.json.bad");
                was_bad = true;
                Value::Null
            }
            qrs_library::paths::JsonFile::Unreadable(e) => {
                crate::applog::write(&format!(
                    "captures: captures.json couldn't be read ({e}): not saved over this session"
                ));
                locked = Some(e);
                Value::Null
            }
        };
        let items: Vec<Item> = v
            .get("items")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Item::from_json)
                    .map(|mut i| {
                        i.fix_skin();
                        i
                    })
                    .collect()
            })
            .unwrap_or_default();
        let next = v
            .get("next")
            .and_then(Value::as_u64)
            .map(|n| n as u32)
            .unwrap_or(1)
            .max(items.iter().map(|i| i.id + 1).max().unwrap_or(1));
        let stamp = std::fs::metadata(dir.join("captures.json"))
            .and_then(|m| m.modified())
            .ok();
        let hidden = v
            .get("hidden")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default();
        let mut lib = Library {
            folder,
            offline: false,
            hidden,
            dir,
            next,
            items,
            stamp,
            locked,
            was_bad,
            sums: Default::default(),
        };
        // (each capture by its metadata, cached by file name, size and time: its model is read when a board first
        // uses it, P54.39c, D602)
        let mut infos = InfoCache::load(&lib.dir);
        lib.offline = lib.folder.as_ref().is_some_and(|f| !f.is_dir());
        for n in 0..lib.items.len() {
            lib.items[n].at = lib.locate(&lib.items[n]);
        }
        for it in &lib.items {
            if let Err(e) = lib.register(it, &mut infos) {
                crate::applog::write(&format!("captures: {} not loaded: {e}", it.file));
            }
        }
        infos.save();
        lib
    }

    fn register(&self, it: &Item, infos: &mut InfoCache) -> Result<(), String> {
        let Some(path) = it.at.clone() else {
            nam::unregister(it.id);
            return Err("its file isn't there".into());
        };
        nam::set_trim(it.id, it.trim.unwrap_or(0.0));
        // the gain ladder (P37.2): the captures of one TONE3000 tone and kind are settings of one unit
        if let (Some(tone), Some(gain)) = (it.tone_id, it.gain) {
            nam::set_ladder(it.id, tone * 8 + it.kind as u64, gain);
        }
        match it.kind {
            Kind::Nam | Kind::Pedal | Kind::Studio => {
                let key = InfoCache::key(&path);
                let info = nam::register_nam_file(it.id, &path, infos.get(&key))?;
                infos.put(key, &info);
                Ok(())
            }
            Kind::Ir | Kind::Space => nam::register_ir_file(it.id, &path),
        }
    }

    /// captures.json couldn't be read at start: what to tell someone adding a capture (None: fine).
    pub fn locked(&self) -> Option<String> {
        self.locked.as_ref().map(|e| {
            format!("captures.json couldn't be read ({e}): another program may hold it. Restart quickRS to add captures")
        })
    }

    fn save(&mut self) -> std::io::Result<()> {
        REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Some(e) = self.locked() {
            return Err(std::io::Error::other(e));
        }
        std::fs::create_dir_all(&self.dir)?;
        let mut v =
            json!({"next": self.next, "items": self.items.iter().map(Item::to_json).collect::<Vec<_>>()});
        if !self.hidden.is_empty() {
            v["hidden"] = json!(self.hidden);
        }
        qrs_library::paths::write_atomic(
            &self.dir.join("captures.json"),
            &serde_json::to_string_pretty(&v).unwrap_or_default(),
        )?;
        self.stamp = std::fs::metadata(self.dir.join("captures.json"))
            .and_then(|m| m.modified())
            .ok();
        Ok(())
    }

    /// Read captures.json again if it changed on disk since (a set added from outside the app).
    pub fn sync(&mut self) {
        if self.dir.as_os_str().is_empty() {
            return;
        }
        let now = std::fs::metadata(self.dir.join("captures.json"))
            .and_then(|m| m.modified())
            .ok();
        if now.is_some() && now != self.stamp {
            let root = self.dir.parent().map(Path::to_path_buf).unwrap_or_default();
            let l = Library::open_in(&root, self.folder.clone());
            if l.locked.is_some() && self.locked.is_none() {
                // (held by another program for a moment: keep what's open, try again on the next change)
                self.stamp = now;
                return;
            }
            *self = l;
        }
    }

    /// What to put on a song's board: the newest of a kind set up for the song, else (`any`) the newest.
    pub fn for_song(&self, kind: Kind, title: &str, any: bool) -> Option<&Item> {
        let t = title.trim().to_lowercase();
        let newest = |a: &&Item, b: &&Item| a.added.total_cmp(&b.added);
        let tagged = self
            .of(kind)
            .filter(|i| !t.is_empty() && i.songs.contains(&t))
            .max_by(newest);
        if any {
            tagged.or_else(|| self.of(kind).max_by(newest))
        } else {
            tagged
        }
    }

    /// Keep measured trims (and save the list).
    pub fn set_trims(&mut self, trims: &[(u32, f32)]) {
        for &(id, t) in trims {
            if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
                i.trim = Some(t);
                i.trim_v = TRIM_V;
            }
        }
        if let Err(e) = self.save() {
            crate::applog::write(&format!("captures: trims not saved: {e}"));
        }
    }

    /// The TONE3000 key saved beside the library (captures/tone3000.json), if any.
    pub fn key(&self) -> Option<String> {
        std::fs::read_to_string(self.dir.join("tone3000.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.get("client_id").and_then(Value::as_str).map(str::to_string))
    }

    pub fn get(&self, id: u32) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn of(&self, kind: Kind) -> impl Iterator<Item = &Item> {
        self.items
            .iter()
            .filter(move |i| i.kind == kind && i.at.is_some())
    }

    /// The captures that can be played now (their files are there).
    pub fn here(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| i.at.is_some())
    }

    /// TONE3000's words and picture for every capture of a tone (`tone3000::fill`): whether any had use of them.
    pub fn tell(&mut self, tone_id: u64, w: &Item) -> bool {
        let mut any = false;
        for i in self.items.iter_mut().filter(|i| i.tone_id == Some(tone_id)) {
            for (to, from) in [
                (&mut i.image, &w.image),
                (&mut i.about, &w.about),
                (&mut i.tone, &w.tone),
                (&mut i.tags, &w.tags),
            ] {
                if to.is_none() && from.is_some() {
                    to.clone_from(from);
                    any = true;
                }
            }
        }
        if any {
            let _ = self.save();
        }
        any
    }

    /// The player says what a capture is.
    pub fn set_kind(&mut self, id: u32, kind: Kind) {
        let Some(i) = self.items.iter_mut().find(|i| i.id == id) else {
            return;
        };
        if i.kind.is_ir() != kind.is_ir() {
            return;
        }
        i.kind = kind;
        i.kind_set = true;
        i.sorted = true;
        // (levelled again as what it is now)
        i.trim = None;
        i.trim_v = 0;
        let it = i.clone();
        let mut infos = InfoCache::load(&self.dir);
        infos.keep();
        let _ = self.register(&it, &mut infos);
        let _ = self.save();
    }

    /// How many of the folder's files were taken off the list; `unhide` lets the next look bring them back.
    pub fn hidden(&self) -> usize {
        self.hidden.len()
    }

    pub fn unhide(&mut self) {
        self.hidden.clear();
        let _ = self.save();
    }

    /// Add a file's bytes (checked first: a capture must parse and run, an IR decode), registered at once. `meta`
    /// fills in what the file doesn't say (TONE3000's tone). (The global `add_bytes` does the same with the check
    /// outside the library's lock; this one is the tests'.)
    #[cfg(test)]
    pub fn add(&mut self, kind: Kind, name: &str, bytes: &[u8], meta: Item) -> Result<Item, String> {
        let id = self.reserve()?;
        let meta = check(kind, id, bytes, meta)?;
        self.commit(id, kind, name, bytes, meta)
    }

    /// An id for a capture about to be checked (taken even if the check fails: ids are never reused).
    fn reserve(&mut self) -> Result<u32, String> {
        if let Some(e) = self.locked() {
            return Err(e);
        }
        let id = self.next;
        self.next = id + 1;
        Ok(id)
    }

    /// A checked capture (registered under `id`) saved into the folder and the list.
    fn commit(&mut self, id: u32, kind: Kind, name: &str, bytes: &[u8], meta: Item) -> Result<Item, String> {
        let ext = if kind.is_ir() { "wav" } else { "nam" };
        // in the player's folder (a tone in a folder of its own, with its notes) when there is one, else quickRS's own
        let mine = self.tone_dir(&meta);
        let saved = || -> Result<String, String> {
            let dir = mine.as_ref().unwrap_or(&self.dir);
            std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make a folder for it: {e}"))?;
            // (a name no file has yet: a file copied in by hand may already be called "5 Foo.nam", P54.13)
            let base = match mine {
                Some(_) => safe(name),
                None => format!("{id} {}", safe(name)),
            };
            let mut file = format!("{base}.{ext}");
            let mut n = 2;
            while dir.join(&file).exists()
                || (mine.is_none() && self.items.iter().any(|i| i.file.eq_ignore_ascii_case(&file)))
            {
                file = format!("{base} {n}.{ext}");
                n += 1;
            }
            std::fs::write(dir.join(&file), bytes).map_err(|e| format!("couldn't save it: {e}"))?;
            Ok(file)
        };
        let file = match saved() {
            Ok(f) => f,
            Err(e) => {
                nam::unregister(id);
                return Err(e);
            }
        };
        self.next = self.next.max(id + 1);
        let sum = digest(bytes);
        let sum_hex = folder::hex(&sum);
        self.hidden.retain(|h| *h != sum_hex);
        let mut it = Item {
            id,
            kind,
            name: name.trim().to_string(),
            added: now(),
            sum: Some(sum_hex),
            sorted: true,
            ..meta
        };
        match (&mine, &self.folder) {
            (Some(d), Some(f)) => {
                let at = d.join(&file);
                it.path = at.strip_prefix(f).ok().map(|p| {
                    p.components()
                        .map(|c| c.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/")
                });
                it.at = Some(at);
                let notes = d.join(folder::NOTES);
                if it.tone.is_some() && it.tone_url.is_some() && !notes.exists() {
                    let _ = std::fs::write(notes, it.notes().text());
                }
            }
            _ => {
                self.sums.insert(file.to_lowercase(), sum);
                it.at = Some(self.dir.join(&file));
                it.file = file;
            }
        }
        // (played from its file, not kept whole in memory)
        let mut infos = InfoCache::load(&self.dir);
        infos.keep();
        self.register(&it, &mut infos)?;
        infos.save();
        self.items.push(it.clone());
        self.save().map_err(|e| format!("couldn't save the list: {e}"))?;
        Ok(it)
    }

    /// Add a .nam or .wav from disk; a .nam as `as_` when given (the dialog's tab), else from its metadata (tests).
    #[cfg(test)]
    pub fn add_path_as(&mut self, path: &Path, as_: Option<Kind>) -> Result<Item, String> {
        if let Some(e) = too_big(path) {
            return Err(e);
        }
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let (kind, name) = kind_and_name(path, &bytes, as_);
        self.add(kind, &name, &bytes, blank(kind))
    }

    /// Add many files at once (P54.16, D314): each path a .nam or .wav, or a folder whose .nam and .wav files (and its
    /// subfolders') go in. A file whose bytes are already in the library is passed over; one that doesn't run is
    /// named in the report with why. `as_` as in `add_path_as` (a dialog's tab). (The app adds through the global
    /// `add_files`, which does the same with the reading and checking outside the library's lock; this is the tests'.)
    #[cfg(test)]
    pub fn add_many(&mut self, paths: &[PathBuf], as_: Option<Kind>) -> AddReport {
        add_many_with(paths, as_, &mut |f| f(self))
    }

    /// The SHA-256 of every file in the library (to pass over a file added twice): each file read once a session.
    fn digests(&mut self) -> Vec<[u8; 32]> {
        let mut out = Vec::with_capacity(self.items.len());
        for i in &self.items {
            let key = i.file.to_lowercase();
            if let Some(d) = i.sum.as_deref().and_then(unhex) {
                out.push(d);
            } else if i.file.is_empty() {
            } else if let Some(d) = self.sums.get(&key) {
                out.push(*d);
            } else if let Ok(b) = std::fs::read(self.dir.join(&i.file)) {
                let d = digest(&b);
                self.sums.insert(key, d);
                out.push(d);
            }
        }
        out
    }

    /// Files put in the captures folder by hand (copied in, not through quickRS) join the library where they are
    /// (P54.16, D314: they used to be ignored, even by Read again): every .nam and .wav at the folder's top that
    /// captures.json doesn't list, registered in place as `source: "file"`. A copy of a capture already in is left
    /// alone. A file named the way quickRS names them ("12 Plexi.nam") gets its number back as its id when that's
    /// free, so saved tones find it again (P54.13). Nothing is adopted while captures.json couldn't be read or was
    /// broken this session (D410: the list would be saved over with every file renumbered).
    pub fn adopt_loose(&mut self) -> AddReport {
        let mut rep = AddReport::default();
        if self.locked.is_some() || self.was_bad {
            return rep;
        }
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            return rep;
        };
        let listed: Vec<String> = self.items.iter().map(|i| i.file.to_lowercase()).collect();
        let mut loose: Vec<PathBuf> = rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_capture_file(p))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| !listed.contains(&n.to_lowercase()))
            })
            .collect();
        if loose.is_empty() {
            return rep;
        }
        // (numbered ones first, so a plain name never takes a number that a numbered file had)
        loose.sort_by_key(|p| (own_number(p).is_none(), own_number(p), p.clone()));
        let mut have = self.digests();
        for f in loose {
            let file = f.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
            if let Some(e) = too_big(&f) {
                rep.failed.push((file, e));
                continue;
            }
            let Ok(bytes) = std::fs::read(&f) else { continue };
            let d = digest(&bytes);
            if have.contains(&d) || self.hidden.contains(&folder::hex(&d)) {
                rep.already += 1;
                continue;
            }
            let (kind, name) = kind_and_name(&f, &bytes, None);
            let id = own_number(&f)
                .filter(|&n| n > 0 && self.get(n).is_none() && !nam::is_registered(n))
                .unwrap_or(self.next);
            match check(kind, id, &bytes, blank(kind)) {
                Ok(meta) => {
                    self.next = self.next.max(id + 1);
                    self.sums.insert(file.to_lowercase(), d);
                    let it = Item {
                        id,
                        kind,
                        name,
                        file,
                        added: now(),
                        sum: Some(folder::hex(&d)),
                        sorted: true,
                        at: Some(f.clone()),
                        ..meta
                    };
                    self.items.push(it.clone());
                    have.push(d);
                    rep.added.push(it);
                }
                Err(e) => rep.failed.push((file, e)),
            }
        }
        if !rep.added.is_empty()
            && let Err(e) = self.save()
        {
            crate::applog::write(&format!("captures: the list not saved: {e}"));
        }
        rep
    }

    pub fn remove(&mut self, id: u32) {
        if let Some(i) = self.items.iter().position(|x| x.id == id) {
            let it = self.items.remove(i);
            // (quickRS's own copy goes; a file in the player's folder is theirs: it only leaves the list)
            if !it.file.is_empty() {
                self.sums.remove(&it.file.to_lowercase());
                let own = self.dir.join(&it.file);
                let theirs = it
                    .path
                    .as_deref()
                    .zip(self.folder.as_ref())
                    .map(|(p, f)| f.join(p));
                if it.path.is_none() || theirs.is_some_and(|t| t.is_file() && !folder::same_file(&own, &t)) {
                    let _ = std::fs::remove_file(own);
                }
            }
            if it.path.is_some()
                && let Some(s) = it.sum
                && !self.hidden.contains(&s)
            {
                self.hidden.push(s);
            }
            nam::unregister(id);
            let _ = self.save();
        }
    }
}

/// The library behind a lock, for `add_many_with` / `add_bytes_with`: the global one's mutex, or a test's own library.
type Lock<'a> = &'a mut dyn FnMut(&mut dyn FnMut(&mut Library));

/// `Library::add_many`, with the library taken only for moments (an id, then the save): files are read, hashed and
/// checked (a capture parsed and built, an IR decoded) outside it, so the pedal faces reading names every frame
/// never wait on a big add (P54.13).
fn add_many_with(paths: &[PathBuf], as_: Option<Kind>, lock: Lock) -> AddReport {
    let mut rep = AddReport::default();
    let files = capture_files(paths);
    if files.is_empty() {
        rep.none_found = true;
        return rep;
    }
    let (mut have, mut locked) = (Vec::new(), None);
    lock(&mut |l| {
        have = l.digests();
        locked = l.locked();
    });
    if let Some(e) = locked {
        rep.failed.push(("captures.json".into(), e));
        return rep;
    }
    for f in files {
        if let Some(e) = too_big(&f) {
            rep.failed.push((file_label(&f), e));
            continue;
        }
        let Ok(bytes) = std::fs::read(&f) else {
            rep.failed.push((file_label(&f), "couldn't read it".into()));
            continue;
        };
        let d = digest(&bytes);
        if have.contains(&d) {
            rep.already += 1;
            continue;
        }
        let (kind, name) = kind_and_name(&f, &bytes, as_);
        match add_bytes_with(kind, &name, &bytes, blank(kind), lock) {
            Ok(it) => {
                have.push(d);
                rep.added.push(it);
            }
            Err(e) => rep.failed.push((file_label(&f), e)),
        }
    }
    rep
}

/// `Library::add` with the check outside the lock.
fn add_bytes_with(kind: Kind, name: &str, bytes: &[u8], meta: Item, lock: Lock) -> Result<Item, String> {
    let mut id = Err(String::new());
    lock(&mut |l| id = l.reserve());
    let id = id?;
    let meta = check(kind, id, bytes, meta)?;
    let (mut meta, mut out) = (Some(meta), Err("not saved".to_string()));
    lock(&mut |l| {
        if let Some(m) = meta.take() {
            out = l.commit(id, kind, name, bytes, m);
        }
    });
    out
}

/// Add a file's bytes to the app's library (a TONE3000 download): `Library::add`, checked outside the lock.
pub fn add_bytes(kind: Kind, name: &str, bytes: &[u8], meta: Item) -> Result<Item, String> {
    ready();
    add_bytes_with(kind, name, bytes, meta, &mut |f| with(|l| f(l)))
}

/// The number quickRS put before a file's name ("12 Plexi.nam": 12).
fn own_number(p: &Path) -> Option<u32> {
    let stem = p.file_stem()?.to_str()?;
    let (n, rest) = stem.split_once(' ')?;
    (!rest.is_empty() && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        .then(|| n.parse().ok())
        .flatten()
}

/// Check a file's bytes before it joins the library (a capture must parse and run, an IR decode): registered under
/// `id`, with what the file says filled into `meta` where it's empty.
fn check(kind: Kind, id: u32, bytes: &[u8], mut meta: Item) -> Result<Item, String> {
    match kind {
        Kind::Nam | Kind::Pedal | Kind::Studio => {
            let json = std::str::from_utf8(bytes).map_err(|_| "not a NAM capture (not text)".to_string())?;
            let info = nam::register_nam(id, json)?;
            if meta.gear.is_none() {
                meta.gear = info.gear.clone();
            }
            if meta.creator.is_none() {
                meta.creator = info.modeled_by.clone();
            }
            if meta.cab.is_none() && kind == Kind::Nam {
                meta.cab = info.includes_cab;
            }
        }
        Kind::Ir | Kind::Space => {
            nam::register_ir(id, bytes)?;
        }
    }
    Ok(meta)
}

/// What a file is (`folder::sort`; a .nam is `as_` when given) and what to call it: named by its metadata, else its file name (quickRS's own "12 " prefix taken off).
fn kind_and_name(path: &Path, bytes: &[u8], as_: Option<Kind>) -> (Kind, String) {
    let kind = match as_ {
        Some(k) if !k.is_ir() && !is_wav(path) => k,
        _ => folder::sort(is_wav(path), bytes, None),
    };
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("capture");
    let stem = match stem.split_once(' ') {
        Some((n, rest)) if !rest.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => rest,
        _ => stem,
    };
    let name = if !kind.is_ir() {
        std::str::from_utf8(bytes)
            .ok()
            .and_then(|j| nam::inspect(j).ok())
            .and_then(|i| i.name)
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| stem.to_string())
    } else {
        stem.to_string()
    };
    (kind, name)
}

/// A .wav (an impulse response) by its name.
fn is_wav(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
}

fn unhex(s: &str) -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

fn digest(b: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(b).into()
}

/// A .nam (capture) or .wav (IR) by its name.
pub fn is_capture_file(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("nam") || e.eq_ignore_ascii_case("wav"))
}

/// The .nam and .wav files among `paths`: a file as it is (if it's one), a folder's own and its subfolders' (8 deep,
/// at most `MAX_ADD` files), in name order.
pub fn capture_files(paths: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(d: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let mut ents: Vec<PathBuf> = rd.filter_map(Result::ok).map(|e| e.path()).collect();
        ents.sort();
        for p in ents {
            if out.len() >= MAX_ADD {
                return;
            }
            if p.is_dir() {
                if depth < 8 {
                    walk(&p, depth + 1, out);
                }
            } else if is_capture_file(&p) {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            walk(p, 0, &mut out);
        } else if is_capture_file(p) {
            out.push(p.clone());
        }
        if out.len() >= MAX_ADD {
            out.truncate(MAX_ADD);
            break;
        }
    }
    out
}

/// Whether something dropped on the window is for the captures (D314): a .nam or .wav file, or a folder with captures
/// in it and no songs at its top (a folder of songs still opens as songs).
pub fn is_capture_drop(p: &Path) -> bool {
    if !p.is_dir() {
        return is_capture_file(p);
    }
    let songs = std::fs::read_dir(p).is_ok_and(|rd| {
        rd.filter_map(Result::ok).any(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.ends_with(".psarc")
                || n.ends_with(".feedpak")
                || n.ends_with(".sloppak")
                || n == "manifest.json"
        })
    });
    // (stops at the first one: a big folder isn't walked whole on the UI thread)
    fn any(d: &Path, depth: usize) -> bool {
        let Ok(rd) = std::fs::read_dir(d) else {
            return false;
        };
        rd.filter_map(Result::ok).map(|e| e.path()).any(|p| {
            if p.is_dir() {
                depth < 8 && any(&p, depth + 1)
            } else {
                is_capture_file(&p)
            }
        })
    }
    !songs && any(p, 0)
}

/// The most files one add takes (a folder of a whole hard disk is refused past this).
pub const MAX_ADD: usize = 2000;

fn file_label(p: &Path) -> String {
    p.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("a file")
        .to_string()
}

/// What adding many files did (`add_many`, `adopt_loose`).
#[derive(Debug, Default)]
pub struct AddReport {
    pub added: Vec<Item>,
    /// Files already in the library (the same bytes).
    pub already: usize,
    /// Files that didn't go in, with why.
    pub failed: Vec<(String, String)>,
    /// Nothing among the paths was a .nam or .wav.
    pub none_found: bool,
}

impl AddReport {
    /// One line for a note: "Added 58 · 2 already in · 1 couldn't run (bad.nam: not a NAM capture)".
    pub fn words(&self) -> String {
        if self.none_found {
            return "No .nam or .wav files there".into();
        }
        let mut parts = Vec::new();
        match self.added.len() {
            0 => parts.push("Nothing new added".to_string()),
            1 => parts.push(format!("Added \u{201c}{}\u{201d}", self.added[0].name)),
            n => parts.push(format!("Added {n} captures")),
        }
        if self.already > 0 {
            parts.push(format!("{} already in", self.already));
        }
        match self.failed.len() {
            0 => {}
            1 => parts.push(format!(
                "1 couldn't run ({}: {})",
                self.failed[0].0, self.failed[0].1
            )),
            n => parts.push(format!("{n} couldn't run (first: {})", self.failed[0].0)),
        }
        parts.join(" \u{b7} ")
    }
}

/// A .nam file's own word on what it is ("amp", "pedal", ...), from its metadata.
fn gear_type(bytes: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    v.get("metadata")?
        .get("gear_type")?
        .as_str()
        .map(str::to_lowercase)
}

/// An item with nothing filled in (`add` fills it).
pub fn blank(kind: Kind) -> Item {
    Item {
        id: 0,
        kind,
        name: String::new(),
        file: String::new(),
        added: 0.0,
        source: "file".into(),
        creator: None,
        licence: None,
        tone_id: None,
        tone_url: None,
        gear: None,
        cab: None,
        size: None,
        songs: Vec::new(),
        ir: None,
        skin: None,
        rs: Vec::new(),
        gain: None,
        bass: false,
        trim: None,
        trim_v: 0,
        path: None,
        sum: None,
        tone: None,
        about: None,
        tags: None,
        image: None,
        sorted: false,
        kind_set: false,
        at: None,
    }
}

static LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ROOT: OnceLock<PathBuf> = OnceLock::new();
static FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The player's NAM folder (config.json `nam_folder`), if one is picked.
pub fn folder() -> Option<PathBuf> {
    FOLDER.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_folder_from(config: &qrs_library::Config) {
    let f = config
        .get("nam_folder")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    *FOLDER.lock().unwrap_or_else(|e| e.into_inner()) = f;
}

/// The player picked their NAM folder (the caller keeps it in config.json): looked through at once, on a thread.
pub fn set_folder(f: Option<PathBuf>) {
    *FOLDER.lock().unwrap_or_else(|e| e.into_inner()) = f.clone();
    with(|l| l.folder = f);
    folder::look(true);
}

/// Delete quickRS's own copies of files that are in the player's folder (`folder::drop_copies`), on a thread.
pub fn drop_copies() {
    std::thread::spawn(|| folder::drop_copies(&mut |f| with(|l| f(l))));
}

/// Songs' tones are made of captures (config.json `nam_songs`, on unless set false; P33): else of our models.
static SONGS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn songs_use_nam() -> bool {
    ON && SONGS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_songs_use_nam(on: bool) {
    SONGS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// A song tone's board: of captures (`auto`) when songs use NAM, else of our models.
/// (P41.1: for a song, whose own captures and the amp on its record come first.)
pub fn song_board_in(tone: &qrs_formats::rig::RigTone, song: &auto::SongHint) -> qrs_audio::board::Board {
    if songs_use_nam() {
        ready();
        with(|l| auto::nam_board_for(tone, song, l))
    } else {
        qrs_audio::board::rs_gear::board_for(tone)
    }
}

/// A board's captures whose files aren't loaded (deleted, moved, another computer's, or a build without NAM) fall
/// back to models of ours instead of passing the guitar through dry (P38.2, D154): a missing amp capture turns off
/// and the amp of ours beside it (a song's NAM board keeps it, `auto::swap`) plays, or the model it stands in for
/// (its skin; our clean amp when nothing says) is put in after it, with a cab; a missing IR gives way to our cab, a
/// missing NAM pedal to its drive of ours. Returns how many fell back (the room says so). Nothing happens while the
/// library is still opening.
pub fn heal(board: &mut qrs_audio::board::Board) -> usize {
    if !board.blocks.iter().any(|b| b.def().file && b.on) {
        return 0;
    }
    ready();
    if ON && !is_ready() {
        return 0;
    }
    heal_with(
        board,
        |b| !nam::is_registered(b.asset),
        crate::player::board::captures::skin_of,
    )
}

/// The file blocks on a board whose files aren't loaded (on or off): the room's "capture missing" mark.
pub fn missing_on(board: &qrs_audio::board::Board) -> usize {
    if ON && !is_ready() {
        return 0;
    }
    board
        .blocks
        .iter()
        .filter(|b| b.def().file && !nam::is_registered(b.asset))
        .count()
}

/// `heal`, with what counts as missing and where skins come from (tests).
pub fn heal_with(
    board: &mut qrs_audio::board::Board,
    missing: impl Fn(&qrs_audio::board::Block) -> bool,
    skin: impl Fn(u32) -> Option<String>,
) -> usize {
    use crate::player::board::captures::{engage_with, has_cab};
    use qrs_audio::board::{Block, Kind as BKind, MAX_BLOCKS, catalog};
    let mut n = 0;
    let mut i = 0;
    while i < board.blocks.len() {
        let b = board.blocks[i];
        if !(b.def().file && b.on && missing(&b)) {
            i += 1;
            continue;
        }
        n += 1;
        board.blocks[i].on = false;
        let kind = b.def().kind;
        // the unit of ours to fall back to: one beside it (after, then anywhere) that's off, of the same kind
        let same = |x: &Block| {
            !x.def().file
                && !x.on
                && match kind {
                    BKind::Drive | BKind::Fuzz => matches!(x.def().kind, BKind::Drive | BKind::Fuzz),
                    k => x.def().kind == k,
                }
        };
        let near = board
            .blocks
            .get(i + 1)
            .filter(|x| same(x) && !matches!(kind, BKind::Dynamics | BKind::Reverb))
            .map(|_| i + 1)
            .or_else(|| {
                matches!(kind, BKind::Amp | BKind::Cab)
                    .then(|| board.blocks.iter().position(same))
                    .flatten()
            });
        let uid = match near {
            Some(j) => {
                board.blocks[j].on = true;
                board.blocks[j].uid
            }
            None => {
                // (studio gear and reverbs: nothing of ours is that unit, so the rest of the sound plays without it)
                if matches!(kind, BKind::Dynamics | BKind::Reverb) {
                    i += 1;
                    continue;
                }
                let fallback = match kind {
                    BKind::Amp => "amp_clean",
                    BKind::Cab => "cab_1x12",
                    _ => "green",
                };
                let id = skin(b.asset)
                    .filter(|s| {
                        catalog::find(s).is_some_and(|m| {
                            qrs_audio::board::MODELS[m].kind == kind
                                || (matches!(kind, BKind::Drive | BKind::Fuzz)
                                    && matches!(qrs_audio::board::MODELS[m].kind, BKind::Drive | BKind::Fuzz))
                        })
                    })
                    .unwrap_or_else(|| fallback.to_string());
                let Some(mut nb) = Block::of(&id) else {
                    i += 1;
                    continue;
                };
                nb.on = true;
                let uid = nb.uid;
                if board.blocks.len() < MAX_BLOCKS {
                    board.blocks.insert(i + 1, nb);
                } else {
                    board.blocks[i] = nb;
                }
                // (an amp that comes in with no cab of ours on the board gets one)
                if kind == BKind::Amp
                    && !board
                        .blocks
                        .iter()
                        .any(|x| x.def().kind == BKind::Cab && !x.def().file)
                    && board.blocks.len() < MAX_BLOCKS
                    && let Some(c) = Block::of("cab_1x12")
                {
                    let at = board.index_of(uid).map(|k| k + 1).unwrap_or(board.blocks.len());
                    board.blocks.insert(at, c.with("mic", 2.5));
                }
                uid
            }
        };
        if kind == BKind::Amp {
            engage_with(board, uid, has_cab, &skin);
        }
        i += 1;
    }
    n
}

/// One of our boards for a song's part (the gear index's tones) as songs play it: NAM when songs use NAM.
pub fn nam_of_board(board: qrs_audio::board::Board, part: &str) -> qrs_audio::board::Board {
    if songs_use_nam() {
        ready();
        let bass = part.to_lowercase().contains("bass");
        with(|l| auto::nam_of(board, bass, l))
    } else {
        board
    }
}

#[cfg(feature = "shots")]
/// The library's place and settings, with nothing started (the checker opens it itself).
pub fn init_quiet(data_root: &Path, config: &qrs_library::Config) {
    set_songs_use_nam(config.get("nam_songs").and_then(Value::as_bool).unwrap_or(true));
    set_reference(config);
    set_folder_from(config);
    let _ = ROOT.set(data_root.to_path_buf());
}

/// Open the library at start (on a thread: the board finds captures as soon as they're registered).
pub fn init(data_root: &Path, config: &qrs_library::Config) {
    if !ON {
        return;
    }
    set_songs_use_nam(config.get("nam_songs").and_then(Value::as_bool).unwrap_or(true));
    set_reference(config);
    set_folder_from(config);
    let _ = ROOT.set(data_root.to_path_buf());
    std::thread::spawn(|| {
        ready();
        // (files copied into the folder by hand since: in the library now, D314)
        let rep = with(Library::adopt_loose);
        if !rep.added.is_empty() || !rep.failed.is_empty() {
            crate::applog::write(&format!("captures: found in the folder: {}", rep.words()));
        }
        // (the player's folder, on a thread of its own: files changed since)
        folder::look(false);
        // (captures new to the library get their level trim, measured here: a few tenths of a second each)
        let n = crate::namcheck::calibrate(false);
        if n > 0 {
            crate::applog::write(&format!("captures: {n} level trims measured"));
        }
    });
}

/// The interface reference level captures are driven at (config.json `nam_input_dbu`, Settings › Neural Amp
/// Modeler; +12 dBu unless set).
fn set_reference(config: &qrs_library::Config) {
    if let Some(v) = config.get("nam_input_dbu").and_then(Value::as_f64) {
        nam::set_input_dbu(v as f32);
    }
}

/// Look for new files (the button): captures.json read again if it changed, files copied into quickRS's own folder
/// taken in, and the player's folder looked through, on a thread (`folder::news` says what it found).
pub fn look_again() {
    if !ON {
        return;
    }
    std::thread::spawn(|| {
        ready();
        with(|l| {
            l.sync();
            l.adopt_loose();
        });
        folder::look(true);
    });
}

/// Add files and folders to the library (many at once: `Library::add_many`), their levels measured after on a
/// thread; says what happened.
pub fn add_files(paths: &[PathBuf], as_: Option<Kind>) -> AddReport {
    ready();
    // (files already in the player's folder are found there, not copied beside themselves)
    let theirs = folder();
    let (inside, outside): (Vec<PathBuf>, Vec<PathBuf>) = paths
        .iter()
        .cloned()
        .partition(|p| theirs.as_ref().is_some_and(|f| p.starts_with(f)));
    if !inside.is_empty() {
        folder::look(true);
        if outside.is_empty() {
            return AddReport::default();
        }
    }
    let rep = add_many_with(&outside, as_, &mut |f| with(|l| f(l)));
    if !rep.added.is_empty() {
        std::thread::spawn(|| crate::namcheck::calibrate(false));
    }
    rep
}

/// Whether the library has been opened (it opens on a thread at start: a few seconds for hundreds of captures).
pub fn is_ready() -> bool {
    LOADED.load(std::sync::atomic::Ordering::Acquire)
}

/// The library is open (opened here, on this thread, if the start-up one hasn't yet: a song's tone needs it).
pub fn ready() {
    use std::sync::atomic::Ordering;
    if !ON || LOADED.load(Ordering::Acquire) {
        return;
    }
    let Some(root) = ROOT.get() else { return };
    // (opened outside the library's lock: the UI reads names from it every frame meanwhile)
    static OPENING: Mutex<()> = Mutex::new(());
    let _g = OPENING.lock().unwrap_or_else(|e| e.into_inner());
    if LOADED.load(Ordering::Acquire) {
        return;
    }
    let l = Library::open_in(root, folder());
    with(|x| *x = l);
    REV.fetch_add(1, Ordering::Relaxed);
    LOADED.store(true, Ordering::Release);
}

/// Read the library again if its file changed on disk.
pub fn sync() {
    with(Library::sync);
}

/// A capture's or IR's name, for a block (None: not in the library).
pub fn name_of(id: u32) -> Option<String> {
    with(|l| l.get(id).map(|i| i.name.clone()))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use qrs_audio::board::{Block, Board, Kind as BKind};

    fn ids(b: &Board) -> Vec<(&'static str, bool)> {
        b.blocks.iter().map(|x| (x.def().id, x.on)).collect()
    }

    #[test]
    fn a_missing_capture_falls_back_to_the_model_beside_it() {
        // a song's NAM board: the capture (with its cab), our amp off beside it, our cab off
        let mut nam = Block::of("amp_nam").unwrap();
        nam.asset = 900_001;
        let mut ours = Block::of("amp_lead").unwrap().with("gain", 7.0);
        ours.on = false;
        let mut cab = Block::of("cab_4x12").unwrap();
        cab.on = false;
        let mut b = Board::new(vec![nam, ours, cab]);
        assert_eq!(heal_with(&mut b, |_| true, |_| None), 1);
        assert_eq!(
            ids(&b),
            vec![("amp_nam", false), ("amp_lead", true), ("cab_4x12", true)]
        );
        assert_eq!(b.blocks[1].get("gain"), Some(7.0), "the song's knobs");
        // a file that's there: nothing changes
        let mut b2 = Board::new(vec![nam, ours, cab]);
        assert_eq!(heal_with(&mut b2, |_| false, |_| None), 0);
        assert!(b2.blocks[0].on);
    }

    #[test]
    fn a_missing_capture_with_nothing_beside_it_gets_its_skin_and_a_cab() {
        let mut nam = Block::of("amp_nam").unwrap();
        nam.asset = 900_002;
        let mut ir = Block::of("cab_ir").unwrap();
        ir.asset = 900_003;
        let mut b = Board::new(vec![nam, ir]);
        let n = heal_with(
            &mut b,
            |_| true,
            |a| (a == 900_002).then(|| "amp_crunch".to_string()),
        );
        assert!(n >= 1);
        let on: Vec<&str> = b.blocks.iter().filter(|x| x.on).map(|x| x.def().id).collect();
        assert!(on.contains(&"amp_crunch"), "{:?}", ids(&b));
        assert!(
            b.blocks
                .iter()
                .any(|x| x.on && x.def().kind == BKind::Cab && !x.def().file),
            "{:?}",
            ids(&b)
        );
        assert!(!b.blocks.iter().any(|x| x.on && x.def().file), "{:?}", ids(&b));
        // a missing NAM pedal gives way to the drive of ours after it
        let mut p = Block::of("pedal_nam").unwrap();
        p.asset = 900_004;
        let mut d = Block::of("green").unwrap();
        d.on = false;
        let mut b = Board::new(vec![
            p,
            d,
            Block::of("amp_lead").unwrap(),
            Block::of("cab_4x12").unwrap(),
        ]);
        assert_eq!(heal_with(&mut b, |_| true, |_| None), 1);
        assert_eq!(ids(&b)[..2], [("pedal_nam", false), ("green", true)]);
    }

    pub(super) fn tiny() -> String {
        r#"{"version": "0.5.4", "architecture": "WaveNet", "sample_rate": 48000,
            "metadata": {"name": "Tiny Amp", "gear_make": "Test", "gear_model": "One", "gear_type": "amp"},
            "config": {"layers": [{"input_size": 1, "condition_size": 1, "channels": 1, "head_size": 1,
                "kernel_size": 1, "dilations": [1], "activation": "ReLU", "gated": false, "head_bias": false}],
                "head": null, "head_scale": 1.0},
            "weights": [1.0, 2.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0]}"#
            .to_string()
    }

    #[test]
    fn a_hot_rod_sounds_like_one_model_per_channel() {
        let mut a = blank(Kind::Nam);
        a.name = "Hot Rod Deluxe III \u{b7} Drive 5".into();
        a.gain = Some(5.0);
        a.skin = Some("amp_clean".into());
        a.fix_skin();
        assert_eq!(a.skin.as_deref(), Some("amp_lead"));
        let mut b = blank(Kind::Nam);
        b.name = "2015 Fender Hot Rod Deluxe III \u{b7} edge Funky Clean".into();
        b.gain = Some(4.0);
        b.skin = Some("amp_lead".into());
        b.fix_skin();
        assert_eq!(b.skin.as_deref(), Some("amp_clean"));
    }

    /// P41.1 (D165): clean channels flip to the Twin, a B-18 to the B-15; a JCM800 turned down stays the 800.
    #[test]
    fn clean_channels_sound_like_the_twin_and_a_b18_like_the_b15() {
        let cap = |name: &str, gear: &str, skin: &str, gain: f32, bass: bool| {
            let mut a = blank(Kind::Nam);
            a.name = name.into();
            a.gear = Some(gear.into());
            a.skin = Some(skin.into());
            a.gain = Some(gain);
            a.bass = bass;
            a.fix_skin();
            a.skin.unwrap()
        };
        for (n, g) in [
            (
                "Bogner Ecstasy 101B \u{b7} clean Fender Clean",
                "Bogner Ecstasy 101B",
            ),
            (
                "Mesa Boogie Mark V \u{b7} clean Ch 1 Fat CLN SC",
                "Mesa Boogie Mark V",
            ),
            (
                "Marshall DSL100H \u{b7} clean CH Classic Clean",
                "Marshall DSL100H",
            ),
            ("Marshall JCM900 \u{b7} clean CLEAN 01", "Marshall JCM900"),
        ] {
            assert_eq!(cap(n, g, "amp_lead", 2.0, false), "amp_clean", "{n}");
        }
        assert_eq!(
            cap(
                "Marshall JCM800 \u{b7} clean P5 B5 M5 T5 MV5 G3",
                "Marshall JCM800",
                "amp_lead",
                3.0,
                false
            ),
            "amp_lead"
        );
        // (P41.6) a driven Mark, SLO, Orange or Hiwatt capture sounds like its own voice of ours
        assert_eq!(
            cap(
                "Mesa Boogie Mark V \u{b7} crunch",
                "Mesa Boogie Mark V",
                "amp_lead",
                6.5,
                false
            ),
            "amp_cali"
        );
        assert_eq!(
            cap(
                "Soldano SLO-100 \u{b7} lead",
                "Soldano SLO-100",
                "amp_lead",
                7.0,
                false
            ),
            "amp_snake"
        );
        assert_eq!(
            cap(
                "EVH 5150 III \u{b7} red",
                "EVH 5150 III",
                "amp_modern",
                8.0,
                false
            ),
            "amp_snake"
        );
        assert_eq!(
            cap(
                "Orange Rockerverb 50 \u{b7} dirty",
                "Orange Rockerverb",
                "amp_crunch",
                6.0,
                false
            ),
            "amp_tangerine"
        );
        assert_eq!(
            cap(
                "Hiwatt DR103 \u{b7} loud",
                "Hiwatt DR103",
                "amp_crunch",
                6.0,
                false
            ),
            "amp_surrey"
        );
        assert_eq!(
            cap(
                "Ampeg B-18 \u{b7} clean B18 Bass Chan",
                "Ampeg B-18",
                "amp_bass",
                2.5,
                true
            ),
            "amp_b15"
        );
    }

    /// A data folder of a test's own, its library's ids starting at `base`. The audio side's registry of captures is
    /// one for the whole process, keyed by id: tests running at once whose libraries all started at id 1 registered
    /// and unregistered each other's captures (`files_copied_into_the_folder_are_found` saw its ids unregistered by
    /// another test's clean-up), so each test's ids are its own. The folder is new each time (no leftovers from an
    /// earlier run with the same process id).
    pub(super) fn test_root(name: &str, base: u32) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("qrs-captures-{name}-{}-{nanos}", std::process::id()));
        let dir = root.join("captures");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("captures.json"),
            format!(r#"{{"next": {base}, "items": []}}"#),
        )
        .unwrap();
        root
    }

    #[test]
    fn many_files_and_a_folder_go_in_at_once() {
        let root = test_root("many", 1000);
        let src = root.join("my NAM folder");
        std::fs::create_dir_all(src.join("pedals/deeper")).unwrap();
        std::fs::write(src.join("a.nam"), tiny()).unwrap();
        // (the same capture under another name: passed over, not added twice)
        std::fs::write(src.join("a copy.nam"), tiny()).unwrap();
        std::fs::write(src.join("pedals/b.nam"), tiny().replace("Tiny Amp", "Tiny B")).unwrap();
        std::fs::write(
            src.join("pedals/deeper/c.nam"),
            tiny()
                .replace("Tiny Amp", "Tiny C")
                .replace("\"amp\"", "\"pedal\""),
        )
        .unwrap();
        std::fs::write(src.join("pedals/broken.nam"), "{}").unwrap();
        std::fs::write(src.join("notes.txt"), "not a capture").unwrap();
        let mut l = Library::open(&root);
        let rep = l.add_many(std::slice::from_ref(&src), None);
        let names: Vec<&str> = rep.added.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["Tiny Amp", "Tiny B", "Tiny C"]);
        assert_eq!(rep.already, 1);
        assert_eq!(rep.failed.len(), 1);
        assert_eq!(rep.failed[0].0, "broken.nam");
        assert_eq!(l.items[2].kind, Kind::Pedal, "its metadata says pedal");
        assert!(
            rep.words()
                .starts_with("Added 3 captures \u{b7} 1 already in \u{b7} 1 couldn't run"),
            "{}",
            rep.words()
        );
        // again: nothing new
        let rep = l.add_many(&[src.join("a.nam"), src.join("pedals")], None);
        assert!(rep.added.is_empty());
        assert_eq!(rep.already, 3);
        assert_eq!(rep.words().split(" \u{b7} ").next(), Some("Nothing new added"));
        // a folder with nothing to add
        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(l.add_many(&[empty], None).none_found);
        for it in &l.items {
            nam::unregister(it.id);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn what_a_drop_on_the_window_is_for() {
        let root = std::env::temp_dir().join(format!("qrs-captures-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let caps = root.join("caps");
        let songs = root.join("songs");
        std::fs::create_dir_all(caps.join("deep")).unwrap();
        std::fs::create_dir_all(&songs).unwrap();
        std::fs::write(caps.join("deep/a.nam"), "x").unwrap();
        std::fs::write(songs.join("a.nam"), "x").unwrap();
        std::fs::write(songs.join("song.psarc"), "x").unwrap();
        assert!(is_capture_drop(&caps), "a folder of captures");
        assert!(!is_capture_drop(&songs), "a folder of songs opens as songs");
        assert!(is_capture_drop(&caps.join("deep/a.nam")));
        assert!(is_capture_drop(Path::new("cab.WAV")));
        assert!(!is_capture_drop(Path::new("song.psarc")));
        assert!(!is_capture_drop(&root.join("nothing-here")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn files_copied_into_the_folder_are_found() {
        let root = test_root("loose", 2000);
        let src = root.join("in");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("first.nam"), tiny()).unwrap();
        let mut l = Library::open(&root);
        let first = l.add_path_as(&src.join("first.nam"), None).unwrap();
        // copied in by hand: a new one, a copy of the first, a broken one, one with quickRS's numbered name
        let dir = root.join("captures");
        std::fs::write(dir.join("dropped-by-hand.nam"), tiny().replace("Tiny Amp", "")).unwrap();
        std::fs::write(dir.join("again.nam"), tiny()).unwrap();
        std::fs::write(dir.join("junk.nam"), "not json").unwrap();
        std::fs::write(
            dir.join("31 Old Friend.nam"),
            // (no name in it either, but other bytes)
            tiny().replace("Tiny Amp", " "),
        )
        .unwrap();
        std::fs::write(dir.join("readme.txt"), "x").unwrap();
        let rep = l.adopt_loose();
        let mut got: Vec<(String, String)> = rep
            .added
            .iter()
            .map(|i| (i.name.clone(), i.file.clone()))
            .collect();
        got.sort();
        assert_eq!(
            got,
            [
                ("Old Friend".to_string(), "31 Old Friend.nam".to_string()),
                ("dropped-by-hand".to_string(), "dropped-by-hand.nam".to_string()),
            ],
            "named by the file (quickRS's number taken off), kept where they are"
        );
        assert_eq!(rep.already, 1);
        assert_eq!(rep.failed.len(), 1);
        assert!(
            rep.added
                .iter()
                .all(|i| i.source == "file" && i.id != first.id && nam::is_registered(i.id))
        );
        // (quickRS's own number is its id again, P54.13; the other gets a new one)
        let id_of = |n: &str| rep.added.iter().find(|i| i.name == n).map(|i| i.id);
        assert_eq!(id_of("Old Friend"), Some(31));
        assert!(id_of("dropped-by-hand").unwrap() > first.id);
        // in captures.json now: opened again, all three, and nothing more to find
        let mut l2 = Library::open(&root);
        assert_eq!(l2.items.len(), 3);
        assert!(l2.adopt_loose().added.is_empty());
        for it in &l2.items {
            nam::unregister(it.id);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_or_broken_list_is_never_saved_over_or_renumbered() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = test_root("locked", 4000);
        let dir = root.join("captures");
        // a library of two, saved by quickRS: "4000 Tiny Amp.nam", "4001 Tiny B.nam"
        let src = root.join("in");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.nam"), tiny()).unwrap();
        std::fs::write(src.join("b.nam"), tiny().replace("Tiny Amp", "Tiny B")).unwrap();
        let mut l = Library::open(&root);
        let rep = l.add_many(&[src.join("a.nam"), src.join("b.nam")], None);
        assert_eq!(rep.added.len(), 2);
        let ids: Vec<(u32, String)> = l.items.iter().map(|i| (i.id, i.file.clone())).collect();
        for it in &l.items {
            nam::unregister(it.id);
        }
        let list = dir.join("captures.json");
        let saved = std::fs::read(&list).unwrap();
        // locked at start: nothing adopted, nothing saved, adding refused with why
        let hold = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&list)
            .unwrap();
        let mut l = Library::open(&root);
        assert!(l.items.is_empty());
        assert!(l.adopt_loose().added.is_empty());
        assert!(l.add_path_as(&src.join("a.nam"), None).is_err());
        assert!(l.locked().is_some());
        drop(hold);
        assert_eq!(std::fs::read(&list).unwrap(), saved, "captures.json untouched");
        // broken: kept as .bad, nothing adopted this session
        std::fs::write(&list, "{ cut short").unwrap();
        let mut l = Library::open(&root);
        assert!(l.adopt_loose().added.is_empty());
        assert!(dir.join("captures.json.bad").exists());
        // the next start (no list now): the files come back under their own numbers
        let mut l = Library::open(&root);
        let rep = l.adopt_loose();
        let mut got: Vec<(u32, String)> = rep.added.iter().map(|i| (i.id, i.file.clone())).collect();
        got.sort();
        assert_eq!(got, ids, "the ids saved tones use");
        // and a new one never takes a file name that's there
        std::fs::write(dir.join("4002 Tiny C.nam"), "not mine").unwrap();
        let it = l
            .add(
                Kind::Nam,
                "Tiny C",
                tiny().replace("Tiny Amp", "Tiny C").as_bytes(),
                blank(Kind::Nam),
            )
            .unwrap();
        assert_ne!(it.file, "4002 Tiny C.nam");
        assert_eq!(
            std::fs::read_to_string(dir.join("4002 Tiny C.nam")).unwrap(),
            "not mine"
        );
        for it in &l.items {
            nam::unregister(it.id);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_too_big_wav_is_not_taken_for_an_ir() {
        let root = test_root("big", 5000);
        let f = root.join("recording.wav");
        let file = std::fs::File::create(&f).unwrap();
        file.set_len(MAX_IR_BYTES + 1).unwrap();
        drop(file);
        let mut l = Library::open(&root);
        let e = l.add_path_as(&f, None).unwrap_err();
        assert!(e.contains("too long to be an impulse response"), "{e}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn captures_are_kept_and_found_again() {
        let root = test_root("kept", 3000);
        let src = root.join("in");
        std::fs::create_dir_all(&src).unwrap();
        let f = src.join("my amp.nam");
        std::fs::write(&f, tiny()).unwrap();
        let mut l = Library::open(&root);
        let it = l.add_path_as(&f, None).unwrap();
        assert_eq!(it.name, "Tiny Amp");
        assert_eq!(it.gear.as_deref(), Some("Test One"));
        assert!(nam::is_registered(it.id));
        // junk is refused and leaves nothing behind
        let bad = src.join("bad.nam");
        std::fs::write(&bad, "{}").unwrap();
        assert!(l.add_path_as(&bad, None).is_err());
        assert_eq!(l.items.len(), 1);
        // opened again: the same item, registered again
        nam::unregister(it.id);
        let l2 = Library::open(&root);
        // (the same items: `added` may lose its last digit through JSON)
        let sig = |v: &[Item]| {
            v.iter()
                .map(|i| (i.id, i.name.clone(), i.file.clone(), i.gear.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(sig(&l2.items), sig(&l.items));
        assert!((l2.items[0].added - l.items[0].added).abs() < 1e-3);
        assert!(nam::is_registered(it.id));
        let mut l2 = l2;
        l2.remove(it.id);
        assert!(l2.items.is_empty());
        assert!(!nam::is_registered(it.id));
        let _ = std::fs::remove_dir_all(&root);
    }
}
