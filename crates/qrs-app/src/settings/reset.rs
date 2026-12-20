//! "Reset <page> to defaults" and "Reset all settings…" (P35.7, D92; new in quickRS): the config.json keys each page
//! owns go back to their defaults (removed, so the app's own default reads), and the device prefs the page shows
//! (config.json `audio`) are set back field by field (kept as an object: without one, the Python app's old device
//! keys would be read again on the next start). No key is renamed; the Python app reads the same file.
//!
//! Every reset keeps your song folders, RS's keys, scores, saved licks and lessons, each input's calibration
//! and the theme you picked; Reset all also keeps the tone (the choice, the custom knobs and the saved tones).

use qrs_audio::AudioPrefs;
use qrs_audio::tone::ToneParams;
use qrs_library::Config;
use serde_json::{Value, json};

use crate::player::highway_size::size_from;
use crate::player::tiles::TILES;
use crate::player::tuner_face::Face;
use crate::player::{Backdrop, LOOK_STEPS, NoteColours, gem_from};
use crate::update;

/// The config.json keys a page owns (what its reset removes).
pub fn keys(page: &str) -> &'static [&'static str] {
    match page {
        "sound" | "audio" => &["volume", "guitar_volume", "monitor", "monitor_mic"],
        // display_offset: the Screen timing, once the timing tool brings it (removing a missing key does nothing)
        // (timing_auto: Auto calibrate, back on)
        "timing" | "practice" => &[
            "input_offset",
            "av_offset",
            "display_offset",
            "countdown",
            crate::timing_cal::AUTO_KEY,
            crate::timing_cal::WAIT_KEY,
        ],
        "tone" => &["tone_v2", "tone_custom", "tone_preset"],
        "display" => &[
            "knobs",
            "string_colors",
            crate::player::hints::FINGERS_KEY,
            "text_size",
            "note_view",
            "notation",
            "tiles",
            "lyrics_next",
            "tuner_face",
            // the highway's background, note size, note colours and box size (P53.5: the confirm said "the highway")
            "hw_backdrop",
            "hw_size",
            "hw_colours",
            "hw_gem",
            // the highway's looks (P54.21)
            "hw_notes",
            "hw_shade",
            "hw_glow",
            // RS's stage data on the highway (P54.29; `highway::STAGE_KEYS`)
            "hw_rs_lights",
            "hw_rs_crowd",
            "hw_rs_tones",
            "hw_rs_sections",
            "hw_rs_beats",
        ],
        // (the note widget's place and size are kept: they're where you put it, not settings)
        "widget" => &[
            "note_widget",
            "note_widget_scale",
            "note_widget_more",
            "note_widget_chords",
            "note_widget_hold",
            "note_widget_hold_rs",
            "note_widget_hold_qrs",
            "note_widget_heat",
            "note_widget_lock",
        ],
        "library" => &["select_preview", "prefer", "recordings_dir", "takes_dir"],
        "about" | "updates" => &[update::KEY_CHECK, update::KEY_SKIP],
        // (the captures, the TONE3000 key and NAM for songs are kept: only the reference level, P37.15)
        "nam" => &["nam_input_dbu"],
        _ => &[],
    }
}

/// The pages Reset all resets (all but Tone: your tone is kept).
pub const ALL: [&str; 7] = ["sound", "timing", "display", "widget", "library", "about", "nam"];

/// Never touched by a reset: folders, keys, scores, tones, calibration, the theme, the first-time setup's record.
/// (Listed for the tests: no page owns one of them.)
#[cfg(test)]
pub const KEPT: [&str; 15] = [
    "nam_setup",
    "nam_songs",
    "nam_page",
    "tone3000_client_id",
    "library_dirs",
    "library_dirs_removed",
    qrs_library::config::SEARCH_RS_DLC,
    "tone_presets",
    "tone_by_input",
    "input_cal",
    "theme",
    "dark_theme",
    "guitar_setup",
    "first_setup",
    "update_last_check",
];

/// The device prefs a page shows, back to their defaults (Sound: the devices, the channel, the RS setup;
/// Timing: low-latency output and the buffer).
pub fn reset_prefs(prefs: &mut AudioPrefs, page: &str) {
    let d = AudioPrefs::default();
    match page {
        "sound" | "audio" => {
            prefs.input = d.input;
            prefs.output = d.output;
            prefs.channel = d.channel;
            prefs.use_rs_setup = d.use_rs_setup;
        }
        "timing" | "practice" => {
            prefs.exclusive = d.exclusive;
            prefs.buffer = d.buffer;
        }
        _ => {}
    }
}

