//! Finding songs: every `.psarc`, `.feedpak` and `.sloppak` (file, or folder with a manifest) in the library
//! folders, read into a cached index keyed by path + size + modification time, so later launches only read what
//! changed (port of rsplay/library.py, for both formats). Multi-song psarcs (songs.psarc, RS1 packs) list each song.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use qrs_formats::package::Format;
use qrs_formats::{Keys, Package};
use serde::{Deserialize, Serialize};

use crate::paths::write_atomic;

/// Bumped whenever SongEntry changes, so old indexes are read again.
pub const INDEX_VERSION: u32 = 1; // (the parts' levels have their own: `difficulty::LEVEL_VERSION`)

/// Multi-song game archives that live next to the dlc folder; they aren't single songs.
pub const NOT_SONGS: &[&str] = &[
    "audio", "cache", "crowd", "etudes", "gears", "guitars", "session", "songs", "static", "video",
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartEntry {
    pub key: String,
    pub name: String,
    pub tuning: String,
    #[serde(default)]
    pub bonus: bool,
    /// How hard the part is (P37.6b, D137); None when its chart couldn't be read.
    #[serde(default)]
    pub level: Option<crate::difficulty::PartLevel>,
    /// The capo's fret, 0 for none (P54.14; RS's CapoFret, a feedpak's `capo`).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub capo: i32,
    /// What the part has, for the library's technique filters (`parttags::TAGS` ids: "bends", "tapping", "bonus"...;
    /// P54.10, worked out with the level, so `LEVEL_VERSION` 2 reads songs indexed before it again).
    #[serde(default)]
    pub tags: Vec<String>,
}

fn is_zero(v: &i32) -> bool {
    *v == 0
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SongEntry {
    pub path: String,
    pub size: u64,
    pub mtime: f64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub year: i32,
    #[serde(default)]
    pub length: f64,
    #[serde(default)]
    pub arrangements: Vec<PartEntry>,
    #[serde(default)]
    pub error: String,
    /// Set for songs inside multi-song packs (songs.psarc, rs1compatibility*).
    #[serde(default)]
    pub song_key: String,
    /// "psarc" or "feedpak".
    #[serde(default)]
    pub format: String,
    /// A feedpak's provenance: the id of the psarc it was converted from ("file_p.psarc|SongKey").
    #[serde(default)]
    pub source_id: String,
    /// A psarc that can't be read without RS's keys.
    #[serde(default)]
    pub needs_keys: bool,
    /// The `difficulty::LEVEL_VERSION` the parts' levels were worked out with (0: none yet).
    #[serde(default)]
    pub level_v: u32,
}

impl SongEntry {
    pub fn file_name(&self) -> String {
        Path::new(&self.path)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// The Python app's id: "file name|song key".
    pub fn id(&self) -> String {
        format!("{}|{}", self.file_name(), self.song_key)
    }

    pub fn display_title(&self) -> String {
        if !self.title.is_empty() {
            return self.title.clone();
        }
        let stem = Path::new(&self.path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        stem.strip_suffix("_p").map(String::from).unwrap_or(stem)
    }

    pub fn is_feedpak(&self) -> bool {
        self.format == "feedpak"
    }

    pub fn playable(&self) -> bool {
        self.error.is_empty() && !self.needs_keys && !self.arrangements.is_empty()
    }

    pub fn search_text(&self) -> String {
        let stem = Path::new(&self.path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!("{} {} {} {}", self.title, self.artist, self.album, stem).to_lowercase()
    }
}

fn ext_of(p: &Path) -> String {
    p.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

/// Every song file in the folders (sorted, folders walked recursively). The base game's songs.psarc next to a dlc
/// folder is included, as the Python app did.
pub fn find_song_files(dirs: &[PathBuf]) -> Vec<PathBuf> {
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let mut items: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        items.sort();
        for p in items {
            let ext = ext_of(&p);
            if ext == "feedpak" || ext == "sloppak" {
                out.push(p); // a file or a folder pack
            } else if p.is_dir() {
                walk(&p, out);
            } else if ext == "psarc" {
                let stem = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if !NOT_SONGS.contains(&stem.as_str()) {
                    out.push(p);
                }
            }
        }
    }
    let mut out = Vec::new();
    for d in dirs {
        if !d.is_dir() {
            continue;
        }
        walk(d, &mut out);
        if d.file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("dlc"))
            && let Some(parent) = d.parent()
        {
            let songs = parent.join("songs.psarc");
            if songs.is_file() && !out.contains(&songs) {
                out.push(songs);
            }
        }
    }
    out
}

/// (size, mtime) of a song file; for a folder pack, its manifest's.
pub fn stamp(path: &Path) -> Option<(u64, f64)> {
    let target = if path.is_dir() {
        ["manifest.yaml", "manifest.yml"]
            .iter()
            .map(|m| path.join(m))
            .find(|m| m.is_file())?
    } else {
        path.to_path_buf()
    };
    let md = std::fs::metadata(&target).ok()?;
    let mtime = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    Some((md.len(), mtime))
}

fn entry_of(pkg: &mut Package, path: &Path, size: u64, mtime: f64, song_key: &str) -> SongEntry {
    let mut e = SongEntry {
        path: path.to_string_lossy().into_owned(),
        size,
        mtime,
        song_key: song_key.to_string(),
        format: match pkg.format() {
            Format::Psarc => "psarc".into(),
            Format::Feedpak => "feedpak".into(),
        },
        ..Default::default()
    };
    e.title = pkg.title();
    e.artist = pkg.artist();
    e.album = pkg.album();
    e.year = pkg.year();
    e.length = pkg.duration();
    e.source_id = pkg.feedpak_ref().map(|f| f.source_id()).unwrap_or_default();
    let infos = pkg.arrangements.clone();
    for a in &infos {
        // the part's level from its full chart (D137: read once here, kept in the index)
        let chart = pkg.load_info(a, 1.0).ok();
        let level = chart.as_ref().map(crate::difficulty::part_level);
        let tags = crate::parttags::part_tags(&a.props, chart.as_ref(), a.bonus, a.custom);
        e.arrangements.push(PartEntry {
            key: a.key.clone(),
            name: a.name.clone(),
            tuning: a.tuning_name(),
            bonus: a.bonus,
            level,
            capo: a.capo.max(0),
            tags,
        });
    }
    e.level_v = crate::difficulty::LEVEL_VERSION;
    if e.arrangements.is_empty() {
        e.error = "no playable arrangements".into();
    }
    e
}

/// One entry per song in the package (packs like songs.psarc hold dozens). A file that can't be read gives one
/// entry with its error (or `needs_keys`), so it isn't read again until it changes (or, for `needs_keys`, until
/// there are keys).
pub fn read_entries(path: &Path, keys: &Keys) -> Vec<SongEntry> {
    let Some((size, mtime)) = stamp(path) else {
        return Vec::new();
    };
    let failed = |err: qrs_formats::Error| -> Vec<SongEntry> {
        let fmt = if ext_of(path) == "psarc" {
            "psarc"
        } else {
            "feedpak"
        };
        vec![SongEntry {
            path: path.to_string_lossy().into_owned(),
            size,
            mtime,
            needs_keys: err.is_key_missing(),
            error: err.to_string(),
            format: fmt.into(),
            ..Default::default()
        }]
    };
    let mut pkg = match Package::open(path, keys, None) {
        Ok(p) => p,
        Err(e) => return failed(e),
    };
    let song_keys = pkg.song_keys();
    if song_keys.len() <= 1 {
        return vec![entry_of(&mut pkg, path, size, mtime, "")];
    }
    // (the pack opened once: each song picked from it, not the file opened again per song, D635)
    song_keys
        .iter()
        .map(|k| {
            pkg.select_song(k);
            entry_of(&mut pkg, path, size, mtime, k)
        })
        .collect()
}

/// `read_entries` with a reader's panic caught: one damaged file becomes an error row instead of ending the scan
/// (whose `scanning` flag would then stay up for good).
pub fn read_guarded(path: &Path, read: impl FnOnce() -> Vec<SongEntry>) -> Vec<SongEntry> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)) {
        Ok(rows) => rows,
        Err(why) => {
            let why = why
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| why.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            let (size, mtime) = stamp(path).unwrap_or_default();
            vec![SongEntry {
                path: path.to_string_lossy().into_owned(),
                size,
                mtime,
                error: format!("couldn't read this file (the reader failed: {why})"),
                format: if ext_of(path) == "psarc" {
                    "psarc"
                } else {
                    "feedpak"
                }
                .into(),
                ..Default::default()
            }]
        }
    }
}

/// A scan to run: keys, folders, index, and whether the index is forgotten first (a rescan).
type ScanJob = (Keys, Vec<PathBuf>, PathBuf, bool);

#[derive(Serialize, Deserialize)]
struct IndexFile {
    version: u32,
    songs: Vec<SongEntry>,
}

/// The cached index: path -> its entries.
pub fn load_index(path: &Path) -> std::collections::HashMap<String, Vec<SongEntry>> {
    let mut out: std::collections::HashMap<String, Vec<SongEntry>> = std::collections::HashMap::new();
    let Some(doc) = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<IndexFile>(&t).ok())
    else {
        return out;
    };
    if doc.version != INDEX_VERSION {
        return out;
    }
    for e in doc.songs {
        out.entry(e.path.clone()).or_default().push(e);
    }
    out
}

