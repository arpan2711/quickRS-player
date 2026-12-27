//! Song tones finished on the captures they play (P56.2, D710), and what that measured, kept. New code. Rendering a
//! board with captures takes a few tenths of a second, so each measurement is kept in memory and in
//! `<data>/.quickrs-cache/tone-levels.json` (safe to delete): opening a song again renders nothing. A key is the
//! board as it was measured (`finish::signature`), `finish::VERSION`, each capture's and IR's file name, size and
//! trim, and the interface level captures are driven at; anything else and the board is measured again.
//!
//! A capture's trim measured again while a song that uses it is open is held until the next song (`hold`,
//! `release_held`): the song's levels were worked out with the old one.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use qrs_audio::board::finish::{self, Measured, Report};
use qrs_audio::board::played::Di;
use qrs_audio::board::{Board, nam};
use serde_json::{Map, Value, json};

/// Measurements kept; past it the file starts again (a library of 6000 tones has that many boards on captures).
const KEPT: usize = 20_000;
/// The file is written this often at most while boards are being measured, and on `save`.
const SAVE_EVERY: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Kept {
    /// The file read into `by_key` (None: not opened yet).
    path: Option<PathBuf>,
    by_key: BTreeMap<String, Measured>,
    dirty: bool,
    saved: Option<Instant>,
}

