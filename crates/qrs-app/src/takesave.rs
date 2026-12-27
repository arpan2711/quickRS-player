//! Loop takes written to disk (P61, D1013): each on a thread of its own, so a slow or full disk never holds up the
//! page, the settings or the scores, and one place knows what is still being written (closing waits for it, a
//! moment). A take that can't go in its folder goes in the data folder's own `takes`; one that can't go there either
//! is said. Where a kept take went is told by the "Saved" notice, on the next start when the app closed first.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui;
use qrs_analysis::take::{TakeInput, TakeReport, add_take, save_take};
use qrs_library::paths::DataDir;

use crate::takepart::{Head, Part};

/// Before the stamp in the name of a take that isn't the whole stretch: counted apart from the whole ones, so false
/// starts never push those out of a stretch's last ten.
const PART: &str = "part-";

/// Now, as a take's name has it.
pub fn stamp_now() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

/// Where takes go, and what's being written. Clones share the second.
#[derive(Clone)]
pub struct Takes {
    root: PathBuf,
    /// The data folder's own `takes`, when `root` won't take it.
    spare: PathBuf,
    /// Where one being recorded is kept safe meanwhile (`takepart`).
    parts: PathBuf,
    /// The last kept take, until its notice has been shown.
    note: PathBuf,
    ctx: egui::Context,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    work: Mutex<Work>,
    done: Condvar,
    /// The last session's note has been read.
    looked: AtomicBool,
}

#[derive(Default)]
struct Work {
    next: u64,
    pending: Vec<(u64, Arc<Job>)>,
    kept: Vec<PathBuf>,
}

struct Job {
    input: Arc<TakeInput>,
    report: Option<TakeReport>,
    stamp: String,
    /// Brought back after a crash (`recover`).
    recovered: bool,
    /// Its file while it was recorded: gone once this is written.
    part: Mutex<Option<Part>>,
    /// Written (it can be tried in both folders at once, `close`).
    done: AtomicBool,
}

impl Takes {
    pub fn new(ctx: &egui::Context, data: &DataDir) -> Takes {
        let spare = qrs_library::config::default_takes_dir(&data.root);
        Takes {
            root: spare.clone(),
            spare,
            parts: data.cache().join("take"),
            note: data.cache().join("take-kept.json"),
            ctx: ctx.clone(),
            shared: Arc::default(),
        }
    }

    /// The same, writing to `root` (Settings › Library's takes folder).
    pub fn to(&self, root: PathBuf) -> Takes {
        Takes { root, ..self.clone() }
    }

    fn work(&self) -> MutexGuard<'_, Work> {
        self.shared.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A take begins: its guitar kept safe on the disk as it comes in.
    pub fn part(&self, head: Head) -> Part {
        Part::start(&self.parts, head)
    }

    /// Write a take (`part_way`: not the whole stretch). One without a report was kept, not finished: it's told.
    pub fn save(
        &self,
        input: Arc<TakeInput>,
        report: Option<TakeReport>,
        part_way: bool,
        part: Option<Part>,
    ) {
        let job = Job {
            input,
            report,
            stamp: format!("{}{}", if part_way { PART } else { "" }, stamp_now()),
            recovered: false,
            part: Mutex::new(part),
            done: AtomicBool::new(false),
        };
        let (id, job) = self.queue(job);
        self.start(id, job, self.root.clone());
    }

    fn queue(&self, job: Job) -> (u64, Arc<Job>) {
        let job = Arc::new(job);
        let mut w = self.work();
        w.next += 1;
        let id = w.next;
        w.pending.push((id, job.clone()));
        (id, job)
    }

    /// The app starts: takes the last one was still recording when it was killed (or the power went) go to the takes
    /// folder and are told (D1066).
    pub fn recover(&self) {
        let me = self.clone();
        let _ = std::thread::Builder::new()
            .name("take-recover".into())
            .spawn(move || me.bring_back());
    }

    fn bring_back(&self) {
        for (input, stamp, part) in crate::takepart::left_behind(&self.parts) {
            crate::applog::write(&format!("take: one of {stamp} was left behind"));
            let (id, job) = self.queue(Job {
                input: Arc::new(input),
                report: None,
                stamp: format!("{PART}{stamp}"),
                recovered: true,
                part: Mutex::new(Some(part)),
                done: AtomicBool::new(false),
            });
            self.write(id, &job, &self.root);
        }
    }

