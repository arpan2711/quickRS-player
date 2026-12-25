//! Your NAM folder: the one folder the player picks (config.json `nam_folder`). Its captures and IRs are used where
//! they are, never copied or changed: the library keeps what it knows about each (id, level, songs, words, picture)
//! in captures.json and finds the file by its path in the folder, or by its contents when it was moved or renamed.
//!
//! A scan walks the folder and reads only files that are new or changed (`Seen`: size and time per file, kept in
//! `<data>/.quickrs-cache/nam-folder.json`), so looking again costs a directory listing. It runs on its own thread
//! (`look`), with the library's lock taken only to copy the list out and put the changes in.
//!
//! The notes TONE3000 tools leave beside captures (`TONE_INFO.txt`: title, creator, licence, gear, link,
//! description) and a picture in the same folder are read too.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use qrs_audio::board::nam;
use serde_json::{Map, Value, json};

use super::{Item, Kind, Library, Lock, blank, check, digest, is_capture_file, now, too_big};

/// The notes file beside a tone's captures.
pub const NOTES: &str = "TONE_INFO.txt";
/// How deep under the folder captures are looked for, and how many are taken.
const DEEP: usize = 8;
const MOST: usize = 5000;

/// What the notes beside a tone's files say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notes {
    pub title: String,
    pub creator: Option<String>,
    pub licence: Option<String>,
    pub gear: Option<String>,
    pub makes: Option<String>,
    pub tags: Option<String>,
    pub url: Option<String>,
    pub tone_id: Option<u64>,
    pub about: Option<String>,
}

impl Notes {
    pub fn parse(text: &str) -> Option<Notes> {
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        let mut n = Notes {
            title: lines.next()?.trim().to_string(),
            ..Default::default()
        };
        if n.title.is_empty() {
            return None;
        }
        for l in lines.by_ref() {
            let l = l.trim();
            if l.is_empty() {
                break;
            }
            let Some((k, v)) = l.split_once(':') else { continue };
            let v = Some(v.trim().to_string()).filter(|v| !v.is_empty());
            match k.trim().to_lowercase().as_str() {
                "creator" => n.creator = v,
                "license" | "licence" => n.licence = v,
                "gear" => n.gear = v.map(|v| v.to_lowercase()),
                "makes" => n.makes = v,
                "tags" => n.tags = v,
                "link" => {
                    n.tone_id = v
                        .as_deref()
                        .and_then(|u| u.trim_end_matches('/').rsplit(['-', '/']).next()?.parse().ok());
                    n.url = v.filter(|u| u.starts_with("https://"));
                }
                _ => {}
            }
        }
        let about = lines.collect::<Vec<_>>().join("\n").trim().to_string();
        n.about = (!about.is_empty()).then_some(about);
        Some(n)
    }

    /// The same words, for a tone quickRS downloads.
    pub fn text(&self) -> String {
        let mut s = format!("{}\n", self.title);
        for (k, v) in [
            ("Creator", &self.creator),
            ("License", &self.licence),
            ("Gear", &self.gear),
            ("Makes", &self.makes),
            ("Tags", &self.tags),
            ("Link", &self.url),
        ] {
            if let Some(v) = v {
                s.push_str(&format!("{k}: {v}\n"));
            }
        }
        s.push_str("Downloaded from TONE3000\n");
        if let Some(a) = &self.about {
            s.push_str(&format!("\n{a}\n"));
        }
        s
    }

    /// Fill an item with what they say.
    fn tell(&self, it: &mut Item) {
        let set = |to: &mut Option<String>, v: &Option<String>| {
            if v.is_some() {
                to.clone_from(v);
            }
        };
        it.tone = Some(self.title.clone());
        set(&mut it.creator, &self.creator);
        set(&mut it.licence, &self.licence);
        set(&mut it.tone_url, &self.url);
        set(&mut it.about, &self.about);
        if self.tone_id.is_some() {
            it.tone_id = self.tone_id;
        }
        if it.gear.is_none() {
            it.gear.clone_from(&self.makes);
        }
        let tags: Vec<&str> = [&self.makes, &self.tags]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        if !tags.is_empty() {
            it.tags = Some(tags.join(", "));
        }
        if it.kind == Kind::Nam && it.cab.is_none() {
            it.cab = match self.gear.as_deref() {
                Some("amp-cab" | "full-rig") => Some(true),
                Some("amp") => Some(false),
                _ => None,
            };
        }
    }
}

/// What a file is, by what's known of it: the gear TONE3000 lists it as, a capture's own metadata, and for an IR
/// how long it rings (a speaker cab is over in a few hundredths of a second).
pub fn sort(wav: bool, bytes: &[u8], gear: Option<&str>) -> Kind {
    if wav {
        return match gear {
            Some("cab") => Kind::Ir,
            Some("space") => Kind::Space,
            _ if nam::inspect_ir(bytes) == Ok(true) => Kind::Space,
            _ => Kind::Ir,
        };
    }
    match gear {
        Some("pedal") => Kind::Pedal,
        Some("outboard") => Kind::Studio,
        Some("amp" | "amp-cab" | "full-rig") => Kind::Nam,
        _ => match super::gear_type(bytes).as_deref() {
            Some("pedal") => Kind::Pedal,
            Some("studio" | "outboard") => Kind::Studio,
            _ => Kind::Nam,
        },
    }
}

