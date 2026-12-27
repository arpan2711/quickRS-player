//! Backups of the user's files (P54.39c, round-3 long-term review #4, D594; new in quickRS). Atomic writes stop
//! half-written files, but nothing else stood between a bad save (a bug, an older build, a sync conflict) and months
//! of scores. So: on the first start of each day the five files are copied into `<data>/backups/<yyyy-mm-dd>/`
//! (the newest `KEEP_DAYS` kept), before an update swaps in a new version into `before-update-<version>-<when>/`
//! (the newest `KEEP_SNAPSHOTS`), and before a restore into `before-restore-<when>/` (so a restore can be undone).
//! A file that isn't a whole JSON object is never copied: a damaged file mustn't push a good copy out.
//!
//! Each backup holds an `about.json` (`{"at": secs, "why": "daily" | "update" | "restore", "version": "0.5.6"}`)
//! and the files at their places under the data folder (`captures/captures.json`).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::paths::write_atomic;

/// The files backed up, as paths under the data folder.
pub const FILES: [&str; 5] = [
    "config.json",
    "userdata.json",
    "progress.json",
    "reviews.json",
    "captures/captures.json",
];

/// Daily backups kept.
pub const KEEP_DAYS: usize = 7;
/// Backups made before an update, and before a restore, kept (each kind).
pub const KEEP_SNAPSHOTS: usize = 3;

const ABOUT: &str = "about.json";

/// Why a backup was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    Daily,
    /// Before an update to this version.
    Update(String),
    /// Before a restore.
    Restore,
}

impl Why {
    fn key(&self) -> &'static str {
        match self {
            Why::Daily => "daily",
            Why::Update(_) => "update",
            Why::Restore => "restore",
        }
    }
}

/// A backup on disk.
#[derive(Clone, Debug, PartialEq)]
pub struct Backup {
    pub dir: PathBuf,
    pub why: Why,
    /// Seconds since 1970.
    pub at: f64,
    /// The version that made it.
    pub version: String,
    /// The files in it (`FILES` names) and their sizes.
    pub files: Vec<(String, u64)>,
}

impl Backup {
    /// "Sat 5 Dec 2026, 09:14 · daily · 4 files" style words for a list (local time).
    pub fn label(&self) -> String {
        use chrono::TimeZone;
        let when = chrono::Local
            .timestamp_opt(self.at as i64, 0)
            .single()
            .map(|t| t.format("%a %-d %b %Y, %H:%M").to_string())
            .unwrap_or_else(|| "unknown date".into());
        let why = match &self.why {
            Why::Daily => "daily copy".to_string(),
            Why::Update(v) => format!("before the update to {v}"),
            Why::Restore => "before a restore".to_string(),
        };
        let n = self.files.len();
        format!("{when} · {why} · {n} file{}", if n == 1 { "" } else { "s" })
    }
}

fn now_s() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// Whether `bytes` are a whole JSON object (what the app's files are).
fn whole_object(bytes: &[u8]) -> bool {
    let first = bytes.iter().find(|b| !b.is_ascii_whitespace());
    first == Some(&b'{') && serde_json::from_slice::<serde::de::IgnoredAny>(bytes).is_ok()
}

/// Copy the files from `root` into a new backup folder `dir` (made here). Returns the files copied; a folder
/// with nothing to copy is removed again.
fn copy_into(root: &Path, dir: &Path, why: &Why, version: &str) -> std::io::Result<Vec<String>> {
    std::fs::create_dir_all(dir)?;
    crate::saver::flush(std::time::Duration::from_secs(5)); // (what was just saved is in the copy)
    let mut copied = Vec::new();
    for f in FILES {
        let Ok(bytes) = std::fs::read(root.join(f)) else {
            continue;
        };
        if !whole_object(&bytes) {
            continue;
        }
        write_atomic(&dir.join(f), &bytes)?;
        copied.push(f.to_string());
    }
    if copied.is_empty() {
        let _ = std::fs::remove_dir_all(dir);
        return Ok(copied);
    }
    let mut about = json!({"at": now_s().round(), "why": why.key(), "version": version});
    if let Why::Update(to) = why {
        about["to"] = json!(to);
    }
    write_atomic(&dir.join(ABOUT), &about.to_string())?;
    Ok(copied)
}

