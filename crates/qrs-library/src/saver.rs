//! Saving off the caller's thread (P61.28, D971; new in quickRS). One writer thread takes the app's saves: a newer
//! save of a file replaces a waiting one, files are written in the order they were last saved, at most one round of
//! writes each `GAP`, and each through `paths::write_atomic`'s temp, sync, rename. A save that fails is kept and
//! tried again until it lands or a newer one replaces it. `flush` waits for everything asked for so far.
//!
//! Off until the app calls `start` (the CLI and tests save where they're asked). `paths::read_json_file` and a
//! direct `paths::write_atomic` of a file wait for its queued save first (`settle`), so order per file holds.

use std::cell::Cell;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};

/// At least this long between two rounds of writes (a burst of saves makes a few writes; a lone one is at once).
const GAP: Duration = Duration::from_millis(250);
/// Waits before a failed save is tried again (the last one repeats).
const RETRY_S: [u64; 6] = [1, 2, 4, 8, 16, 30];
/// The longest a read or a direct write waits for a file's queued save (a drive that hangs).
const SETTLE: Duration = Duration::from_secs(5);

type Write = Box<dyn Fn(&Path, &[u8]) -> std::io::Result<()> + Send>;

enum Work {
    Bytes(PathBuf, Vec<u8>),
    Job(Box<dyn FnOnce() + Send>),
}

struct Item {
    work: Work,
    /// The number of the oldest request this one stands for (`flush` waits by it).
    since: u64,
}

impl Item {
    fn path(&self) -> Option<&Path> {
        match &self.work {
            Work::Bytes(p, _) => Some(p),
            Work::Job(_) => None,
        }
    }
}

struct Failed {
    path: PathBuf,
    data: Vec<u8>,
    since: u64,
    tries: usize,
    at: Instant,
    /// The last `hurry` it was tried for.
    seen: u64,
}

#[derive(Default)]
struct State {
    queue: VecDeque<Item>,
    /// The round being written, and the one out of it now.
    round: VecDeque<Item>,
    now: Option<(Option<PathBuf>, u64)>,
    failed: Vec<Failed>,
    next: u64,
    /// Goes up when someone wants the writes now; `served` is how far the writer has got.
    hurry: u64,
    served: u64,
}

impl State {
    /// Whether everything asked for up to `target` is written (or, failing, tried since `hurry`).
    fn done(&self, target: u64, hurry: u64) -> bool {
        self.queue.iter().chain(&self.round).all(|i| i.since > target)
            && self.now.as_ref().is_none_or(|n| n.1 > target)
            && self.failed.iter().all(|f| f.since > target || f.seen >= hurry)
    }

    fn has(&self, path: &Path) -> bool {
        self.queue
            .iter()
            .chain(&self.round)
            .any(|i| i.path() == Some(path))
            || self.now.as_ref().is_some_and(|n| n.0.as_deref() == Some(path))
    }
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    done: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The lock, given up on at `deadline` (never a deadlock in the panic hook).
    fn lock_by(&self, deadline: Instant) -> Option<MutexGuard<'_, State>> {
        loop {
            match self.state.try_lock() {
                Ok(g) => return Some(g),
                Err(TryLockError::Poisoned(e)) => return Some(e.into_inner()),
                Err(TryLockError::WouldBlock) if Instant::now() >= deadline => return None,
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(2)),
            }
        }
    }
}

/// A writer thread and its queue (the app has one; tests make their own).
pub struct Saver {
    shared: Arc<Shared>,
}

thread_local! {
    static WRITER: Cell<bool> = const { Cell::new(false) };
}