/// A file's name as people read it ("lxp1_hall_b" → "lxp1 hall b"), with quickRS's own number taken off.
fn stem_words(p: &Path) -> String {
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("capture");
    stem.replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A file's name with its tone's in front when it says nothing of it ("reverb 1" → "Roland Re-301 · reverb 1").
fn clear_name(stem: &str, tone: Option<&str>) -> String {
    let Some(t) = tone.filter(|t| !t.is_empty()) else {
        return stem.to_string();
    };
    let low = stem.to_lowercase();
    let told = t
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w.len() > 2 && low.contains(w));
    if told {
        stem.to_string()
    } else {
        format!("{t} \u{b7} {stem}")
    }
}

/// A file in the folder.
struct Found {
    /// Its path in the folder, with `/` between the parts.
    rel: String,
    path: PathBuf,
    len: u64,
    time: u64,
}

/// What a walk of the folder found.
#[derive(Default)]
struct Walk {
    files: Vec<Found>,
    /// By folder (its path in the folder): the notes there and a picture.
    notes: HashMap<String, PathBuf>,
    pictures: HashMap<String, String>,
}

fn is_picture(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["jpg", "jpeg", "png", "webp"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}

/// Every capture under `root` (None: the folder can't be read: a drive that isn't connected, no permission).
/// (`own`: quickRS's own captures folder. Its files aren't the player's, wherever the player's folder is.)
fn walk(root: &Path, own: &Path) -> Option<Walk> {
    fn go(d: &Path, rel: &str, depth: usize, w: &mut Walk, own: &Path) {
        if same_file(d, own) {
            return;
        }
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let mut ents: Vec<(String, std::fs::DirEntry)> = rd
            .filter_map(Result::ok)
            .filter_map(|e| Some((e.file_name().to_str()?.to_string(), e)))
            .filter(|(n, _)| !n.starts_with('.'))
            .collect();
        ents.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, e) in ents {
            if w.files.len() >= MOST {
                return;
            }
            let p = e.path();
            let at = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            let Ok(m) = std::fs::metadata(&p) else { continue };
            if m.is_dir() {
                if depth < DEEP {
                    go(&p, &at, depth + 1, w, own);
                }
            } else if is_capture_file(&p) {
                let time = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                w.files.push(Found {
                    rel: at,
                    path: p,
                    len: m.len(),
                    time,
                });
            } else if name.eq_ignore_ascii_case(NOTES) {
                w.notes.insert(rel.to_string(), p);
            } else if is_picture(&p) {
                w.pictures.entry(rel.to_string()).or_insert(at);
            }
        }
    }
    std::fs::read_dir(root).ok()?;
    let mut w = Walk::default();
    go(root, "", 0, &mut w, own);
    Some(w)
}

/// What stands for the nearest folder at or above a file's ("a/b/c.nam": a/b, then a, then the top).
fn nearest<'a, T>(rel: &str, by: &'a HashMap<String, T>) -> Option<&'a T> {
    let mut at = rel;
    loop {
        let up = at.rsplit_once('/').map_or("", |(d, _)| d);
        if let Some(v) = by.get(up) {
            return Some(v);
        }
        if up.is_empty() {
            return None;
        }
        at = up;
    }
}

/// A file as last read: its size and time, what's in it, and why it can't be used (if it can't).
#[derive(Clone, Debug, PartialEq)]
struct Seen {
    len: u64,
    time: u64,
    sum: String,
    bad: Option<String>,
}

fn seen_path(captures: &Path) -> PathBuf {
    captures
        .parent()
        .unwrap_or(captures)
        .join(".quickrs-cache")
        .join("nam-folder.json")
}

fn load_seen(captures: &Path, folder: &Path) -> HashMap<String, Seen> {
    let read = || -> Option<HashMap<String, Seen>> {
        let v: Value = serde_json::from_slice(&std::fs::read(seen_path(captures)).ok()?).ok()?;
        if v.get("folder")?.as_str()? != folder.to_string_lossy() {
            return None;
        }
        Some(
            v.get("files")?
                .as_object()?
                .iter()
                .filter_map(|(k, f)| {
                    Some((
                        k.clone(),
                        Seen {
                            len: f.get("len")?.as_u64()?,
                            time: f.get("time")?.as_u64()?,
                            sum: f.get("sum")?.as_str()?.to_string(),
                            bad: f.get("bad").and_then(Value::as_str).map(str::to_string),
                        },
                    ))
                })
                .collect(),
        )
    };
    read().unwrap_or_default()
}

fn save_seen(captures: &Path, folder: &Path, seen: &HashMap<String, Seen>) {
    let files: Map<String, Value> = seen
        .iter()
        .map(|(k, s)| {
            let mut f = json!({"len": s.len, "time": s.time, "sum": s.sum});
            if let Some(b) = &s.bad {
                f["bad"] = json!(b);
            }
            (k.clone(), f)
        })
        .collect();
    let v = json!({"folder": folder.to_string_lossy(), "files": files});
    let _ = qrs_library::paths::write_atomic(&seen_path(captures), &v.to_string());
}

