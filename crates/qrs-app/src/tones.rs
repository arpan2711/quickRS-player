//! The guitar tone in config.json, in the Python app's keys (so both apps read the same file): `tone_v2` is the
//! tone's name ("as is", "clean", "crunch", "lead", "custom"; quickRS adds "bass", "acoustic" and "board", which
//! the Python app reads as "as is") and `tone_custom` the custom tone's knobs (port of the tone half of
//! rsplay/settingsview.py and engine.TONES). The Python app's saved tones (`tone_presets`, `tone_preset`) stay in the
//! file untouched (D557). The pedalboard's own keys are in `pedalboard.rs` (D26).
//!
//! `tone_v2` is the tone outside songs: the menus, Home, nothing playing. A song keeps it too, until its own tones are
//! asked for (`songs_own`, D1112): then the rig plays them in songs, and leaving puts `tone_v2` back.

use qrs_audio::tone::{KNOBS, Preset, ToneParams, ToneSpec};
use qrs_library::Config;
use serde_json::{Map, Value};

/// Every tone, in the order the settings page shows them.
pub const TONES: [&str; 8] = [
    "as is", "board", "clean", "crunch", "lead", "bass", "acoustic", "custom",
];
/// What the T key steps through (not Custom: no screen edits it since P54.5).
const CYCLE: [&str; 5] = ["as is", "board", "clean", "crunch", "lead"];
/// Songs play their own tones although the tone outside them isn't the rig (absent: off).
pub const SONGS_OWN: &str = "tone_songs_own";

pub fn label(name: &str) -> &'static str {
    match name {
        "clean" => "Clean",
        "crunch" => "Crunch",
        "lead" => "Lead",
        "bass" => "Bass",
        "acoustic" => "Acoustic",
        "custom" => "Custom",
        "board" => "Rig",
        _ => "As is",
    }
}

pub fn name_of(spec: &ToneSpec) -> &'static str {
    match spec {
        ToneSpec::AsIs => "as is",
        ToneSpec::Preset { preset } => match preset {
            Preset::Clean => "clean",
            Preset::Crunch => "crunch",
            Preset::Lead => "lead",
            Preset::Bass => "bass",
            Preset::Acoustic => "acoustic",
        },
        ToneSpec::Custom { .. } => "custom",
        ToneSpec::Board { .. } => "board",
    }
}

pub fn spec_of(name: &str, custom: ToneParams) -> ToneSpec {
    let preset = |preset| ToneSpec::Preset { preset };
    match name {
        "clean" => preset(Preset::Clean),
        "crunch" => preset(Preset::Crunch),
        "lead" => preset(Preset::Lead),
        "bass" => preset(Preset::Bass),
        "acoustic" => preset(Preset::Acoustic),
        "custom" => ToneSpec::Custom { params: custom },
        "board" => ToneSpec::Board {
            board: qrs_audio::board::preset("Clean").expect("ready-made"),
        },
        _ => ToneSpec::AsIs,
    }
}

/// The tone named, with the pedalboard as config.json keeps it.
pub fn spec_for(cfg: &Config, name: &str) -> ToneSpec {
    if name == "board" {
        return ToneSpec::Board {
            board: crate::pedalboard::my_board(cfg),
        };
    }
    spec_of(name, custom(cfg))
}

/// The tone after this one on the T key.
pub fn next(name: &str) -> &'static str {
    match CYCLE.iter().position(|t| *t == name) {
        Some(i) => CYCLE[(i + 1) % CYCLE.len()],
        None => CYCLE[0],
    }
}

/// The custom tone's knobs (defaults where config.json has none).
pub fn custom(cfg: &Config) -> ToneParams {
    cfg.get("tone_custom")
        .map(ToneParams::from_json)
        .unwrap_or_default()
}

/// The knobs as the Python app stores them (rounded to 3 places, its knob step).
pub fn params_json(p: &ToneParams) -> Value {
    let mut m = Map::new();
    for (k, ..) in KNOBS {
        let v = p.get(k).unwrap_or(0.0) as f64;
        m.insert(k.into(), Value::from((v * 1000.0).round() / 1000.0));
    }
    Value::Object(m)
}

/// The tone named in config.json.
pub fn current(cfg: &Config) -> ToneSpec {
    spec_for(cfg, &cfg.str("tone_v2", "as is"))
}

