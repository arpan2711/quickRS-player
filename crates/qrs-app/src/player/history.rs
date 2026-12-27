//! The last runs of each song's part, for its review (new in quickRS, P29.3, owner request): `reviews.json` in the
//! data folder (not userdata.json, which keeps the Python app's shape), one entry per song and part ("<song id>|<part
//! name>") holding its newest `KEEP` runs, newest first: when, the accuracy, and the judged notes (time in ms and a
//! code: 0 hit, 1 late, 2 early, 3 miss). The review is made again from the notes and the chart when one is picked.
//! Since P34.6 a run also keeps its review's gist (the parts listed, the worst one, the accuracy cleaning them up
//! would make), for Home's Carry on card, which has no chart to make the review from.

use std::path::Path;

use qrs_analysis::Judgement;
use serde_json::{Map, Value, json};

/// Runs kept per song and part.
pub const KEEP: usize = 4;

/// A run as saved.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedRun {
    /// Seconds since 1970.
    pub at: f64,
    pub acc: f64,
    pub notes: Vec<(f64, Judgement)>,
    /// Its review in short (runs saved before P34.6 have none).
    pub gist: Option<Gist>,
    /// Notes that passed while the input was gone, not in `notes`: a part run, never the best (D1014).
    pub unheard: usize,
}

/// A review in short, for Home.
#[derive(Clone, Debug, PartialEq)]
pub struct Gist {
    /// The parts listed to practise.
    pub spots: usize,
    /// The one that cost the most: "Breakdown riff, bars 41–44", "Main riff, plays 6×"; "" with none.
    pub worst: String,
    /// The run's accuracy with the listed parts played clean.
    pub potential: f64,
    /// The first listed part's name, and the run's accuracy with that one alone played clean (none: saved before
    /// P61.14).
    pub first: Option<(String, f64)>,
    /// Each listed part's place, in list order (D1074: Home leaves out the ones mastered since; none: saved before).
    pub places: Vec<GistSpot>,
    /// Listed parts mastered since the run (`since_practice`; not saved).
    pub done: usize,
}

/// One listed part in a run's gist.
#[derive(Clone, Debug, PartialEq)]
pub struct GistSpot {
    /// The loop it's practised as, its ends in ms.
    pub range: (i64, i64),
    /// As `Gist::worst` words it, and its name alone.
    pub words: String,
    pub name: String,
    /// The run's accuracy with this one played clean.
    pub gain: f64,
}

/// A run's gist as the practice since leaves it: the parts whose loop has been mastered after the run are left out.
pub fn since_practice(
    mut g: Gist,
    acc: f64,
    run_at: f64,
    spots: &std::collections::HashMap<(i64, i64), super::progress::Spot>,
) -> Gist {
    let left: Vec<GistSpot> = g
        .places
        .iter()
        .filter(|p| {
            !spots
                .get(&p.range)
                .is_some_and(|s| s.mastered() && s.best_at >= run_at)
        })
        .cloned()
        .collect();
    let done = g.places.len() - left.len();
    if done == 0 {
        return g;
    }
    g.done = done;
    g.spots = g.spots.saturating_sub(done);
    g.worst = left.first().map(|p| p.words.clone()).unwrap_or_default();
    g.first = left.first().map(|p| (p.name.clone(), p.gain));
    g.potential = (acc + left.iter().map(|p| p.gain - acc).sum::<f64>()).min(1.0);
    g.places = left;
    g
}

/// An accuracy as shown: 100% only when nothing at all was lost.
pub fn pct(a: f64) -> String {
    let n = (a * 100.0).round() as i64;
    format!("{}%", if a < 1.0 - 1e-9 { n.min(99) } else { n })
}