pub fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

/// What a scan did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scan {
    /// The captures new to the library.
    pub added: Vec<u32>,
    /// Captures already known, found (or found again) in the folder.
    pub linked: usize,
    /// Captures whose file isn't in the folder any more.
    pub gone: usize,
    /// Files that can't be used, with why.
    pub failed: Vec<(String, String)>,
    /// The folder can't be reached (a drive that isn't connected).
    pub offline: bool,
    /// Files read (not known from the last look).
    pub read: usize,
}

impl Scan {
    /// One line for the player.
    pub fn words(&self) -> String {
        if self.offline {
            return "Your NAM folder can't be reached. Is its drive connected?".into();
        }
        let mut s = match (self.added.len(), self.linked) {
            (0, 0) => "Nothing new in your NAM folder".to_string(),
            (0, n) => format!(
                "{n} capture{} found in your NAM folder",
                if n == 1 { "" } else { "s" }
            ),
            (1, _) => "1 new capture".into(),
            (n, _) => format!("{n} new captures"),
        };
        match self.failed.len() {
            0 => {}
            1 => s.push_str(&format!(
                " \u{b7} 1 file can't be used ({}: {})",
                self.failed[0].0, self.failed[0].1
            )),
            n => s.push_str(&format!(
                " \u{b7} {n} files can't be used (first: {})",
                self.failed[0].0
            )),
        }
        s
    }
}

/// How far a scan is: files looked at, of how many (0: not scanning).
static DONE: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);

/// Bring the library up to date with its folder, through `lock` (the app's library, or a test's).
pub(super) fn scan(lock: Lock) -> Scan {
    let mut rep = Scan::default();
    let (mut items, mut dir, mut folder, mut hidden, mut shut) =
        (Vec::new(), PathBuf::new(), None, Vec::new(), false);
    lock(&mut |l| {
        items = l.items.clone();
        dir = l.dir.clone();
        folder.clone_from(&l.folder);
        hidden.clone_from(&l.hidden);
        // (the list couldn't be read this session: nothing may be saved over it, D410)
        shut = l.locked.is_some() || l.was_bad;
    });
    if shut {
        return rep;
    }
    let before = items.clone();
    if let Some(folder) = folder {
        let w =
            walk(&folder, &dir).filter(|w| !w.files.is_empty() || !items.iter().any(|i| i.path.is_some()));
        match w {
            // (an empty folder that had captures is a mount point with its drive away: nothing is forgotten)
            None => rep.offline = true,
            Some(w) => look_through(&folder, &dir, w, &mut items, &hidden, &mut rep, lock),
        }
    }
    sort_unsorted(&dir, &mut items);
    let changed: Vec<Item> = items.into_iter().filter(|i| !before.contains(i)).collect();
    let offline = rep.offline;
    // (what each capture says of itself, read here: the list isn't held while megabytes of weights parse)
    let mut infos = super::InfoCache::load(&dir);
    infos.keep();
    let mut root = None;
    lock(&mut |l| root.clone_from(&l.folder));
    for c in changed.iter().filter(|c| !c.kind.is_ir()) {
        let Some(p) = c.path.as_deref().zip(root.as_ref()).map(|(p, f)| f.join(p)) else {
            continue;
        };
        let key = super::InfoCache::key(&p);
        if infos.get(&key).is_none()
            && let Some(i) = std::fs::read_to_string(&p)
                .ok()
                .and_then(|j| nam::inspect(&j).ok())
        {
            infos.put(key, &i);
        }
    }
    infos.save();
    lock(&mut |l| l.take_in(&changed, offline));
    TOTAL.store(0, Ordering::Relaxed);
    rep
}