impl Saver {
    /// None when the thread couldn't be started (the caller then writes where it is).
    pub fn new(gap: Duration, write: Write) -> Option<Saver> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
            done: Condvar::new(),
        });
        let s = shared.clone();
        std::thread::Builder::new()
            .name("qrs-saver".into())
            .spawn(move || run(&s, gap, &write))
            .ok()?;
        Some(Saver { shared })
    }

    /// Write `data` to `path` soon, in place of any save of it still waiting.
    pub fn save(&self, path: &Path, data: Vec<u8>) {
        let mut st = self.shared.lock();
        st.next += 1;
        let mut since = st.next;
        if let Some(i) = st.queue.iter().position(|i| i.path() == Some(path))
            && let Some(old) = st.queue.remove(i)
        {
            since = since.min(old.since);
        }
        if let Some(i) = st.failed.iter().position(|f| f.path == path) {
            since = since.min(st.failed.remove(i).since);
        }
        st.queue.push_back(Item {
            work: Work::Bytes(path.to_path_buf(), data),
            since,
        });
        self.shared.wake.notify_all();
    }

    /// Run `job` on the writer thread, after what's waiting.
    pub fn job(&self, job: impl FnOnce() + Send + 'static) {
        let mut st = self.shared.lock();
        st.next += 1;
        let since = st.next;
        st.queue.push_back(Item {
            work: Work::Job(Box::new(job)),
            since,
        });
        self.shared.wake.notify_all();
    }

    /// Write what's waiting now, without waiting for it.
    pub fn hurry(&self) {
        self.shared.lock().hurry += 1;
        self.shared.wake.notify_all();
    }

    /// Write everything asked for so far (failed saves tried once more) and wait, at most `limit`. True when it's
    /// all on disk.
    pub fn flush(&self, limit: Duration) -> bool {
        if WRITER.get() {
            return false;
        }
        let deadline = Instant::now() + limit;
        let Some(mut st) = self.shared.lock_by(deadline) else {
            return false;
        };
        st.hurry += 1;
        let (target, hurry) = (st.next, st.hurry);
        self.shared.wake.notify_all();
        while !st.done(target, hurry) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            st = self
                .shared
                .done
                .wait_timeout(st, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        st.failed.iter().all(|f| f.since > target)
    }

    /// Wait for a queued save of `path` to have been tried (before it's read or written directly).
    pub fn settle(&self, path: &Path) {
        if WRITER.get() {
            return;
        }
        let deadline = Instant::now() + SETTLE;
        let mut st = self.shared.lock();
        if !st.has(path) {
            return;
        }
        st.hurry += 1;
        self.shared.wake.notify_all();
        while st.has(path) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            st = self
                .shared
                .done
                .wait_timeout(st, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// A newer copy of `path` was written directly: an older failed save of it mustn't go over it.
    pub fn superseded(&self, path: &Path) {
        if !WRITER.get() {
            self.shared.lock().failed.retain(|f| f.path != path);
        }
    }
}

fn run(s: &Shared, gap: Duration, write: &Write) {
    WRITER.set(true);
    let mut last: Option<Instant> = None;
    loop {
        // wait for a round to be due, and take it
        let (hurry, tries) = {
            let mut st = s.lock();
            loop {
                let now = Instant::now();
                let hurried = st.hurry > st.served;
                let retry = st.failed.iter().map(|f| f.at).min();
                let due = last.map_or(now, |l| l + gap);
                if hurried || retry.is_some_and(|r| r <= now) || (!st.queue.is_empty() && due <= now) {
                    break;
                }
                let next = (!st.queue.is_empty())
                    .then_some(due)
                    .into_iter()
                    .chain(retry)
                    .min();
                st = match next {
                    Some(t) => {
                        s.wake
                            .wait_timeout(st, t.saturating_duration_since(now))
                            .unwrap_or_else(|e| e.into_inner())
                            .0
                    }
                    None => s.wake.wait(st).unwrap_or_else(|e| e.into_inner()),
                };
            }
            let hurry = st.hurry;
            let hurried = hurry > st.served;
            st.served = hurry;
            let now = Instant::now();
            // (failed saves are older than anything queued: first)
            let (again, wait): (Vec<Failed>, Vec<Failed>) = std::mem::take(&mut st.failed)
                .into_iter()
                .partition(|f| hurried || f.at <= now);
            st.failed = wait;
            let mut round = std::mem::take(&mut st.queue);
            let mut tries = Vec::new();
            for f in again.into_iter().rev() {
                tries.push((f.path.clone(), f.tries));
                round.push_front(Item {
                    work: Work::Bytes(f.path, f.data),
                    since: f.since,
                });
            }
            st.round = round;
            drop(st);
            (hurry, tries)
        };
        last = Some(Instant::now());
        loop {
            let item = {
                let mut st = s.lock();
                let item = st.round.pop_front();
                st.now = item.as_ref().map(|i| (i.path().map(Path::to_path_buf), i.since));
                item
            };
            let Some(Item { work, since }) = item else {
                break;
            };
            match work {
                // (a panic in one mustn't stop the next or leave `flush` waiting)
                Work::Job(job) => {
                    let _ = catch_unwind(AssertUnwindSafe(job));
                }
                Work::Bytes(path, data) => {
                    let ok = catch_unwind(AssertUnwindSafe(|| write(&path, &data).is_ok())).unwrap_or(false);
                    let mut st = s.lock();
                    if ok {
                    } else if let Some(newer) = st.queue.iter_mut().find(|i| i.path() == Some(path.as_path()))
                    {
                        // (the newer one is what a `flush` waits for now)
                        newer.since = newer.since.min(since);
                    } else {
                        let n = tries.iter().find(|t| t.0 == path).map_or(0, |t| t.1 + 1);
                        let wait = Duration::from_secs(RETRY_S[n.min(RETRY_S.len() - 1)]);
                        st.failed.push(Failed {
                            path,
                            data,
                            since,
                            tries: n,
                            at: Instant::now() + wait,
                            seen: hurry,
                        });
                    }
                }
            }
            s.lock().now = None;
            s.done.notify_all();
        }
        s.done.notify_all();
    }
}

// -- the app's one --------------------------------------------------------------------------------------------------

static ASYNC: AtomicBool = AtomicBool::new(false);
static MAIN: OnceLock<Option<Saver>> = OnceLock::new();

fn main_saver() -> Option<&'static Saver> {
    MAIN.get_or_init(|| Saver::new(GAP, Box::new(crate::paths::write_now)))
        .as_ref()
}

/// The one already running (nothing is queued without it).
fn running() -> Option<&'static Saver> {
    MAIN.get().and_then(Option::as_ref)
}