pub fn save_index(path: &Path, songs: &[SongEntry]) {
    let doc = IndexFile {
        version: INDEX_VERSION,
        songs: songs.to_vec(),
    };
    if let Ok(text) = serde_json::to_string(&doc) {
        let _ = write_atomic(path, &text);
    }
}

/// The song list; `start_scan` fills it in the background and reports progress.
#[derive(Default)]
pub struct Library {
    pub songs: Mutex<Arc<Vec<SongEntry>>>,
    /// Files found / read so far in the current scan.
    pub total: AtomicUsize,
    pub done: AtomicUsize,
    pub scanning: AtomicBool,
    /// The last scan ran to its end (false after one that panicked part-way: its list may be partial, so nothing
    /// that trusts a whole list, such as pruning covers, runs; P54.13).
    pub complete: AtomicBool,
    /// Goes up whenever `songs` changes.
    pub version: AtomicU64,
    /// A rescan asked for while a scan ran: run when it ends (the lock also guards `scanning` going down).
    rescan_next: Mutex<Option<ScanJob>>,
}

impl Library {
    pub fn new() -> Arc<Library> {
        Arc::new(Library::default())
    }

    /// The current list (cheap: shared).
    pub fn snapshot(&self) -> Arc<Vec<SongEntry>> {
        self.songs.lock().map(|g| g.clone()).unwrap_or_default()
    }

