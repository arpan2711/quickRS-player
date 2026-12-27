//! Opening a song in the background: the chart, the lyrics and the song's audio (decoded at the engine's rate; a
//! stemmed feedpak's stems each decoded and mixed as the pack sets them, P20.3), with the loading card meanwhile
//! (port of rsplay/app.py `open_song` / `draw_loading`).

use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use eframe::egui;
use egui::{Align2, Painter, Rect, pos2, vec2};
use qrs_analysis::keyguess;
use qrs_audio::decode::{SongBuffer, decode_song_while};
use qrs_audio::stems::StemSet;
use qrs_formats::lyrics::Line;
use qrs_formats::{Arrangement, Keys, Package};
use qrs_library::SongEntry;
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::{pixels, px};

use crate::library::{centerx, ipx, snap, trunc_px, txt};

pub struct Loaded {
    pub g: usize,
    pub entry: SongEntry,
    /// The part's key.
    pub part: String,
    pub arr: Arrangement,
    pub lyrics: Vec<Line>,
    pub song: Option<SongBuffer>,
    /// A stemmed feedpak's stems (`song` is their mix as the pack sets it).
    pub stems: Option<std::sync::Arc<StemSet>>,
    pub audio_error: String,
    /// The song's key from all its parts (P49.1: one key signature per song, `keyguess::parts_key`), at sounding pitch.
    pub key: Option<keyguess::Key>,
    /// The part's difficulty ladder, phrase by phrase (P54.28); None for a chart with one level.
    pub ladder: Option<qrs_formats::Ladder>,
}

