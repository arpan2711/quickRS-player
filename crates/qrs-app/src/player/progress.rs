//! Practice that counts (new in quickRS, P54.9, the teacher's review; D260-D261): the best run at every speed and
//! difficulty, and the speed ladder.
//!
//! - `progress.json` in the data folder (userdata.json keeps the Python app's shape and its high score, which only a
//!   run at 100% speed and difficulty makes). One entry per song and part ("<song id>|<part name>", as reviews.json),
//!   holding the best run at each speed and difficulty (whole percents): its accuracy, score, when, and how many
//!   whole runs were played at that setting. A run counts when it was played from the start to the end at one speed
//!   and difficulty, not note by note, with the guitar on.
//! - The ladder (RS's Riff Repeater; P54.13, D423): `NEED` loop passes in a row at `CLEAN` or better step the speed
//!   up by `STEP` below full speed, and at full speed raise the difficulty; two passes in a row under `ROUGH`, or
//!   three under `SHAKY`, step the speed back down, never below where the ladder started. Each loop keeps its own
//!   ladder while the song is open, in continuous mode too. One switch, "Step up after clean loops" (config
//!   `auto_level`, with `speed_ladder` kept the same).
//! - Writes go through the app's writer thread (`qrs_library::saver`, P61.28), in order (`record_later`, `store_levels_later`; round-3 E8, D619): a
//!   progress.json locked by OneDrive or an antivirus is retried for about 1.5 s before it's given up on, and that
//!   wait mustn't freeze the window at every stop. A part opened meanwhile takes its levels from
//!   the queue (`latest_levels`), with no wait.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Condvar, Mutex};
#[cfg(test)]
use std::time::Duration;

use serde_json::{Map, Value, json};

/// A loop pass this good is clean (`NEED` of them in a row step the ladder up).
pub const CLEAN: f64 = 0.9;
/// Two passes in a row under this step it back down.
pub const ROUGH: f64 = 0.6;
/// Three passes in a row under this step it back down (stuck at a speed, practising mistakes).
pub const SHAKY: f64 = 0.8;
/// Clean passes in a row before a step up (one can be luck).
pub const NEED: u32 = 2;
/// The ladder's step.
pub const STEP: f64 = 0.05;
/// Where a loop goes back to when its ladder adds notes at full speed: new notes are learnt below tempo, then the
/// ladder climbs again (P54.39b, D577). Also the speed below which dynamic difficulty's passes don't count (D576).
pub const LEVEL_SPEED: f64 = 0.85;

/// The best run at one speed and difficulty.
#[derive(Clone, Debug, PartialEq)]
pub struct Best {
    /// Percent of the song's speed.
    pub speed: u32,
    /// Percent difficulty.
    pub level: u32,
    pub acc: f64,
    pub score: i64,
    /// Seconds since 1970.
    pub at: f64,
    /// Whole runs played at this speed and difficulty.
    pub runs: u32,
}

/// A whole run as it's recorded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub speed: f64,
    pub level: f64,
    pub acc: f64,
    pub score: i64,
    pub at: f64,
}

/// What recording a run found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    pub speed: u32,
    pub level: u32,
    pub acc: f64,
    /// The best at this setting before the run (None: the first run at it).
    pub before: Option<f64>,
}

impl Outcome {
    /// A new best at its setting (the first run at a setting is one).
    pub fn new_best(&self) -> bool {
        self.before.is_none_or(|b| self.acc > b + 1e-9)
    }
}

fn pct(v: f64) -> u32 {
    (v * 100.0).round().clamp(0.0, 1000.0) as u32
}

fn to_json(b: &Best) -> Value {
    json!({"speed": b.speed, "level": b.level, "acc": (b.acc * 10000.0).round() / 10000.0, "score": b.score,
        "at": b.at.round(), "runs": b.runs})
}

fn from_json(v: &Value) -> Option<Best> {
    let n = |k: &str| v.get(k).and_then(Value::as_f64);
    Some(Best {
        speed: n("speed")? as u32,
        level: n("level")? as u32,
        acc: n("acc")?.clamp(0.0, 1.0),
        score: v.get("score").and_then(Value::as_i64).unwrap_or(0),
        at: n("at").unwrap_or(0.0),
        runs: n("runs").unwrap_or(1.0).max(1.0) as u32,
    })
}

fn read(path: &Path) -> Map<String, Value> {
    match qrs_library::paths::read_json_file(path) {
        qrs_library::paths::JsonFile::Object(m) => m,
        _ => Map::new(),
    }
}

/// Hardest and fastest first.
fn sort(v: &mut [Best]) {
    v.sort_by(|a, b| b.level.cmp(&a.level).then(b.speed.cmp(&a.speed)));
}

/// A song part's bests, hardest and fastest first (none when the file or the entry isn't there).
pub fn load(path: &Path, key: &str) -> Vec<Best> {
    let mut v: Vec<Best> = read(path)
        .get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(from_json).collect())
        .unwrap_or_default();
    sort(&mut v);
    v
}

/// Record a whole run: its setting's best kept (a better accuracy replaces it; ties keep the older), its runs
/// counted. Returns the part's bests after it and what the run did.
///
/// A progress.json that's there but can't be read (locked by OneDrive or an antivirus) is never saved over: an
/// error, and the run isn't kept (P54.13, D410; saving would keep only this song's bests).
pub fn record(path: &Path, key: &str, run: Run) -> std::io::Result<(Vec<Best>, Outcome)> {
    let mut all = match qrs_library::paths::read_json_file(path) {
        qrs_library::paths::JsonFile::Object(m) => m,
        qrs_library::paths::JsonFile::Unreadable(e) => {
            return Err(std::io::Error::other(format!(
                "progress.json couldn't be read ({e}), so it isn't saved over"
            )));
        }
        // (a broken file is kept as progress.json.bad by the read: starting afresh loses nothing)
        _ => Map::new(),
    };
    let mut v: Vec<Best> = all
        .get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(from_json).collect())
        .unwrap_or_default();
    let (speed, level) = (pct(run.speed), pct(run.level));
    let before = v
        .iter()
        .find(|b| b.speed == speed && b.level == level)
        .map(|b| b.acc);
    let out = Outcome {
        speed,
        level,
        acc: run.acc,
        before,
    };
    match v.iter_mut().find(|b| b.speed == speed && b.level == level) {
        Some(b) => {
            b.runs += 1;
            if out.new_best() {
                b.acc = run.acc;
                b.score = run.score;
                b.at = run.at;
            }
        }
        None => v.push(Best {
            speed,
            level,
            acc: run.acc,
            score: run.score,
            at: run.at,
            runs: 1,
        }),
    }
    sort(&mut v);
    all.insert(key.to_string(), Value::Array(v.iter().map(to_json).collect()));
    qrs_library::paths::write_atomic(
        path,
        &serde_json::to_string(&Value::Object(all)).unwrap_or_default(),
    )?;
    Ok((v, out))
}

