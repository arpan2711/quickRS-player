//! Where settings, user data and caches live (D6): `QUICKRS_DATA` if set (tests, screenshots); else next to the
//! program (or in a `quickRS Data` folder beside it or beside quickRS.app) when a `config.json` or `userdata.json`
//! is there (a portable install); else the OS data folder
//! (`%APPDATA%\quickRS` on Windows).

use std::path::{Path, PathBuf};

/// The folder a portable install keeps its data in, next to the program (or next to quickRS.app on a Mac).
pub const PORTABLE_DIR: &str = "quickRS Data";

/// Where a portable install's data may be: next to the program, its "quickRS Data" folder, and for a macOS app
/// bundle (`X/quickRS.app/Contents/MacOS/quickrs`) the "quickRS Data" folder beside the bundle.
fn portable_candidates(exe_dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![exe_dir.to_path_buf(), exe_dir.join(PORTABLE_DIR)];
    if exe_dir.ends_with("Contents/MacOS")
        && let Some(beside_app) = exe_dir.parent().and_then(Path::parent).and_then(Path::parent)
    {
        out.push(beside_app.join(PORTABLE_DIR));
    }
    out
}

#[derive(Clone, Debug)]
pub struct DataDir {
    pub root: PathBuf,
}

impl DataDir {
    pub fn locate() -> DataDir {
        if let Some(d) = std::env::var_os("QUICKRS_DATA") {
            return DataDir::at(PathBuf::from(d));
        }
        if let Some(exe_dir) = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
        {
            for dir in portable_candidates(&exe_dir) {
                if dir.join("config.json").is_file() || dir.join("userdata.json").is_file() {
                    return DataDir::at(dir);
                }
            }
        }
        let root = directories::ProjectDirs::from("", "", "quickRS")
            .map(|p| p.data_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        DataDir::at(root)
    }

    pub fn at(root: PathBuf) -> DataDir {
        let _ = std::fs::create_dir_all(&root);
        DataDir { root }
    }

    pub fn config(&self) -> PathBuf {
        self.root.join("config.json")
    }

    pub fn userdata(&self) -> PathBuf {
        self.root.join("userdata.json")
    }

    pub fn cache(&self) -> PathBuf {
        self.root.join(".quickrs-cache")
    }

    pub fn index(&self) -> PathBuf {
        self.cache().join("library.json")
    }

    pub fn art(&self) -> PathBuf {
        self.cache().join("art")
    }

    /// keys.json next to the data (the Python app kept it in its folder).
    pub fn keys(&self) -> PathBuf {
        self.root.join("keys.json")
    }

    /// The daily copies of the user's files and the ones made before an update or a restore (P54.39c, D594).
    pub fn backups(&self) -> PathBuf {
        self.root.join("backups")
    }
}

/// Write `data` (text or bytes) to `path` through a temporary file, flushed to the disk before it's renamed into
/// place, so a crash or power cut never leaves half a file (or an empty one). The temporary file's name is this
/// write's own (`<name>.<pid>-<n>.tmp`), so two writes at once (two threads, or a second quickRS) never share one
/// (P54.13; it was a fixed `<name>.tmp`).
/// A save of `path` still queued (`saver`) goes first, and one that had failed is dropped: this is newer.
pub fn write_atomic(path: &Path, data: &(impl AsRef<[u8]> + ?Sized)) -> std::io::Result<()> {
    crate::saver::settle(path);
    let written = write_now(path, data.as_ref());
    if written.is_ok() {
        crate::saver::superseded(path);
    }
    written
}

/// `write_atomic` itself, with nothing to wait for (the writer thread's).
pub(crate) fn write_now(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}-{n}.tmp", std::process::id()));
    let tmp = path.with_file_name(name);
    let written = (|| {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        rename_retrying(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    note_save(path, written.as_ref().err());
    written
}

/// A rename over a file another program holds for a moment (an antivirus scan, a sync tool): tried a few times.
pub(crate) fn rename_retrying(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if tries < 3 && e.kind() != std::io::ErrorKind::NotFound => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(40 * tries));
            }
            Err(e) => return Err(e),
        }
    }
}

// -- what went wrong with the user's files, for the app to say (P54.39c, D593, D596) --------------------------------