/// From here on `save` queues (the app, once its window is opening).
pub fn start() {
    ASYNC.store(true, Ordering::SeqCst);
}

/// Save `data` as `path`: queued once `start` was called (a failure is then told by `paths::take_file_notes` and
/// tried again), else written here.
pub fn save(path: &Path, data: Vec<u8>) -> std::io::Result<()> {
    match ASYNC.load(Ordering::SeqCst).then(main_saver).flatten() {
        Some(s) => {
            s.save(path, data);
            Ok(())
        }
        None => crate::paths::write_atomic(path, &data),
    }
}

/// Run `job` on the writer thread (whether or not `start` was called); here when there's no thread.
pub fn job(job: impl FnOnce() + Send + 'static) {
    match main_saver() {
        Some(s) => s.job(job),
        None => job(),
    }
}

/// Write what's waiting now, without waiting for it.
pub fn hurry() {
    if let Some(s) = running() {
        s.hurry();
    }
}

/// Everything saved so far written, waiting at most `limit`; whether it all got there.
pub fn flush(limit: Duration) -> bool {
    running().is_none_or(|s| s.flush(limit))
}

/// Flush, and save directly from here on (the app is closing: a later save mustn't be left in the queue).
pub fn shutdown(limit: Duration) -> bool {
    ASYNC.store(false, Ordering::SeqCst);
    flush(limit)
}

pub(crate) fn settle(path: &Path) {
    if let Some(s) = running() {
        s.settle(path);
    }
}