/// The first start of `today` ("2026-12-06"): a daily backup, unless there's one; then the old ones pruned. Returns
/// the folder made (None: there was one today, or nothing to back up).
pub fn daily(backups: &Path, root: &Path, today: &str, version: &str) -> std::io::Result<Option<PathBuf>> {
    let dir = backups.join(today);
    if dir.join(ABOUT).is_file() {
        return Ok(None);
    }
    let copied = copy_into(root, &dir, &Why::Daily, version)?;
    prune(backups);
    Ok((!copied.is_empty()).then_some(dir))
}

/// A backup before something risky (an update to `why`'s version, a restore), named by the time.
pub fn snapshot(backups: &Path, root: &Path, why: Why, version: &str) -> std::io::Result<Option<PathBuf>> {
    let dir = snapshot_unpruned(backups, root, &why, version)?;
    prune(backups);
    Ok(dir)
}

/// A backup before a step that can still fail (Update now's swap, P54.45, D686): made, but nothing older is pruned
/// until `keep` says the step went through; `discard` (the step failed, nothing changed) removes it again, so failed
/// tries never push a good backup out.
#[must_use]
pub struct Pending {
    backups: PathBuf,
    dir: Option<PathBuf>,
}

impl Pending {
    /// The folder made (None: nothing to back up).
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// The step went through: the backup stays and the old ones are pruned.
    pub fn keep(self) -> Option<PathBuf> {
        prune(&self.backups);
        self.dir
    }

