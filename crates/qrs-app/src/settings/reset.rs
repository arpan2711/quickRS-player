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
use crate::player::tuner_face::Face;
use crate::player::{Backdrop, LOOK_STEPS, NoteColours, gem_from};
use crate::update;

/// The config.json keys a page owns (what its reset removes).
pub fn keys(page: &str) -> &'static [&'static str] {
    match page {
        "sound" | "audio" => &[
            "volume",
            "guitar_volume",
            "monitor",
            "monitor_mic",
            crate::state::MONITOR_BY_INPUT,
            "board_drive_match",
            // the footer's master volume, and the even song levels (P61.12, D937)
            crate::volume::MASTER_KEY,
            crate::songlevel::EVEN_KEY,
            crate::songlevel::TARGET_KEY,
        ],
        // display_offset: the Screen timing (removing a missing key does nothing)
        // (timing_auto: Auto calibrate, back on)
        "timing" | "practice" => &[
            "input_offset",
            crate::timing_cal::BY_HAND_KEY,
            "av_offset",
            "display_offset",
            "countdown",
            crate::timing_cal::AUTO_KEY,
            crate::timing_cal::WAIT_KEY,
            // (or old runs would set the latency again after the next song)
            crate::timing_cal::RUNS_KEY,
        ],
        "tone" => &["tone_v2", crate::tones::SONGS_OWN, "tone_custom", "tone_preset"],
        "display" => &[
            "string_colors",
            crate::player::hints::FINGERS_KEY,
            "text_size",
            crate::motion::KEY,
            "note_view",
            "notation",
            "tiles",
            "tiles_collapsed",
            crate::player::setup_page::SETUP_FOLDED,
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
            // the floor's fret numbers (P57.2)
            "hw_fret_numbers",
        ],
        "experimental" => &[crate::experimental::LEVELS, crate::experimental::TEACHER],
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
pub const ALL: [&str; 8] = [
    "sound",
    "timing",
    "display",
    "widget",
    "library",
    "about",
    "experimental",
    "nam",
];

/// Never touched by a reset: folders, keys, scores, tones, calibration, the theme, the first-time setup's record,
/// and what was asked or told once. (Listed for the tests: no page owns one of them.)
#[cfg(test)]
pub const KEPT: [&str; 22] = [
    "nam_setup",
    "nam_songs",
    "nam_page",
    "tone3000_client_id",
    "library_dirs",
    "library_dirs_removed",
    qrs_library::config::SEARCH_RS_DLC,
    "tone_presets",
    "tone_by_input",
    "tone_by_hand",
    "input_cal",
    "theme",
    "dark_theme",
    "guitar_setup",
    "first_setup",
    "update_last_check",
    // (what's plugged in; the rig following song tones; the converter's folder; told or asked once)
    "instrument",
    "board_follow",
    "board_always_mine",
    crate::convert::CONFIG_TO,
    crate::settings::fastout::OFFER_KEY,
    crate::songlevel::TOLD_KEY,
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
/// (Tone holds the amp captures; the widget is a page again since P62.7).
pub fn groups(page: &str) -> &'static [&'static str] {
    match page {
        "display" => &["display"],
        "tone" => &["tone", "nam"],
        "sound" | "audio" => &["sound"],
        "timing" | "practice" => &["timing"],
        "about" | "updates" => &["about"],
        "library" => &["library"],
        "widget" => &["widget"],
        "experimental" => &["experimental"],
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
        // a reset widget opens on its NOTE view (P57.26, D734): written, as a config without the keys keeps the NECK
        // view it always opened on
        if *g == "widget" {
            crate::notewidget::View::Note.write(cfg);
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
        "monitor" | "select_preview" | "countdown" | "show_fingers" | update::KEY_CHECK => {
            json!(true)
        }
        "note_widget_chords" | "note_widget_hold" | "note_widget_hold_rs" | "note_widget_hold_qrs" => {
            json!(true)
        }
        // (the widget's NOTE view: what a new widget and a reset one open on, P57.26)
        "monitor_mic" | "string_colors" | "note_widget_more" | "note_widget_scale" | "note_widget"
        | "note_widget_lock" => {
            json!(false)
        }
        "hw_rs_lights" | "hw_rs_crowd" | "hw_rs_tones" | "hw_rs_sections" | "hw_rs_beats" => json!(false),
        crate::experimental::LEVELS | crate::experimental::TEACHER | crate::tones::SONGS_OWN => json!(false),
        "note_widget_heat" => json!(crate::notewidget::HEAT_DEFAULT),
        "input_offset" | "av_offset" | "display_offset" => json!(0.0),
        crate::volume::MASTER_KEY => json!(1.0),
        crate::songlevel::EVEN_KEY => json!(true),
        crate::songlevel::TARGET_KEY => json!(qrs_audio::songlevel::DEFAULT_TARGET),
        crate::timing_cal::AUTO_KEY => json!(true),
        crate::timing_cal::WAIT_KEY => json!(false),
        "nam_input_dbu" => json!(qrs_audio::board::nam::INPUT_DBU),
        "tone_v2" => json!("as is"),
        "text_size" => json!(100),
        crate::motion::KEY => json!(crate::motion::asked()),
        "note_view" => json!("guitar"),
        "hw_fret_numbers" => json!("rs"),
        update::KEY_SKIP => json!(""),
        _ => return None,
    })
}

/// A saved list of card keys that names just `keys`.
fn same_keys(v: &Value, keys: &[&str]) -> bool {
    v.as_array().is_none_or(|a| {
        a.len() == keys.len() && keys.iter().all(|k| a.iter().any(|x| x.as_str() == Some(*k)))
    })
}

/// Whether a key's saved value is what it'd be unset (numbers to a millionth; the notation's switches all on;
/// the tiles in their first order, each shown; the custom knobs where they start).
pub fn is_default(key: &str, v: &Value) -> bool {
    match key {
        // which saved tone is picked isn't a change by itself, nor are the songs timed so far
        "tone_preset" | crate::timing_cal::RUNS_KEY => true,
        // (which cards are folded, in any order)
        "tiles_collapsed" => same_keys(v, crate::player::tiles::FOLDED_AT_FIRST),
        crate::player::setup_page::SETUP_FOLDED => same_keys(v, crate::player::setup_page::FOLDED_AT_FIRST),
        "notation" => v
            .as_object()
            .is_none_or(|m| m.values().all(|x| x.as_bool() != Some(false))),
        // (every card in its first place: the setting-up cards since P60.1; an old list's Rig and Tuner entries,
        // left from when they were tiles, aren't the column's)
        "tiles" => v.as_array().is_none() || crate::player::tiles::tiles_are_default(v),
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
        for page in [
            "sound",
            "timing",
            "tone",
            "display",
            "widget",
            "library",
            "about",
            "experimental",
        ] {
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
            // (on: the default is off, so a reset has something to change)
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
        let pages = [
            "sound",
            "timing",
            "tone",
            "display",
            "widget",
            "library",
            "about",
            "experimental",
        ];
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

    /// Every config key a Settings page writes is one a page's reset removes, or is kept on purpose (P61.12, D937).
    #[test]
    fn every_key_a_page_writes_is_reset_or_kept() {
        let owned: Vec<&str> = [
            "sound",
            "timing",
            "tone",
            "display",
            "widget",
            "library",
            "about",
            "experimental",
            "nam",
        ]
        .iter()
        .flat_map(|p| keys(p).iter().copied())
        .collect();
        let known = |k: &str| owned.contains(&k) || KEPT.contains(&k);
        // written through a name, a value or a helper
        for k in [
            "volume",
            "guitar_volume",
            "monitor",
            "monitor_mic",
            crate::volume::MASTER_KEY,
            crate::songlevel::EVEN_KEY,
            crate::songlevel::TARGET_KEY,
            crate::songlevel::TOLD_KEY,
            crate::player::hints::FINGERS_KEY,
            "tiles",
            "tiles_collapsed",
            "tone_v2",
            crate::tones::SONGS_OWN,
            "tone_custom",
            "board_follow",
            "input_cal",
            "instrument",
            crate::convert::CONFIG_TO,
            crate::settings::fastout::OFFER_KEY,
            crate::timing_cal::AUTO_KEY,
            crate::timing_cal::WAIT_KEY,
            crate::timing_cal::RUNS_KEY,
            update::KEY_CHECK,
        ] {
            assert!(known(k), "{k}");
        }
        // written by name in the pages' own code: a new one fails here until it's listed
        let code = [
            include_str!("mod.rs"),
            include_str!("audio.rs"),
            include_str!("balance.rs"),
            include_str!("convert.rs"),
            include_str!("fastout.rs"),
            include_str!("guide.rs"),
            include_str!("library.rs"),
            include_str!("nam.rs"),
            include_str!("namintro.rs"),
            include_str!("pages.rs"),
            include_str!("screen_sync.rs"),
            include_str!("setup.rs"),
            include_str!("timing.rs"),
            include_str!("tone.rs"),
            include_str!("updates.rs"),
            include_str!("widget.rs"),
        ];
        let mut found = 0;
        for src in code {
            let src = src.split("mod tests {").next().unwrap_or(src);
            for lead in ["config.set(\"", "\"toggle:", "\"set:"] {
                for after in src.split(lead).skip(1) {
                    let end = after.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
                    let k = &after[..end.unwrap_or(after.len())];
                    if !k.is_empty() {
                        found += 1;
                        assert!(known(k), "{k}");
                    }
                }
            }
        }
        assert!(found > 10, "{found}");
    }

    #[test]
    fn the_volumes_and_even_levels_reset_with_sound() {
        for (k, v) in [
            (crate::volume::MASTER_KEY, json!(0.4)),
            (crate::songlevel::EVEN_KEY, json!(false)),
            (crate::songlevel::TARGET_KEY, json!(-20.0)),
        ] {
            let mut c = Config::default();
            c.set(k, v);
            assert!(differs(&c, "sound"), "{k}");
            reset(&mut c, "sound");
            assert!(c.get(k).is_none() && !differs(&c, "sound"), "{k}");
        }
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
        assert!(!p.exclusive && p.buffer.is_none());
        assert!(c.get(crate::timing_cal::RUNS_KEY).is_none());
        // the Sound page's device choice and the other pages' keys stay
        assert_eq!(p.input, before.input);
        assert_eq!(p.channel, Some(1));
        assert!(c.get("volume").is_some() && c.get("text_size").is_some() && c.get("tone_v2").is_some());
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
        c.set("tiles", json!([["score", true], ["note", true]]));
        assert!(differs(&c, "display"));
        c.set("tiles", json!([["note", false]]));
        assert!(differs(&c, "display"));
        // (the Rig and the Tuner aren't the column's since P57.16: their old entries are no change)
        c.set(
            "tiles",
            json!([["note", true], ["board", false], ["tuner", false]]),
        );
        assert!(!differs(&c, "display"));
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
        // the widget's reset is its own page's (P62.7), Tone's covers the amp captures' level (P54.5)
        c.set("note_widget_heat", json!(true));
        assert!(!differs(&c, "display") && differs(&c, "widget"));
        reset(&mut c, "display");
        assert!(c.get("note_widget_heat").is_some());
        reset(&mut c, "widget");
        assert!(c.get("note_widget_heat").is_none());
        // (the experimental switches are their page's since P62.11)
        c.set(crate::experimental::LEVELS, json!(true));
        assert!(!differs(&c, "display") && differs(&c, "experimental"));
        reset(&mut c, "experimental");
        assert!(c.get(crate::experimental::LEVELS).is_none());
        // (switched on and off again is no change)
        c.set(crate::experimental::LEVELS, json!(false));
        assert!(!differs(&c, "experimental"));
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