    fn start(&self, id: u64, job: Arc<Job>, root: PathBuf) {
        let me = self.clone();
        let (j, r) = (job.clone(), root.clone());
        let thread = std::thread::Builder::new().name("take-save".into());
        if thread.spawn(move || me.write(id, &j, &r)).is_err() {
            self.write(id, &job, &root);
        }
    }

    fn write(&self, id: u64, job: &Job, root: &Path) {
        // (one brought back pushes no older take out: R4 L3)
        let save = if job.recovered { add_take } else { save_take };
        let put = |root: &Path| save(root, &job.input, job.report.as_ref(), &job.stamp);
        let got = put(root).or_else(|e| {
            if root == self.spare {
                return Err(e);
            }
            crate::applog::write(&format!(
                "take: its folder can't be written ({e}); in the data folder instead"
            ));
            put(&self.spare)
        });
        if job.done.swap(true, SeqCst) {
            return; // (written to the spare folder meanwhile, `close`)
        }
        // (nothing here with the lock held: the window asks for it every frame, R3 L6)
        let mut kept = None;
        let part = job.part.lock().unwrap_or_else(PoisonError::into_inner).take();
        match got {
            Ok(json) => {
                if let Some(p) = part {
                    p.remove();
                }
                if job.report.is_none() {
                    let wav = json.with_extension("wav");
                    crate::applog::write("take: kept as far as it got");
                    self.put_note(&wav);
                    kept = Some(wav);
                }
            }
            Err(e) => {
                // (tried again at the next start; one that fails there too, on a disk with room, would for ever: R4 L2)
                match part {
                    Some(p) if job.recovered && e.kind() != std::io::ErrorKind::StorageFull => p.set_aside(),
                    Some(p) => p.leave(),
                    None => {}
                }
                qrs_library::paths::note_lost("your take", &e.to_string());
            }
        }
        let mut w = self.work();
        w.kept.extend(kept);
        w.pending.retain(|p| p.0 != id);
        drop(w);
        self.shared.done.notify_all();
        self.ctx.request_repaint();
    }

    fn put_note(&self, wav: &Path) {
        #[cfg(test)]
        tests::slow_disk(&self.note);
        let _ = std::fs::create_dir_all(self.note.parent().unwrap_or(&self.spare));
        let _ = std::fs::write(&self.note, serde_json::json!({ "take": wav }).to_string());
    }

    /// Wait until every take is written, at most `limit`. False when one still isn't.
    pub fn wait(&self, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        let mut w = self.work();
        while !w.pending.is_empty() {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            w = self
                .shared
                .done
                .wait_timeout(w, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        true
    }

    /// The app is closing: wait for the takes, at most `limit`; past half of it, what a folder still hasn't taken (a
    /// drive that went away) is written to the data folder instead.
    pub fn close(&self, limit: Duration) -> bool {
        if self.wait(limit / 2) {
            return true;
        }
        crate::applog::write("take: its folder is slow; in the data folder instead");
        let late = self.work().pending.clone();
        for (id, job) in late {
            self.start(id, job, self.spare.clone());
        }
        self.wait(limit / 2)
    }

    /// The takes kept since the last call (the first: the one the last session closed on), to be shown.
    pub fn kept(&self) -> Vec<PathBuf> {
        let mut out = std::mem::take(&mut self.work().kept);
        if !self.shared.looked.swap(true, SeqCst) && out.is_empty() {
            let last = std::fs::read_to_string(&self.note)
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| v.get("take")?.as_str().map(PathBuf::from));
            out.extend(last.filter(|p| p.is_file()));
            let _ = std::fs::remove_file(&self.note);
        }
        if !out.is_empty() {
            let _ = std::fs::remove_file(&self.note);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_analysis::take::TakeTiming;

    fn input() -> Arc<TakeInput> {
        let mut arr = qrs_formats::Arrangement::new("Lead");
        (arr.artist, arr.title) = ("A".into(), "B".into());
        Arc::new(TakeInput {
            arr,
            from: 1.0,
            to: 9.0,
            samples: vec![0.1; 4000],
            timing: TakeTiming::linear(1000, 0.0, 1.0),
        })
    }

    fn takes(dir: &Path) -> Takes {
        Takes::new(&egui::Context::default(), &DataDir::at(dir.to_path_buf()))
    }

    /// The app closed on a take: the next start says where it is, once.
    #[test]
    fn a_take_kept_at_the_close_is_told_by_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let t = takes(dir.path());
        t.save(input(), None, true, None);
        assert!(t.close(Duration::from_secs(20)));
        let next = takes(dir.path());
        let told = next.kept();
        assert_eq!(told.len(), 1);
        assert!(told[0].is_file() && told[0].starts_with(dir.path().join("takes")));
        assert!(told[0].to_string_lossy().contains("-part-"), "{told:?}");
        assert!(next.kept().is_empty());
        assert!(takes(dir.path()).kept().is_empty(), "told once");
    }

    /// Nowhere to put it (both folders are a file): said.
    #[test]
    fn a_take_that_cant_be_saved_is_said() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("takes"), b"in the way").unwrap();
        let t = takes(dir.path());
        t.save(input(), None, false, None);
        assert!(t.wait(Duration::from_secs(20)) && t.kept().is_empty());
        let said = crate::state::file_notes(&DataDir::at(dir.path().to_path_buf()));
        assert!(
            said.iter().any(|s| s.starts_with("Couldn't save your take: ")),
            "{said:?}"
        );
    }