fn look_through(
    folder: &Path,
    dir: &Path,
    w: Walk,
    items: &mut Vec<Item>,
    hidden: &[String],
    rep: &mut Scan,
    lock: Lock,
) {
    DONE.store(0, Ordering::Relaxed);
    TOTAL.store(w.files.len(), Ordering::Relaxed);
    let old = load_seen(dir, folder);
    let mut seen: HashMap<String, Seen> = HashMap::new();
    let there: HashSet<&str> = w.files.iter().map(|f| f.rel.as_str()).collect();
    let notes: HashMap<String, Notes> = w
        .notes
        .iter()
        .filter_map(|(d, p)| {
            let text = std::fs::read(p).ok()?;
            Some((d.clone(), Notes::parse(&String::from_utf8_lossy(&text))?))
        })
        .collect();
    let known = |f: &Found| old.get(&f.rel).filter(|s| s.len == f.len && s.time == f.time);
    // (quickRS's own copies from before are matched by what's in them, so saved sounds keep their captures)
    if w.files.iter().any(|f| known(f).is_none()) {
        for i in items.iter_mut().filter(|i| i.sum.is_none() && !i.file.is_empty()) {
            i.sum = std::fs::read(dir.join(&i.file)).ok().map(|b| hex(&digest(&b)));
        }
    }
    let mut by_sum: HashMap<String, usize> = HashMap::new();
    let mut by_path: HashMap<String, usize> = HashMap::new();
    for (n, i) in items.iter().enumerate() {
        if let Some(s) = &i.sum {
            by_sum.entry(s.clone()).or_insert(n);
        }
        if let Some(p) = &i.path {
            by_path.insert(p.clone(), n);
        }
    }
    let mut touched: HashSet<usize> = HashSet::new();
    for f in &w.files {
        DONE.fetch_add(1, Ordering::Relaxed);
        let mut bytes = None;
        let s = match known(f) {
            Some(s) => s.clone(),
            None => {
                rep.read += 1;
                let mut s = Seen {
                    len: f.len,
                    time: f.time,
                    sum: String::new(),
                    bad: too_big(&f.path),
                };
                if s.bad.is_none() {
                    // (a file that can't be read now is tried again next time)
                    let Ok(b) = std::fs::read(&f.path) else { continue };
                    s.sum = hex(&digest(&b));
                    bytes = Some(b);
                }
                s
            }
        };
        if let Some(bad) = &s.bad {
            rep.failed.push((f.rel.clone(), bad.clone()));
            seen.insert(f.rel.clone(), s);
            continue;
        }
        if let Some(&n) = by_path.get(&f.rel) {
            if items[n].sum.as_deref() != Some(s.sum.as_str()) {
                // (the same file with something else in it: the same capture, measured again)
                items[n].sum = Some(s.sum.clone());
                items[n].trim = None;
                items[n].trim_v = 0;
                touched.insert(n);
            }
            seen.insert(f.rel.clone(), s);
            continue;
        }
        if let Some(&n) = by_sum.get(&s.sum) {
            let it = &mut items[n];
            if it.path.as_deref().is_none_or(|p| !there.contains(p)) {
                it.path = Some(f.rel.clone());
                by_path.insert(f.rel.clone(), n);
                touched.insert(n);
                rep.linked += 1;
            }
            seen.insert(f.rel.clone(), s);
            continue;
        }
        if hidden.contains(&s.sum) {
            seen.insert(f.rel.clone(), s);
            continue;
        }
        let Some(b) = bytes.or_else(|| std::fs::read(&f.path).ok()) else {
            continue;
        };
        let gear = nearest(&f.rel, &notes).and_then(|n| n.gear.clone());
        let (_, name) = super::kind_and_name(&f.path, &b, None);
        let kind = sort(super::is_wav(&f.path), &b, gear.as_deref());
        let mut id = Err(String::new());
        lock(&mut |l| id = l.reserve());
        let Ok(id) = id else { return };
        match check(kind, id, &b, blank(kind)) {
            Ok(meta) => {
                by_sum.insert(s.sum.clone(), items.len());
                by_path.insert(f.rel.clone(), items.len());
                touched.insert(items.len());
                items.push(Item {
                    id,
                    name,
                    added: now(),
                    path: Some(f.rel.clone()),
                    sum: Some(s.sum.clone()),
                    sorted: true,
                    ..meta
                });
                rep.added.push(id);
                seen.insert(f.rel.clone(), s);
            }
            Err(e) => {
                nam::unregister(id);
                rep.failed.push((f.rel.clone(), e.clone()));
                seen.insert(f.rel.clone(), Seen { bad: Some(e), ..s });
            }
        }
    }
    rep.gone = items
        .iter()
        .filter(|i| i.path.as_deref().is_some_and(|p| !there.contains(p)))
        .count();
    // what the notes and pictures beside them say
    for i in items.iter_mut() {
        let Some(rel) = i.path.clone().filter(|p| there.contains(p.as_str())) else {
            continue;
        };
        if let Some(n) = nearest(&rel, &notes) {
            n.tell(i);
            if !i.sorted && !i.kind_set && n.gear.is_some() {
                // (the gear alone settles these; an outboard IR is listened to: `sort_unsorted`)
                let wav = super::is_wav(Path::new(&rel));
                let gear = n.gear.as_deref();
                if !wav || matches!(gear, Some("cab" | "space")) {
                    i.kind = sort(wav, b"", gear);
                    i.sorted = true;
                }
            }
        }
        match nearest(&rel, &w.pictures) {
            Some(p) => i.image = Some(p.clone()),
            // (a picture that was in the folder and isn't any more; one quickRS fetched, "@...", stays)
            None if i.image.as_deref().is_some_and(|p| !p.starts_with('@')) => i.image = None,
            None => {}
        }
    }
    // names: a capture's own, unless others say the same (six settings of one unit): then its file's
    let mut count: HashMap<String, usize> = HashMap::new();
    for i in items.iter() {
        *count.entry(i.name.to_lowercase()).or_default() += 1;
    }
    for n in touched {
        let i = &mut items[n];
        let Some(rel) = i.path.as_deref().filter(|_| i.source == "file") else {
            continue;
        };
        let shared = count.get(&i.name.to_lowercase()).is_some_and(|c| *c > 1);
        if shared || super::is_wav(Path::new(rel)) {
            i.name = clear_name(&stem_words(Path::new(rel)), i.tone.as_deref());
        }
    }
    if seen != old {
        save_seen(dir, folder, &seen);
    }
}