/// The device prefs as config.json has them.
pub fn prefs_of(cfg: &Config) -> AudioPrefs {
    cfg.get("audio")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

/// The key groups a page's reset covers: its own, and since P54.5 (D208) the parts that were pages of their own
/// (Display holds the quickRS Widget card, Tone the amp captures).
pub fn groups(page: &str) -> &'static [&'static str] {
    match page {
        "display" => &["display", "widget"],
        "tone" => &["tone", "nam"],
        "sound" | "audio" => &["sound"],
        "timing" | "practice" => &["timing"],
        "about" | "updates" => &["about"],
        "library" => &["library"],
        "widget" => &["widget"],
        "nam" => &["nam"],
        _ => &[],
    }
}

/// Reset a page in `cfg` (the caller applies it to the engine and saves).
pub fn reset(cfg: &mut Config, page: &str) {
    for g in groups(page) {
        for k in keys(g) {
            cfg.remove(k);
        }
    }
    if matches!(page, "sound" | "audio" | "timing" | "practice") {
        let mut prefs = prefs_of(cfg);
        reset_prefs(&mut prefs, page);
        cfg.set("audio", serde_json::to_value(&prefs).unwrap_or_default());
    }
}

/// Reset every page but Tone.
pub fn reset_all(cfg: &mut Config) {
    for page in ALL {
        reset(cfg, page);
    }
}

/// A plain key's value when it isn't set (None: any value set is a change, as a folder is).
fn default_of(key: &str) -> Option<Value> {
    Some(match key {
        "volume" | "guitar_volume" => json!(0.8),
        "monitor" | "lyrics_next" | "select_preview" | "countdown" | "show_fingers" | update::KEY_CHECK => {
            json!(true)
        }
        "note_widget_scale"
        | "note_widget_chords"
        | "note_widget_hold"
        | "note_widget_hold_rs"
        | "note_widget_hold_qrs" => json!(true),
        "monitor_mic" | "string_colors" | "note_widget_more" | "note_widget" | "note_widget_lock" => {
            json!(false)
        }
        "hw_rs_lights" | "hw_rs_crowd" | "hw_rs_tones" | "hw_rs_sections" | "hw_rs_beats" => json!(false),
        "note_widget_heat" => json!(crate::notewidget::HEAT_DEFAULT),
        "input_offset" | "av_offset" | "display_offset" => json!(0.0),
        crate::timing_cal::AUTO_KEY => json!(true),
        crate::timing_cal::WAIT_KEY => json!(false),
        "nam_input_dbu" => json!(qrs_audio::board::nam::INPUT_DBU),
        "tone_v2" => json!("as is"),
        "knobs" => json!("amp"),
        "text_size" => json!(100),
        "note_view" => json!("piano"),
        update::KEY_SKIP => json!(""),
        _ => return None,
    })
}

/// Whether a key's saved value is what it'd be unset (numbers to a millionth; the notation's switches all on;
/// the tiles in their first order, each shown; the custom knobs where they start).
pub fn is_default(key: &str, v: &Value) -> bool {
    match key {
        // which saved tone is picked isn't a change by itself
        "tone_preset" => true,
        "notation" => v
            .as_object()
            .is_none_or(|m| m.values().all(|x| x.as_bool() != Some(false))),
        "tiles" => {
            let Some(items) = v.as_array() else {
                return true;
            };
            let saved: Vec<(&str, bool)> = items
                .iter()
                .filter_map(|i| Some((i.get(0)?.as_str()?, i.get(1)?.as_bool()?)))
                .collect();
            let first: Vec<&str> = TILES
                .iter()
                .map(|t| t.0)
                .filter(|k| saved.iter().any(|s| s.0 == *k))
                .collect();
            saved.iter().map(|s| s.0).eq(first) && saved.iter().all(|(_, on)| *on)
        }
        "tone_custom" => ToneParams::from_json(v) == ToneParams::default(),
        // (the choices as the highway and the tuner read them: an unknown word is their default too)
        "hw_backdrop" => Backdrop::parse(v.as_str().unwrap_or("")) == Backdrop::default(),
        "hw_colours" => NoteColours::parse(v.as_str().unwrap_or("")) == NoteColours::default(),
        "tuner_face" => Face::parse(v.as_str().unwrap_or("")) == Face::default(),
        "hw_notes" | "hw_shade" | "hw_glow" => LOOK_STEPS
            .iter()
            .find(|l| l.key == key)
            .is_some_and(|l| l.parse(v.as_str().unwrap_or("")) == l.default),
        // (a percentage, number or text: the step it picks against the step nothing picks)
        "hw_size" | "hw_gem" => {
            let step = |c: &Config| {
                if key == "hw_size" {
                    size_from(c)
                } else {
                    gem_from(c)
                }
            };
            let mut c = Config::default();
            c.set(key, v.clone());
            step(&c) == step(&Config::default())
        }
        _ => match (default_of(key), v.as_f64()) {
            (Some(d), Some(x)) if d.is_number() => (d.as_f64().unwrap_or(0.0) - x).abs() < 1e-6,
            (Some(d), _) => d == *v,
            (None, _) => false,
        },
    }
}