    /// A takes folder that can't be written (here a file is in its place): the data folder's own.
    #[test]
    fn a_folder_that_wont_take_it_isnt_the_end_of_a_take() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("gone");
        std::fs::write(&bad, b"in the way").unwrap();
        let t = takes(dir.path()).to(bad);
        t.save(input(), None, false, None);
        assert!(t.wait(Duration::from_secs(20)));
        let kept = t.kept();
        assert!(kept[0].starts_with(dir.path().join("takes")), "{kept:?}");
    }

    /// A note whose folder is named "slow..." takes a second to write (`put_note`).
    pub fn slow_disk(note: &Path) {
        if note.to_string_lossy().contains("slow-disk") {
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    /// R3 L6: the window asks what was kept every frame; a disk slow to take the note doesn't hold it up.
    #[test]
    fn a_slow_disk_doesnt_hold_the_window_up() {
        let dir = tempfile::Builder::new().prefix("slow-disk").tempdir().unwrap();
        let t = takes(dir.path());
        t.save(input(), None, true, None);
        let (mut longest, mut kept) = (Duration::ZERO, Vec::new());
        let end = Instant::now() + Duration::from_secs(20);
        while kept.is_empty() && Instant::now() < end {
            let asked = Instant::now();
            kept = t.kept();
            longest = longest.max(asked.elapsed());
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(kept.len(), 1);
        assert!(longest < Duration::from_millis(600), "{longest:?}");
    }

    fn head(from: f64) -> Head {
        Head {
            artist: "A".into(),
            title: "B".into(),
            part: "Lead".into(),
            from,
            to: from + 8.0,
            speed: 1.0,
            rate: 1000,
            t0: from,
            stamp: "20261223-120000".into(),
        }
    }

    fn parts(t: &Takes) -> usize {
        std::fs::read_dir(&t.parts).map_or(0, Iterator::count)
    }

    /// R3 L5: quickRS killed in the middle of a take: the next start finds it, says so once, and the file it was in
    /// is gone. One hardly begun is only tidied away; one being recorded now is left alone.
    #[test]
    fn a_take_a_kill_cut_short_is_kept_by_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let t = takes(dir.path());
        let guitar: Vec<f32> = (0..3000).map(|i| (i as f32 * 0.3).sin() * 0.5).collect();
        let mut going = t.part(head(1.0));
        going.push(&guitar[..900]);
        let next = takes(dir.path());
        while parts(&t) == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(300));
        assert!(
            crate::takepart::left_behind(&t.parts).is_empty(),
            "it is still being recorded"
        );
        going.push(&guitar);
        going.leave(); // (its thread ends and lets go of the file, as the system does for a killed app)
        let mut short = t.part(head(50.0));
        short.push(&guitar[..300]);
        short.leave();
        let end = Instant::now() + Duration::from_secs(20);
        let mut told = Vec::new();
        while told.is_empty() && Instant::now() < end {
            next.recover();
            std::thread::sleep(Duration::from_millis(50));
            assert!(next.wait(Duration::from_secs(20)));
            told = next.kept();
        }
        assert_eq!(told.len(), 1, "{told:?}");
        let name = told[0].to_string_lossy().into_owned();
        assert!(name.ends_with("Lead-1.0-9.0-part-20261223-120000.wav"), "{name}");
        assert_eq!(std::fs::metadata(&told[0]).unwrap().len(), 44 + 2 * 3000);
        while parts(&t) > 0 {
            assert!(Instant::now() < end, "left lying about");
            next.recover();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            next.wait(Duration::from_secs(20)) && next.kept().is_empty(),
            "told once"
        );
    }

    fn part_file(t: &Takes, name: &str, head: &str, samples: usize) -> PathBuf {
        std::fs::create_dir_all(&t.parts).unwrap();
        let path = t.parts.join(name);
        let mut bytes = head.as_bytes().to_vec();
        bytes.push(b'\n');
        bytes.resize(bytes.len() + 2 * samples, 40);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn recovered(t: &Takes) -> Vec<PathBuf> {
        t.bring_back();
        t.kept()
    }

    /// R4 L2, L3, L5: a damaged part file is tried once, then set aside with what's in it; a file far too big for a take
    /// isn't read at all. A very long name is only cut.
    #[test]
    fn a_damaged_part_file_is_tried_once_and_kept() {
        let ok = serde_json::to_value(head(1.0)).unwrap();
        let with = |k: &str, v: serde_json::Value| {
            let mut h = ok.clone();
            h[k] = v;
            h.to_string()
        };
        let bad = [
            ("garbage", "not a head".to_string()),
            ("rate", with("rate", 0.into())),
            ("times", with("from", 1e300.into())),
            ("stamp", with("stamp", "9".repeat(300).into())),
        ];
        for (name, head) in bad {
            let dir = tempfile::tempdir().unwrap();
            let t = takes(dir.path());
            let path = part_file(&t, "x.part", &head, 3000);
            let was = std::fs::read(&path).unwrap();
            assert!(recovered(&t).is_empty(), "{name}");
            assert!(!path.exists(), "{name}: tried again at each start");
            assert_eq!(std::fs::read(t.parts.join("x.part-kept")).unwrap(), was, "{name}");
            assert!(crate::takepart::left_behind(&t.parts).is_empty(), "{name}");
        }
        let dir = tempfile::tempdir().unwrap();
        let t = takes(dir.path());
        part_file(
            &t,
            "long.part",
            &with("title", "A long name ".repeat(40).into()),
            3000,
        );
        assert_eq!(recovered(&t).len(), 1);
        let big = part_file(&t, "big.part", &ok.to_string(), 3000);
        let f = std::fs::File::options().write(true).open(&big).unwrap();
        f.set_len(513 * 1024 * 1024).unwrap();
        drop(f);
        assert!(recovered(&t).is_empty() && !big.exists());
        assert!(t.parts.join("big.part-kept").is_file());
    }

    /// R4 L3: a take brought back pushes none of the older ones out.
    #[test]
    fn a_take_brought_back_costs_no_other() {
        let dir = tempfile::tempdir().unwrap();
        let t = takes(dir.path());
        for k in 0..qrs_analysis::take::KEEP_PER_STRETCH {
            save_take(&t.root, &input(), None, &format!("{PART}20261201-1200{k:02}")).unwrap();
        }
        let song = t.root.join("A - B");
        let count = || std::fs::read_dir(&song).unwrap().count();
        let was = count();
        part_file(&t, "x.part", &serde_json::to_string(&head(1.0)).unwrap(), 3000);
        assert_eq!(recovered(&t).len(), 1);
        assert_eq!(count(), was + 2);
    }

    /// A take that is written leaves nothing behind; one that can't be is tried again by the next start.
    #[test]
    fn the_file_of_a_take_goes_with_the_take() {
        let dir = tempfile::tempdir().unwrap();
        let t = takes(dir.path());
        let mut p = t.part(head(1.0));
        p.push(&[0.1; 4000]);
        t.save(input(), None, false, Some(p));
        assert!(t.wait(Duration::from_secs(20)));
        assert_eq!((t.kept().len(), parts(&t)), (1, 0));

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("takes"), b"in the way").unwrap();
        let t = takes(dir.path());
        let mut p = t.part(head(1.0));
        p.push(&[0.1; 4000]);
        t.save(input(), None, false, Some(p));
        assert!(t.wait(Duration::from_secs(20)));
        // (its own thread makes the file: on a busy PC that can be after the failed save)
        let end = Instant::now() + Duration::from_secs(20);
        while parts(&t) == 0 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(parts(&t), 1);
    }
}