/// Captures from before the kinds were told apart (studio gear filed as amps, reverbs as cabs) get their kind, once.
fn sort_unsorted(dir: &Path, items: &mut [Item]) {
    for i in items.iter_mut().filter(|i| !i.sorted && !i.kind_set) {
        let Some(p) =
            i.at.clone()
                .or_else(|| (!i.file.is_empty()).then(|| dir.join(&i.file)))
        else {
            continue;
        };
        let Ok(b) = std::fs::read(&p) else { continue };
        let k = sort(super::is_wav(&p), &b, None);
        // (a capture picked as a pedal stays one: only what the old list couldn't say is changed)
        if matches!(k, Kind::Studio | Kind::Space) {
            i.kind = k;
        }
        i.sorted = true;
    }
}

impl Library {
    /// Where an item's file is now: in the player's folder, else quickRS's own copy of it.
    pub(super) fn locate(&self, it: &Item) -> Option<PathBuf> {
        let linked = it
            .path
            .as_deref()
            .and_then(|p| self.folder.as_ref().map(|f| f.join(p)))
            .filter(|p| p.is_file());
        linked.or_else(|| {
            (!it.file.is_empty())
                .then(|| self.dir.join(&it.file))
                .filter(|p| p.is_file())
        })
    }

    /// A scan's changes put in, by id (an item removed meanwhile stays removed), and saved once.
    fn take_in(&mut self, changed: &[Item], offline: bool) {
        let mut again: Vec<u32> = Vec::new();
        for c in changed {
            match self.items.iter_mut().find(|i| i.id == c.id) {
                Some(i) => {
                    // (a level measured while the scan ran is kept, unless the file itself changed)
                    let (trim, trim_v) = if i.sum.is_some() && i.sum != c.sum {
                        (None, 0)
                    } else {
                        (i.trim, i.trim_v)
                    };
                    if i.sum != c.sum || i.kind != c.kind {
                        again.push(c.id);
                    }
                    let songs = std::mem::take(&mut i.songs);
                    *i = Item {
                        trim,
                        trim_v,
                        songs,
                        ..c.clone()
                    };
                }
                None if self.next > c.id
                    && c.path.is_some()
                    && !self.hidden.iter().any(|h| c.sum.as_ref() == Some(h)) =>
                {
                    self.items.push(c.clone());
                    again.push(c.id);
                }
                None => {}
            }
        }
        // (a file that came, went or moved is registered from where it is now)
        let mut infos = super::InfoCache::load(&self.dir);
        infos.keep();
        for n in 0..self.items.len() {
            let at = self.locate(&self.items[n]);
            if at != self.items[n].at || again.contains(&self.items[n].id) {
                self.items[n].at = at;
                let it = self.items[n].clone();
                if let Err(e) = self.register(&it, &mut infos) {
                    crate::applog::write(&format!("captures: {} not loaded: {e}", it.name));
                }
            }
        }
        infos.save();
        if !changed.is_empty()
            && let Err(e) = self.save()
        {
            crate::applog::write(&format!("captures: the list not saved: {e}"));
        }
        self.offline = offline;
        super::REV.fetch_add(1, Ordering::Relaxed);
    }

    /// The bytes quickRS's own copies take that the player's folder has too (what `drop_copies` frees).
    pub fn copies(&self) -> (usize, u64) {
        let own: Vec<u64> = self
            .items
            .iter()
            .filter(|i| self.copy_is_spare(i))
            .filter_map(|i| std::fs::metadata(self.dir.join(&i.file)).ok())
            .map(|m| m.len())
            .collect();
        (own.len(), own.iter().sum())
    }

    /// quickRS has its own copy of a file it plays from the folder (told by where it plays from: no disk read).
    fn copy_is_spare(&self, i: &Item) -> bool {
        !i.file.is_empty()
            && i.path.is_some()
            && i.at
                .as_ref()
                .is_some_and(|a| self.folder.as_ref().is_some_and(|f| a.starts_with(f)))
    }

    /// quickRS's own copies that aren't needed: (id, the copy, the player's file).
    fn spares(&self) -> Vec<(u32, PathBuf, PathBuf)> {
        self.items
            .iter()
            .filter(|i| self.copy_is_spare(i))
            .filter_map(|i| Some((i.id, self.dir.join(&i.file), i.at.clone()?)))
            .collect()
    }

    /// Where a tone picked on TONE3000 goes in the player's folder: beside its other files, else a folder of its own.
    pub(super) fn tone_dir(&self, meta: &Item) -> Option<PathBuf> {
        let folder = self.folder.as_ref().filter(|f| f.is_dir())?;
        let Some(tone) = &meta.tone else {
            return Some(folder.clone());
        };
        let beside = self
            .items
            .iter()
            .filter(|i| meta.tone_id.is_some() && i.tone_id == meta.tone_id)
            .find_map(|i| Some(folder.join(i.path.as_deref()?).parent()?.to_path_buf()))
            .filter(|d| d.is_dir() && d != folder);
        Some(beside.unwrap_or_else(|| {
            folder.join(match &meta.creator {
                Some(c) => format!("{} - {}", super::safe(tone), super::safe(c)),
                None => super::safe(tone),
            })
        }))
    }
}

