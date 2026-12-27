//! Songs at an even level in the player (P57.15, D731). New code. Each song's loudness is measured once on a worker
//! (`qrs_audio::songlevel`), never on the loading thread or the audio thread, and kept in
//! `<data>/.quickrs-cache/song-levels.json` (safe to delete) by the song file's name, size and time: opening it again
//! measures nothing. With Settings › Sound's "Even out song levels" on (config `even_song_levels`, on by default since
//! the owner's blind listening test, D875), a song louder than the target (`song_level_target`, -14 LUFS) is cut toward it through
//! the song's own gain on the output (`Engine::set_song_level`, which glides: no click), never boosted.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};

use qrs_audio::decode::SongBuffer;
use qrs_audio::songlevel::{self, SongLevel};
use qrs_library::config::Config;
use serde_json::{Map, Value, json};

/// config.json: the switch (on by default: the owner preferred it blind, D875).
pub const EVEN_KEY: &str = "even_song_levels";
/// config.json: the target (LUFS; one of `songlevel::TARGETS`).
pub const TARGET_KEY: &str = "song_level_target";
/// config.json: the first switch-on's word about the Song knob was said.
pub const TOLD_KEY: &str = "song_level_told";
/// The cache file's format; another and it's measured again.
const VERSION: u64 = 1;
/// Songs kept; past it the file starts again.
const KEPT: usize = 50_000;

pub fn enabled(c: &Config) -> bool {
    c.bool(EVEN_KEY, true)
}

pub fn target(c: &Config) -> f32 {
    songlevel::snap_target(c.f64(TARGET_KEY, songlevel::DEFAULT_TARGET as f64) as f32)
}

/// The cut (dB, 0 or less) this config makes of a song measured `m`.
pub fn cut_for(c: &Config, m: Option<SongLevel>) -> f32 {
    match m {
        Some(m) if enabled(c) => songlevel::cut_db(m.lufs, target(c)),
        _ => 0.0,
    }
}

/// The `i`th of `songlevel::TARGETS`, loudest first, in words with its number: "Quieter (\u{2212}16)" (P61.18).
pub fn target_words(i: usize) -> String {
    const WORDS: [&str; 4] = ["Standard", "Quieter", "Quieter still", "Quietest"];
    let v = songlevel::TARGETS[i];
    format!(
        "{} ({}{:.0})",
        WORDS[i],
        if v < 0.0 { "\u{2212}" } else { "" },
        v.abs()
    )
}

/// What the switch's line says of the song open, while it's on: "This song is turned down 7.6 dB to match".
pub fn song_words(c: &Config, m: Option<SongLevel>) -> String {
    match m {
        None => "This song: not measured yet".into(),
        Some(m) => {
            let cut = cut_for(c, Some(m));
            if cut < -0.05 {
                format!("This song is turned down {:.1} dB to match", -cut)
            } else {
                "This song is left as it is".into()
            }
        }
    }
}

/// A song file's key in the cache: its name, size and modified time (a song moved keeps its measurement).
pub fn file_key(path: &Path) -> String {
    let m = std::fs::metadata(path).ok();
    let len = m.as_ref().map_or(0, |m| m.len());
    let secs = m
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{name}|{len}|{secs}")
}

/// The kept measurements.
#[derive(Default)]
pub struct Cache {
    path: Option<PathBuf>,
    by_key: BTreeMap<String, SongLevel>,
}