/// The user's own files (not caches): a save of one of these that fails, or a read that finds one damaged, is told.
pub const USER_FILES: [&str; 6] = [
    "config.json",
    "userdata.json",
    "progress.json",
    "reviews.json",
    "captures.json",
    "practice.jsonl",
];

fn is_user_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| USER_FILES.iter().any(|u| u.eq_ignore_ascii_case(n)))
}

/// Something to tell the user about one of their files.
#[derive(Clone, Debug, PartialEq)]
pub enum FileNote {
    /// It was there but damaged (not JSON): kept as `kept`, the session started without it.
    Damaged { path: PathBuf, kept: PathBuf },
    /// Saving it failed (the first failure since it last saved fine): why.
    SaveFailed { path: PathBuf, why: String },
    /// It saved again after a failure.
    Saved { path: PathBuf },
    /// Something made once (a take) couldn't be saved and is gone: what, why.
    Lost { what: String, why: String },
}

fn notes() -> &'static std::sync::Mutex<(Vec<FileNote>, std::collections::HashSet<PathBuf>)> {
    static N: std::sync::OnceLock<std::sync::Mutex<(Vec<FileNote>, std::collections::HashSet<PathBuf>)>> =
        std::sync::OnceLock::new();
    N.get_or_init(Default::default)
}

/// A save's result, noted: only a change (failing after fine, fine after failing) of a user file is queued.
fn note_save(path: &Path, err: Option<&std::io::Error>) {
    if !is_user_file(path) {
        return;
    }
    let mut n = notes().lock().unwrap_or_else(|e| e.into_inner());
    let (queue, failing) = &mut *n;
    match err {
        Some(e) => {
            if failing.insert(path.to_path_buf()) {
                queue.push(FileNote::SaveFailed {
                    path: path.to_path_buf(),
                    why: e.to_string(),
                });
            }
        }
        None => {
            if failing.remove(path) {
                queue.push(FileNote::Saved {
                    path: path.to_path_buf(),
                });
            }
        }
    }
}

/// Note that `what` couldn't be saved, for the player to be told.
pub fn note_lost(what: &str, why: &str) {
    let lost = FileNote::Lost {
        what: what.into(),
        why: why.into(),
    };
    notes().lock().unwrap_or_else(|e| e.into_inner()).0.push(lost);
}

/// Whether a user file's last save failed (it's saved again at exit).
pub fn save_failing(path: &Path) -> bool {
    notes().lock().unwrap_or_else(|e| e.into_inner()).1.contains(path)
}

/// What happened to the user's files since the last call (the app shows it: a toast and a log line).
pub fn take_file_notes() -> Vec<FileNote> {
    std::mem::take(&mut notes().lock().unwrap_or_else(|e| e.into_inner()).0)
}

/// What reading a JSON settings file found.
#[derive(Debug)]
pub enum JsonFile {
    /// Its top-level object.
    Object(serde_json::Map<String, serde_json::Value>),
    /// No file there (a first start): start empty, saving is fine.
    Missing,
    /// There, but not a JSON object (cut short, hand-edited): renamed to `<name>.bad` (or `.bad-<time>` when a
    /// `.bad` is already there), so starting empty and saving loses nothing.
    Bad,
    /// There but couldn't be read, even after a few tries (locked by OneDrive, an antivirus or a backup tool, or no
    /// permission): start empty but never save over it this session, or the scores it holds would be lost (P54.1).
    Unreadable(String),
}

/// How many times, and how long apart, a file that fails to read is tried again before it's given up on.
const READ_TRIES: u32 = 5;
const READ_RETRY_MS: u64 = 150;

/// Read a JSON file's top-level object, telling a missing file from one that's there but can't be read (the
/// latter tried again a few times first, a lock from a sync tool usually lasting a moment).
pub fn read_json_file(path: &Path) -> JsonFile {
    crate::saver::settle(path); // (a save just asked for is read back)
    read_json_file_with(path, |p| std::fs::read(p))
}