/// Two paths lead to one file or folder (links followed).
pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Whether a folder can't be the player's: it's quickRS's own, or inside it.
pub(crate) fn is_quickrs_own(f: &Path) -> bool {
    let own = super::with(|l| l.dir.clone());
    match (f.canonicalize(), own.canonicalize()) {
        (Ok(f), Ok(own)) => f.starts_with(own),
        _ => f.starts_with(&own),
    }
}

/// Delete quickRS's own copies of files that are in the player's folder with the same contents (each compared before
/// it goes; the folder's files are never touched): how many went.
pub(super) fn drop_copies(lock: Lock) -> usize {
    let mut spares = Vec::new();
    lock(&mut |l| spares = l.spares());
    let mut gone = Vec::new();
    for (id, own, theirs) in spares {
        // (one file under two names is no copy: deleting it would lose it)
        if same_file(&own, &theirs) {
            continue;
        }
        let same = match (std::fs::read(&own), std::fs::read(&theirs)) {
            (Ok(a), Ok(b)) => a == b,
            (Err(e), Ok(_)) => e.kind() == std::io::ErrorKind::NotFound,
            _ => false,
        };
        if same && (!own.exists() || std::fs::remove_file(&own).is_ok()) {
            gone.push(id);
        }
    }
    if !gone.is_empty() {
        lock(&mut |l| {
            for i in l.items.iter_mut().filter(|i| gone.contains(&i.id)) {
                i.file.clear();
            }
            let _ = l.save();
        });
    }
    gone.len()
}

// -- looking, on its own thread ----------------------------------------------------------------------------------

#[derive(Default)]
struct Looking {
    running: bool,
    /// Asked for again while one ran.
    again: bool,
    last: Option<(Instant, Scan)>,
    /// A look the player asked for has something to say (`news`).
    tell: bool,
    /// Ids that came with the last scans (marked "new" in the lists this session).
    fresh: HashSet<u32>,
}

fn looking() -> &'static Mutex<Looking> {
    static L: std::sync::OnceLock<Mutex<Looking>> = std::sync::OnceLock::new();
    L.get_or_init(Default::default)
}

fn state() -> std::sync::MutexGuard<'static, Looking> {
    looking().lock().unwrap_or_else(|e| e.into_inner())
}

/// Look through the folder now, on a thread (`tell`: the player asked, `news` says what came of it).
pub fn look(tell: bool) {
    {
        let mut s = state();
        s.tell |= tell;
        if s.running {
            s.again = true;
            return;
        }
        s.running = true;
    }
    std::thread::spawn(|| {
        loop {
            super::ready();
            let t = Instant::now();
            let rep = scan(&mut |f| super::with(|l| f(l)));
            if rep.read > 0 || rep.linked > 0 || !rep.added.is_empty() {
                crate::applog::write(&format!(
                    "captures: looked through the NAM folder in {:.1} s ({} files read): {}",
                    t.elapsed().as_secs_f32(),
                    rep.read,
                    rep.words()
                ));
            }
            let measure = !rep.added.is_empty() || rep.linked > 0;
            let mut s = state();
            // (a first look brings them all: none stands out then)
            if rep.added.len() <= 30 {
                s.fresh.extend(rep.added.iter().copied());
            }
            s.last = Some((Instant::now(), rep));
            if !std::mem::take(&mut s.again) {
                s.running = false;
                drop(s);
                if measure {
                    crate::namcheck::calibrate(false);
                }
                return;
            }
        }
    });
}

/// Look again if it's been a while: when a page that lists captures opens, or quickRS is come back to (files may have
/// been downloaded in the browser meanwhile). Cheap when nothing changed.
pub fn glance() {
    let due = {
        let s = state();
        !s.running
            && s.last
                .as_ref()
                .is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(15))
    };
    if due && super::is_ready() && super::folder().is_some() {
        look(false);
    }
}

/// The scan running now: files looked at, of how many.
pub fn progress() -> Option<(usize, usize)> {
    let total = TOTAL.load(Ordering::Relaxed);
    (total > 0 && state().running).then(|| (DONE.load(Ordering::Relaxed).min(total), total))
}

/// What the look the player asked for found, once.
pub fn news() -> Option<Scan> {
    let mut s = state();
    if s.running || !s.tell {
        return None;
    }
    s.tell = false;
    s.last.as_ref().map(|(_, r)| r.clone())
}

/// The last scan, for the settings' lines.
pub fn last() -> Option<Scan> {
    state().last.as_ref().map(|(_, r)| r.clone())
}