/// A song's best whole run short of 100% speed and difficulty: its accuracy, speed % and level %.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slow {
    pub acc: f64,
    pub speed: u32,
    pub level: u32,
}

impl Slow {
    /// The run that got further: the higher level, then the better accuracy, then the faster.
    fn beats(&self, o: &Slow) -> bool {
        self.level
            .cmp(&o.level)
            .then(self.acc.total_cmp(&o.acc))
            .then(self.speed.cmp(&o.speed))
            .is_gt()
    }

    /// As the library's BEST column and Home say it: "88% at 75%" (a slow run of every note), "88% lvl 60%" (a
    /// run below the full level, P54.28).
    pub fn text(&self) -> String {
        let acc = (self.acc * 100.0).round() as i64;
        if self.level >= 100 {
            format!("{acc}% at {}%", self.speed)
        } else {
            format!("{acc}% lvl {}%", self.level)
        }
    }
}

/// Every song's best whole run short of full speed and full difficulty, by song id (`Slow::beats`: a run at the full
/// level before one below it, then the best accuracy, the faster of equals). Read again when the file changes
/// (checked at most once a second), for the library's BEST column and Home (P54.13, D429: those showed only the 100%
/// score, so 30 runs at 70% looked like a song never played; P54.28: runs below the full level count too, or a
/// player whose songs start part-way up would see a blank column again).
pub fn slow_bests(path: &Path) -> std::sync::Arc<std::collections::HashMap<String, Slow>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::{Instant, SystemTime};
    type Cache = (
        std::path::PathBuf,
        Option<SystemTime>,
        Instant,
        Arc<HashMap<String, Slow>>,
    );
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, _, at, m)) = c.as_ref()
        && p == path
        && at.elapsed().as_secs_f64() < 1.0
    {
        return m.clone();
    }
    let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    if let Some((p, mt, at, m)) = c.as_mut()
        && p == path
        && *mt == mtime
    {
        *at = Instant::now();
        return m.clone();
    }
    let mut map: HashMap<String, Slow> = HashMap::new();
    for (key, v) in read(path) {
        let id = key
            .rsplit_once('|')
            .map_or(key.as_str(), |(id, _)| id)
            .to_string();
        for b in v.as_array().into_iter().flatten().filter_map(from_json) {
            if b.level >= 100 && b.speed >= 100 {
                continue;
            }
            let s = Slow {
                acc: b.acc,
                speed: b.speed,
                level: b.level.min(100),
            };
            let e = map.entry(id.clone()).or_insert(s);
            if s.beats(e) {
                *e = s;
            }
        }
    }
    let m = Arc::new(map);
    *c = Some((path.to_path_buf(), mtime, Instant::now(), m.clone()));
    m
}

/// The best slow run of any of a song's ids (see `slow_bests`).
pub fn slow_best(path: &Path, ids: &[String]) -> Option<Slow> {
    let m = slow_bests(path);
    ids.iter()
        .filter_map(|id| m.get(id).copied())
        .reduce(|a, b| if b.beats(&a) { b } else { a })
}

/// A write for the worker.
enum Job {
    Record(
        PathBuf,
        String,
        Run,
        Sender<std::io::Result<(Vec<Best>, Outcome)>>,
    ),
    Levels(PathBuf, String, qrs_analysis::dyndiff::Saved, f64, f64),
    /// A loop's ladder speed: (path, key, range, (speed, from), at).
    Loop(PathBuf, String, (i64, i64), (f64, f64), f64),
    /// A loop's kept ladder, read in turn (`load_loop_later`).
    Kept(PathBuf, String, (i64, i64), Sender<Option<(f64, f64)>>),
    /// A practised spot (`keep_spot_later`).
    Spot(PathBuf, String, (i64, i64), Spot),
}

/// Writes queued and not yet done, and a wake for `flush`.
static PENDING: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

fn pending() -> std::sync::MutexGuard<'static, usize> {
    PENDING.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// Counts a job done when it goes, however it ends (a panic mustn't leave `flush` waiting).
struct Done;

impl Drop for Done {
    fn drop(&mut self) {
        *pending() -= 1;
        PENDING.1.notify_all();
    }
}

fn run_job(job: Job) {
    match job {
        Job::Record(path, key, run, reply) => {
            let _ = reply.send(record(&path, &key, run));
        }
        Job::Loop(path, key, range, speed_from, at) => {
            if let Err(e) = store_loop(&path, &key, range, speed_from, at) {
                crate::applog::write(&format!("progress: couldn't keep the loop's speed: {e}"));
            }
        }
        Job::Kept(path, key, range, reply) => {
            let _ = reply.send(load_loop(&path, &key, range));
        }
        Job::Spot(path, key, range, spot) => match store_spot(&path, &key, range, spot) {
            Ok(()) => {
                let mut q = queued_spots();
                let k = (path, key, range);
                if q.get(&k) == Some(&spot) {
                    q.remove(&k);
                }
            }
            Err(e) => crate::applog::write(&format!("progress: couldn't keep the practice: {e}")),
        },
        Job::Levels(path, key, saved, level, at) => match store_levels(&path, &key, &saved, level, at) {
            Ok(_) => {
                // (not when a later one is queued behind this)
                let mut q = queued();
                let k = (path, key);
                if q.get(&k).is_some_and(|(s, l)| *s == saved && *l == level) {
                    q.remove(&k);
                }
            }
            Err(e) => crate::applog::write(&format!("progress: couldn't keep the levels: {e}")),
        },
    }
}

/// On the app's writer thread (`qrs_library::saver`), in order with its other saves.
fn queue(job: Job) {
    *pending() += 1;
    let done = Done;
    qrs_library::saver::job(move || {
        let _done = done;
        run_job(job);
    });
}

/// `record` on the writer thread: the answer comes on the receiver.
pub fn record_later(path: &Path, key: &str, run: Run) -> Receiver<std::io::Result<(Vec<Best>, Outcome)>> {
    let (tx, rx) = channel();
    queue(Job::Record(path.to_path_buf(), key.to_string(), run, tx));
    rx
}

