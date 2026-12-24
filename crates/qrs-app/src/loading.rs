//! Opening a song in the background: the chart, the lyrics and the song's audio (decoded at the engine's rate; a
//! stemmed feedpak's stems each decoded and mixed as the pack sets them, P20.3), with the loading card meanwhile
//! (port of rsplay/app.py `open_song` / `draw_loading`).

use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use eframe::egui;
use egui::{Align2, Painter, Rect, pos2, vec2};
use qrs_audio::decode::{SongBuffer, decode_song};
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
    pub key: Option<qrs_analysis::keyguess::Key>,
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
}

impl Loading {
    /// Start reading row `g`'s song `e` (part `part`), decoding its audio at `rate` (None: no engine, no audio).
    pub fn start(g: usize, e: &SongEntry, part: &str, keys: &Keys, rate: Option<u32>) -> Loading {
        let (tx, rx) = channel();
        let (entry, part_key, keys) = (e.clone(), part.to_string(), keys.clone());
        let title = e.display_title();
        std::thread::Builder::new()
            .name("qrs-open-song".into())
            .spawn(move || {
                let res = (|| -> Result<Loaded, String> {
                    let sk = (!entry.song_key.is_empty()).then_some(entry.song_key.as_str());
                    let mut pkg = Package::open(&entry.path, &keys, sk).map_err(|e| e.to_string())?;
                    let (arr, ladder) = pkg.load_ladder(Some(&part_key), 1.0).map_err(|e| e.to_string())?;
                    // the song's key from every part (a part that won't load is left out), the other parts read from
                    // a second copy of the package on another thread while this one decodes the audio (D636)
                    let others: Vec<_> = pkg
                        .arrangements
                        .iter()
                        .filter(|i| i.key != part_key)
                        .cloned()
                        .collect();
                    let (path, sk2, keys2) = (entry.path.clone(), sk.map(str::to_string), keys.clone());
                    let guess = std::thread::Builder::new()
                        .name("qrs-song-key".into())
                        .spawn(move || -> Vec<Arrangement> {
                            if others.is_empty() {
                                return Vec::new();
                            }
                            let Ok(mut pkg) = Package::open(&path, &keys2, sk2.as_deref()) else {
                                return Vec::new();
                            };
                            others.iter().filter_map(|i| pkg.load_info(i, 1.0).ok()).collect()
                        })
                        .ok();
                    // the song's tone boards made and measured (their loudness: a few board renders, ~150 ms that froze
                    // the player's first frame) on another thread too, so the player's own `SongRig::new` finds them
                    // measured (D634)
                    let mut tones = Arrangement::default();
                    (tones.rig, tones.artist, tones.title) =
                        (arr.rig.clone(), arr.artist.clone(), arr.title.clone());
                    let rig = std::thread::Builder::new()
                        .name("qrs-song-rig".into())
                        .spawn(move || {
                            crate::pedalboard::SongRig::new(&tones, "", "", &Default::default());
                        })
                        .ok();
                    // lyrics are a nice-to-have: never block the song on them
                    let lyrics = pkg.load_lyrics().unwrap_or_default();
                    let mut audio_error = String::new();
                    // a stemmed feedpak: every stem (one that won't decode falls back to the single-stem path)
                    let stems = match (rate, qrs_formats::song_audio::song_stems(&mut pkg)) {
                        (Some(rate), Ok(Some((stems, full)))) => match StemSet::decode(rate, stems, full) {
                            Ok(set) => Some(std::sync::Arc::new(set)),
                            Err(e) => {
                                crate::applog::write(&format!("{}: stems: {e}", entry.path));
                                None
                            }
                        },
                        _ => None,
                    };
                    let song = match rate {
                        None => None,
                        Some(_) if stems.is_some() => stems.as_ref().map(|s| s.mix(&s.default_mix())),
                        Some(rate) => match qrs_formats::song_audio::song_audio(&mut pkg, false) {
                            Ok(Some(enc)) => match decode_song(&enc, rate).map_err(|e| e.to_string()) {
                                Ok(b) => Some(b),
                                Err(e) => {
                                    audio_error = e;
                                    None
                                }
                            },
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
                    let others = guess.and_then(|h| h.join().ok()).unwrap_or_default();
                    if let Some(h) = rig {
                        let _ = h.join();
                    }
                    let key = qrs_analysis::keyguess::parts_key(std::iter::once(&arr).chain(others.iter()));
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
        }
    }

    #[cfg(feature = "shots")]
    pub fn is_stub(&self) -> bool {
        self.stub.is_some()
    }

    /// The result once it's ready.
    pub fn poll(&self) -> Option<Result<Loaded, String>> {
        self.rx.try_recv().ok()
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
