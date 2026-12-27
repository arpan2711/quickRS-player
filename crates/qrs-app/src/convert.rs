//! The converter inside quickRS (P54.31, D500; it was a window of its own, `quickRS Converter.exe`, until then):
//! every .psarc song under some folders made into a feedpak, an open file that plays without RS's keys. It runs
//! `qrs_library::feedpak_export::folder` (the same code as `quickrs-cli convert-folder`: decompression caps, `.part`
//! files renamed in when whole, songs already converted skipped) on a thread of its own with the keys in use, so
//! the app stays usable meanwhile; `AppState` holds it, so it carries on when Settings or the first run closes.
//! Settings › Library's CONVERT TO FEEDPAKS card and the first run's songs page start it and show how it goes;
//! when it ends the feedpak folder joins the library (`AppState::converted_into`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};

use qrs_formats::Keys;
use qrs_library::config::same_dir;
use qrs_library::feedpak_export::folder::{Event, convert_folder_with};
use qrs_library::scan::SongEntry;

/// config.json: where the feedpaks go, once chosen by hand (a new key; the Python app ignores it).
pub const CONFIG_TO: &str = "convert_to";
/// The failures kept to show (the rest are counted).
pub const FAILURES_KEPT: usize = 50;
/// What converting costs, for the words beside it (P54.11's measures: ~2.5 s a song one at a time on a reviewer's
/// PC; the owner's 1,328 psarcs are 6.5 GB, their feedpaks 6.9 GB).
pub const COST: &str = "About 2-3 seconds a song (about 40 minutes for 1,000) and about as much disk space as the \
                        .psarc files.";
/// Why there's nothing to convert with: no keys.
pub const NO_KEYS: &str = "Needs RS's keys this once, to read the .psarc files: Find my keys first.";

/// How a conversion is going.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// .psarc files found in all the folders (known once they're counted).
    pub total: usize,
    /// Files finished (converted, already there or failed).
    pub done: usize,
    pub made: usize,
    pub skipped: usize,
    /// Made again over a pack from an older converter (round-3 E2).
    pub updated: usize,
    pub failed: usize,
    /// The last song converted (its feedpak's name).
    pub last: String,
    /// (file, why), the first `FAILURES_KEPT`.
    pub failures: Vec<(String, String)>,
}

/// How it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub progress: Progress,
    pub to: PathBuf,
    /// Stop was pressed.
    pub stopped: bool,
    /// Why nothing could be converted (no .psarc files, the folder couldn't be made).
    pub error: Option<String>,
}

/// What the card shows.
pub enum Shown<'a> {
    Idle,
    Running(Progress),
    Done(&'a Report),
}

struct Job {
    stop: Arc<AtomicBool>,
    progress: Arc<Mutex<Progress>>,
    to: PathBuf,
    rx: Receiver<Report>,
}

/// The converter: one job at a time, and how the last one ended.
#[derive(Default)]
pub struct Converter {
    job: Option<Job>,
    pub last: Option<Report>,
    /// Screenshots: a state made up ("running", "done"), no thread.
    staged: Option<(Progress, Option<Report>)>,
    /// Where the feedpaks go, chosen by hand this session (else `default_to`).
    pub to: Option<PathBuf>,
    /// The folders to convert, chosen by hand this session (else the library's folders with .psarc songs).
    pub from: Option<Vec<PathBuf>>,
    /// A job started that Settings hasn't shown yet (its card opens by itself once).
    pub announce: bool,
}

impl Converter {
    pub fn running(&self) -> bool {
        self.job.is_some() || self.staged.as_ref().is_some_and(|s| s.1.is_none())
    }

    /// Start converting `from` into `to` with `keys` (refused, with why, when it can't).
    pub fn start(
        &mut self,
        keys: &Keys,
        from: Vec<PathBuf>,
        to: PathBuf,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<(), String> {
        if self.running() {
            return Err("A conversion is running already".into());
        }
        check(keys, &from, &to)?;
        let stop = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(Progress::default()));
        let (tx, rx) = channel();
        let (keys, s, p, t) = (keys.clone(), stop.clone(), progress.clone(), to.clone());
        std::thread::Builder::new()
            .name("qrs-convert".into())
            .spawn(move || {
                let r = run(&keys, &from, &t, &s, &p, workers(), &wake);
                let _ = tx.send(r);
                wake();
            })
            .map_err(|e| format!("Couldn't start converting: {e}"))?;
        self.last = None;
        self.announce = true;
        self.job = Some(Job {
            stop,
            progress,
            to,
            rx,
        });
        Ok(())
    }