/// `store_levels` on the writer thread (a failure is logged).
pub fn store_levels_later(path: &Path, key: &str, saved: qrs_analysis::dyndiff::Saved, level: f64, at: f64) {
    queued().insert((path.to_path_buf(), key.to_string()), (saved.clone(), level));
    queue(Job::Levels(path.to_path_buf(), key.to_string(), saved, level, at));
}

/// Levels on their way to progress.json (a failed write stays here for the session).
type Queued = HashMap<(PathBuf, String), (qrs_analysis::dyndiff::Saved, f64)>;

fn queued() -> std::sync::MutexGuard<'static, Queued> {
    static Q: std::sync::LazyLock<Mutex<Queued>> = std::sync::LazyLock::new(Default::default);
    Q.lock().unwrap_or_else(|e| e.into_inner())
}

/// A part's kept levels as last said: those still being written, else the file's. No wait for the writer (round 2
/// L8: opening a part waited up to 2 s on the window's thread).
pub fn latest_levels(path: &Path, key: &str) -> Option<(qrs_analysis::dyndiff::Saved, f64)> {
    let waiting = queued().get(&(path.to_path_buf(), key.to_string())).cloned();
    waiting.or_else(|| load_levels(path, key))
}

/// `store_loop` on the writer thread (a failure is logged).
pub fn store_loop_later(path: &Path, key: &str, range: (i64, i64), speed_from: (f64, f64), at: f64) {
    queue(Job::Loop(
        path.to_path_buf(),
        key.to_string(),
        range,
        speed_from,
        at,
    ));
}

/// `load_loop` on the writer thread, after what's queued (a loop kept a moment ago is read back), so no frame waits
/// for a file held by another program.
pub fn load_loop_later(path: &Path, key: &str, range: (i64, i64)) -> Receiver<Option<(f64, f64)>> {
    let (tx, rx) = channel();
    queue(Job::Kept(path.to_path_buf(), key.to_string(), range, tx));
    qrs_library::saver::hurry();
    rx
}

/// A write that hasn't finished, for as long as this is kept (tests: what `flush` waits for).
#[cfg(test)]
pub(crate) fn hold_write() -> impl Drop {
    *pending() += 1;
    Done
}

/// Wait (at most `limit`) for the writes queued so far; whether they're all done.
#[cfg(test)]
pub fn flush(limit: Duration) -> bool {
    qrs_library::saver::hurry();
    let n = pending();
    let (n, _) = PENDING
        .1
        .wait_timeout_while(n, limit, |n| *n > 0)
        .unwrap_or_else(|e| e.into_inner());
    *n == 0
}

/// The key of the kept levels in progress.json (P54.28, D466): one object beside the song entries. A build from
/// before it skips it (it reads arrays under song keys) and writes it back untouched.
pub const DD_KEY: &str = "dd";
/// How many of the parts played last the starting level of a new song is the mean of.
pub const SKILL_PARTS: usize = 8;

/// A part's kept levels, phrase group by phrase group: (the levels, the song's level 0..1 when they were kept).
pub fn load_levels(path: &Path, key: &str) -> Option<(qrs_analysis::dyndiff::Saved, f64)> {
    let all = read(path);
    let e = all.get(DD_KEY)?.get(key)?;
    let ints = |k: &str| -> Option<Vec<i64>> { e.get(k)?.as_array()?.iter().map(Value::as_i64).collect() };
    let idx = |k: &str| -> Vec<usize> {
        ints(k)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| usize::try_from(v).ok())
            .collect()
    };
    Some((
        qrs_analysis::dyndiff::Saved {
            tops: ints("tops")?.into_iter().map(|v| v as i32).collect(),
            levels: ints("levels")?.into_iter().map(|v| v as i32).collect(),
            locked: idx("locked"),
            mastered: idx("mastered"),
        },
        e.get("level")
            .and_then(Value::as_f64)
            .unwrap_or(1.0)
            .clamp(0.0, 1.0),
    ))
}

/// Keep a part's levels (`level`: the song's level 0..1, `at`: seconds since 1970). As `record`: a progress.json
/// that's there but can't be read is never saved over.
pub fn store_levels(
    path: &Path,
    key: &str,
    saved: &qrs_analysis::dyndiff::Saved,
    level: f64,
    at: f64,
) -> std::io::Result<()> {
    let mut all = match qrs_library::paths::read_json_file(path) {
        qrs_library::paths::JsonFile::Object(m) => m,
        qrs_library::paths::JsonFile::Unreadable(e) => {
            return Err(std::io::Error::other(format!(
                "progress.json couldn't be read ({e}), so it isn't saved over"
            )));
        }
        _ => Map::new(),
    };
    let mut dd = match all.remove(DD_KEY) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    dd.insert(
        key.to_string(),
        json!({"tops": saved.tops, "levels": saved.levels, "locked": saved.locked, "mastered": saved.mastered,
            "level": (level * 1000.0).round() / 1000.0, "at": at.round()}),
    );
    all.insert(DD_KEY.to_string(), Value::Object(dd));
    qrs_library::paths::write_atomic(
        path,
        &serde_json::to_string(&Value::Object(all)).unwrap_or_default(),
    )
}

/// progress.json's key for each loop's last ladder speed (P54.39b, D584): {"<song id>|<part>": {"<a ms>-<b ms>":
/// {"speed", "from", "at"}}}. An object, so older builds (which read arrays under song keys) skip it and write it back.
pub const LOOPS_KEY: &str = "loops";

/// A loop's ladder as last left: (the speed it had got to, where it started), None when none is kept.
pub fn load_loop(path: &Path, key: &str, range: (i64, i64)) -> Option<(f64, f64)> {
    let all = read(path);
    let e = all
        .get(LOOPS_KEY)?
        .get(key)?
        .get(format!("{}-{}", range.0, range.1))?;
    let speed = e.get("speed")?.as_f64()?;
    let from = e.get("from").and_then(Value::as_f64).unwrap_or(speed);
    (0.25..=1.5)
        .contains(&speed)
        .then_some((speed, from.clamp(0.25, speed)))
}