impl Kept {
    fn open(path: &Path) -> Kept {
        let v: Value = std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let num = |a: &[Value], i: usize| a.get(i).and_then(Value::as_f64).map(|x| x as f32);
        let by_key = v
            .get("levels")
            .and_then(Value::as_object)
            .filter(|_| v.get("version").and_then(Value::as_u64) == Some(finish::VERSION as u64))
            .map(|m| {
                m.iter()
                    .filter_map(|(k, a)| {
                        let a = a.as_array()?;
                        let m = Measured {
                            lufs: num(a, 0)?,
                            peak_db: num(a, 1)?,
                            hiss_db: num(a, 2)?,
                        };
                        Some((k.clone(), m))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Kept {
            path: Some(path.to_path_buf()),
            by_key,
            dirty: false,
            saved: None,
        }
    }

    fn put(&mut self, key: String, m: Measured) {
        // (a number that isn't one has no place in JSON, and a broken board is measured again)
        if !(m.lufs.is_finite() && m.peak_db.is_finite() && m.hiss_db.is_finite()) {
            return;
        }
        if self.by_key.len() >= KEPT {
            self.by_key.clear();
        }
        self.by_key.insert(key, m);
        self.dirty = true;
    }

    fn save(&mut self) {
        let (true, Some(path)) = (self.dirty, &self.path) else {
            return;
        };
        self.dirty = false;
        self.saved = Some(Instant::now());
        let levels: Map<String, Value> = self
            .by_key
            .iter()
            .map(|(k, m)| (k.clone(), json!([m.lufs, m.peak_db, m.hiss_db])))
            .collect();
        let v = json!({"version": finish::VERSION, "levels": levels});
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        // (a cache: not worth a word when it can't be written)
        let _ = qrs_library::paths::write_atomic(path, &v.to_string());
    }
}

static KEPT_LEVELS: Mutex<Kept> = Mutex::new(Kept {
    path: None,
    by_key: BTreeMap::new(),
    dirty: false,
    saved: None,
});

/// Boards rendered to be measured since the start (the check: opening a song again renders none).
static RENDERS: AtomicUsize = AtomicUsize::new(0);

#[cfg_attr(not(feature = "shots"), allow(dead_code))]
pub fn renders() -> usize {
    RENDERS.load(Ordering::Relaxed)
}

fn kept<R>(f: impl FnOnce(&mut Kept) -> R) -> R {
    let mut k = KEPT_LEVELS.lock().unwrap_or_else(|e| e.into_inner());
    if k.path.is_none()
        && let Some(root) = super::ROOT.get()
    {
        // (what was measured before the data folder was known stays)
        let had = std::mem::take(&mut k.by_key);
        *k = Kept::open(&root.join(".quickrs-cache").join("tone-levels.json"));
        k.dirty = !had.is_empty();
        k.by_key.extend(had);
    }
    f(&mut k)
}

/// Write what was measured now.
pub fn save() {
    kept(Kept::save);
}

#[cfg(feature = "shots")]
/// Forget what's in memory: the next board reads the file again (the check's "opened again").
pub fn reopen() {
    save();
    *KEPT_LEVELS.lock().unwrap_or_else(|e| e.into_inner()) = Kept::default();
}

/// A kept measurement's key: the board, how it was measured, and the files it plays.
fn key(board: &Board, di: &Di) -> String {
    use sha2::{Digest, Sha256};
    let mut s = format!(
        "{}|{:.2}|{}",
        finish::VERSION,
        nam::input_dbu(),
        finish::signature(board, di)
    );
    for id in finish::files(board) {
        let file = super::with(|l| l.get(id).map(|i| (l.dir.join(&i.file), i.file.clone())));
        let (file, size) = match file {
            Some((path, name)) => (name, std::fs::metadata(path).map_or(0, |m| m.len())),
            None => Default::default(),
        };
        s += &format!("|{file}|{size}|{:.2}", trim_now(id));
    }
    Sha256::digest(s.as_bytes())[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `finish::measure`, kept.
pub fn measure(board: &Board, di: &Di) -> Measured {
    measure_unless(board, di, &|| false).unwrap_or_else(|| finish::measure(board, di))
}

/// `measure`, given up (None, and nothing kept) once `stop` says so.
fn measure_unless(board: &Board, di: &Di, stop: &(dyn Fn() -> bool + Sync)) -> Option<Measured> {
    let k = key(board, di);
    if let Some(m) = kept(|c| c.by_key.get(&k).copied()) {
        return Some(m);
    }
    let m = finish::measure_unless(board, di, stop)?;
    RENDERS.fetch_add(1, Ordering::Relaxed);
    kept(|c| {
        c.put(k, m);
        if c.saved.is_none_or(|t| t.elapsed() > SAVE_EVERY) {
            c.save();
        }
    });
    Some(m)
}

/// `measure`, when it was measured before: None now if it wasn't (never a render on the thread that asks), and it's
/// measured in the background for the next time (`heard_later` moves when it's done).
pub fn known(board: &Board, di: &Di) -> Option<Measured> {
    let k = key(board, di);
    let m = kept(|c| c.by_key.get(&k).copied());
    // (a few at a time: the others are asked for again when one lands)
    let free = |u: &mut HashMap<String, bool>| {
        let go = !u.contains_key(&k) && u.values().filter(|on| **on).count() < 2;
        if go {
            u.insert(k.clone(), true);
        }
        go
    };
    if m.is_none() && under_way(free) {
        let (b, d, name) = (board.clone(), di.clone(), k.clone());
        let song = SONG.load(Ordering::Acquire);
        let started = std::thread::Builder::new()
            .name("qrs-tone-level".into())
            .spawn(move || {
                qrs_audio::board::finish::stand_back();
                // (one that comes out broken stays there: not rendered over and over)
                // (given up when its song is gone: whoever still wants it, a sound heard in the room, asks again)
                measuring(name, || measure_unless(&b, &d, &|| gone(song)));
                if under_way(|u| !u.values().any(|on| *on)) {
                    save();
                }
            });
        if started.is_err() {
            under_way(|u| u.remove(&k));
        }
    }
    m
}

/// One measurement `known` started: its slot is given back however it ends, given up included (round 2 L5: a panic kept it for the
/// session); one that comes out broken or panics stays marked, not rendered over and over.
fn measuring(name: String, f: impl FnOnce() -> Option<Measured>) {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_ok_and(|m| {
        m.is_none_or(|m| m.lufs.is_finite() && m.peak_db.is_finite() && m.hiss_db.is_finite())
    });
    under_way(|u| {
        if ok {
            u.remove(&name)
        } else {
            u.insert(name, false)
        }
    });
    LATER.fetch_add(1, Ordering::Release);
}

/// `known`, and until it is, how loud the board is on the reference if that was measured (when the song was opened): as near
/// as tones came before P61, some dB off for a part played softly. `missed`: it isn't known yet. Never waits.
pub fn known_or_near(board: &Board, di: &Di, missed: &std::cell::Cell<bool>) -> Option<Measured> {
    let m = known(board, di);
    if m.is_some() {
        return m;
    }
    missed.set(true);
    let k = key(board, &Di::Reference(di.bass()));
    kept(|c| c.by_key.get(&k).copied())
}

/// The boards `known` is having measured (true), and the ones that couldn't be.
fn under_way<R>(f: impl FnOnce(&mut HashMap<String, bool>) -> R) -> R {
    static U: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);
    let mut u = U.lock().unwrap_or_else(|e| e.into_inner());
    f(u.get_or_insert_with(HashMap::new))
}

/// Songs opened and closed so far.
static SONG: AtomicUsize = AtomicUsize::new(0);

fn gone(song: usize) -> bool {
    SONG.load(Ordering::Acquire) != song
}

/// The song was closed, or another is being opened: what `known` is measuring for it stops. (What it had measured is kept by
/// the board and the notes, so it can't end up on another song.)
pub fn song_gone() {
    SONG.fetch_add(1, Ordering::AcqRel);
}

static LATER: AtomicUsize = AtomicUsize::new(0);

/// How many boards `known` had measured in the background so far.
pub fn heard_later() -> usize {
    LATER.load(Ordering::Acquire)
}

/// A song tone's board on captures brought to its loudness, its gate set for what it really hisses.
pub fn finish(board: &mut Board, di: &Di) -> Report {
    finish_with(board, di, &measure)
}

/// `finish`, its loudness on what the song plays found by `measure`.
pub fn finish_with(board: &mut Board, di: &Di, last: &dyn Fn(&Board, &Di) -> Measured) -> Report {
    let r = finish::song_tone_with(board, di, &mut |b, d| last(b, d));
    let ids = finish::files(board);
    held(|h| h.on_songs.extend(ids));
    r
}

// -- trims measured again while a song plays ------------------------------------------------------------------------

#[derive(Default)]
struct Held {
    /// Captures the open song's tones were finished with.
    on_songs: HashSet<u32>,
    /// Captures whose new trim waits for the next song: the trim still in force.
    old: HashMap<u32, f32>,
}

fn held<R>(f: impl FnOnce(&mut Held) -> R) -> R {
    static H: Mutex<Option<Held>> = Mutex::new(None);
    let mut h = H.lock().unwrap_or_else(|e| e.into_inner());
    f(h.get_or_insert_with(Held::default))
}

/// The trim capture `id` plays at now (the library's, unless a new one is held).
pub fn trim_now(id: u32) -> f32 {
    held(|h| h.old.get(&id).copied())
        .or_else(|| super::with(|l| l.get(id).and_then(|i| i.trim)))
        .unwrap_or(0.0)
}

/// Capture `id`'s trim goes from `was` to `new`: in force now, or held while a song that uses it is open.
pub fn set_trim(id: u32, was: f32, new: f32) {
    let hold = held(|h| {
        let hold = h.on_songs.contains(&id) && (was - new).abs() > 0.05;
        if hold {
            h.old.entry(id).or_insert(was);
        }
        hold
    });
    if !hold {
        nam::set_trim(id, new);
    }
}

/// A song is being opened: the trims held for the one before are in force from here.
pub fn release_held() {
    let ids: Vec<u32> = held(|h| {
        h.on_songs.clear();
        h.old.drain().map(|(id, _)| id).collect()
    });
    for id in ids {
        if let Some(t) = super::with(|l| l.get(id).and_then(|i| i.trim)) {
            nam::set_trim(id, t);
        }
    }
}

/// The library was opened again (its trims are all in force).
pub fn forget_held() {
    held(|h| h.old.clear());
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_audio::board::Block;

    #[test]
    fn what_a_closed_song_was_waiting_for_is_given_up() {
        // (a board no other test measures)
        let amp = Block::of("amp_clean").unwrap().with("gain", 3.21);
        let b = Board::new(vec![amp, Block::of("cab_2x12").unwrap()]);
        let di = Di::Reference(false);
        let song = SONG.load(Ordering::Acquire);
        song_gone();
        assert!(gone(song));
        assert!(measure_unless(&b, &di, &|| gone(song)).is_none());
        let k = key(&b, &di);
        assert!(kept(|c| !c.by_key.contains_key(&k)), "nothing kept of it");
        assert!(measure(&b, &di).lufs > -40.0);
    }

    #[test]
    fn measurements_are_kept_on_disk_and_thrown_away_with_the_version() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("cache").join("tone-levels.json");
        let mut k = Kept::open(&p);
        let m = Measured {
            lufs: -21.37,
            peak_db: -4.25,
            hiss_db: 33.1,
        };
        k.put("a".into(), m);
        k.put("broken".into(), Measured { lufs: f32::NAN, ..m });
        k.save();
        let again = Kept::open(&p);
        assert_eq!(again.by_key.get("a"), Some(&m), "the very same numbers");
        assert!(!again.by_key.contains_key("broken"));
        let old = std::fs::read_to_string(&p).unwrap().replace(
            &format!("\"version\":{}", finish::VERSION),
            &format!("\"version\":{}", finish::VERSION + 1),
        );
        std::fs::write(&p, old).unwrap();
        assert!(Kept::open(&p).by_key.is_empty(), "another measuring's numbers");
        std::fs::write(&p, "{ not json").unwrap();
        assert!(Kept::open(&p).by_key.is_empty());
    }
}

#[cfg(test)]
mod measuring_tests {
    use super::*;

    /// Round 2 L5: a measurement that panics gives its slot back.
    #[test]
    fn a_panicking_measurement_frees_its_slot() {
        let name = "test: panics".to_string();
        under_way(|u| u.insert(name.clone(), true));
        measuring(name.clone(), || panic!("a measurement that dies"));
        assert_eq!(under_way(|u| u.get(&name).copied()), Some(false));
    }
}