/// Home's lines on a part's last review (P34.6): an encouraging headline, the worst part, and what cleaning up
/// would make; or, for a run saved without its gist, the headline from its accuracy and where to look.
pub fn gist_lines(acc: f64, gist: Option<&Gist>) -> Vec<String> {
    let perfect = acc >= 1.0 - 1e-9;
    let Some(g) = gist else {
        let head = match acc {
            _ if perfect => "A perfect run last time".to_string(),
            a if a >= 0.95 => format!("Almost there: {} last time", pct(a)),
            a if a >= 0.85 => format!("A little here and there: {}", pct(a)),
            a if a >= 0.7 => format!("Getting there: {} last time", pct(a)),
            a => format!("{} last time", pct(a)),
        };
        return vec![head, "Open it to see where to practise".to_string()];
    };
    let n = g.spots;
    let spots = if n == 1 {
        "1 spot".to_string()
    } else {
        format!("{n} spots")
    };
    let head = match acc {
        _ if n == 0 && g.done == 1 => "That spot is clean in practice now".to_string(),
        _ if n == 0 && g.done > 1 => format!("All {} spots are clean in practice now", g.done),
        _ if n == 0 && perfect => "A perfect run: nothing to clean up".to_string(),
        a if n == 0 && a >= 0.9 => "Clean: no spot lost a whole note".to_string(),
        a if n == 0 => format!("{} last time", pct(a)),
        a if a >= 0.95 => format!("Almost there: {spots} left to clean up"),
        a if a >= 0.85 => format!("A little here and there: {spots}"),
        a if a >= 0.7 => format!("Getting there: {spots} to work on"),
        _ if n == 1 => format!("{spots} to work on"),
        _ => format!("{spots} to work on, worst first"),
    };
    let mut out = vec![head];
    if !g.worst.is_empty() {
        out.push(g.worst.clone());
    }
    // one reachable target: the first part's own gain (all of them, for a run saved before that was kept)
    let (what, to) = match &g.first {
        Some((name, a)) => (name.as_str(), *a),
        None => ("them", g.potential),
    };
    if n > 0 && pct(to) != pct(acc) && to > acc {
        out.push(match &g.first {
            Some(_) => format!("Get {what} clean and you'd be at about {}", pct(to)),
            None => format!("Clean {what} up and you'd be at {}", pct(to)),
        });
    }
    out
}

fn code(j: Judgement) -> u8 {
    match j {
        Judgement::Hit => 0,
        Judgement::Late => 1,
        Judgement::Early => 2,
        Judgement::Miss => 3,
    }
}

fn judgement(c: u64) -> Option<Judgement> {
    Some(match c {
        0 => Judgement::Hit,
        1 => Judgement::Late,
        2 => Judgement::Early,
        3 => Judgement::Miss,
        _ => return None,
    })
}

fn to_json(r: &SavedRun) -> Value {
    let notes: Vec<Value> = r
        .notes
        .iter()
        .map(|&(t, j)| json!([(t * 1000.0).round() as i64, code(j)]))
        .collect();
    let mut v = json!({"at": r.at, "acc": r.acc, "notes": notes});
    if r.unheard > 0 {
        v["unheard"] = json!(r.unheard);
    }
    if let Some(g) = &r.gist {
        v["gist"] = json!({"spots": g.spots, "worst": g.worst, "potential": g.potential});
        if let Some((name, gain)) = &g.first {
            v["gist"]["first"] = json!({"name": name, "gain": gain});
        }
        if !g.places.is_empty() {
            let places: Vec<Value> = g
                .places
                .iter()
                .map(|p| json!({"a": p.range.0, "b": p.range.1, "words": p.words, "name": p.name, "gain": p.gain}))
                .collect();
            v["gist"]["places"] = Value::Array(places);
        }
    }
    v
}