/// Keep a loop's ladder speed (each step it takes; the file is never saved over when it can't be read, D410).
pub fn store_loop(
    path: &Path,
    key: &str,
    range: (i64, i64),
    (speed, from): (f64, f64),
    at: f64,
) -> std::io::Result<()> {
    let mut all = match qrs_library::paths::read_json_file(path) {
        qrs_library::paths::JsonFile::Object(m) => m,
        qrs_library::paths::JsonFile::Unreadable(e) => {
            return Err(std::io::Error::other(format!(
                "progress.json couldn't be read ({e}), so it isn't saved over"
            )));
        }
        _ => Map::new(),
    };
    let mut loops = match all.remove(LOOPS_KEY) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let mut song = match loops.remove(key) {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    let r = |v: f64| (v * 100.0).round() / 100.0;
    song.insert(
        format!("{}-{}", range.0, range.1),
        json!({"speed": r(speed), "from": r(from), "at": at.round()}),
    );
    loops.insert(key.to_string(), Value::Object(song));
    all.insert(LOOPS_KEY.to_string(), Value::Object(loops));
    qrs_library::paths::write_atomic(
        path,
        &serde_json::to_string(&Value::Object(all)).unwrap_or_default(),
    )
}

// -- practised spots (D1074) --------------------------------------------------------------------------------------

/// progress.json's key for what each practised loop has reached: {"<song id>|<part>": {"<a ms>-<b ms>": {"acc",
/// "acc_speed", "full", "best_at", "speed", "at"}}}. An object, as "loops" is: older builds write it back untouched,
/// and fields a newer one adds to a spot are kept.
pub const SPOTS_KEY: &str = "spots";
/// Spots kept per song part, and parts with spots kept at all (the ones practised longest ago go).
pub const SPOTS_PER_PART: usize = 48;
pub const SPOT_PARTS: usize = 400;

/// What one loop has reached.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// The best pass: its accuracy, the speed it was at, with every note showing, and when.
    pub acc: f64,
    pub acc_speed: f64,
    pub full: bool,
    pub best_at: f64,
    /// The speed it had got to, and when it was last practised.
    pub speed: f64,
    pub at: f64,
}

impl Spot {
    /// Played clean, at the song's speed, with every note.
    pub fn mastered(&self) -> bool {
        self.full && self.acc >= CLEAN - 1e-9 && self.acc_speed >= 1.0 - 1e-6
    }

    /// The order of "best": a clean pass over one that isn't, the faster of two clean ones, else the more accurate.
    fn rank(&self) -> (bool, f64, f64) {
        let clean = self.acc >= CLEAN - 1e-9;
        if clean {
            (true, self.acc_speed + f64::from(u8::from(self.full)), self.acc)
        } else {
            (false, self.acc, self.acc_speed)
        }
    }

    /// This after one more pass `p` (a spot of that pass alone): the best of both, the newer speed and time.
    pub fn after(self, p: Spot) -> Spot {
        let best = if p.rank() >= self.rank() { p } else { self };
        Spot {
            speed: p.speed,
            at: p.at,
            ..best
        }
    }

    /// The best pass in words: "100% at 90% speed, today" (`day`: when it was practised last).
    pub fn words(&self, day: &str) -> String {
        let pc = |v: f64| (v * 100.0).round() as i64;
        let speed = if self.acc_speed >= 1.0 - 1e-6 && self.acc_speed < 1.0 + 1e-6 {
            "full speed".to_string()
        } else {
            format!("{}% speed", pc(self.acc_speed))
        };
        format!("{} at {speed}, {day}", super::history::pct(self.acc))
    }
}

fn spot_from_json(v: &Value) -> Option<Spot> {
    let n = |k: &str| v.get(k).and_then(Value::as_f64);
    let speed = n("speed")?;
    let acc = n("acc")?.clamp(0.0, 1.0);
    let at = n("at").unwrap_or(0.0);
    (0.25..=1.5).contains(&speed).then_some(Spot {
        acc,
        acc_speed: n("acc_speed").unwrap_or(speed),
        full: v.get("full").and_then(Value::as_bool).unwrap_or(false),
        best_at: n("best_at").unwrap_or(at),
        speed,
        at,
    })
}

fn range_of(s: &str) -> Option<(i64, i64)> {
    let (a, b) = s.split_once('-')?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// Spots still on their way to the file.
type QueuedSpots = HashMap<(PathBuf, String, (i64, i64)), Spot>;

fn queued_spots() -> std::sync::MutexGuard<'static, QueuedSpots> {
    static Q: std::sync::LazyLock<Mutex<QueuedSpots>> = std::sync::LazyLock::new(Default::default);
    Q.lock().unwrap_or_else(|e| e.into_inner())
}

static SPOT_STAMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Goes up with every spot kept this session (views cache against it).
pub fn spots_stamp() -> u64 {
    SPOT_STAMP.load(std::sync::atomic::Ordering::Relaxed)
}

/// A song part's practised loops, by their ends in ms (none when nothing is kept).
pub fn load_spots(path: &Path, key: &str) -> HashMap<(i64, i64), Spot> {
    let all = read(path);
    let mut out: HashMap<(i64, i64), Spot> = all
        .get(SPOTS_KEY)
        .and_then(|s| s.get(key))
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| Some((range_of(k)?, spot_from_json(v)?)))
                .collect()
        })
        .unwrap_or_default();
    for ((p, k, range), spot) in queued_spots().iter() {
        if p == path && k == key {
            out.insert(*range, *spot);
        }
    }
    out
}

/// Keep a spot (the whole of it, as `Spot::after` made it). As the other writes: a progress.json that can't be read
/// is never saved over (D410), and neither is a "spots" shaped as this build doesn't know.
pub fn store_spot(path: &Path, key: &str, range: (i64, i64), s: Spot) -> std::io::Result<()> {
    let mut all = match qrs_library::paths::read_json_file(path) {
        qrs_library::paths::JsonFile::Object(m) => m,
        qrs_library::paths::JsonFile::Unreadable(e) => {
            return Err(std::io::Error::other(format!(
                "progress.json couldn't be read ({e}), so it isn't saved over"
            )));
        }
        _ => Map::new(),
    };
    let newer = || std::io::Error::other("progress.json's spots are from a newer quickRS: left as they are");
    let mut spots = match all.remove(SPOTS_KEY) {
        None => Map::new(),
        Some(Value::Object(m)) => m,
        Some(_) => return Err(newer()),
    };
    let mut part = match spots.remove(key) {
        None => Map::new(),
        Some(Value::Object(m)) => m,
        Some(_) => return Err(newer()),
    };
    let name = format!("{}-{}", range.0, range.1);
    let mut e = match part.remove(&name) {
        None => Map::new(),
        Some(Value::Object(m)) => m,
        Some(_) => return Err(newer()),
    };
    let r = |v: f64| (v * 10000.0).round() / 10000.0;
    for (k, v) in [
        ("acc", json!(r(s.acc))),
        ("acc_speed", json!(r(s.acc_speed))),
        ("full", json!(s.full)),
        ("best_at", json!(s.best_at.round())),
        ("speed", json!(r(s.speed))),
        ("at", json!(s.at.round())),
    ] {
        e.insert(k.to_string(), v);
    }
    part.insert(name, Value::Object(e));
    let at = |v: &Value| v.get("at").and_then(Value::as_f64).unwrap_or(0.0);
    oldest_out(&mut part, SPOTS_PER_PART, at);
    spots.insert(key.to_string(), Value::Object(part));
    oldest_out(&mut spots, SPOT_PARTS, |part| {
        part.as_object()
            .map_or(0.0, |m| m.values().map(at).fold(0.0, f64::max))
    });
    all.insert(SPOTS_KEY.to_string(), Value::Object(spots));
    qrs_library::paths::write_atomic(
        path,
        &serde_json::to_string(&Value::Object(all)).unwrap_or_default(),
    )
}