pub struct Loading {
    pub title: String,
    pub started: Instant,
    rx: Receiver<Result<Loaded, String>>,
    #[cfg_attr(not(feature = "shots"), allow(dead_code))]
    /// Screenshot mode's stand-in: the sender kept so it never finishes.
    stub: Option<std::sync::mpsc::Sender<Result<Loaded, String>>>,
    /// Set when the card goes (Esc, another song): the loader stops at its next step (round 2 L4).
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// Nobody is waiting for this song any more.
impl Drop for Loading {
    fn drop(&mut self) {
        self.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The newest loader's number.
static NEWEST: std::sync::Mutex<u64> = std::sync::Mutex::new(0);

fn newest() -> std::sync::MutexGuard<'static, u64> {
    NEWEST.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The tempo the delays' Sync is measured at, set by loader `me` only while no newer one has begun: the lock makes
/// the check and the setting one step, so a loader on its way out never puts its tempo over the next song's (R3 L9).
fn set_tempo(me: u64, cancel: &std::sync::atomic::AtomicBool, bpm: f32) -> Result<(), String> {
    let newest = newest();
    if *newest != me {
        return Err("not wanted any more".into());
    }
    wanted(cancel)?;
    qrs_audio::board::set_tempo(bpm);
    Ok(())
}

/// Stop here when the card has gone.
fn wanted(cancel: &std::sync::atomic::AtomicBool) -> Result<(), String> {
    match cancel.load(std::sync::atomic::Ordering::Relaxed) {
        true => Err("not wanted any more".into()),
        false => Ok(()),
    }
}

impl Loading {
    /// Start reading row `g`'s song `e` (part `part`), decoding its audio at `rate` (None: no engine, no audio).
    /// `ud`: your changes to its tones, levelled as it opens (P61). `levels`: its difficulty ladder too (D1097).
    pub fn start(
        g: usize,
        e: &SongEntry,
        part: &str,
        keys: &Keys,
        rate: Option<u32>,
        ud: &qrs_library::UserData,
        levels: bool,
    ) -> Loading {
        let (tx, rx) = channel();
        let (entry, part_key, keys) = (e.clone(), part.to_string(), keys.clone());
        let title = e.display_title();
        let mut kept = qrs_library::UserData::default();
        for k in ["rigs", "rig_sounds", "room_rigs"] {
            if let Some(v) = ud.other.get(k) {
                kept.other.insert(k.into(), v.clone());
            }
        }
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = cancel.clone();
        let me = {
            let mut n = newest();
            *n += 1;
            *n
        };
        let sid = e.id();
        let part_name = e
            .arrangements
            .iter()
            .find(|a| a.key == part)
            .map(|a| a.name.clone());
        std::thread::Builder::new()
            .name("qrs-open-song".into())
            .spawn(move || {
                let res = (|| -> Result<Loaded, String> {
                    let sk = (!entry.song_key.is_empty()).then_some(entry.song_key.as_str());
                    wanted(&stop)?;
                    let mut pkg = Package::open(&entry.path, &keys, sk).map_err(|e| e.to_string())?;
                    // (no ladder read while the levels are off, D1097)
                    let (mut arr, ladder) = if levels {
                        pkg.load_ladder(Some(&part_key), 1.0)
                    } else {
                        pkg.load(Some(&part_key), 1.0).map(|a| (a, None))
                    }
                    .map_err(|e| e.to_string())?;
                    // (the delays' Sync is measured at this song's tempo, not the last one's, round 2 L6)
                    let beats: Vec<f64> = arr.beats.iter().map(|b| b.time).collect();
                    set_tempo(me, &stop, qrs_audio::board::tempo_of_beats(&beats))?;
                    // (what each tone plays, from the full chart: what it's levelled on, D920)
                    qrs_audio::board::played::mark(&mut arr);
                    // the song's key from every part (a part that won't load is left out), the other parts read from
                    // a second copy of the package on another thread while this one decodes the audio (D636)
                    let others: Vec<_> = pkg
                        .arrangements
                        .iter()
                        .filter(|i| i.key != part_key)
                        .cloned()
                        .collect();
                    let (path, sk2, keys2) = (entry.path.clone(), sk.map(str::to_string), keys.clone());
                    let stop2 = stop.clone();
                    let guess = std::thread::Builder::new()
                        .name("qrs-song-key".into())
                        .spawn(move || -> Vec<keyguess::Weights> {
                            if others.is_empty() {
                                return Vec::new();
                            }
                            let Ok(mut pkg) = Package::open(&path, &keys2, sk2.as_deref()) else {
                                return Vec::new();
                            };
                            keyguess::other_parts(&mut pkg, &others, &stop2)
                        })
                        .ok();
                    // the song's tone boards made and measured (their loudness: a few board renders, ~150 ms that froze
                    // the player's first frame) on another thread too, so the player's own `SongRig::new` finds them
                    // measured (D634)
                    // (P61: levelled on what the song plays only for the tones it starts on; the player has the others
                    // measured in the background, in the song's order, while it plays: no longer to open)
                    let first = crate::pedalboard::SongRig::first(&arr);
                    let mut tones = Arrangement::default();
                    (tones.rig, tones.artist, tones.title, tones.is_bass) = (
                        arr.rig.clone(),
                        arr.artist.clone(),
                        arr.title.clone(),
                        arr.is_bass,
                    );
                    let part_name = part_name.unwrap_or_else(|| arr.name.clone());
                    let stop3 = stop.clone();
                    let rig = std::thread::Builder::new()
                        .name("qrs-song-rig".into())
                        .spawn(move || {
                            // (P56.2: boards on captures take a few tenths of a second each: several at once, and kept)
                            let hint = crate::captures::auto::SongHint::new(&tones.artist, &tones.title);
                            let own: Vec<usize> = first
                                .iter()
                                .copied()
                                .filter(|i| {
                                    let key = tones.rig.get(*i).map_or("", |t| &t.key);
                                    !crate::pedalboard::is_changed(&kept, &sid, &part_name, key)
                                })
                                .collect();
                            crate::captures::warm_song(&tones.rig, &hint, &own);
                            if wanted(&stop3).is_err() {
                                return;
                            }
                            for (i, t) in tones.rig.iter_mut().enumerate() {
                                if !first.contains(&i) {
                                    t.played = None;
                                }
                            }
                            crate::pedalboard::SongRig::warm(&tones, &sid, &part_name, &kept);
                            crate::captures::levels::save();
                        })
                        .ok();
                    wanted(&stop)?;
                    // lyrics are a nice-to-have: never block the song on them
                    let lyrics = pkg.load_lyrics().unwrap_or_default();
                    let mut audio_error = String::new();
                    let go = || wanted(&stop).is_ok(); // (the longest step: it stops part way too, R3 L9)
                    // a stemmed feedpak: every stem (one that won't decode falls back to the single-stem path)
                    let stems = match (rate, qrs_formats::song_audio::song_stems(&mut pkg)) {
                        (Some(rate), Ok(Some((stems, full)))) => {
                            match StemSet::decode_while(rate, stems, full, &go) {
                                Ok(set) => Some(std::sync::Arc::new(set)),
                                Err(e) => {
                                    crate::applog::write(&format!("{}: stems: {e}", entry.path));
                                    None
                                }
                            }
                        }
                        _ => None,
                    };
                    wanted(&stop)?;
                    let song = match rate {
                        None => None,
                        Some(_) if stems.is_some() => stems.as_ref().map(|s| s.mix(&s.default_mix())),
                        Some(rate) => match qrs_formats::song_audio::song_audio(&mut pkg, false) {
                            Ok(Some(enc)) => {
                                match decode_song_while(&enc, rate, &go).map_err(|e| e.to_string()) {
                                    Ok(b) => Some(b),
                                    Err(e) => {
                                        audio_error = e;
                                        None
                                    }
                                }
                            }
                            Ok(None) => {
                                audio_error = "the song has no audio".into();
                                None
                            }
                            Err(e) => {
                                audio_error = e.to_string();
                                None
                            }
                        },
                    };
                    wanted(&stop)?;
                    let others = guess.and_then(|h| h.join().ok()).unwrap_or_default();
                    if let Some(h) = rig {
                        let _ = h.join();
                    }
                    let key = keyguess::key_of_parts(keyguess::part_weights(&arr).into_iter().chain(others));
                    Ok(Loaded {
                        g,
                        entry,
                        part: part_key,
                        arr,
                        lyrics,
                        song,
                        stems,
                        audio_error,
                        key,
                        ladder,
                    })
                })();
                let _ = tx.send(res);
            })
            .ok();
        Loading {
            title,
            started: Instant::now(),
            rx,
            stub: None,
            cancel,
        }
    }

    #[cfg(test)]
    fn stub_for_test() -> Loading {
        let (tx, rx) = channel();
        Loading {
            title: String::new(),
            started: Instant::now(),
            rx,
            stub: Some(tx),
            cancel: Default::default(),
        }
    }

    #[cfg(feature = "shots")]
    /// A loading card that never finishes (screenshot mode).
    pub fn stub(title: &str) -> Loading {
        let (tx, rx) = channel();
        Loading {
            title: title.into(),
            started: Instant::now(),
            rx,
            stub: Some(tx),
            cancel: Default::default(),
        }
    }

    #[cfg(feature = "shots")]
    pub fn is_stub(&self) -> bool {
        self.stub.is_some()
    }

    /// The result once it's ready. A loader that ended without one (it panicked) is an error, not "Loading" for
    /// ever (P61).
    pub fn poll(&self) -> Option<Result<Loaded, String>> {
        use std::sync::mpsc::TryRecvError;
        match self.rx.try_recv() {
            Ok(res) => Some(res),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(
                "something went wrong while reading it (quickrs.log says more)".into(),
            )),
        }
    }

    /// The song's title on a raised card, with three lights taking turns to come on (laid out in the Python app's
    /// whole pixels, as the library).
    pub fn draw(&self, p: &Painter, area: Rect) {
        let th = t();
        let ctx = p.ctx();
        let (w, h) = (ipx(area.width()), ipx(area.height()));
        let tw = text::width(ctx, &self.title, Style::new(22.0, 800, th.text)).min(trunc_px(w * 0.6));
        let (cw, ch) = (px(300.0).max(tw + px(52.0)), px(150.0));
        // card.center = (w // 2, h // 2)
        let card = Rect::from_min_size(
            area.min
                + vec2(
                    pixels((w / 2.0).floor() as f32) - snap(cw / 2.0),
                    pixels((h / 2.0).floor() as f32) - snap(ch / 2.0),
                ),
            vec2(cw, ch),
        );
        paint::raised(p, card, Some(26.0), 8.0, Fill::Base, 0.0);
        let mid = centerx(card);
        txt(
            p,
            &self.title,
            pos2(mid, card.min.y + px(26.0)),
            22.0,
            th.text,
            800,
            Align2::CENTER_TOP,
            Some(card.width() - px(52.0)),
        );
        let lit = (self.started.elapsed().as_secs_f32() * 3.0) as usize % 3;
        for i in 0..3 {
            let c = pos2(mid - px(24.0) + i as f32 * px(24.0), card.min.y + px(80.0));
            if i == lit {
                paint::led(p, c, 12.0, th.accent);
            } else {
                paint::dot(p, c, 6.0, th.unlit);
            }
        }
        txt(
            p,
            "Loading…",
            pos2(mid, card.max.y - px(24.0)),
            14.0,
            th.caption,
            500,
            Align2::CENTER_BOTTOM,
            None,
        );
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Round 2 L4 and L6: a card that goes stops its loader, and the tones are measured at the tempo of the song
    /// being opened.
    #[test]
    fn a_card_that_goes_stops_its_loader_and_the_song_s_tempo_is_set_while_loading() {
        let l = Loading::stub_for_test();
        let cancel = l.cancel.clone();
        assert!(wanted(&cancel).is_ok());
        drop(l);
        assert!(wanted(&cancel).is_err());

        let root = tempfile::tempdir().unwrap();
        let song = root.path().join("x.feedpak");
        std::fs::create_dir_all(&song).unwrap();
        let manifest = "title: t\nartist: a\nduration: 20\narrangements:\n  - {id: lead, file: lead.json}\n";
        std::fs::write(song.join("manifest.yaml"), manifest).unwrap();
        // (93 to the minute: no other test's)
        let beats: Vec<String> = (0..16)
            .map(|i| format!(r#"{{"time":{},"measure":-1}}"#, f64::from(i) * 60.0 / 93.0))
            .collect();
        let chart = format!(
            r#"{{"beats":[{}],"notes":[{{"t":1,"s":1,"f":3}}]}}"#,
            beats.join(",")
        );
        std::fs::write(song.join("lead.json"), chart).unwrap();
        let entry = SongEntry {
            path: song.to_string_lossy().into_owned(),
            ..Default::default()
        };
        // (the tempo is the process's: another test may set it in between, so a few tries)
        let at_its_tempo = (0..5).any(|_| {
            let l = Loading::start(
                0,
                &entry,
                "lead",
                &Keys::default(),
                None,
                &Default::default(),
                true,
            );
            let t = Instant::now();
            loop {
                if let Some(r) = l.poll() {
                    // (or it has begun a song of its own, which makes this loader an old one)
                    match r {
                        Ok(_) => break (qrs_audio::board::tempo() - 93.0).abs() < 0.5,
                        Err(e) => assert!(e.to_string().contains("not wanted"), "{e}"),
                    }
                    break false;
                }
                assert!(t.elapsed().as_secs() < 30);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        });
        assert!(at_its_tempo);
    }

    /// R3 L9: a loader still on its way out never puts its song's tempo over the next one's.
    #[test]
    fn an_older_loader_doesnt_set_the_tempo() {
        let live = std::sync::atomic::AtomicBool::new(false);
        // (other tests load songs too: one that begins in between makes this one old as well)
        let ok = (0..50).any(|_| {
            let mine = {
                let mut n = newest();
                *n += 1;
                *n
            };
            set_tempo(mine, &live, 91.0).is_ok()
        });
        assert!(ok);
        let old = {
            let mut n = newest();
            *n += 1;
            *n - 1
        };
        assert!(set_tempo(old, &live, 57.0).is_err());
        assert!((qrs_audio::board::tempo() - 57.0).abs() > 0.5);
    }

    /// P61: a loader thread that died used to leave the loading card up for good.
    #[test]
    fn a_dead_loader_is_an_error() {
        let (tx, rx) = channel();
        let l = Loading {
            title: "Song".into(),
            started: Instant::now(),
            rx,
            stub: None,
            cancel: Default::default(),
        };
        assert!(l.poll().is_none());
        std::thread::spawn(move || {
            let _tx = tx;
            panic!("a loader that dies");
        })
        .join()
        .unwrap_err();
        assert!(l.poll().is_some_and(|r| r.is_err()));
    }
}