    /// Stop after the songs being converted now.
    pub fn stop(&self) {
        if let Some(j) = &self.job {
            j.stop.store(true, Ordering::Relaxed);
        }
    }

    /// The job's report once it has ended (once), kept in `last`.
    pub fn poll(&mut self) -> Option<Report> {
        let j = self.job.as_ref()?;
        let r = match j.rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Report {
                progress: lock(&j.progress).clone(),
                to: j.to.clone(),
                stopped: false,
                error: Some("The conversion stopped unexpectedly".into()),
            },
        };
        self.job = None;
        self.last = Some(r.clone());
        Some(r)
    }

    /// What to show: running (with a copy of its progress), the last one's report, or nothing yet.
    pub fn shown(&self) -> Shown<'_> {
        if let Some((p, r)) = &self.staged {
            return match r {
                Some(r) => Shown::Done(r),
                None => Shown::Running(p.clone()),
            };
        }
        match (&self.job, &self.last) {
            (Some(j), _) => Shown::Running(lock(&j.progress).clone()),
            (None, Some(r)) => Shown::Done(r),
            (None, None) => Shown::Idle,
        }
    }

    /// Screenshots: "running" or "done" made up (None: the real state again).
    #[cfg(feature = "shots")]
    pub fn stage(&mut self, what: Option<&str>, to: &Path) {
        let p = Progress {
            total: 312,
            done: 118,
            made: 116,
            skipped: 0,
            updated: 0,
            failed: 2,
            last: "Artist - A Song Title.feedpak".into(),
            failures: vec![
                ("broken_p.psarc".into(), "not a PSARC file".into()),
                ("custom_song_p.psarc".into(), "a part's SNG doesn't read".into()),
            ],
        };
        self.staged = match what {
            Some("running") => Some((p, None)),
            Some("done") => {
                let p = Progress {
                    done: 312,
                    made: 306,
                    skipped: 4,
                    ..p
                };
                Some((
                    p.clone(),
                    Some(Report {
                        progress: p,
                        to: to.to_path_buf(),
                        stopped: false,
                        error: None,
                    }),
                ))
            }
            _ => None,
        };
    }

    /// The folders to convert: chosen this session, else the library's with .psarc songs.
    pub fn sources(&self, dirs: &[PathBuf], songs: &[SongEntry]) -> Vec<PathBuf> {
        match &self.from {
            Some(f) => f.clone(),
            None => psarc_dirs(dirs, songs),
        }
    }

    /// Where the feedpaks go: chosen this session, else the one saved (config.json `convert_to`), else next to the
    /// first folder's.
    pub fn target(&self, saved: Option<PathBuf>, from: &[PathBuf]) -> Option<PathBuf> {
        self.to
            .clone()
            .or(saved)
            .or_else(|| from.first().map(|f| default_to(f)))
    }
}

fn lock(m: &Mutex<Progress>) -> std::sync::MutexGuard<'_, Progress> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The threads a conversion uses in the app: half the cores, 1 to 4 (the CLI takes all, up to 8).
fn workers() -> Option<usize> {
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
    Some((n / 2).clamp(1, 4))
}

/// Whether a conversion can start: the keys to read .psarc files, a folder to read and one to write.
pub fn check(keys: &Keys, from: &[PathBuf], to: &Path) -> Result<(), String> {
    if !keys.can_read_psarc() {
        return Err(NO_KEYS.into());
    }
    if from.is_empty() {
        return Err("No folder with .psarc songs: choose one".into());
    }
    if let Some(f) = from.iter().find(|f| !f.is_dir()) {
        return Err(format!("{} isn't there", f.display()));
    }
    if to.as_os_str().is_empty() {
        return Err("Choose where the feedpaks go".into());
    }
    Ok(())
}