/// Keep `max` entries of `m`, the ones practised last.
fn oldest_out(m: &mut Map<String, Value>, max: usize, at: impl Fn(&Value) -> f64) {
    if m.len() <= max {
        return;
    }
    let mut order: Vec<(f64, String)> = m.iter().map(|(k, v)| (at(v), k.clone())).collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, k) in order.drain(max..) {
        m.remove(&k);
    }
}

/// `store_spot` on the writer thread; read back at once through `load_spots`.
pub fn keep_spot_later(path: &Path, key: &str, range: (i64, i64), spot: Spot) {
    queued_spots().insert((path.to_path_buf(), key.to_string(), range), spot);
    SPOT_STAMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    queue(Job::Spot(path.to_path_buf(), key.to_string(), range, spot));
}

/// Where the player has got to in other songs: the mean level of the `SKILL_PARTS` parts played last (not `but`),
/// None with none kept. A new song starts there (D462).
pub fn skill(path: &Path, but: &str) -> Option<f64> {
    let all = read(path);
    let mut v: Vec<(f64, f64)> = all
        .get(DD_KEY)?
        .as_object()?
        .iter()
        .filter(|(k, _)| k.as_str() != but)
        .filter_map(|(_, e)| Some((e.get("at")?.as_f64()?, e.get("level")?.as_f64()?)))
        .collect();
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    v.truncate(SKILL_PARTS);
    Some((v.iter().map(|x| x.1).sum::<f64>() / v.len() as f64).clamp(0.0, 1.0))
}

/// The level a run with levels per phrase is kept at (D467): its level rounded down to a tenth, and 100% only
/// when every phrase was at its top (`full`). A run averaging 68% is a 60% run: never credited above what was
/// played.
pub fn run_level(level: f64, full: bool) -> f64 {
    if full {
        1.0
    } else {
        ((level.clamp(0.0, 1.0) * 10.0 + 1e-9).floor() / 10.0).min(0.9)
    }
}

/// A setting in words: "75% speed", "80% difficulty", "75% speed, 80% difficulty" ("full speed" at 100% of both).
pub fn setting(speed: u32, level: u32) -> String {
    match (speed, level) {
        (100, 100) => "full speed".to_string(),
        (100, lv) => format!("{lv}% difficulty"),
        (sp, 100) => format!("{sp}% speed"),
        (sp, lv) => format!("{sp}% speed, {lv}% difficulty"),
    }
}

/// The results card's line on the other speeds at a difficulty: "60% 72%  ·  90% 81%" (slowest first, the speed
/// `but` left out), or "" when there are none.
pub fn other_speeds(bests: &[Best], level: u32, but: u32) -> String {
    let mut v: Vec<&Best> = bests
        .iter()
        .filter(|b| b.level == level && b.speed != but)
        .collect();
    v.sort_by_key(|b| b.speed);
    v.iter()
        .map(|b| format!("{}% {}%", b.speed, (b.acc * 100.0).round() as i64))
        .collect::<Vec<_>>()
        .join("  ·  ")
}

/// The player's practice state: the bests as last read or written, the last run's outcome, the ladder, the click.
pub struct Practice {
    pub path: std::path::PathBuf,
    pub bests: Vec<Best>,
    /// Whose bests `bests` are (the key they were read for).
    pub bests_for: String,
    /// The last whole run's (None: the run ended wasn't whole, or nothing was played).
    pub outcome: Option<Outcome>,
    /// Config `speed_ladder`.
    pub ladder_on: bool,
    /// Each loop's ladder (its ends in ms) while the song is open: back on a loop, it carries on.
    pub ladders: std::collections::HashMap<(i64, i64), Ladder>,
    /// Config `song_click`: the click on the song's beats.
    pub click_on: bool,
    /// A whole run being recorded on the writer thread (round-3 E8): its key and the answer to come.
    pub recording: Option<(String, Receiver<std::io::Result<(Vec<Best>, Outcome)>>)>,
    /// What the engine has as the click (a hash of the beats, the offset and on/off it was made for).
    pub click_sent: Option<(u64, i64, bool)>,
    /// (chart id, a hash of its beats): a new chart with the same beats (a difficulty step) sends no new click
    /// (round-3 E4).
    pub click_beats: (u64, u64),
}

impl Practice {
    pub fn new(data: &Path, config: &qrs_library::Config) -> Practice {
        Practice {
            path: data.join("progress.json"),
            bests: Vec::new(),
            bests_for: String::new(),
            outcome: None,
            ladder_on: super::dd::auto_on(config),
            ladders: Default::default(),
            click_on: config.bool("song_click", false),
            recording: None,
            click_sent: None,
            click_beats: (0, 0),
        }
    }

    /// A song part's bests (read once per part).
    pub fn bests(&mut self, key: &str) -> &[Best] {
        if self.bests_for != key {
            self.bests = load(&self.path, key);
            self.bests_for = key.to_string();
        }
        &self.bests
    }
}

impl super::PlayerView {
    /// The click follows its switch, the chart's beats (another part) and the sync offset (P54.9): the chart's
    /// beats in song seconds, a bar's first accented. Keyed on the beats, not the chart: a difficulty step builds a
    /// new chart with the same beats, and the click isn't made again for it (round-3 E4).
    pub(super) fn sync_click(&mut self) {
        let Some(e) = self.engine().cloned() else {
            return;
        };
        if self.practice.click_beats.0 != self.chart.id {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for b in &self.chart.beats {
                (b.time.to_bits(), b.is_downbeat()).hash(&mut h);
            }
            self.practice.click_beats = (self.chart.id, h.finish());
        }
        let want = (
            self.practice.click_beats.1,
            (self.offset * 1000.0).round() as i64,
            self.practice.click_on,
        );
        if self.practice.click_sent == Some(want) {
            return;
        }
        let beats = self.practice.click_on.then(|| {
            self.chart
                .beats
                .iter()
                .map(|b| (b.time + self.offset, b.is_downbeat()))
                .collect()
        });
        // (marked sent only once it got there: a full queue is tried again next frame, P54.13)
        if e.set_song_click(beats) {
            self.practice.click_sent = Some(want);
        }
    }
}

