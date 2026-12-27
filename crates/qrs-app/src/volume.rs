//! One scale for the volumes (P57.5, P57.14, D730): the player's GUITAR, SONG and MASTER knobs and the amp room's
//! OUTPUT show a level the same way, percent on the face and dB in the hint. The guitar goes to 200 %, the song
//! and the master to 100 %. (Linear gain, as the knobs always were: a new taper would move every saved level.)

/// The guitar's top (config `guitar_volume`): twice its sound's own level.
pub const GUITAR_MAX: f32 = 2.0;

/// The config key of the master volume (P57.14: a new key, 0-1, default 1; the Python app's keys are untouched).
pub const MASTER_KEY: &str = "master_volume";

/// The song's volume on a new install (config `volume`; the guitar's stays 0.8). At equal knobs the guitar sat 1.8 LU under
/// the recording on 40 songs (the round 3 review), and the owner's own blind pick was 3 to 5 over it: 3.3 dB less song
/// puts it about 1.5 over.
pub const NEW_SONG: f64 = 0.55;

/// A first start with no song volume from anywhere (the Python app's is kept): `NEW_SONG`. An install that has run before
/// keeps its knobs, set or not: nobody's mix moves under them.
pub fn new_install(cfg: &mut qrs_library::Config, first_run: bool) {
    if first_run && cfg.get("volume").is_none() {
        cfg.set("volume", NEW_SONG);
    }
}

/// A level as set: clamped to `0..=max` and rounded to whole percent, as saved.
pub fn level(g: f32, max: f32) -> f32 {
    (g.clamp(0.0, max) * 100.0).round() / 100.0
}

/// "80%" (what the face says).
pub fn pct(g: f32) -> String {
    format!("{}%", (g * 100.0).round() as i64)
}

/// "−1.9 dB", "+3.5 dB" or "off" (what the hint says).
pub fn db(g: f32) -> String {
    if g < 1e-3 {
        "off".into()
    } else {
        let d = 20.0 * g.log10();
        if d.abs() < 0.05 {
            "0.0 dB".into()
        } else {
            format!("{}{:.1} dB", if d < 0.0 { "\u{2212}" } else { "+" }, d.abs())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Round 3: only a new install gets the quieter song; a config that was there keeps the 0.8 it never wrote down.
    #[test]
    fn only_a_new_install_starts_with_the_song_lower() {
        let dir = std::env::temp_dir().join(format!("qrs-vol-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut new = qrs_library::Config::load(dir.join("none.json"));
        new_install(&mut new, true);
        assert_eq!(new.f64("volume", 0.8), NEW_SONG);
        let mut old = qrs_library::Config::load(dir.join("none.json"));
        new_install(&mut old, false);
        assert_eq!(old.f64("volume", 0.8), 0.8);
        let mut python = qrs_library::Config::load(dir.join("none.json"));
        python.set("volume", 0.3);
        new_install(&mut python, true);
        assert_eq!(python.f64("volume", 0.8), 0.3);
    }

    #[test]
    fn a_level_reads_in_percent_and_in_db() {
        assert_eq!(pct(0.8), "80%");
        assert_eq!(pct(1.5), "150%");
        assert_eq!(db(1.0), "0.0 dB");
        assert_eq!(db(0.5), "\u{2212}6.0 dB");
        assert_eq!(db(2.0), "+6.0 dB");
        assert_eq!(db(0.0), "off");
        assert_eq!(level(2.7, GUITAR_MAX), 2.0);
        assert_eq!(level(1.234, GUITAR_MAX), 1.23);
        assert_eq!(level(1.5, 1.0), 1.0);
    }
}