/// Convert every .psarc under `from` (folders inside another of them read once) into `to`, counting into
/// `progress`; `wake` after each song. Runs to the end unless `stop` is set.
pub fn run(
    keys: &Keys,
    from: &[PathBuf],
    to: &Path,
    stop: &AtomicBool,
    progress: &Mutex<Progress>,
    workers: Option<usize>,
    wake: &(dyn Fn() + Sync),
) -> Report {
    let from = outermost(from);
    let counts: Vec<usize> = from.iter().map(|d| count_psarcs(d)).collect();
    lock(progress).total = counts.iter().sum();
    wake();
    let mut error = None;
    let mut base = 0;
    for (d, n) in from.iter().zip(&counts) {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if *n == 0 {
            continue;
        }
        let on = |e: Event| {
            let mut p = lock(progress);
            match e {
                Event::Found(_) => {}
                Event::Made(i, name) => {
                    p.done = p.done.max(base + i);
                    p.made += 1;
                    p.last = name;
                }
                Event::Updated(i, name) => {
                    p.done = p.done.max(base + i);
                    p.updated += 1;
                    p.last = name;
                }
                Event::Skipped(i, _) => {
                    p.done = p.done.max(base + i);
                    p.skipped += 1;
                }
                Event::Failed(i, name, why) => {
                    p.done = p.done.max(base + i);
                    p.failed += 1;
                    if p.failures.len() < FAILURES_KEPT {
                        p.failures.push((name, why));
                    }
                }
            }
            drop(p);
            wake();
        };
        if let Err(e) = convert_folder_with(keys, d, to, false, false, workers, stop, &on) {
            error = Some(e);
        }
        base += n;
    }
    let p = lock(progress).clone();
    // (a folder that failed as a whole matters only when nothing at all was done)
    if p.done > 0 {
        error = None;
    }
    if p.total == 0 {
        error = Some(match from.as_slice() {
            [one] => format!("No .psarc songs in {}", one.display()),
            _ => "No .psarc songs in those folders".into(),
        });
    }
    Report {
        stopped: stop.load(Ordering::Relaxed) && p.done < p.total,
        progress: p,
        to: to.to_path_buf(),
        error,
    }
}

/// The .psarc song files under a folder.
pub fn count_psarcs(d: &Path) -> usize {
    qrs_library::scan::find_song_files(&[d.to_path_buf()])
        .iter()
        .filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("psarc")))
        .count()
}

/// The folders, less any inside another of them (read once).
fn outermost(from: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for f in from {
        let inside = from.iter().any(|o| !same_dir(o, f) && f.starts_with(o) && f != o);
        if !inside && !out.iter().any(|o| same_dir(o, f)) {
            out.push(f.clone());
        }
    }
    out
}

/// The library's folders that hold .psarc songs.
pub fn psarc_dirs(dirs: &[PathBuf], songs: &[SongEntry]) -> Vec<PathBuf> {
    dirs.iter()
        .filter(|d| {
            songs
                .iter()
                .any(|s| s.format != "feedpak" && is_psarc(s) && Path::new(&s.path).starts_with(d))
        })
        .cloned()
        .collect()
}

fn is_psarc(s: &SongEntry) -> bool {
    Path::new(&s.path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("psarc"))
}

/// The .psarc files under `from` the library knows (counted once each, multi-song packs too) and their size.
pub fn psarc_songs(from: &[PathBuf], songs: &[SongEntry]) -> (usize, u64) {
    let mut seen = std::collections::HashSet::new();
    let mut bytes = 0;
    for s in songs {
        if is_psarc(s) && from.iter().any(|d| Path::new(&s.path).starts_with(d)) && seen.insert(&s.path) {
            bytes += s.size;
        }
    }
    (seen.len(), bytes)
}

/// A "feedpak" folder next to a "dlc" folder (the library finds that one by itself), else one inside the folder.
pub fn default_to(from: &Path) -> PathBuf {
    let dlc = from
        .file_name()
        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("dlc"));
    match (dlc, from.parent()) {
        (true, Some(parent)) => parent.join("feedpak"),
        _ => from.join("feedpak"),
    }
}

/// Bytes in short ("1.6 GB", "640 MB").
pub fn size_words(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{:.0} MB", mb.max(1.0))
    }
}

/// The folders in one line: the first, and how many more.
pub fn folders_words(from: &[PathBuf]) -> String {
    match from {
        [] => String::new(),
        [one] => one.display().to_string(),
        [first, rest @ ..] => format!("{}  (and {} more)", first.display(), rest.len()),
    }
}