/// What the ladder does after a loop pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Up to this speed.
    Up(f64),
    /// Back down to this speed (rough passes).
    Down(f64),
    /// Clean enough at full speed: the difficulty may go up (and the speed back to `LEVEL_SPEED`).
    Level,
    /// Rough passes after a level step: take that step back first (fewer notes), the speed after.
    Unlevel,
    Stay,
}

/// A loop's ladder: where it started (it never steps below that), the clean, rough and shaky passes in a row, and
/// the level steps it made that rough passes would take back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ladder {
    pub from: Option<f64>,
    pub clean: u32,
    pub rough: u32,
    pub shaky: u32,
    pub levels: u32,
}

impl Ladder {
    /// The step after a pass at `acc` with the song at `speed`.
    pub fn pass(&mut self, speed: f64, acc: f64) -> Step {
        // (on the speed keys' 5% grid, as whole percents: 0.65 + 0.05 is 0.7, not 0.7000000000000001)
        let snap = |v: f64| ((v / STEP).round() * STEP * 100.0).round() / 100.0;
        self.from.get_or_insert(speed);
        if acc >= CLEAN {
            self.rough = 0;
            self.shaky = 0;
            self.clean += 1;
            if self.clean < NEED {
                return Step::Stay;
            }
            self.clean = 0;
            if speed < 1.0 - 1e-6 {
                return Step::Up(snap(speed + STEP).min(1.0));
            }
            return Step::Level;
        }
        self.clean = 0;
        if acc < SHAKY {
            self.shaky += 1;
        } else {
            self.shaky = 0;
        }
        if acc < ROUGH {
            self.rough += 1;
        } else {
            self.rough = 0;
        }
        if self.rough >= 2 || self.shaky >= 3 {
            self.rough = 0;
            self.shaky = 0;
            // (the notes it added go first: the speed only after)
            if self.levels > 0 {
                self.levels -= 1;
                return Step::Unlevel;
            }
            if let Some(from) = self.from
                && speed > from + 1e-6
            {
                return Step::Down(snap(speed - STEP).max(from));
            }
        }
        Step::Stay
    }

    /// The player raised the loop's phrases on a `Step::Level` and set the speed back to `LEVEL_SPEED`: the ladder
    /// remembers the step (rough passes take it back) and may climb from there.
    pub fn leveled(&mut self) {
        self.levels += 1;
        self.from = Some(self.from.map_or(LEVEL_SPEED, |f| f.min(LEVEL_SPEED)));
    }