/// The name of the tone outside songs.
pub fn outside(cfg: &Config) -> &'static str {
    name_of(&spec_of(&cfg.str("tone_v2", "as is"), ToneParams::default()))
}

/// Its words on the screen: the rig is your own sound there.
pub fn outside_label(cfg: &Config) -> &'static str {
    match outside(cfg) {
        "board" => "Your sound",
        n => label(n),
    }
}

/// Whether songs play their own tones: the rig follows them, or they were asked for over another tone.
pub fn songs_own(cfg: &Config) -> bool {
    if outside(cfg) == "board" {
        crate::pedalboard::follow(cfg) && !crate::pedalboard::always_mine(cfg)
    } else {
        cfg.bool(SONGS_OWN, false)
    }
}

/// Songs play their own tones, or (off) the tone outside them.
pub fn set_songs_own(cfg: &mut Config, on: bool) {
    crate::pedalboard::set_always_mine(cfg, false);
    let rig = outside(cfg) == "board";
    if on || rig {
        crate::pedalboard::set_follow(cfg, on);
    }
    if on && !rig {
        cfg.set(SONGS_OWN, true);
    } else {
        cfg.remove(SONGS_OWN);
    }
}

/// A tone picked: outside songs and in them.
pub fn store(cfg: &mut Config, spec: &ToneSpec) {
    cfg.set("tone_v2", name_of(spec));
    cfg.remove(SONGS_OWN);
    if let ToneSpec::Custom { params } = spec {
        cfg.set("tone_custom", params_json(params));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(json: &str) -> Config {
        let dir = std::env::temp_dir().join(format!("qrs-tones-{}-{}", std::process::id(), json.len()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("config.json");
        std::fs::write(&path, json).unwrap();
        Config::load(path)
    }

    #[test]
    fn reads_the_python_keys() {
        let c = cfg(r#"{"tone_v2": "custom", "tone_custom": {"drive": 20.0, "gate": -60}}"#);
        match current(&c) {
            ToneSpec::Custom { params } => {
                assert_eq!(params.drive, 20.0);
                assert_eq!(params.gate, -60.0);
                assert_eq!(params.room, ToneParams::default().room);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(current(&cfg("{}")), ToneSpec::AsIs);
        assert_eq!(name_of(&current(&cfg(r#"{"tone_v2": "lead"}"#))), "lead");
    }

    #[test]
    fn stores_and_cycles() {
        let mut c = cfg("{}");
        let mut p = ToneParams::default();
        p.set("delay", 0.25);
        store(&mut c, &ToneSpec::Custom { params: p });
        assert_eq!(c.str("tone_v2", ""), "custom");
        assert_eq!(custom(&c).delay, 0.25);
        assert_eq!(next("lead"), "as is");
        assert_eq!(next("custom"), "as is");
        assert_eq!(next("as is"), "board");
        assert_eq!(next("bass"), "as is");
        for t in TONES {
            assert_eq!(name_of(&spec_of(t, p)), t);
        }
    }

    /// D1112: a tone picked is kept in songs; their own can be asked for over it, and the pick after that wins again.
    #[test]
    fn songs_keep_the_tone_picked_until_their_own_is_asked_for() {
        let mut c = cfg(r#"{"tone_v2": "clean", "board_follow": false}"#);
        assert!(!songs_own(&c));
        set_songs_own(&mut c, true);
        assert!(songs_own(&c) && crate::pedalboard::follow(&c));
        assert_eq!(outside(&c), "clean");
        store(&mut c, &spec_of("lead", ToneParams::default()));
        assert!(!songs_own(&c) && c.get(SONGS_OWN).is_none());
        // (on the rig: its own switch, as before)
        store(&mut c, &spec_of("board", ToneParams::default()));
        assert!(songs_own(&c));
        set_songs_own(&mut c, false);
        assert!(!songs_own(&c) && !crate::pedalboard::follow(&c));
        assert_eq!(outside_label(&c), "Your sound");
        // (your sound kept on every song from the card: Settings says so)
        set_songs_own(&mut c, true);
        crate::pedalboard::set_always_mine(&mut c, true);
        assert!(!songs_own(&c));
    }
}
