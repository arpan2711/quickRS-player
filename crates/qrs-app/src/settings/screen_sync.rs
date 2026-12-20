//! Settings > Timing's Screen: "line them up" (the calibration plan of 2026-12-17; it replaces the timing tool's
//! screen run, which had the player strum to dots and so measured their feel too). A click plays on the jam every
//! `PERIOD` seconds and a light flashes with it; the player slides the flash earlier or later until the two happen
//! together, and Use this keeps it as `display_offset`. No guitar: it's the eye against the ear, nothing else.
//!
//! The slider is the picture's shift (`pick`, ms, - earlier): the flash shows while the jam's beat heard at
//! `now - pick` is in its first `FLASH` seconds, the way the player draws the chart at `position + display_offset`
//! (`timing_cal::draw_now`), so `display_offset = -pick`.

use std::sync::Arc;

use qrs_audio::Engine;
use qrs_audio::clock::now_ns;
use qrs_audio::jam::{ClickParams, DrumParams};

use super::balance::JamSaved;

/// The click's period (s): 75 bpm, slow enough to judge each one.
pub const PERIOD: f64 = 0.8;
/// How long the light stays lit (s).
pub const FLASH: f64 = 0.09;
/// The slider's range and step (ms).
pub const RANGE_MS: f64 = 150.0;
pub const STEP_MS: f64 = 5.0;

/// The words the card uses.
pub const INTRO: &str = "Line up the picture with the sound. Press Start, then move the slider until the flash and \
                         the click happen together. No guitar needed.";
pub const TV_TIP: &str = "On a TV? Turn on its Game Mode first: it can cut the picture's delay a lot.";

/// The click playing, the jam put back when it's dropped (Stop, another page, Settings closed).
pub(super) struct Sync {
    engine: Arc<Engine>,
    saved: Option<JamSaved>,
}

impl Sync {
    pub(super) fn start(engine: Arc<Engine>) -> Sync {
        let saved = JamSaved::of(&engine);
        if engine.jam().running {
            engine.jam_stop();
        }
        engine.set_backing(None);
        engine.set_drums(DrumParams {
            on: false,
            ..saved.drums()
        });
        engine.set_click(ClickParams {
            on: true,
            accent: false,
            volume: 0.8,
        });
        engine.set_jam_meter(4);
        engine.set_jam_tempo(60.0 / PERIOD);
        engine.jam_play(0);
        Sync {
            engine,
            saved: Some(saved),
        }
    }

    /// Whether the light is lit now, with the picture shifted `pick_ms`.
    pub(super) fn lit(&self, pick_ms: f64) -> bool {
        let clock = self.engine.jam_clock();
        if !clock.playing {
            return false;
        }
        let at = (now_ns() as i64 - (pick_ms * 1e6) as i64).max(0) as u64;
        lit_at(clock.at(at))
    }
}

impl Drop for Sync {
    fn drop(&mut self) {
        if let Some(s) = self.saved.take() {
            s.restore(&self.engine);
        }
    }
}

/// Whether a beat heard at `beat` (the jam's beats, one per `PERIOD`) is within the flash.
pub fn lit_at(beat: f64) -> bool {
    beat >= 0.0 && (beat - beat.floor()) * PERIOD < FLASH
}

/// The slider's position (0..1) as the picture's shift (ms, to `STEP_MS`).
pub fn pick_of(u: f32) -> f64 {
    let ms = -RANGE_MS + 2.0 * RANGE_MS * f64::from(u.clamp(0.0, 1.0));
    (ms / STEP_MS).round() * STEP_MS
}

/// The picture's shift (ms) as the slider's position.
pub fn u_of(pick_ms: f64) -> f32 {
    ((pick_ms.clamp(-RANGE_MS, RANGE_MS) + RANGE_MS) / (2.0 * RANGE_MS)) as f32
}

/// The shift as the card says it: "in step with the sound", "20 ms earlier", "15 ms later".
pub fn pick_words(pick_ms: f64) -> String {
    let ms = pick_ms.round();
    if ms == 0.0 {
        "in step with the sound".into()
    } else {
        format!(
            "{:.0} ms {}",
            ms.abs(),
            if ms < 0.0 { "earlier" } else { "later" }
        )
    }
}

/// The saved `display_offset` (s) in the card's words.
pub fn saved_words(display_offset: f64) -> String {
    if (display_offset * 1000.0).round() == 0.0 {
        "Not set: the picture is drawn in step with the sound.".into()
    } else {
        format!("Saved: picture {}.", pick_words(-display_offset * 1000.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slider_reads_in_five_ms_steps_either_way() {
        assert_eq!(pick_of(0.0), -150.0);
        assert_eq!(pick_of(0.5), 0.0);
        assert_eq!(pick_of(1.0), 150.0);
        assert_eq!(pick_of(0.51), 5.0);
        assert_eq!(pick_of(2.0), 150.0);
        for ms in [-150.0, -35.0, 0.0, 20.0, 150.0] {
            assert_eq!(pick_of(u_of(ms)), ms);
        }
    }

    #[test]
    fn the_words_say_which_way_the_picture_moves() {
        assert_eq!(pick_words(0.0), "in step with the sound");
        assert_eq!(pick_words(-20.0), "20 ms earlier");
        assert_eq!(pick_words(15.0), "15 ms later");
        // a screen that lags 30 ms: the picture drawn 30 ms earlier, display_offset +30 ms
        assert_eq!(saved_words(0.030), "Saved: picture 30 ms earlier.");
        assert!(saved_words(0.0).starts_with("Not set"));
        assert!(!INTRO.to_lowercase().contains("tune") && INTRO.contains("No guitar"));
    }

    #[test]
    fn the_light_flashes_at_the_start_of_each_beat() {
        assert!(lit_at(0.0) && lit_at(3.05) && lit_at(7.1));
        assert!(!lit_at(3.2) && !lit_at(0.5) && !lit_at(-0.95));
        // just before a click: dark
        assert!(!lit_at(4.99));
    }
}