impl Cache {
    pub fn open(path: &Path) -> Cache {
        let v: Value = std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let by_key = v
            .get("songs")
            .and_then(Value::as_object)
            .filter(|_| v.get("version").and_then(Value::as_u64) == Some(VERSION))
            .map(|m| {
                m.iter()
                    .filter_map(|(k, a)| {
                        let a = a.as_array()?;
                        let n = |i: usize| a.get(i).and_then(Value::as_f64).map(|x| x as f32);
                        Some((
                            k.clone(),
                            SongLevel {
                                lufs: n(0)?,
                                peak_db: n(1)?,
                            },
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Cache {
            path: Some(path.to_path_buf()),
            by_key,
        }
    }

    pub fn get(&self, key: &str) -> Option<SongLevel> {
        self.by_key.get(key).copied()
    }

    /// Keep a measurement and write the file.
    pub fn put(&mut self, key: String, m: SongLevel) {
        if !(m.lufs.is_finite() && m.peak_db.is_finite()) {
            return;
        }
        if self.by_key.len() >= KEPT {
            self.by_key.clear();
        }
        self.by_key.insert(key, m);
        let Some(path) = &self.path else { return };
        let songs: Map<String, Value> = self
            .by_key
            .iter()
            .map(|(k, m)| {
                let r = |x: f32| (x * 100.0).round() / 100.0;
                (k.clone(), json!([r(m.lufs), r(m.peak_db)]))
            })
            .collect();
        let v = json!({"version": VERSION, "songs": songs});
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        // (a cache: not worth a word when it can't be written)
        let _ = qrs_library::paths::write_atomic(path, &v.to_string());
    }
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
/// The data folder's cache folder, set when the app starts (`init`); without it what's measured is kept in memory
/// only (tests and checks never write into a data folder by accident).
static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Where measurements are kept: `<data>/.quickrs-cache/song-levels.json` (at the app's start).
pub fn init(cache_dir: &Path) {
    let _ = ROOT.set(cache_dir.join("song-levels.json"));
}
/// A song's level: kept, else measured (and kept). Off the UI and audio threads.
pub fn level_of(file: &Path, song: &SongBuffer) -> SongLevel {
    level_in(&CACHE, || ROOT.get().cloned(), file, song)
}

fn level_in(
    cache: &Mutex<Option<Cache>>,
    cache_path: impl FnOnce() -> Option<PathBuf>,
    file: &Path,
    song: &SongBuffer,
) -> SongLevel {
    let key = file_key(file);
    {
        let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
        let c = c.get_or_insert_with(|| match cache_path() {
            Some(p) => Cache::open(&p),
            None => Cache::default(),
        });
        if let Some(m) = c.get(&key) {
            return m;
        }
    }
    let m = songlevel::measure(song);
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = c.as_mut() {
        c.put(key, m);
    }
    m
}

/// The open song's measurement, for Settings › Sound's line (None while it's measured, or no song).
static OPEN: Mutex<Option<SongLevel>> = Mutex::new(None);

pub fn open_song_level() -> Option<SongLevel> {
    *OPEN.lock().unwrap_or_else(|e| e.into_inner())
}

fn set_open(m: Option<SongLevel>) {
    *OPEN.lock().unwrap_or_else(|e| e.into_inner()) = m;
}

/// The player's side: the song's measurement arriving from its worker, and the cut set on the engine.
#[derive(Default)]
pub struct Leveller {
    pub measured: Option<SongLevel>,
    rx: Option<Receiver<SongLevel>>,
    /// The cut last set on the engine (dB).
    pub cut: f32,
}

impl Leveller {
    /// Start finding the level of `song` (from `file`) on a worker; the engine's cut is lifted meanwhile.
    pub fn start(engine: Option<&qrs_audio::Engine>, file: &str, song: Option<&SongBuffer>) -> Leveller {
        if let Some(e) = engine {
            e.set_song_level(1.0, false);
        }
        set_open(None);
        let Some(song) = song.filter(|s| s.frames() > 0).cloned() else {
            return Leveller::default();
        };
        let (tx, rx) = channel();
        let file = PathBuf::from(file);
        let _ = std::thread::Builder::new()
            .name("qrs-song-level".into())
            .spawn(move || {
                let _ = tx.send(level_of(&file, &song));
            });
        Leveller {
            rx: Some(rx),
            ..Default::default()
        }
    }

    /// Every frame: a measurement that arrived is applied (gliding if the song plays). True when it arrived.
    pub fn poll(&mut self, engine: Option<&qrs_audio::Engine>, c: &Config, playing: bool) -> bool {
        let Some(m) = self.rx.as_ref().and_then(|r| r.try_recv().ok()) else {
            return false;
        };
        self.rx = None;
        self.measured = Some(m);
        set_open(Some(m));
        self.apply(engine, c, playing);
        true
    }

    /// Set the cut the config asks for (the switch or target changed, or the measurement came).
    pub fn apply(&mut self, engine: Option<&qrs_audio::Engine>, c: &Config, playing: bool) {
        self.cut = cut_for(c, self.measured);
        if let Some(e) = engine {
            e.set_song_level(songlevel::gain(self.cut), playing);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn sine(amp: f32) -> SongBuffer {
        let v: Vec<i16> = (0..48000 * 2)
            .flat_map(|i| {
                let x = amp * (2.0 * std::f32::consts::PI * 997.0 * i as f32 / 48000.0).sin();
                let s = qrs_audio::decode::song_i16(x);
                [s, s]
            })
            .collect();
        SongBuffer {
            rate: 48000,
            samples: Arc::new(v),
        }
    }

    #[test]
    fn a_song_is_measured_once_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let song_file = dir.path().join("loud_p.psarc");
        std::fs::write(&song_file, b"x").unwrap();
        let cache = dir.path().join("cache").join("song-levels.json");
        let song = sine(10f32.powf(-8.0 / 20.0));
        let mem = Mutex::new(None);
        let a = level_in(&mem, || Some(cache.clone()), &song_file, &song);
        assert!((a.lufs + 8.0).abs() < 0.1, "{}", a.lufs);
        // the same file again: from memory, nothing measured
        let b = level_in(&mem, || Some(cache.clone()), &song_file, &sine(0.01));
        assert_eq!(a, b);
        // (measured again, this quiet stand-in would read -40 LUFS)
        // and from the file, as the next start reads it: nothing measured either
        let fresh = Mutex::new(None);
        let c = level_in(&fresh, || Some(cache.clone()), &song_file, &sine(0.01));
        assert!((c.lufs - a.lufs).abs() < 0.01, "{} vs {}", c.lufs, a.lufs);
    }

    #[test]
    fn the_config_sets_the_cut() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = Config::load(dir.path().join("config.json"));
        let loud = Some(SongLevel {
            lufs: -8.0,
            peak_db: 0.0,
        });
        let quiet = Some(SongLevel {
            lufs: -20.0,
            peak_db: -3.0,
        });
        assert!(enabled(&c));
        assert_eq!(target(&c), -14.0);
        assert!((cut_for(&c, loud) + 6.0).abs() < 1e-4);
        c.set(EVEN_KEY, false);
        assert_eq!(cut_for(&c, loud), 0.0);
        c.set(EVEN_KEY, true);
        assert_eq!(cut_for(&c, quiet), 0.0);
        assert_eq!(cut_for(&c, None), 0.0);
        c.set(TARGET_KEY, -20.0);
        assert!((cut_for(&c, loud) + 12.0).abs() < 1e-4);
        assert_eq!(cut_for(&c, quiet), 0.0);
        // kept and read back
        c.save().unwrap();
        let c2 = Config::load(dir.path().join("config.json"));
        assert!(enabled(&c2));
        assert_eq!(target(&c2), -20.0);
        assert_eq!(song_words(&c2, loud), "This song is turned down 12.0 dB to match");
        assert_eq!(song_words(&c2, quiet), "This song is left as it is");
        assert_eq!(target_words(0), "Standard (\u{2212}14)");
        assert_eq!(target_words(3), "Quietest (\u{2212}20)");
    }
}