/// The line under a conversion: how far it is, or how it ended.
pub fn status(shown: &Shown<'_>) -> Option<(String, bool)> {
    match shown {
        Shown::Idle => None,
        Shown::Running(p) if p.total == 0 => Some(("Looking for songs…".into(), true)),
        Shown::Running(p) => Some((
            format!(
                "{} of {} songs  \u{b7}  {} converted{}",
                p.done,
                p.total,
                p.made + p.updated,
                if p.failed > 0 {
                    format!("  \u{b7}  {} failed", p.failed)
                } else {
                    String::new()
                }
            ),
            true,
        )),
        Shown::Done(r) => Some(match &r.error {
            Some(e) => (e.clone(), false),
            None => {
                let p = &r.progress;
                let head = if r.stopped { "Stopped" } else { "Done" };
                let mut s = format!("{head}: {} converted", p.made);
                if p.updated > 0 {
                    s += &format!(", {} updated from an older converter", p.updated);
                }
                if p.skipped > 0 {
                    s += &format!(", {} already there", p.skipped);
                }
                if p.failed > 0 {
                    s += &format!(", {} failed", p.failed);
                }
                // (a run that made or found songs is good news; its failures are listed under it)
                (s, p.failed == 0 || p.made + p.updated + p.skipped > 0)
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::testutil::{TEST_PSARC_KEY, demo_psarc, test_keys};

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("qrs-convert-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Two demo songs (the same chart under two names: the second would be "... (2).feedpak"). The test builders
    /// have no real Wwise audio, so their export stops at "song audio: ..." (a failure counted like any other);
    /// a feedpak already there is skipped before that.
    fn songs_in(d: &Path) {
        for n in ["one_p.psarc", "two_p.psarc"] {
            std::fs::write(d.join(n), demo_psarc(Some(&TEST_PSARC_KEY))).unwrap();
        }
    }

    fn go(from: &[PathBuf], to: &Path, stop: bool) -> Report {
        let s = AtomicBool::new(stop);
        let p = Mutex::new(Progress::default());
        run(&test_keys(), from, to, &s, &p, Some(2), &|| {})
    }

    #[test]
    fn counts_failures_and_skips_what_is_there() {
        let d = scratch("skip");
        let src = d.join("dlc");
        std::fs::create_dir_all(&src).unwrap();
        songs_in(&src);
        let to = default_to(&src);
        assert_eq!(to, d.join("feedpak"), "a feedpak folder next to dlc");
        let r = go(std::slice::from_ref(&src), &to, false);
        assert_eq!(r.error, None);
        assert!(!r.stopped);
        let p = &r.progress;
        assert_eq!((p.total, p.done, p.made, p.failed), (2, 2, 0, 2));
        assert_eq!(p.failures.len(), 2);
        assert!(
            p.failures.iter().all(|(_, why)| why.contains("audio")),
            "{:?}",
            p.failures
        );
        let (line, ok) = status(&Shown::Done(&r)).unwrap();
        assert_eq!((line.as_str(), ok), ("Done: 0 converted, 2 failed", false));
        // the songs already there (as a run before would have left them): skipped, not converted again
        let first = qrs_library::feedpak_export::default_out(&src.join("one_p.psarc"), &test_keys(), None);
        let stem = first.file_stem().unwrap().to_string_lossy().into_owned();
        for (f, from) in [
            (format!("{stem}.feedpak"), "one_p.psarc|"),
            (format!("{stem} (2).feedpak"), "two_p.psarc|"),
        ] {
            let manifest = format!("title: T\nrocksmith:\n  rsplay_id: \"{from}\"\n");
            let files = [("manifest.yaml".to_string(), manifest.into_bytes())].into();
            qrs_library::feedpak_export::write_zip(&files, &to.join(f), None).unwrap();
        }
        let r = go(std::slice::from_ref(&src), &to, false);
        assert_eq!(
            (r.progress.made, r.progress.skipped, r.progress.failed),
            (0, 2, 0)
        );
        assert_eq!(
            status(&Shown::Done(&r)).unwrap().0,
            "Done: 0 converted, 2 already there"
        );
        // (round-3 E2) one an older converter made is made again: here the export fails (no audio in the test
        // song), so it counts as failed and the old pack stays whole
        let old = to.join(format!("{stem}.feedpak"));
        std::fs::remove_file(&old).unwrap();
        std::fs::create_dir_all(&old).unwrap();
        let manifest = "title: T
artist: A
arrangements: []
rocksmith:
  converter: rsfeedpak 0.1.2
";
        std::fs::write(old.join("manifest.yaml"), manifest).unwrap();
        let r = go(std::slice::from_ref(&src), &to, false);
        assert_eq!(
            (r.progress.made, r.progress.skipped, r.progress.failed),
            (0, 1, 1)
        );
        assert_eq!(
            std::fs::read_to_string(old.join("manifest.yaml")).unwrap(),
            manifest
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn stop_converts_nothing_more() {
        let d = scratch("stop");
        songs_in(&d);
        let r = go(std::slice::from_ref(&d), &d.join("out"), true);
        assert!(r.stopped);
        assert_eq!(r.progress.made, 0);
        assert!(status(&Shown::Done(&r)).unwrap().0.starts_with("Stopped"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_folder_inside_another_is_read_once_and_empty_ones_say_so() {
        let d = scratch("nest");
        let sub = d.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        songs_in(&sub);
        let r = go(&[d.clone(), sub.clone()], &d.join("out"), false);
        assert_eq!((r.progress.total, r.progress.done), (2, 2));
        let empty = scratch("empty");
        let r = go(std::slice::from_ref(&empty), &empty.join("out"), false);
        assert!(
            r.error
                .as_deref()
                .is_some_and(|e| e.starts_with("No .psarc songs"))
        );
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&empty);
    }

    #[test]
    fn no_keys_is_refused_with_why() {
        let d = scratch("nokeys");
        let e = check(&Keys::default(), std::slice::from_ref(&d), &d.join("out")).unwrap_err();
        assert!(e.contains("keys") && e.contains("Find my keys"), "{e}");
        let mut c = Converter::default();
        assert!(
            c.start(&Keys::default(), vec![d.clone()], d.join("out"), || {})
                .is_err()
        );
        assert!(!c.running());
        assert!(check(&test_keys(), &[], &d).is_err(), "no folder");
        assert!(check(&test_keys(), std::slice::from_ref(&d), &d).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_job_runs_on_its_thread_and_reports_once() {
        let d = scratch("job");
        songs_in(&d);
        let mut c = Converter::default();
        c.start(&test_keys(), vec![d.clone()], d.join("feedpak"), || {})
            .unwrap();
        assert!(c.running());
        let t = std::time::Instant::now();
        let r = loop {
            if let Some(r) = c.poll() {
                break r;
            }
            assert!(t.elapsed().as_secs() < 60, "it never ended");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert!(!c.running());
        assert_eq!((r.progress.total, r.progress.done), (2, 2));
        assert!(c.poll().is_none(), "reported once");
        assert!(matches!(c.shown(), Shown::Done(_)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_feedpak_folder_joins_the_library_once() {
        let d = scratch("lib");
        let data = d.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let ctx = eframe::egui::Context::default();
        let mut st = crate::state::AppState::for_test(&ctx, data, Default::default());
        let out = d.join("my feedpaks");
        std::fs::create_dir_all(out.join("sub")).unwrap();
        st.converted_into(&out);
        let has =
            |st: &crate::state::AppState, p: &Path| st.config.added_dirs().iter().any(|x| same_dir(x, p));
        assert!(has(&st, &out), "added to library_dirs");
        assert!(st.dirs.iter().any(|x| same_dir(x, &out)), "and read");
        // a folder inside a song folder is read with it: not added again
        st.converted_into(&out.join("sub"));
        assert!(!has(&st, &out.join("sub")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sources_are_the_library_folders_with_psarcs() {
        let e = |p: &str, fmt: &str, size: u64| SongEntry {
            path: p.into(),
            format: fmt.into(),
            size,
            ..Default::default()
        };
        let a = PathBuf::from("C:/songs/dlc");
        let b = PathBuf::from("C:/songs/feedpak");
        let songs = vec![
            e("C:/songs/dlc/x_p.psarc", "psarc", 3 << 20),
            e("C:/songs/dlc/x_p.psarc", "psarc", 3 << 20),
            e("C:/songs/dlc/y_p.psarc", "psarc", 5 << 20),
            e("C:/songs/feedpak/x.feedpak", "feedpak", 3 << 20),
        ];
        let dirs = vec![a.clone(), b];
        let c = Converter::default();
        let from = c.sources(&dirs, &songs);
        assert_eq!(from, vec![a.clone()]);
        assert_eq!(
            psarc_songs(&from, &songs),
            (2, 8 << 20),
            "a multi-song pack counted once"
        );
        assert_eq!(c.target(None, &from), Some(PathBuf::from("C:/songs/feedpak")));
        assert_eq!(size_words(8 << 20), "8 MB");
    }
}