pub(crate) fn superseded(path: &Path) {
    if let Some(s) = running() {
        s.superseded(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    const S: Duration = Duration::from_secs(10);

    fn counting(gap: Duration) -> (Saver, Arc<Mutex<Vec<(PathBuf, Vec<u8>)>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let l = log.clone();
        let w: Write = Box::new(move |p, d| {
            crate::paths::write_now(p, d)?;
            l.lock().unwrap().push((p.to_path_buf(), d.to_vec()));
            Ok(())
        });
        (Saver::new(gap, w).unwrap(), log)
    }

    #[test]
    fn a_burst_makes_a_handful_of_writes_and_the_last_wins() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.json");
        let (s, log) = counting(Duration::from_millis(250));
        let t = Instant::now();
        for i in 0..200 {
            s.save(&p, format!("{{\"n\": {i}}}").into_bytes());
            std::thread::sleep(Duration::from_millis(5));
        }
        let most = (t.elapsed().as_millis() / 250 + 2) as usize;
        assert!(s.flush(S));
        let n = log.lock().unwrap().len();
        assert!(n >= 1 && n <= most, "{n} writes, {most} at most");
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{\"n\": 199}");
    }

    #[test]
    fn a_save_then_an_exit_keeps_it_in_the_order_saved() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.json"), dir.path().join("b.json"));
        // (a long gap: only the flush gets the second round out)
        let (s, log) = counting(Duration::from_secs(60));
        s.save(&a, b"1".to_vec());
        assert!(s.flush(S));
        s.save(&a, b"2".to_vec());
        s.save(&b, b"3".to_vec());
        s.save(&a, b"4".to_vec());
        assert!(s.flush(S));
        let got: Vec<Vec<u8>> = log.lock().unwrap().iter().map(|x| x.1.clone()).collect();
        assert_eq!(got, [b"1".to_vec(), b"3".to_vec(), b"4".to_vec()]);
        assert_eq!(std::fs::read(&a).unwrap(), b"4");
    }

    #[test]
    fn a_failed_save_is_reported_kept_and_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        // the folder is a file: every write into it fails, as on a full or locked disk
        let blocked = dir.path().join("sub");
        std::fs::write(&blocked, "x").unwrap();
        let p = blocked.join("userdata.json");
        let (s, log) = counting(Duration::from_millis(10));
        s.save(&p, b"{}".to_vec());
        assert!(!s.flush(S), "not on disk");
        assert!(crate::paths::save_failing(&p));
        assert!(!s.flush(S), "tried again, still failing");
        std::fs::remove_file(&blocked).unwrap();
        assert!(s.flush(S));
        assert_eq!(std::fs::read(&p).unwrap(), b"{}");
        assert!(!crate::paths::save_failing(&p));
        assert_eq!(log.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_retry_never_goes_over_a_newer_copy() {
        let dir = tempfile::tempdir().unwrap();
        let fail = Arc::new(AtomicBool::new(true));
        let f = fail.clone();
        let s = Saver::new(
            Duration::from_millis(10),
            Box::new(move |p, d| {
                if f.load(Ordering::SeqCst) {
                    return Err(std::io::Error::other("locked"));
                }
                crate::paths::write_now(p, d)
            }),
        )
        .unwrap();
        let p = dir.path().join("c.json");
        s.save(&p, b"old".to_vec());
        assert!(!s.flush(S));
        s.settle(&p);
        std::fs::write(&p, "restored").unwrap();
        s.superseded(&p);
        fail.store(false, Ordering::SeqCst);
        assert!(s.flush(S));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "restored");
    }

    #[test]
    fn jobs_run_in_order_and_settle_waits_for_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.json");
        let (s, _) = counting(Duration::from_secs(60));
        let count = Arc::new(AtomicUsize::new(0));
        for want in 0..3 {
            let c = count.clone();
            s.job(move || assert_eq!(c.fetch_add(1, Ordering::SeqCst), want));
        }
        s.job(|| panic!("one bad job"));
        s.save(&p, b"5".to_vec());
        s.settle(&p);
        assert_eq!(std::fs::read(&p).unwrap(), b"5");
        assert_eq!(count.load(Ordering::SeqCst), 3);
    }

    /// Killed between the temp file's write and its rename: the old file is whole.
    #[test]
    fn a_crash_midway_leaves_the_old_file_whole() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("userdata.json");
        crate::paths::write_atomic(&p, "{\"a\": 1}").unwrap();
        std::fs::write(dir.path().join("userdata.json.999-0.tmp"), "{\"a\": ").unwrap();
        assert!(matches!(
            crate::paths::read_json_file(&p),
            crate::paths::JsonFile::Object(m) if m["a"] == 1
        ));
    }
}