    /// The ladder's state in words for the loop's readout: "1 of 2 clean" (empty with none yet).
    pub fn state(&self) -> String {
        if self.clean == 0 {
            String::new()
        } else {
            format!("{} of {NEED} clean", self.clean)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(speed: f64, level: f64, acc: f64) -> Run {
        Run {
            speed,
            level,
            acc,
            score: (acc * 1000.0) as i64,
            at: 1.0,
        }
    }

    /// P54.39b (D584): a loop's ladder speed is kept per song part and loop, beside the bests and the levels, and
    /// none of them loses the others.
    #[test]
    fn a_loops_ladder_speed_is_kept_beside_the_bests_and_levels() {
        let dir = std::env::temp_dir().join(format!("qrs-progress-loops-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("progress.json");
        assert_eq!(load_loop(&path, "s|Lead", (1000, 5000)), None);
        record(&path, "s|Lead", run(1.0, 1.0, 0.9)).unwrap();
        store_loop(&path, "s|Lead", (1000, 5000), (0.85, 0.7), 5.0).unwrap();
        store_loop(&path, "s|Lead", (6000, 9000), (0.7, 0.7), 5.0).unwrap();
        store_loop(&path, "t|Bass", (1000, 5000), (0.6, 0.5), 5.0).unwrap();
        assert_eq!(load_loop(&path, "s|Lead", (1000, 5000)), Some((0.85, 0.7)));
        assert_eq!(load_loop(&path, "s|Lead", (6000, 9000)), Some((0.7, 0.7)));
        assert_eq!(load_loop(&path, "t|Bass", (1000, 5000)), Some((0.6, 0.5)));
        assert_eq!(load_loop(&path, "s|Lead", (1000, 5001)), None);
        // (and through the writer thread, as the player keeps it)
        store_loop_later(&path, "s|Lead", (2000, 3000), (0.75, 0.6), 5.0);
        assert!(flush(Duration::from_secs(10)));
        assert_eq!(load_loop(&path, "s|Lead", (2000, 3000)), Some((0.75, 0.6)));
        assert_eq!(load(&path, "s|Lead").len(), 1, "the bests stay");
        // a step later replaces the loop's entry
        store_loop(&path, "s|Lead", (1000, 5000), (0.9, 0.7), 6.0).unwrap();
        assert_eq!(load_loop(&path, "s|Lead", (1000, 5000)), Some((0.9, 0.7)));
        // older builds read song keys as arrays: the loops key is an object they skip
        assert!(read(&path)[LOOPS_KEY].is_object());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P54.28 (D466): the levels live beside the bests under one key older builds skip; recording a run keeps them,
    /// keeping levels keeps the runs.
    /// Round-3 E8: the writes go to the worker in order and return at once, also while progress.json is locked (it
    /// retries there); `flush` waits for them.
    #[test]
    fn writes_leave_the_frame_and_flush_waits_for_them() {
        use qrs_analysis::dyndiff::Saved;
        let dir = std::env::temp_dir().join(format!("qrs-progress-later-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("progress.json");
        std::fs::write(&path, "{}").unwrap();
        let saved = Saved {
            tops: vec![0, 10],
            levels: vec![0, 4],
            locked: vec![],
            mastered: vec![],
        };
        #[cfg(windows)]
        let lock = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&path)
                .unwrap()
        };
        let t0 = std::time::Instant::now();
        let rx = record_later(&path, "s|Lead", run(1.0, 1.0, 0.9));
        store_levels_later(&path, "s|Lead", saved.clone(), 0.4, 1.0);
        assert!(t0.elapsed() < Duration::from_millis(200), "{:?}", t0.elapsed());
        #[cfg(windows)]
        {
            std::thread::sleep(Duration::from_millis(150));
            drop(lock);
        }
        assert!(flush(Duration::from_secs(10)));
        let (bests, out) = rx.recv().unwrap().unwrap();
        assert_eq!(bests.len(), 1);
        assert!(out.new_best());
        assert_eq!(load_levels(&path, "s|Lead"), Some((saved, 0.4)));
        assert_eq!(
            load(&path, "s|Lead").len(),
            1,
            "the run, then the levels beside it"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn levels_are_kept_beside_the_bests_and_neither_loses_the_other() {
        use qrs_analysis::dyndiff::Saved;
        let dir = std::env::temp_dir().join(format!("qrs-progress-dd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("progress.json");
        assert_eq!(load_levels(&path, "s|Lead"), None);
        assert_eq!(skill(&path, ""), None);
        record(&path, "s|Lead", run(0.75, 0.6, 0.8)).unwrap();
        let saved = Saved {
            tops: vec![0, 10, 20],
            levels: vec![0, 7, 12],
            locked: vec![2],
            mastered: vec![],
        };
        store_levels(&path, "s|Lead", &saved, 0.62, 100.0).unwrap();
        store_levels(&path, "t|Bass", &saved, 0.4, 200.0).unwrap();
        assert_eq!(load_levels(&path, "s|Lead"), Some((saved.clone(), 0.62)));
        // the bests are still there, and a run recorded after keeps the levels
        assert_eq!(load(&path, "s|Lead").len(), 1);
        record(&path, "s|Lead", run(1.0, 1.0, 0.9)).unwrap();
        assert_eq!(load_levels(&path, "t|Bass").map(|x| x.1), Some(0.4));
        assert_eq!(load(&path, "s|Lead").len(), 2);
        // the "dd" object is no song: the slow bests and a part's bests skip it
        assert!(load(&path, DD_KEY).is_empty());
        assert!(!slow_bests(&path).contains_key(DD_KEY));
        // the skill is the mean of the other parts' levels
        assert_eq!(skill(&path, "s|Lead"), Some(0.4));
        assert!((skill(&path, "x|Lead").unwrap() - 0.51).abs() < 1e-9);
        // a broken entry reads as none
        std::fs::write(
            &path,
            r#"{"dd": {"s|Lead": {"tops": [1, "x"], "levels": [1, 1]}}}"#,
        )
        .unwrap();
        assert_eq!(load_levels(&path, "s|Lead"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_run_with_levels_per_phrase_is_kept_at_the_tenth_below() {
        assert_eq!(run_level(0.68, false), 0.6);
        assert_eq!(run_level(0.7, false), 0.7);
        assert_eq!(
            run_level(0.999, false),
            0.9,
            "not every phrase at its top: not a 100% run"
        );
        assert_eq!(run_level(1.0, false), 0.9);
        assert_eq!(run_level(1.0, true), 1.0);
        assert_eq!(run_level(0.04, false), 0.0);
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_progress_file_is_never_saved_over() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("qrs-progress-lock-{}", std::process::id()));
        let path = dir.join("progress.json");
        let _ = std::fs::create_dir_all(&dir);
        record(&path, "other|Lead", run(1.0, 1.0, 0.9)).unwrap();
        let before = std::fs::read(&path).unwrap();
        // held with no sharing, the way a sync tool or antivirus holds it for a moment
        let hold = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(record(&path, "s|Lead", run(0.75, 1.0, 0.7)).is_err());
        drop(hold);
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "the other song's best is still there"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_speed_and_difficulty_keeps_its_best() {
        let dir = std::env::temp_dir().join(format!("qrs-progress-{}", std::process::id()));
        let path = dir.join("progress.json");
        let _ = std::fs::remove_file(&path);
        let (_, o) = record(&path, "s|Lead", run(0.75, 1.0, 0.7)).unwrap();
        assert!(o.new_best() && o.before.is_none());
        let (_, o) = record(&path, "s|Lead", run(0.75, 1.0, 0.65)).unwrap();
        assert_eq!(o.before, Some(0.7));
        assert!(!o.new_best());
        let (_, o) = record(&path, "s|Lead", run(0.75, 1.0, 0.88)).unwrap();
        assert!(o.new_best());
        record(&path, "s|Lead", run(1.0, 1.0, 0.5)).unwrap();
        let (v, o) = record(&path, "s|Lead", run(0.6, 0.8, 0.9)).unwrap();
        assert_eq!((o.speed, o.level), (60, 80));
        record(&path, "other|Bass", run(0.5, 1.0, 0.4)).unwrap();
        // hardest and fastest first
        let order: Vec<(u32, u32)> = v.iter().map(|b| (b.level, b.speed)).collect();
        assert_eq!(order, vec![(100, 100), (100, 75), (80, 60)]);
        let back = load(&path, "s|Lead");
        assert_eq!(back, v);
        let b75 = back.iter().find(|b| b.speed == 75).unwrap();
        assert_eq!((b75.acc, b75.runs, b75.score), (0.88, 3, 880));
        assert_eq!(load(&path, "other|Bass").len(), 1);
        assert!(load(&path, "nothing").is_empty());
        assert_eq!(other_speeds(&back, 100, 75), "100% 50%");
        assert_eq!(setting(75, 100), "75% speed");
        assert_eq!(setting(100, 80), "80% difficulty");
        assert_eq!(setting(60, 80), "60% speed, 80% difficulty");
        // the library's slow bests, by song id: the best at full difficulty below full speed before a run below
        // the full level (the 90% at 60% speed, 80% difficulty)
        let slow = |acc, speed, level| Some(Slow { acc, speed, level });
        assert_eq!(slow_best(&path, &["s".into()]), slow(0.88, 75, 100));
        assert_eq!(slow_best(&path, &["s".into()]).unwrap().text(), "88% at 75%");
        assert_eq!(slow_best(&path, &["other".into()]), slow(0.4, 50, 100));
        assert_eq!(slow_best(&path, &["nothing".into()]), None);
        // a song only ever played below the full level (P54.28): its highest level, the best run there
        record(&path, "dd|Lead", run(1.0, 0.5, 0.95)).unwrap();
        record(&path, "dd|Lead", run(1.0, 0.6, 0.7)).unwrap();
        record(&path, "dd|Lead", run(0.8, 0.6, 0.82)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100)); // (the cache looks at the file once a second)
        assert_eq!(slow_best(&path, &["dd".into()]), slow(0.82, 80, 60));
        assert_eq!(slow_best(&path, &["dd".into()]).unwrap().text(), "82% lvl 60%");
        assert_eq!(slow_best(&path, &["dd".into(), "s".into()]), slow(0.88, 75, 100));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_level_step_goes_back_to_85_and_rough_passes_undo_it_first() {
        // (P54.39b, D577: new notes are learnt below tempo)
        let mut l = Ladder::default();
        assert_eq!(l.pass(1.0, 0.95), Step::Stay);
        assert_eq!(l.pass(1.0, 0.95), Step::Level);
        l.leveled();
        assert_eq!(l.from, Some(LEVEL_SPEED), "it may climb from 85% again");
        assert_eq!(l.pass(0.85, 0.95), Step::Stay);
        assert_eq!(l.pass(0.85, 0.95), Step::Up(0.9));
        // two rough passes: the level step goes back before any speed
        assert_eq!(l.pass(0.9, 0.4), Step::Stay);
        assert_eq!(l.pass(0.9, 0.4), Step::Unlevel);
        assert_eq!(l.levels, 0);
        assert_eq!(l.pass(0.9, 0.4), Step::Stay);
        assert_eq!(l.pass(0.9, 0.4), Step::Down(0.85));
    }

    #[test]
    fn the_ladder_climbs_on_two_clean_passes_and_backs_off_only_its_own_steps() {
        let mut l = Ladder::default();
        assert_eq!(l.pass(0.6, 0.95), Step::Stay);
        assert_eq!(l.state(), "1 of 2 clean");
        assert_eq!(l.pass(0.6, 0.95), Step::Up(0.65));
        assert_eq!(l.state(), "");
        assert_eq!(l.pass(0.65, 0.92), Step::Stay);
        assert_eq!(l.pass(0.65, 0.92), Step::Up(0.7));
        // a pass that isn't clean breaks the run
        assert_eq!(l.pass(0.7, 0.95), Step::Stay);
        assert_eq!(l.pass(0.7, 0.85), Step::Stay);
        assert_eq!(l.pass(0.7, 0.95), Step::Stay);
        // two rough passes step back
        assert_eq!(l.pass(0.7, 0.4), Step::Stay);
        assert_eq!(l.pass(0.7, 0.5), Step::Down(0.65));
        // three shaky ones too (stuck at 65-85%)
        assert_eq!(l.pass(0.65, 0.7), Step::Stay);
        assert_eq!(l.pass(0.65, 0.75), Step::Stay);
        assert_eq!(l.pass(0.65, 0.7), Step::Down(0.6));
        // never below where it started
        assert_eq!(l.pass(0.6, 0.1), Step::Stay);
        assert_eq!(l.pass(0.6, 0.1), Step::Stay);
        // at full speed, two clean passes level up; a speed between steps snaps onto the grid
        let mut f = Ladder::default();
        assert_eq!(f.pass(1.0, 1.0), Step::Stay);
        assert_eq!(f.pass(1.0, 1.0), Step::Level);
        let mut g = Ladder::default();
        g.pass(0.72, 0.95);
        assert_eq!(g.pass(0.72, 0.95), Step::Up(0.75));
        // a fresh ladder has nothing of its own to give back
        let mut h = Ladder::default();
        h.pass(0.8, 0.1);
        assert_eq!(h.pass(0.8, 0.1), Step::Stay);
    }
    /// D1074: spots are added to progress.json without touching the rest; an old file has none; what a newer
    /// quickRS wrote is kept; and the file stays bounded.
    #[test]
    fn spots_are_kept_without_harming_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("progress.json");
        let spot = |at: f64| Spot {
            acc: 0.97,
            acc_speed: 0.9,
            full: true,
            best_at: at,
            speed: 0.95,
            at,
        };
        std::fs::write(
            &path,
            r#"{"s|Lead": [{"speed":90,"level":100,"acc":0.5}], "newer": 7}"#,
        )
        .unwrap();
        assert!(load_spots(&path, "s|Lead").is_empty(), "an old file");
        store_spot(&path, "s|Lead", (1000, 2000), spot(5.0)).unwrap();
        assert_eq!(load_spots(&path, "s|Lead")[&(1000, 2000)], spot(5.0));
        let v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(v["newer"], 7);
        assert_eq!(load(&path, "s|Lead").len(), 1);
        // a newer quickRS's extra field on a spot stays
        std::fs::write(
            &path,
            r#"{"spots": {"s|Lead": {"1000-2000": {"speed":0.8,"acc":0.5,"tries":3}}}}"#,
        )
        .unwrap();
        store_spot(&path, "s|Lead", (1000, 2000), spot(6.0)).unwrap();
        let v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(v["spots"]["s|Lead"]["1000-2000"]["tries"], 3);
        // a shape this build doesn't know is left as it is
        let newer = r#"{"spots": [1, 2]}"#;
        std::fs::write(&path, newer).unwrap();
        assert!(store_spot(&path, "s|Lead", (1000, 2000), spot(7.0)).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
        // bounded
        std::fs::write(&path, "{}").unwrap();
        for k in 0..SPOTS_PER_PART + 5 {
            store_spot(&path, "s|Lead", (k as i64, k as i64 + 1), spot(k as f64)).unwrap();
        }
        let kept = load_spots(&path, "s|Lead");
        assert_eq!(kept.len(), SPOTS_PER_PART);
        assert!(
            !kept.contains_key(&(0, 1)) && kept.contains_key(&(52, 53)),
            "the oldest go"
        );
    }

    #[test]
    fn the_best_pass_is_the_fastest_clean_one() {
        let pass = |acc, speed, at| Spot {
            acc,
            acc_speed: speed,
            full: true,
            best_at: at,
            speed,
            at,
        };
        let s = pass(1.0, 0.7, 1.0).after(pass(0.92, 1.0, 2.0));
        assert_eq!((s.acc, s.acc_speed, s.at), (0.92, 1.0, 2.0));
        assert!(s.mastered());
        let s = s.after(pass(0.4, 1.0, 3.0));
        assert_eq!((s.acc, s.best_at, s.at), (0.92, 2.0, 3.0));
        assert_eq!(pass(1.0, 0.9, 1.0).words("today"), "100% at 90% speed, today");
        assert_eq!(
            pass(0.96, 1.0, 1.0).words("yesterday"),
            "96% at full speed, yesterday"
        );
    }
}