fn from_json(v: &Value) -> Option<SavedRun> {
    let notes = v
        .get("notes")?
        .as_array()?
        .iter()
        .filter_map(|n| {
            let a = n.as_array()?;
            Some((
                a.first()?.as_i64()? as f64 / 1000.0,
                judgement(a.get(1)?.as_u64()?)?,
            ))
        })
        .collect();
    Some(SavedRun {
        at: v.get("at")?.as_f64()?,
        acc: v.get("acc").and_then(Value::as_f64).unwrap_or(0.0),
        notes,
        unheard: v.get("unheard").and_then(Value::as_u64).unwrap_or(0) as usize,
        gist: v.get("gist").and_then(|g| {
            Some(Gist {
                spots: g.get("spots")?.as_u64()? as usize,
                worst: g.get("worst").and_then(Value::as_str).unwrap_or("").to_string(),
                potential: g.get("potential").and_then(Value::as_f64).unwrap_or(0.0),
                first: g
                    .get("first")
                    .and_then(|f| Some((f.get("name")?.as_str()?.to_string(), f.get("gain")?.as_f64()?))),
                places: g
                    .get("places")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|p| {
                                Some(GistSpot {
                                    range: (p.get("a")?.as_i64()?, p.get("b")?.as_i64()?),
                                    words: p.get("words")?.as_str()?.to_string(),
                                    name: p.get("name")?.as_str()?.to_string(),
                                    gain: p.get("gain")?.as_f64()?,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                done: 0,
            })
        }),
    })
}

// -- the store (P54.39c, round-3 long-term review #1/#2, D591-D592) ---------------------------------------------------
//
// reviews.json was read whole by every look (Home's Carry on card on the UI thread at start, the player opening a
// part) and read twice then rewritten by every save: at 24.5 MB, 0.85 s a read and 2.1 s a save, growing with every
// part ever played. Now it's read once, on a thread of its own (`preload` at start), kept in memory, capped (`cap`)
// and written on a thread after each run. It's read through `read_json_file` like config.json (D199/D410): a file
// that's there but can't be read is never saved over this session (a save is an error saying so), a damaged one is
// kept as reviews.json.bad.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

/// Parts whose runs keep their judged notes (the newest by their newest run); older parts keep each run's time,
/// accuracy and gist (Home's lines), not its notes.
pub const DETAILED_PARTS: usize = 200;
/// Parts kept at all (the newest by their newest run).
pub const MAX_PARTS: usize = 2000;

#[derive(Debug)]
enum Load {
    Loading,
    Ready,
    /// There but couldn't be read: why. Nothing is saved over it.
    Locked(String),
}

struct Store {
    load: Load,
    runs: HashMap<String, Vec<SavedRun>>,
    /// Goes up when the runs change (loaded, saved): views cache against it.
    stamp: u64,
    /// Writes queued and not done.
    pending: usize,
}

struct Shared {
    m: Mutex<Store>,
    cv: Condvar,
    /// One write at a time (each writes the newest state).
    write: Mutex<()>,
}

fn stores() -> &'static Mutex<HashMap<PathBuf, Arc<Shared>>> {
    static S: OnceLock<Mutex<HashMap<PathBuf, Arc<Shared>>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The store for `path`, its read started on a thread the first time it's asked for.
fn shared(path: &Path) -> Arc<Shared> {
    let mut all = lock(stores());
    if let Some(s) = all.get(path) {
        return s.clone();
    }
    let s = Arc::new(Shared {
        m: Mutex::new(Store {
            load: Load::Loading,
            runs: HashMap::new(),
            stamp: 0,
            pending: 0,
        }),
        cv: Condvar::new(),
        write: Mutex::new(()),
    });
    all.insert(path.to_path_buf(), s.clone());
    drop(all);
    let (s2, p) = (s.clone(), path.to_path_buf());
    let spawned = std::thread::Builder::new()
        .name("reviews-read".into())
        .spawn(move || read_into(&s2, &p));
    if spawned.is_err() {
        read_into(&s, path);
    }
    s
}

fn read_into(s: &Shared, path: &Path) {
    use qrs_library::paths::JsonFile;
    let (load, mut runs) = match qrs_library::paths::read_json_file(path) {
        JsonFile::Object(m) => (Load::Ready, parse(&m)),
        JsonFile::Missing => (Load::Ready, HashMap::new()),
        // (logged and told by the app, from `paths::take_file_notes`)
        JsonFile::Bad => (Load::Ready, HashMap::new()),
        JsonFile::Unreadable(why) => {
            crate::applog::write(&format!(
                "reviews: reviews.json couldn't be read ({why}): not saved over this session"
            ));
            (Load::Locked(why), HashMap::new())
        }
    };
    cap(&mut runs);
    let mut st = lock(&s.m);
    st.load = load;
    st.runs = runs;
    st.stamp += 1;
    drop(st);
    s.cv.notify_all();
}

fn parse(m: &Map<String, Value>) -> HashMap<String, Vec<SavedRun>> {
    m.iter()
        .filter_map(|(k, v)| {
            let runs: Vec<SavedRun> = v.as_array()?.iter().filter_map(from_json).collect();
            (!runs.is_empty()).then(|| (k.clone(), runs))
        })
        .collect()
}

/// A part's runs: the newest `KEEP` (newest first) and, when it fell out of them, the best (by accuracy) after them.
fn cap_part(runs: &mut Vec<SavedRun>) {
    runs.sort_by(|a, b| b.at.total_cmp(&a.at));
    if runs.len() <= KEEP {
        return;
    }
    let whole = (0..runs.len()).filter(|&i| runs[i].unheard == 0);
    let best = whole.max_by(|&a, &b| runs[a].acc.total_cmp(&runs[b].acc).then(b.cmp(&a)));
    let best = best.filter(|&i| i >= KEEP).map(|i| runs[i].clone());
    runs.truncate(KEEP);
    runs.extend(best);
}

/// The whole file bounded: each part capped (`cap_part`), the newest `MAX_PARTS` parts kept, and only the newest
/// `DETAILED_PARTS` keep their notes.
fn cap(all: &mut HashMap<String, Vec<SavedRun>>) {
    let mut order: Vec<(f64, String)> = all
        .iter_mut()
        .map(|(k, runs)| {
            cap_part(runs);
            (runs.first().map_or(0.0, |r| r.at), k.clone())
        })
        .collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    for (i, (_, k)) in order.iter().enumerate() {
        if i >= MAX_PARTS {
            all.remove(k);
        } else if i >= DETAILED_PARTS
            && let Some(runs) = all.get_mut(k)
        {
            for r in runs.iter_mut() {
                r.notes = Vec::new();
            }
        }
    }
}

fn to_text(all: &HashMap<String, Vec<SavedRun>>) -> String {
    let mut keys: Vec<&String> = all.keys().collect();
    keys.sort();
    let mut m = Map::new();
    for k in keys {
        m.insert(k.clone(), Value::Array(all[k].iter().map(to_json).collect()));
    }
    serde_json::to_string(&Value::Object(m)).unwrap_or_default()
}

/// Start reading reviews.json now, on a thread (at start: the Carry on card asks for it soon).
pub fn preload(path: &Path) {
    shared(path);
}

/// The store's version for views to cache against: changes when runs are loaded or saved (None while it's still
/// being read).
pub fn generation(path: &Path) -> Option<u64> {
    let s = shared(path);
    let st = s.m.try_lock().ok()?;
    (!matches!(st.load, Load::Loading)).then_some(st.stamp)
}

/// The newest saved run of `key` (a whole one before a part run), without waiting (None: not read yet, or being written; `Some(None)`: none).
/// For Home, on the UI thread.
pub fn peek_newest(path: &Path, key: &str) -> Option<Option<SavedRun>> {
    let s = shared(path);
    let st = s.m.try_lock().ok()?;
    if matches!(st.load, Load::Loading) {
        return None;
    }
    let newest = |r: &Vec<SavedRun>| r.iter().find(|r| r.unheard == 0).or(r.first()).cloned();
    Some(st.runs.get(key).and_then(newest))
}

fn wait_ready(s: &Shared) -> std::sync::MutexGuard<'_, Store> {
    let mut st = lock(&s.m);
    while matches!(st.load, Load::Loading) {
        st = s.cv.wait(st).unwrap_or_else(|e| e.into_inner());
    }
    st
}

fn with_notes(runs: &[SavedRun]) -> Vec<SavedRun> {
    runs.iter().filter(|r| !r.notes.is_empty()).cloned().collect()
}

/// The runs saved for `key` that can be reviewed (they keep their notes), newest first (the best after them when
/// it's older). Waits for the read (started at start: done by the time a song is open).
pub fn load(path: &Path, key: &str) -> Vec<SavedRun> {
    let s = shared(path);
    let st = wait_ready(&s);
    st.runs.get(key).map(|r| with_notes(r)).unwrap_or_default()
}

/// Save a run for `key`: kept in memory now, written on the writer thread (`flush` waits for it). Returns the part's
/// reviewable runs, newest first. An error, keeping nothing, when reviews.json couldn't be read at start.
pub fn save(path: &Path, key: &str, run: SavedRun) -> std::io::Result<Vec<SavedRun>> {
    let s = shared(path);
    let mut st = wait_ready(&s);
    if let Load::Locked(why) = &st.load {
        return Err(std::io::Error::other(format!(
            "reviews.json couldn't be read ({why}), so it isn't saved over"
        )));
    }
    let runs = st.runs.entry(key.to_string()).or_default();
    runs.insert(0, run);
    cap_part(runs);
    let out = with_notes(runs);
    if st.runs.len() > MAX_PARTS || st.runs.len() > DETAILED_PARTS {
        cap(&mut st.runs);
    }
    st.stamp += 1;
    st.pending += 1;
    drop(st);
    let (s2, p) = (s.clone(), path.to_path_buf());
    let job = move || {
        let _w = lock(&s2.write);
        let text = to_text(&lock(&s2.m).runs);
        // (written beside it, then moved over it: a crash mid-write leaves the old file; a failure is told by
        // `paths::take_file_notes`)
        if let Err(e) = qrs_library::paths::write_atomic(&p, &text) {
            crate::applog::write(&format!("reviews: couldn't save reviews.json: {e}"));
        }
        lock(&s2.m).pending -= 1;
        s2.cv.notify_all();
    };
    qrs_library::saver::job(job);
    Ok(out)
}

/// Wait for every save queued to be written (at exit, and in tests).
pub fn flush(path: &Path) {
    let Some(s) = lock(stores()).get(path).cloned() else {
        return;
    };
    qrs_library::saver::hurry();
    let mut st = lock(&s.m);
    while st.pending > 0 {
        st = s.cv.wait(st).unwrap_or_else(|e| e.into_inner());
    }
}

/// Every store's saves written (at exit).
pub fn flush_all() {
    let paths: Vec<PathBuf> = lock(stores()).keys().cloned().collect();
    for p in paths {
        flush(&p);
    }
}

/// Forget what's in memory, so the next look reads the file again (after a backup is restored).
pub fn forget(path: &Path) {
    flush(path);
    lock(stores()).remove(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(at: f64) -> SavedRun {
        SavedRun {
            at,
            acc: 0.5,
            notes: vec![
                (1.25, Judgement::Hit),
                (2.5, Judgement::Miss),
                (3.0, Judgement::Early),
            ],
            gist: None,
            unheard: 0,
        }
    }

    #[test]
    fn the_newest_four_are_kept_newest_first() {
        let dir = std::env::temp_dir().join(format!("qrs-reviews-{}", std::process::id()));
        let path = dir.join("reviews.json");
        let _ = std::fs::remove_file(&path);
        for k in 0..6 {
            save(&path, "song|Lead", run(k as f64)).unwrap();
        }
        save(&path, "other|Bass", run(9.0)).unwrap();
        flush(&path);
        forget(&path); // (read back from the file)
        let runs = load(&path, "song|Lead");
        assert_eq!(
            runs.iter().map(|r| r.at).collect::<Vec<_>>(),
            vec![5.0, 4.0, 3.0, 2.0]
        );
        assert_eq!(runs[0].notes, run(5.0).notes);
        assert_eq!(load(&path, "other|Bass").len(), 1);
        assert!(load(&path, "nothing").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// D1014: a part run is kept with its count, but it's neither the best nor what Home shows before a whole one.
    #[test]
    fn a_part_run_is_never_the_best() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reviews.json");
        let part = |at: f64| SavedRun {
            acc: 0.99,
            unheard: 7,
            ..run(at)
        };
        save(&path, "s", run(1.0)).unwrap();
        for k in 2..8 {
            save(&path, "s", if k == 2 { part(2.0) } else { run(k as f64) }).unwrap();
        }
        save(&path, "s", part(9.0)).unwrap();
        flush(&path);
        forget(&path);
        let runs = load(&path, "s");
        assert_eq!((runs[0].at, runs[0].unheard), (9.0, 7));
        assert!(runs.iter().all(|r| r.at != 2.0), "not kept as the best: {runs:?}");
        assert_eq!(peek_newest(&path, "s").flatten().map(|r| r.at), Some(7.0));
    }

    #[test]
    fn a_gist_is_kept_with_its_run() {
        let dir = std::env::temp_dir().join(format!("qrs-gist-{}", std::process::id()));
        let path = dir.join("reviews.json");
        let _ = std::fs::remove_file(&path);
        let gist = Gist {
            spots: 2,
            worst: "Main riff, plays 6×".into(),
            potential: 0.97,
            first: Some(("Main riff".into(), 0.91)),
            places: vec![GistSpot {
                range: (16000, 24000),
                words: "Main riff, plays 6×".into(),
                name: "Main riff".into(),
                gain: 0.91,
            }],
            done: 0,
        };
        save(
            &path,
            "s|Lead",
            SavedRun {
                gist: Some(gist.clone()),
                ..run(1.0)
            },
        )
        .unwrap();
        save(&path, "s|Lead", run(2.0)).unwrap();
        let runs = load(&path, "s|Lead");
        assert_eq!(runs[0].gist, None);
        assert_eq!(runs[1].gist, Some(gist));
        flush(&path);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn with(at: f64, acc: f64) -> SavedRun {
        SavedRun { acc, ..run(at) }
    }

    #[test]
    fn the_best_run_stays_after_the_newest_four() {
        let mut runs: Vec<SavedRun> = [
            (1.0, 0.95),
            (2.0, 0.5),
            (3.0, 0.6),
            (4.0, 0.7),
            (5.0, 0.4),
            (6.0, 0.3),
        ]
        .into_iter()
        .map(|(at, acc)| with(at, acc))
        .collect();
        cap_part(&mut runs);
        assert_eq!(
            runs.iter().map(|r| r.at).collect::<Vec<_>>(),
            vec![6.0, 5.0, 4.0, 3.0, 1.0]
        );
        // the best among the newest: nothing added
        let mut runs: Vec<SavedRun> = (0..6).map(|k| with(k as f64, k as f64 / 10.0)).collect();
        cap_part(&mut runs);
        assert_eq!(runs.len(), KEEP);
    }

    #[test]
    fn old_parts_lose_their_notes_then_go() {
        let mut all: HashMap<String, Vec<SavedRun>> = (0..MAX_PARTS + 10)
            .map(|k| (format!("s{k}|Lead"), vec![run(k as f64)]))
            .collect();
        cap(&mut all);
        assert_eq!(all.len(), MAX_PARTS);
        let newest = format!("s{}|Lead", MAX_PARTS + 9);
        assert_eq!(all[&newest][0].notes.len(), 3, "the newest keep their notes");
        let old = format!("s{}|Lead", 20);
        assert!(
            all[&old][0].notes.is_empty(),
            "an old part keeps its run, not its notes"
        );
        assert!(!all.contains_key("s0|Lead"), "the oldest past MAX_PARTS go");
        // a part without notes isn't offered for review, but Home still has its newest run
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reviews.json");
        std::fs::write(&path, to_text(&all)).unwrap();
        assert!(load(&path, &old).is_empty());
        assert_eq!(peek_newest(&path, &old).unwrap().unwrap().at, 20.0);
        assert_eq!(load(&path, &newest).len(), 1);
    }

    #[test]
    fn a_damaged_file_is_kept_aside_and_saving_starts_afresh() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reviews.json");
        std::fs::write(&path, "{\"s|Lead\": [{\"at\": 1").unwrap();
        save(&path, "s|Lead", run(5.0)).unwrap();
        flush(&path);
        assert!(dir.path().join("reviews.json.bad").is_file());
        assert_eq!(load(&path, "s|Lead").len(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_reviews_file_is_never_saved_over() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reviews.json");
        let before = to_text(&HashMap::from([("old|Lead".to_string(), vec![run(1.0)])]));
        std::fs::write(&path, &before).unwrap();
        // (another program holding it with no sharing, as OneDrive or an antivirus can)
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let err = save(&path, "new|Lead", run(2.0)).unwrap_err();
        assert!(err.to_string().contains("isn't saved over"), "{err}");
        flush(&path);
        drop(held);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        assert!(!dir.path().join("reviews.json.bad").exists());
    }

    /// The round-3 benchmark: `QRS_REVIEWS_BENCH=<the 24.5 MB synthetic reviews.json> cargo test --release -p qrs-app
    /// reviews_bench -- --ignored --nocapture`. The file is copied first, never changed.
    #[test]
    #[ignore]
    fn reviews_bench() {
        let Some(src) = std::env::var_os("QRS_REVIEWS_BENCH") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reviews.json");
        std::fs::copy(&src, &path).unwrap();
        let mb = |p: &Path| std::fs::metadata(p).map_or(0.0, |m| m.len() as f64 / 1e6);
        let size0 = mb(&path);
        // before: a read was a whole parse; a save two parses and a write
        let t = std::time::Instant::now();
        let v: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let old_read = t.elapsed();
        let t = std::time::Instant::now();
        let _again: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let old_out = dir.path().join("old.json");
        qrs_library::paths::write_atomic(&old_out, &serde_json::to_string(&v).unwrap()).unwrap();
        let old_save = t.elapsed() + old_read;
        // after: one read on a thread, capped; a save's cost on the caller's thread, and its write
        let t = std::time::Instant::now();
        preload(&path);
        let ui_preload = t.elapsed();
        let t = std::time::Instant::now();
        let first = load(&path, "nothing");
        let read_capped = t.elapsed() + ui_preload;
        assert!(first.is_empty());
        let t = std::time::Instant::now();
        save(&path, "bench|Lead", run(9e9)).unwrap();
        let ui_save = t.elapsed();
        flush(&path);
        let save_total = t.elapsed();
        let size1 = mb(&path);
        let t = std::time::Instant::now();
        forget(&path);
        let _ = load(&path, "nothing");
        let reread = t.elapsed();
        let t = std::time::Instant::now();
        save(&path, "bench|Lead", run(9e9 + 1.0)).unwrap();
        let ui_save2 = t.elapsed();
        flush(&path);
        let save2_total = t.elapsed();
        println!(
            "reviews bench: {size0:.1} MB before; old read {old_read:?}, old save {old_save:?}; preload on the UI thread {ui_preload:?}, first read+cap {read_capped:?}; first save {ui_save:?} on the UI thread, {save_total:?} written ({size1:.1} MB after); capped file read {reread:?}; next save {ui_save2:?} on the UI thread, {save2_total:?} written"
        );
    }

    #[test]
    fn home_lines_cheer_and_name_the_worst() {
        let g = |spots, worst: &str, potential| Gist {
            spots,
            worst: worst.into(),
            potential,
            first: None,
            places: Vec::new(),
            done: 0,
        };
        assert_eq!(
            gist_lines(0.96, Some(&g(2, "Breakdown riff, bars 41–44", 0.99))),
            vec![
                "Almost there: 2 spots left to clean up",
                "Breakdown riff, bars 41–44",
                "Clean them up and you'd be at 99%",
            ]
        );
        assert_eq!(
            gist_lines(0.88, Some(&g(1, "Chorus 2, bars 30–33", 0.9)))[0],
            "A little here and there: 1 spot"
        );
        assert_eq!(
            gist_lines(0.6, Some(&g(5, "Solo", 0.8)))[0],
            "5 spots to work on, worst first"
        );
        assert_eq!(gist_lines(0.0, Some(&g(1, "Solo", 1.0)))[0], "1 spot to work on");
        // the target is the first part's own gain, not all of them
        let one = Gist {
            first: Some(("Riff A".into(), 0.84)),
            ..g(3, "Riff A, plays 7×", 1.0)
        };
        assert_eq!(
            gist_lines(0.6, Some(&one))[2],
            "Get Riff A clean and you'd be at about 84%"
        );
        // never praise at nothing played right, and never 100% for a run that lost a note
        for lines in [
            gist_lines(0.0, Some(&one)),
            gist_lines(0.0, None),
            gist_lines(0.0, Some(&g(0, "", 0.0))),
        ] {
            assert!(
                ["Clean:", "perfect", "Almost", "Getting", "little"]
                    .iter()
                    .all(|w| !lines[0].contains(w)),
                "{lines:?}"
            );
        }
        assert_eq!(pct(0.9999), "99%");
        assert_eq!(pct(1.0), "100%");
        assert!(!gist_lines(0.999, None)[0].contains("perfect"));
        assert_eq!(
            gist_lines(1.0, Some(&g(0, "", 1.0))),
            vec!["A perfect run: nothing to clean up"]
        );
        // a run saved before gists: its accuracy only
        assert_eq!(
            gist_lines(0.952, None),
            vec!["Almost there: 95% last time", "Open it to see where to practise"]
        );
    }
}