    /// The step failed and nothing changed: the backup goes again (the others were never touched).
    pub fn discard(self) {
        if let Some(d) = &self.dir {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

/// `snapshot` without the pruning, for a step that may still fail (see `Pending`).
pub fn pending(backups: &Path, root: &Path, why: Why, version: &str) -> std::io::Result<Pending> {
    let dir = snapshot_unpruned(backups, root, &why, version)?;
    Ok(Pending {
        backups: backups.to_path_buf(),
        dir,
    })
}

fn snapshot_unpruned(
    backups: &Path,
    root: &Path,
    why: &Why,
    version: &str,
) -> std::io::Result<Option<PathBuf>> {
    let stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S").to_string();
    let name = match why {
        Why::Update(to) => format!("before-update-{}-{stamp}", safe(to)),
        Why::Restore => format!("before-restore-{stamp}"),
        Why::Daily => stamp,
    };
    let mut dir = backups.join(&name);
    let mut n = 2;
    while dir.exists() {
        dir = backups.join(format!("{name}-{n}"));
        n += 1;
    }
    let copied = copy_into(root, &dir, why, version)?;
    Ok((!copied.is_empty()).then_some(dir))
}

fn safe(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn read_backup(dir: &Path) -> Option<Backup> {
    let about: Value = serde_json::from_slice(&std::fs::read(dir.join(ABOUT)).ok()?).ok()?;
    let why = match about.get("why").and_then(Value::as_str)? {
        "daily" => Why::Daily,
        "update" => Why::Update(about.get("to").and_then(Value::as_str).unwrap_or("?").to_string()),
        "restore" => Why::Restore,
        _ => return None,
    };
    let files = FILES
        .iter()
        .filter_map(|f| Some((f.to_string(), std::fs::metadata(dir.join(f)).ok()?.len())))
        .collect();
    Some(Backup {
        dir: dir.to_path_buf(),
        why,
        at: about.get("at").and_then(Value::as_f64).unwrap_or(0.0),
        version: about
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        files,
    })
}

/// Every backup, newest first.
pub fn list(backups: &Path) -> Vec<Backup> {
    let mut out: Vec<Backup> = std::fs::read_dir(backups)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().is_dir())
                .filter_map(|e| read_backup(&e.path()))
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| b.at.total_cmp(&a.at).then(b.dir.cmp(&a.dir)));
    out
}

/// The newest backup that holds `file` (a `FILES` name), for a damaged file's note.
pub fn newest_with(backups: &Path, file: &str) -> Option<Backup> {
    list(backups)
        .into_iter()
        .find(|b| b.files.iter().any(|(f, _)| f == file))
}

/// Keep the newest `KEEP_DAYS` daily backups and `KEEP_SNAPSHOTS` of each other kind; folders that aren't
/// backups (no about.json) are left alone.
pub fn prune(backups: &Path) {
    let all = list(backups);
    for kind in ["daily", "update", "restore"] {
        let keep = if kind == "daily" {
            KEEP_DAYS
        } else {
            KEEP_SNAPSHOTS
        };
        for b in all.iter().filter(|b| b.why.key() == kind).skip(keep) {
            let _ = std::fs::remove_dir_all(&b.dir);
        }
    }
}

/// Put a backup's files back over the user's (each written atomically), after a backup of what's there now (so a
/// restore can be undone). Files the backup doesn't hold are left as they are. Returns the files restored.
pub fn restore(backups: &Path, root: &Path, b: &Backup, version: &str) -> std::io::Result<Vec<String>> {
    snapshot(backups, root, Why::Restore, version)?;
    let mut done = Vec::new();
    for (f, _) in &b.files {
        let bytes = std::fs::read(b.dir.join(f))?;
        if !whole_object(&bytes) {
            continue;
        }
        write_atomic(&root.join(f), &bytes)?;
        done.push(f.clone());
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(root: &Path, scores: &str) {
        std::fs::write(root.join("config.json"), r#"{"theme": "midnight"}"#).unwrap();
        std::fs::write(root.join("userdata.json"), format!(r#"{{"scores": {scores}}}"#)).unwrap();
        std::fs::create_dir_all(root.join("captures")).unwrap();
        std::fs::write(root.join("captures/captures.json"), r#"{"next": 1, "items": []}"#).unwrap();
    }

    #[test]
    fn one_daily_backup_a_day_and_seven_kept() {
        let d = tempfile::tempdir().unwrap();
        let (root, bk) = (d.path(), d.path().join("backups"));
        data(root, "{}");
        // (the newest is told by its `at`: the test's days are given one each)
        let set_at = |day: u32| {
            let about = bk.join(format!("2026-12-{day:02}")).join(ABOUT);
            let mut v: Value = serde_json::from_slice(&std::fs::read(&about).unwrap()).unwrap();
            v["at"] = json!(1_000_000 + day);
            std::fs::write(&about, v.to_string()).unwrap();
        };
        let made = daily(&bk, root, "2026-12-01", "0.5.6").unwrap().unwrap();
        set_at(1);
        assert!(made.join("userdata.json").is_file() && made.join("captures/captures.json").is_file());
        assert!(
            !made.join("progress.json").exists(),
            "a file that isn't there isn't made up"
        );
        assert_eq!(
            daily(&bk, root, "2026-12-01", "0.5.6").unwrap(),
            None,
            "once a day"
        );
        for day in 2..=10 {
            daily(&bk, root, &format!("2026-12-{day:02}"), "0.5.6").unwrap();
            set_at(day);
            prune(&bk);
        }
        let l = list(&bk);
        assert_eq!(l.len(), KEEP_DAYS);
        assert!(l[0].dir.ends_with("2026-12-10") && l[6].dir.ends_with("2026-12-04"));
        assert!(l[0].label().contains("daily copy · 3 files"), "{}", l[0].label());
    }

    #[test]
    fn a_damaged_file_is_never_backed_up() {
        let d = tempfile::tempdir().unwrap();
        let (root, bk) = (d.path(), d.path().join("backups"));
        data(root, "{}");
        std::fs::write(root.join("userdata.json"), "{\"scores\": {\"a\": 1").unwrap();
        let made = daily(&bk, root, "2026-12-01", "0.5.6").unwrap().unwrap();
        assert!(!made.join("userdata.json").exists());
        assert!(made.join("config.json").is_file());
        // nothing whole at all: no backup
        let d2 = tempfile::tempdir().unwrap();
        std::fs::write(d2.path().join("config.json"), "[1, 2]").unwrap();
        assert_eq!(
            daily(&d2.path().join("backups"), d2.path(), "2026-12-01", "x").unwrap(),
            None
        );
    }

    #[test]
    fn a_restore_puts_files_back_and_can_be_undone() {
        let d = tempfile::tempdir().unwrap();
        let (root, bk) = (d.path(), d.path().join("backups"));
        data(root, r#"{"song|": {"plays": 40}}"#);
        daily(&bk, root, "2026-12-01", "0.5.6").unwrap();
        // a bad save wipes the scores
        std::fs::write(root.join("userdata.json"), r#"{"scores": {}}"#).unwrap();
        let b = newest_with(&bk, "userdata.json").unwrap();
        let done = restore(&bk, root, &b, "0.5.6").unwrap();
        assert!(done.contains(&"userdata.json".to_string()));
        assert!(
            std::fs::read_to_string(root.join("userdata.json"))
                .unwrap()
                .contains("plays")
        );
        // what was there before the restore is a backup of its own
        let undo = list(&bk).into_iter().find(|b| b.why == Why::Restore).unwrap();
        assert_eq!(
            std::fs::read_to_string(undo.dir.join("userdata.json")).unwrap(),
            r#"{"scores": {}}"#
        );
    }

    #[test]
    fn update_snapshots_are_kept_apart_from_the_days() {
        let d = tempfile::tempdir().unwrap();
        let (root, bk) = (d.path(), d.path().join("backups"));
        data(root, "{}");
        for _ in 0..5 {
            snapshot(&bk, root, Why::Update("0.5.7".into()), "0.5.6").unwrap();
        }
        daily(&bk, root, "2026-12-01", "0.5.6").unwrap();
        std::fs::create_dir_all(bk.join("mine")).unwrap(); // (not a backup: left alone)
        let l = list(&bk);
        assert_eq!(
            l.iter().filter(|b| matches!(b.why, Why::Update(_))).count(),
            KEEP_SNAPSHOTS
        );
        assert_eq!(l.iter().filter(|b| b.why == Why::Daily).count(), 1);
        assert!(bk.join("mine").is_dir());
        assert!(l.iter().any(|b| b.label().contains("before the update to 0.5.7")));
    }

    /// Failed update tries never push out the backup made before the update that worked (P54.45, D686).
    #[test]
    fn failed_tries_never_push_out_a_good_update_backup() {
        let d = tempfile::tempdir().unwrap();
        let (root, bk) = (d.path(), d.path().join("backups"));
        data(root, "{\"good\": 1}");
        // the update that worked, and two older ones
        for v in ["0.5.4", "0.5.5", "0.5.6"] {
            let p = pending(&bk, root, Why::Update(v.into()), "0.5.3").unwrap();
            assert!(p.dir().is_some());
            p.keep();
        }
        // ten tries that failed after their backup was made
        for _ in 0..10 {
            pending(&bk, root, Why::Update("0.6.0".into()), "0.5.6")
                .unwrap()
                .discard();
        }
        let l = list(&bk);
        let ups: Vec<String> = l
            .iter()
            .filter_map(|b| match &b.why {
                Why::Update(v) => Some(v.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(ups, vec!["0.5.6", "0.5.5", "0.5.4"]);
        // the next one that works is kept, the oldest pruned then
        pending(&bk, root, Why::Update("0.6.0".into()), "0.5.6")
            .unwrap()
            .keep();
        let ups = list(&bk)
            .iter()
            .filter(|b| matches!(b.why, Why::Update(_)))
            .count();
        assert_eq!(ups, KEEP_SNAPSHOTS);
        assert!(list(&bk).iter().any(|b| b.why == Why::Update("0.6.0".into())));
        assert!(!list(&bk).iter().any(|b| b.why == Why::Update("0.5.4".into())));
    }
}