    fn publish(&self, songs: Vec<SongEntry>) {
        if let Ok(mut g) = self.songs.lock() {
            *g = Arc::new(songs);
        }
        self.version.fetch_add(1, Ordering::Release);
    }

    /// Scan `dirs` on a background thread (read what isn't in the index at `index`, save the index after).
    pub fn start_scan(self: &Arc<Self>, keys: Keys, dirs: Vec<PathBuf>, index: PathBuf) {
        if self.scanning.swap(true, Ordering::AcqRel) {
            return;
        }
        self.run((keys, dirs, index, false));
    }

    /// Forget the index and scan everything again; during a scan, once it ends (it would save its own index).
    pub fn rescan(self: &Arc<Self>, keys: Keys, dirs: Vec<PathBuf>, index: PathBuf) {
        let job = (keys, dirs, index, true);
        {
            let mut next = self.rescan_next.lock().unwrap_or_else(|e| e.into_inner());
            if self.scanning.swap(true, Ordering::AcqRel) {
                *next = Some(job);
                return;
            }
        }
        self.run(job);
    }

    /// The scan thread (`scanning` already up): this job, then any rescan asked for meanwhile.
    fn run(self: &Arc<Self>, job: ScanJob) {
        let lib = self.clone();
        let spawned = std::thread::Builder::new()
            .name("qrs-library-scan".into())
            .spawn(move || {
                let mut job = Some(job);
                while let Some((keys, dirs, index, fresh)) = job.take() {
                    if fresh {
                        let _ = std::fs::remove_file(&index);
                    }
                    // a panic outside the readers (they're guarded per file) still lets the scan end
                    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        lib.scan(&keys, &dirs, &index)
                    }))
                    .is_ok();
                    lib.complete.store(ok, Ordering::Release);
                    // the new songs first: whoever sees the scan finished sees them too
                    lib.version.fetch_add(1, Ordering::Release);
                    let mut next = lib.rescan_next.lock().unwrap_or_else(|e| e.into_inner());
                    job = next.take();
                    if job.is_none() {
                        lib.scanning.store(false, Ordering::Release);
                    }
                }
            });
        if spawned.is_err() {
            self.scanning.store(false, Ordering::Release);
        }
    }

    /// The scan itself (blocking).
    pub fn scan(&self, keys: &Keys, dirs: &[PathBuf], index: &Path) {
        let cached = load_index(index);
        let files = find_song_files(dirs);
        self.total.store(files.len(), Ordering::Release);
        let mut fresh: Vec<SongEntry> = Vec::new();
        let mut stale: Vec<PathBuf> = Vec::new();
        // songs indexed before their parts had levels (or with older sums): listed as they are, and read again
        let mut relevel: std::collections::HashSet<String> = std::collections::HashSet::new();
        // songs read before the keys were added are read again once they're here
        let retry_keys = keys.can_read_psarc();
        for f in &files {
            let key = f.to_string_lossy().into_owned();
            match (cached.get(&key), stamp(f)) {
                (Some(c), Some((size, mtime)))
                    if c[0].size == size
                        && (c[0].mtime - mtime).abs() < 1.0
                        && !(retry_keys && c.iter().any(|e| e.needs_keys)) =>
                {
                    fresh.extend(c.iter().cloned());
                    if c.iter()
                        .any(|e| e.playable() && e.level_v != crate::difficulty::LEVEL_VERSION)
                    {
                        relevel.insert(key.clone());
                        stale.push(f.clone());
                    }
                }
                (_, Some(_)) => stale.push(f.clone()),
                _ => {}
            }
        }
        self.done.store(files.len() - stale.len(), Ordering::Release);
        self.publish(fresh.clone());
        if stale.is_empty() {
            if cached.len() != files.len() {
                save_index(index, &fresh); // files went away
            }
            return;
        }
        // the biggest files first (a pack of a hundred songs is a long read): they overlap the small ones instead of
        // finishing alone at the end (D635)
        stale.sort_by_cached_key(|f| std::cmp::Reverse(stamp(f).map_or(0, |(size, _)| size)));
        let next = AtomicUsize::new(0);
        let results: Mutex<Vec<SongEntry>> = Mutex::new(fresh);
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .clamp(2, 8);
        let last_publish = Mutex::new(std::time::Instant::now());
        std::thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::AcqRel);
                        let Some(f) = stale.get(i) else { break };
                        let entries = read_guarded(f, || read_entries(f, keys));
                        self.done.fetch_add(1, Ordering::AcqRel);
                        let mut r = results.lock().unwrap_or_else(|e| e.into_inner());
                        let key = f.to_string_lossy();
                        if relevel.contains(key.as_ref()) {
                            r.retain(|e| e.path != key); // (its rows read again replace the listed ones)
                        }
                        r.extend(entries);
                        let mut lp = last_publish.lock().unwrap_or_else(|e| e.into_inner());
                        if lp.elapsed().as_millis() > 250 {
                            *lp = std::time::Instant::now();
                            self.publish(r.clone());
                        }
                    }
                });
            }
        });
        let mut all = results.into_inner().unwrap_or_else(|e| e.into_inner());
        all.sort_by(|a, b| a.path.cmp(&b.path).then(a.song_key.cmp(&b.song_key)));
        save_index(index, &all);
        self.publish(all);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::testutil::{TEST_PSARC_KEY, demo_psarc, test_keys};

    #[test]
    fn a_reader_panic_is_an_error_row() {
        let rows = read_guarded(Path::new("x/broken.psarc"), || panic!("capacity overflow"));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].path, Path::new("x/broken.psarc").to_string_lossy());
        assert!(rows[0].error.contains("capacity overflow"), "{}", rows[0].error);
        assert!(!rows[0].playable());
    }

    /// F5 during a scan isn't lost: the from-scratch scan runs when the first ends, and `scanning` comes down.
    #[test]
    fn a_rescan_during_a_scan_runs_after_it() {
        let dir = std::env::temp_dir().join(format!("qrs-scan-rescan-{}", std::process::id()));
        let (a, b) = (dir.join("a"), dir.join("b"));
        for d in [&a, &b] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(b.join("demo_p.psarc"), demo_psarc(Some(&TEST_PSARC_KEY))).unwrap();
        let index = dir.join("library.json");
        let lib = Library::new();
        lib.start_scan(test_keys(), vec![a], index.clone());
        lib.rescan(test_keys(), vec![b], index.clone());
        let t0 = std::time::Instant::now();
        while lib.scanning.load(Ordering::Acquire) {
            assert!(t0.elapsed().as_secs() < 30, "the scan never ended");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!lib.snapshot().is_empty(), "the rescan's folder was read");
        assert!(lib.rescan_next.lock().unwrap().is_none());
        assert!(index.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn songs_that_needed_keys_are_read_again_once_there_are_keys() {
        let dir = std::env::temp_dir().join(format!("qrs-scan-keys-{}", std::process::id()));
        let songs = dir.join("dlc");
        std::fs::create_dir_all(&songs).unwrap();
        std::fs::write(songs.join("demo_p.psarc"), demo_psarc(Some(&TEST_PSARC_KEY))).unwrap();
        let index = dir.join("library.json");
        let lib = Library::new();

        lib.scan(&Keys::default(), std::slice::from_ref(&songs), &index);
        let before = lib.snapshot();
        assert!(before.len() == 1 && before[0].needs_keys);

        // the next start, with keys.json in place: the file hasn't changed, but the cached row isn't kept
        lib.scan(&test_keys(), std::slice::from_ref(&songs), &index);
        let after = lib.snapshot();
        assert!(!after.is_empty() && after.iter().all(|s| s.playable()));

        // and once read, it's cached as usual
        lib.scan(&test_keys(), std::slice::from_ref(&songs), &index);
        assert_eq!(
            lib.done.load(Ordering::Acquire),
            lib.total.load(Ordering::Acquire)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parts_get_their_level_and_an_older_index_is_read_again_for_them() {
        let dir = std::env::temp_dir().join(format!("qrs-scan-levels-{}", std::process::id()));
        let songs = dir.join("dlc");
        std::fs::create_dir_all(&songs).unwrap();
        std::fs::write(songs.join("demo_p.psarc"), demo_psarc(Some(&TEST_PSARC_KEY))).unwrap();
        let index = dir.join("library.json");
        let lib = Library::new();
        lib.scan(&test_keys(), std::slice::from_ref(&songs), &index);
        let first = lib.snapshot();
        assert!(!first.is_empty());
        for e in first.iter() {
            assert_eq!(e.level_v, crate::difficulty::LEVEL_VERSION);
            assert!(
                e.arrangements.iter().all(|a| a.level.is_some()),
                "{:?}",
                e.arrangements
            );
        }
        // an index from before the levels: the same songs, no levels
        let mut old = (*first).clone();
        for e in &mut old {
            e.level_v = 0;
            e.arrangements.iter_mut().for_each(|a| a.level = None);
        }
        save_index(&index, &old);
        lib.scan(&test_keys(), std::slice::from_ref(&songs), &index);
        let again = lib.snapshot();
        assert_eq!(again.len(), first.len(), "listed once, not twice");
        assert_eq!(*again, *first);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