pub fn is_fresh(id: u32) -> bool {
    state().fresh.contains(&id)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{test_root, tiny};
    use super::*;

    /// A NAM capture whose metadata names it `name` and its gear type.
    fn nam_of(name: &str, gear: &str) -> String {
        let mut v: Value = serde_json::from_str(&tiny()).unwrap();
        v["metadata"] = json!({"name": name, "gear_type": gear});
        v.to_string()
    }

    /// An IR ringing for `t60` seconds.
    fn wav(p: &Path, t60: f32) {
        let mut seed = 9u32;
        let pcm: Vec<i16> = (0..(48000.0 * t60.max(0.2)) as usize)
            .map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                ((seed as f32 / u32::MAX as f32 * 2.0 - 1.0)
                    * 10f32.powf(-3.0 * i as f32 / 48000.0 / t60)
                    * 20000.0) as i16
            })
            .collect();
        qrs_audio::decode::write_wav_i16(p, 48000, 1, &pcm).unwrap();
    }

    fn open(root: &Path, folder: &Path) -> Library {
        Library::open_in(root, Some(folder.to_path_buf()))
    }

    fn look_at(l: &mut Library) -> Scan {
        scan(&mut |f| f(l))
    }

    const INFO: &str = "Roland Re-301\nCreator: aaaa133\nLicense: cc-by\nGear: outboard\nMakes: Roland RE-301\n\
                        Tags: tape, echo\nLink: https://www.tone3000.com/tones/roland-re-301-4242\n\
                        Downloaded from TONE3000\n\nA tape echo.\n\nLine two.\n";

    #[test]
    fn notes_are_read_and_written_alike() {
        let n = Notes::parse(INFO).unwrap();
        assert_eq!(n.title, "Roland Re-301");
        assert_eq!(n.tone_id, Some(4242));
        assert_eq!(n.gear.as_deref(), Some("outboard"));
        assert_eq!(n.about.as_deref(), Some("A tape echo.\n\nLine two."));
        assert_eq!(Notes::parse(&n.text()), Some(n));
        assert_eq!(Notes::parse("\n\n"), None);
    }

    #[test]
    fn a_folder_is_used_where_it_is() {
        let root = test_root("folder", 610_000);
        let mine = root.join("My NAM");
        let echo = mine.join("Outboard/Roland Re-301 - aaaa133");
        std::fs::create_dir_all(&echo).unwrap();
        std::fs::write(echo.join(NOTES), INFO).unwrap();
        std::fs::write(echo.join("photo.jpg"), b"x").unwrap();
        wav(&echo.join("reverb 1.wav"), 1.5);
        std::fs::write(echo.join("tape a.nam"), nam_of("Roland Space Echo", "studio")).unwrap();
        std::fs::write(echo.join("tape b.nam"), nam_of("Roland Space Echo", "amp")).unwrap();
        wav(&mine.join("greenback.wav"), 0.04);
        std::fs::write(mine.join("amp.nam"), nam_of("Plexi", "amp")).unwrap();
        std::fs::write(mine.join("broken.nam"), b"{}").unwrap();
        let mut l = open(&root, &mine);
        let rep = look_at(&mut l);
        assert_eq!(
            (rep.added.len(), rep.failed.len(), rep.read),
            (5, 1, 6),
            "{rep:?}"
        );
        let by = |l: &Library, end: &str| {
            l.items
                .iter()
                .find(|i| i.path.as_deref().unwrap().ends_with(end))
                .unwrap()
                .clone()
        };
        let rev = by(&l, "reverb 1.wav");
        assert_eq!(rev.kind, Kind::Space);
        assert_eq!(rev.name, "Roland Re-301 \u{b7} reverb 1");
        assert_eq!(rev.about.as_deref(), Some("A tape echo.\n\nLine two."));
        assert_eq!(rev.tone_id, Some(4242));
        assert_eq!(
            rev.image.as_deref(),
            Some("Outboard/Roland Re-301 - aaaa133/photo.jpg")
        );
        assert_eq!(by(&l, "greenback.wav").kind, Kind::Ir);
        // both by the notes, whatever the file says; two of one name are told apart
        assert_eq!(by(&l, "tape a.nam").kind, Kind::Studio);
        assert_eq!(by(&l, "tape b.nam").kind, Kind::Studio);
        assert_ne!(by(&l, "tape a.nam").name, by(&l, "tape b.nam").name);
        assert_eq!(by(&l, "amp.nam").name, "Plexi");
        assert!(l.items.iter().all(|i| nam::is_registered(i.id)));
        // nothing was copied, and nothing changed in the folder
        assert_eq!(
            std::fs::read_dir(root.join("captures")).unwrap().count(),
            1,
            "only the list"
        );
        // again: no file read
        let rep = look_at(&mut l);
        assert_eq!((rep.read, rep.added.len(), rep.linked), (0, 0, 0));
        assert_eq!(rep.failed.len(), 1, "still said");
        // moved and renamed: the same capture
        let id = by(&l, "amp.nam").id;
        std::fs::create_dir_all(mine.join("Amps")).unwrap();
        std::fs::rename(mine.join("amp.nam"), mine.join("Amps/my plexi.nam")).unwrap();
        assert_eq!(look_at(&mut l).added.len(), 0);
        assert_eq!(by(&l, "Amps/my plexi.nam").id, id);
        // it all comes back at the next start
        let l2 = open(&root, &mine);
        // (the day it was added is a float: near enough through the file)
        let same = |l: &Library| -> Vec<Item> {
            let day = |i: &Item| Item {
                added: 0.0,
                ..i.clone()
            };
            l.items.iter().map(day).collect()
        };
        assert_eq!(same(&l2), same(&l));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_drive_that_is_away_forgets_nothing() {
        let root = test_root("away", 620_000);
        let mine = root.join("drive");
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::write(mine.join("a.nam"), nam_of("A", "amp")).unwrap();
        let mut l = open(&root, &mine);
        look_at(&mut l);
        let id = l.items[0].id;
        assert!(nam::is_registered(id));
        for empty in [true, false] {
            std::fs::rename(&mine, root.join("unplugged")).unwrap();
            if empty {
                std::fs::create_dir_all(&mine).unwrap();
            }
            assert!(look_at(&mut l).offline);
            assert_eq!(l.items.len(), 1);
            assert!(!nam::is_registered(id), "its sound falls back to ours");
            assert_eq!(l.of(Kind::Nam).count(), 0, "not offered");
            if empty {
                std::fs::remove_dir(&mine).unwrap();
            }
            std::fs::rename(root.join("unplugged"), &mine).unwrap();
            assert!(!look_at(&mut l).offline);
            assert!(nam::is_registered(id));
            assert_eq!(l.of(Kind::Nam).count(), 1);
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn quickrs_own_folder_is_never_a_copy_of_itself() {
        let root = test_root("self", 640_000);
        let own = root.join("captures");
        let mut l = Library::open(&root);
        let a = l
            .add(Kind::Nam, "A", nam_of("A", "amp").as_bytes(), blank(Kind::Nam))
            .unwrap();
        let b = l
            .add(Kind::Nam, "B", nam_of("B", "amp").as_bytes(), blank(Kind::Nam))
            .unwrap();
        // the player's folder is quickRS's own, then one around it: the files there are the only ones
        for mine in [own.clone(), root.clone()] {
            let mut l = open(&root, &mine);
            look_at(&mut l);
            assert_eq!(l.copies(), (0, 0), "{mine:?}");
            assert_eq!(drop_copies(&mut |f| f(&mut l)), 0, "{mine:?}");
            for i in [&a, &b] {
                assert!(own.join(&i.file).is_file(), "{mine:?}");
                assert!(l.get(i.id).is_some_and(|x| x.at.is_some()), "{mine:?}");
            }
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn copies_from_before_become_links_with_the_same_ids() {
        let root = test_root("before", 630_000);
        let mine = root.join("mine");
        std::fs::create_dir_all(&mine).unwrap();
        let bytes = nam_of("LA-2A", "studio");
        std::fs::write(mine.join("la2a.nam"), &bytes).unwrap();
        let mut l = Library::open(&root);
        // (as the old list had it: an amp, copied in)
        let it = l
            .add(Kind::Nam, "LA-2A", bytes.as_bytes(), blank(Kind::Nam))
            .unwrap();
        l.items[0].sorted = false;
        l.save().unwrap();
        let own = root.join("captures").join(&it.file);
        assert!(own.is_file());
        let mut l = open(&root, &mine);
        assert_eq!(look_at(&mut l).linked, 1);
        assert_eq!(l.items.len(), 1);
        assert_eq!((l.items[0].id, l.items[0].kind), (it.id, Kind::Studio));
        assert_eq!(l.copies().0, 1);
        assert_eq!(drop_copies(&mut |f| f(&mut l)), 1);
        assert!(!own.exists() && mine.join("la2a.nam").is_file());
        assert!(open(&root, &mine).items[0].at.is_some());
        // taking it off the list never deletes the player's file, and it stays off
        l.remove(it.id);
        assert!(mine.join("la2a.nam").is_file());
        assert_eq!(look_at(&mut l).added.len(), 0);
        l.unhide();
        assert_eq!(look_at(&mut l).added.len(), 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_download_goes_in_the_folder_with_its_notes() {
        let root = test_root("download", 640_000);
        let mine = root.join("mine");
        std::fs::create_dir_all(&mine).unwrap();
        let mut l = open(&root, &mine);
        let mut meta = blank(Kind::Nam);
        Notes::parse(INFO).unwrap().tell(&mut meta);
        meta.source = "tone3000".into();
        let it = l
            .add(Kind::Studio, "Roland Re-301", nam_of("x", "amp").as_bytes(), meta)
            .unwrap();
        assert_eq!(
            it.path.as_deref(),
            Some("Roland Re-301 - aaaa133/Roland Re-301.nam")
        );
        let n =
            Notes::parse(&std::fs::read_to_string(mine.join("Roland Re-301 - aaaa133").join(NOTES)).unwrap())
                .unwrap();
        assert_eq!(
            (n.tone_id, n.about.as_deref()),
            (Some(4242), Some("A tape echo.\n\nLine two."))
        );
        assert_eq!(look_at(&mut l).added.len(), 0, "known already");
        assert_eq!(l.items[0].kind, Kind::Studio);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_older_quickrs_still_reads_the_new_kinds() {
        for k in Kind::ALL {
            let mut i = blank(k);
            i.id = 1;
            let v = i.to_json();
            assert!(["nam", "pedal", "ir"].contains(&v["kind"].as_str().unwrap()));
            assert_eq!(Item::from_json(&v).unwrap().kind, k);
        }
    }
}