fn read_json_file_with(path: &Path, mut read: impl FnMut(&Path) -> std::io::Result<Vec<u8>>) -> JsonFile {
    let mut tries = 0;
    let bytes = loop {
        match read(path) {
            Ok(b) => break b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return JsonFile::Missing,
            Err(e) => {
                tries += 1;
                if tries >= READ_TRIES {
                    return JsonFile::Unreadable(e.to_string());
                }
                std::thread::sleep(std::time::Duration::from_millis(READ_RETRY_MS * tries as u64));
            }
        }
    };
    match serde_json::from_slice::<serde_json::Value>(&bytes) {
        Ok(serde_json::Value::Object(m)) => JsonFile::Object(m),
        _ => {
            let mut bad = path.as_os_str().to_owned();
            bad.push(".bad");
            let mut bad = PathBuf::from(bad);
            if bad.exists() {
                // keep the earlier broken copy too: the next corruption mustn't overwrite it
                let secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let mut b = path.as_os_str().to_owned();
                b.push(format!(".bad-{secs}"));
                bad = PathBuf::from(b);
            }
            if std::fs::rename(path, &bad).is_ok() && is_user_file(path) {
                notes()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .0
                    .push(FileNote::Damaged {
                        path: path.to_path_buf(),
                        kept: bad,
                    });
            }
            JsonFile::Bad
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_file_is_not_missing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("userdata.json");
        assert!(matches!(read_json_file(&path), JsonFile::Missing));
        // a sharing violation every time: unreadable after the retries, and the file is left alone
        std::fs::write(&path, "{\"a\": 1}").unwrap();
        let mut calls = 0;
        let got = read_json_file_with(&path, |_| {
            calls += 1;
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "in use",
            ))
        });
        assert!(matches!(got, JsonFile::Unreadable(_)), "{got:?}");
        assert_eq!(calls, READ_TRIES);
        assert!(path.is_file());
        // a lock that lets go on the second try reads normally
        let mut calls = 0;
        let got = read_json_file_with(&path, |p| {
            calls += 1;
            if calls == 1 {
                Err(std::io::Error::other("locked"))
            } else {
                std::fs::read(p)
            }
        });
        assert!(matches!(got, JsonFile::Object(m) if m["a"] == 1));
    }

    #[test]
    fn a_damaged_user_file_and_a_failed_save_are_told_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("userdata.json");
        std::fs::write(&path, "{\"scores\": {").unwrap();
        assert!(matches!(read_json_file(&path), JsonFile::Bad));
        let mine = |n: &FileNote| match n {
            FileNote::Damaged { path: p, .. }
            | FileNote::SaveFailed { path: p, .. }
            | FileNote::Saved { path: p } => p.starts_with(dir.path()),
            FileNote::Lost { .. } => false,
        };
        let got: Vec<FileNote> = take_file_notes().into_iter().filter(mine).collect();
        assert_eq!(
            got,
            vec![FileNote::Damaged {
                path: path.clone(),
                kept: dir.path().join("userdata.json.bad")
            }]
        );
        // a save into a folder that's a file fails: told once, however many times it fails; then "saved"
        let blocked = dir.path().join("sub");
        std::fs::write(&blocked, "x").unwrap();
        let target = blocked.join("progress.json");
        assert!(write_atomic(&target, "{}").is_err());
        assert!(write_atomic(&target, "{}").is_err());
        assert!(save_failing(&target));
        let got: Vec<FileNote> = take_file_notes().into_iter().filter(mine).collect();
        assert_eq!(got.len(), 1);
        assert!(matches!(&got[0], FileNote::SaveFailed { path, .. } if *path == target));
        std::fs::remove_file(&blocked).unwrap();
        write_atomic(&target, "{}").unwrap();
        assert!(!save_failing(&target));
        let got: Vec<FileNote> = take_file_notes().into_iter().filter(mine).collect();
        assert_eq!(got, vec![FileNote::Saved { path: target }]);
        // a cache file is nobody's business
        let cache = dir.path().join("sub").join("library.json");
        std::fs::write(dir.path().join("sub"), "x").unwrap_or_default();
        let _ = write_atomic(&cache, "{}");
        assert!(!take_file_notes().iter().any(mine));
    }

    #[test]
    fn a_broken_file_is_kept_and_an_earlier_bad_copy_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        std::fs::write(&path, "{cut sh").unwrap();
        assert!(matches!(read_json_file(&path), JsonFile::Bad));
        assert!(dir.path().join("config.json.bad").is_file() && !path.exists());
        std::fs::write(&path, "[1]").unwrap();
        assert!(matches!(read_json_file(&path), JsonFile::Bad));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("config.json.bad")).unwrap(),
            "{cut sh"
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