/// Whether anything a page owns is off its default (the reset link is greyed out otherwise).
pub fn differs(cfg: &Config, page: &str) -> bool {
    let prefs = prefs_of(cfg);
    let mut reset_ = prefs.clone();
    reset_prefs(&mut reset_, page);
    let keys_differ = groups(page)
        .iter()
        .flat_map(|g| keys(g).iter())
        .any(|k| cfg.get(k).is_some_and(|v| !is_default(k, v)));
    keys_differ || reset_ != prefs
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_audio::{Choice, DevicePref};
    use serde_json::json;

    fn full() -> Config {
        let mut c = Config::default();
        for page in ["sound", "timing", "tone", "display", "widget", "library", "about"] {
            for k in keys(page) {
                c.set(k, json!(1));
            }
        }
        for k in KEPT {
            c.set(k, json!("kept"));
        }
        c.set("scores_x", json!(3));
        let prefs = AudioPrefs {
            input: Choice::Device(nux()),
            channel: Some(1),
            exclusive: true,
            buffer: Some(128),
            use_rs_setup: false,
            ..Default::default()
        };
        c.set("audio", serde_json::to_value(&prefs).unwrap());
        c
    }

    fn nux() -> DevicePref {
        DevicePref {
            backend: qrs_audio::backend::Backend::Asio,
            id: "NUX Audio".into(),
            name: "NUX Audio".into(),
        }
    }

    #[test]
    fn no_page_owns_a_kept_key_and_pages_dont_share() {
        let pages = ["sound", "timing", "tone", "display", "widget", "library", "about"];
        for page in pages {
            for k in keys(page) {
                assert!(!KEPT.contains(k), "{page} resets {k}");
                for other in pages.iter().filter(|o| **o != page) {
                    assert!(!keys(other).contains(k), "{k} on {page} and {other}");
                }
            }
        }
        // the old ids reset the same as the new
        assert_eq!(keys("audio"), keys("sound"));
        assert_eq!(keys("practice"), keys("timing"));
        assert_eq!(keys("updates"), keys("about"));
        assert!(!ALL.contains(&"tone"));
    }

    #[test]
    fn a_page_reset_touches_only_its_own() {
        let mut c = full();
        let before = prefs_of(&c);
        assert!(before.exclusive && before.buffer == Some(128));
        assert!(differs(&c, "timing"));
        reset(&mut c, "timing");
        assert!(!differs(&c, "timing"));
        assert!(c.get("input_offset").is_none() && c.get("av_offset").is_none());
        let p = prefs_of(&c);
        assert!(p.exclusive == AudioPrefs::default().exclusive && p.buffer.is_none());
        // the Sound page's device choice and the other pages' keys stay
        assert_eq!(p.input, before.input);
        assert_eq!(p.channel, Some(1));
        assert!(c.get("volume").is_some() && c.get("knobs").is_some() && c.get("tone_v2").is_some());
        reset(&mut c, "sound");
        let p = prefs_of(&c);
        assert_eq!(p.input, Choice::Auto);
        assert_eq!(p.channel, None);
        assert!(p.use_rs_setup);
        assert!(c.get("volume").is_none() && c.get("monitor").is_none());
        // the prefs stay an object (or the Python app's old device keys would be read again)
        assert!(c.get("audio").is_some_and(|v| v.is_object()));
    }

    #[test]
    fn a_value_saved_at_its_default_is_no_change() {
        let mut c = Config::default();
        c.set("volume", json!(0.8));
        c.set("monitor", json!(true));
        assert!(!differs(&c, "sound"));
        c.set("volume", json!(0.5));
        assert!(differs(&c, "sound"));
        c.set("tone_v2", json!("as is"));
        c.set("tone_preset", json!("Mine"));
        c.set("tone_custom", tones_default());
        assert!(!differs(&c, "tone"));
        c.set("tone_v2", json!("custom"));
        assert!(differs(&c, "tone"));
        c.set("notation", json!({"show": true, "rests": true}));
        c.set("tiles", json!([["board", true], ["note", true], ["tuner", true]]));
        assert!(!differs(&c, "display"));
        c.set("tiles", json!([["note", true], ["board", true]]));
        assert!(differs(&c, "display"));
        c.set("tiles", json!([["board", false]]));
        assert!(differs(&c, "display"));
        c.set("tiles", json!([["board", true]]));
        c.set("notation", json!({"show": false}));
        assert!(differs(&c, "display"));
        // the highway's and the tuner's choices at their defaults (P53.5), however they were saved
        c.set("tiles", json!([["board", true]]));
        c.set("notation", json!({"show": true}));
        assert!(!differs(&c, "display"));
        for (k, v) in [
            ("hw_backdrop", json!("live")),
            ("hw_colours", json!("vivid")),
            ("tuner_face", json!(Face::default().key())),
            ("hw_size", json!(100.0)),
            ("hw_size", json!("100%")),
            ("hw_gem", json!("110")),
            ("hw_gem", json!(110)),
            ("hw_notes", json!("standard")),
            ("hw_shade", json!("standard")),
            ("hw_glow", json!("full")),
            ("hw_glow", json!("nonsense")),
            ("hw_rs_crowd", json!(false)),
            ("hw_rs_lights", json!(false)),
        ] {
            c.set(k, v.clone());
            assert!(!differs(&c, "display"), "{k} {v}");
        }
        for (k, v, back) in [
            ("hw_backdrop", json!("plain"), json!("live")),
            ("hw_colours", json!("tube"), json!("vivid")),
            ("tuner_face", json!("needle"), json!(Face::default().key())),
            ("hw_size", json!(150), json!(100)),
            ("hw_gem", json!("120"), json!(110)),
            ("hw_notes", json!("soft"), json!("standard")),
            ("hw_shade", json!("darker"), json!("standard")),
            ("hw_glow", json!("off"), json!("full")),
            // (P54.29: the light highway, the outer shades, RS's stage data)
            ("hw_backdrop", json!("light"), json!("live")),
            ("hw_backdrop", json!("fire"), json!("live")),
            ("hw_shade", json!("lightest"), json!("standard")),
            ("hw_shade", json!("darkest"), json!("standard")),
            ("hw_rs_crowd", json!(true), json!(false)),
            ("hw_rs_beats", json!(true), json!(false)),
        ] {
            c.set(k, v.clone());
            assert!(differs(&c, "display"), "{k} {v}");
            c.set(k, back);
        }
        // every switch of RS's stage data is Display's to reset, and off unset (P54.29)
        for (k, _, _) in crate::player::STAGE_KEYS {
            assert!(keys("display").contains(&k), "{k}");
            assert_eq!(default_of(k), Some(json!(false)), "{k}");
            c.set(k, json!(true));
        }
        reset(&mut c, "display");
        assert!(crate::player::STAGE_KEYS.iter().all(|k| c.get(k.0).is_none()));
        c.set("hw_size", json!(150));
        reset(&mut c, "display");
        assert!(c.get("hw_size").is_none() && !differs(&c, "display"));
        // Display's reset covers the widget card, Tone's the amp captures' level (P54.5)
        c.set("note_widget_heat", json!(true));
        assert!(differs(&c, "display") && differs(&c, "widget"));
        reset(&mut c, "display");
        assert!(c.get("note_widget_heat").is_none());
        c.set("nam_input_dbu", json!(4.0));
        assert!(differs(&c, "tone"));
        reset(&mut c, "tone");
        assert!(c.get("nam_input_dbu").is_none());
        c.set("input_offset", json!(0.0));
        assert!(!differs(&c, "timing"));
        c.set("input_offset", json!(0.03));
        assert!(differs(&c, "timing"));
    }

    fn tones_default() -> Value {
        crate::tones::params_json(&ToneParams::default())
    }

    #[test]
    fn reset_all_keeps_folders_keys_scores_and_tones() {
        let mut c = full();
        reset_all(&mut c);
        for k in KEPT {
            assert_eq!(c.str(k, ""), "kept", "{k}");
        }
        assert!(c.get("scores_x").is_some());
        assert!(c.get("tone_v2").is_some() && c.get("tone_custom").is_some());
        for page in ALL {
            assert!(!differs(&c, page), "{page}");
        }
        assert_eq!(prefs_of(&c), AudioPrefs::default());
        // a device chosen by hand is a difference
        let p = AudioPrefs {
            output: Choice::Device(nux()),
            ..Default::default()
        };
        c.set("audio", serde_json::to_value(&p).unwrap());
        assert!(differs(&c, "sound"));
        assert!(!differs(&c, "timing"));
    }
}
