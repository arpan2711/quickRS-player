//! Settings › Experimental (D1097): features that are off until asked for. Off, nothing of them shows: with
//! `LEVELS` off every chart is whole (no ladder is even read), and what a song's levels had come to stays in
//! progress.json for when they're turned on again.

use qrs_library::Config;

/// Config: difficulty levels (the DIFFICULTY slider, phrases that step up as you play).
pub const LEVELS: &str = "exp_levels";
/// Config: the Teacher card, and its panel in the full screens.
pub const TEACHER: &str = "exp_teacher";

pub fn levels(cfg: &Config) -> bool {
    cfg.bool(LEVELS, false)
}

pub fn teacher(cfg: &Config) -> bool {
    cfg.bool(TEACHER, false)
}

/// Said when a key asks for the levels while they're off.
pub const LEVELS_OFF: &str = "Difficulty levels are off: every note shows";
pub const WHERE: &str = "  \u{b7}  Settings \u{203a} Experimental";
