//! The amp room in plain words (P41.3, D171; the newcomer's review): what each unit is ("Overdrive pedal", "British
//! crunch amp", "4x12 speaker box") and a rig as one line ("Overdrive pedal → Marshall-style amp → 4x12 speaker box").
//! New code (no Python source).
//!
//! Brands (D42/D58): "Marshall-style" only in the `brands` build (`catalog::SHOW_BRANDS`); the shared build says
//! "British crunch amp".

use qrs_audio::board::{Block, Board, Kind, MODELS, catalog};

/// An amp model's style: (the maker, for the `brands` build; the style in words).
fn amp_style(id: &str) -> Option<(&'static str, &'static str)> {
    Some(match id {
        "amp_clean" => ("Fender", "American clean"),
        "amp_tweed" => ("Fender tweed", "small tweed"),
        "amp_chime" => ("Vox", "British chime"),
        "amp_crunch" => ("Marshall", "British crunch"),
        "amp_lead" => ("Marshall", "British high-gain"),
        "amp_modern" => ("Mesa", "modern high-gain"),
        "amp_bass" => ("Ampeg", "big tube bass"),
        "amp_b15" => ("Ampeg", "vintage bass"),
        "amp_bass_ss" => ("Gallien-Krueger", "punchy bass"),
        "amp_bass_tube" => ("Orange", "British bass"),
        _ => return None,
    })
}

/// An amp model in words: "Marshall-style amp" (`brands`), "British crunch amp" (shared), else "amp".
fn amp_words(id: &str) -> String {
    match amp_style(id) {
        Some((maker, _)) if catalog::SHOW_BRANDS => format!("{maker}-style amp"),
        Some((_, style)) => format!("{style} amp"),
        None => "amp".into(),
    }
}

/// A cab model's size from its id ("cab_4x12" → "4x12").
fn cab_size(id: &str) -> Option<&str> {
    let s = id.strip_prefix("cab_")?.split('_').next()?;
    s.contains('x').then_some(s)
}

/// What a model of ours is, in a newcomer's words.
pub fn model_words(id: &str) -> String {
    let Some(d) = MODELS.iter().find(|m| m.id == id) else {
        return "unit".into();
    };
    let w: &str = match (d.family(), id) {
        (_, "amp_nam") => "real amp, captured",
        (_, "pedal_nam") => "real pedal, captured",
        (_, "cab_ir") => "speaker box (IR)",
        (Kind::Amp, _) => return amp_words(id),
        (Kind::Cab, _) => {
            return match cab_size(id) {
                Some(s) if is_bass_model(id) => format!("bass {s} speaker box"),
                Some(s) if id.ends_with("_open") => format!("open-backed {s} speaker box"),
                Some(s) => format!("{s} speaker box"),
                None => "speaker box".into(),
            };
        }
        (_, "gate") => "Noise gate",
        (Kind::Dynamics, _) => "Compressor",
        (_, "boost" | "treble_boost") => "Boost pedal",
        (_, "orange" | "rodent" | "metal") => "Distortion pedal",
        (_, "bass_drive" | "bass_grind") => "Bass drive pedal",
        (Kind::Drive, _) => "Overdrive pedal",
        (_, "octave_fuzz") => "Octave fuzz pedal",
        (Kind::Fuzz, _) => "Fuzz pedal",
        (_, "acoustic") => "Acoustic simulator",
        (Kind::Eq, _) => "EQ",
        (_, "wah") => "Wah pedal",
        (_, "env_filter") => "Auto-wah",
        (_, "lofi") => "Lo-fi filter",
        (Kind::Filter, _) => "Filter",
        (_, "chorus") => "Chorus",
        (_, "flanger") => "Flanger",
        (_, "phaser") => "Phaser",
        (_, "tremolo") => "Tremolo",
        (_, "vibe") => "Vibe",
        (_, "rotary") => "Rotary speaker",
        (_, "octaver") => "Octave pedal",
        (Kind::Modulation, _) => "Modulation",
        (_, "tape_echo") => "Tape echo",
        (Kind::Delay, _) => "Delay",
        (_, "spring") => "Spring reverb",
        (_, "plate") => "Plate reverb",
        (_, "room") => "Room reverb",
        (_, "hall") => "Hall reverb",
        (Kind::Reverb, _) => "Reverb",
    };
    w.to_string()
}

/// What a unit on a board is: a model's words, a capture by the gear it stands for ("British crunch amp, captured").
pub fn unit_words(b: &Block) -> String {
    let def = b.def();
    if def.file && b.asset != 0 {
        let skin = crate::player::board::captures::skin_of(b.asset);
        let like = skin.as_deref().filter(|s| catalog::find(s).is_some());
        return match (def.id, like) {
            ("amp_nam", Some(s)) => format!("{}, captured", model_words(s)),
            ("pedal_nam", Some(s)) => format!("{}, captured", model_words(s)),
            _ => model_words(def.id),
        };
    }
    model_words(def.id)
}

/// Capitalised for the start of a line ("british crunch amp" never: the words start as written, a lower-case first
/// word gets its capital).
pub fn cap(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// A rig as one line, the units that are on: "Overdrive pedal → British crunch amp → 4x12 speaker box".
pub fn chain_words(b: &Board) -> String {
    let parts: Vec<String> = b
        .blocks
        .iter()
        .filter(|x| x.on)
        .map(|x| cap(&unit_words(x)))
        .collect();
    if parts.is_empty() {
        return "Nothing on: you hear yourself dry".into();
    }
    parts.join(" \u{2192} ")
}

/// A capture's name, short (P41.3, D172): the gear without its year, and the setting in plain words when it has one
/// ("1976 Fender Deluxe Reverb · edge SFDR Sweet Spot V4 T5 B5" → "Fender Deluxe Reverb · edge of breakup"). The
/// rest (knob settings, size, licence) is in its info card.
pub fn short_capture_name(n: &str) -> String {
    let at = [" \u{b7} ", " - ", " | "]
        .iter()
        .filter_map(|s| n.find(s).map(|i| (i, s.len())))
        .min();
    let (gear, set) = match at {
        Some((i, l)) => (&n[..i], &n[i + l..]),
        None => (n, ""),
    };
    // (no bracketed tail, no leading year)
    let gear = gear[..[" (", " [", ", "]
        .iter()
        .filter_map(|s| gear.find(s))
        .min()
        .unwrap_or(gear.len())]
        .trim();
    let gear = match gear.split_once(' ') {
        Some((y, rest)) if y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty() => rest,
        _ => gear,
    };
    let set = setting_words(set);
    let s = if set.is_empty() {
        gear.to_string()
    } else {
        format!("{gear} \u{b7} {set}")
    };
    let s = if s.chars().count() > 44 {
        gear.to_string()
    } else {
        s
    };
    if s.chars().count() > 40 {
        format!("{}\u{2026}", s.chars().take(39).collect::<String>())
    } else {
        s
    }
}

/// A capture's setting in a player's words: the first character word it has ("edge" → "edge of breakup", "crunch",
/// "clean"...), else nothing (a setting like "V4 T5 B5" or a pack's name says nothing to a newcomer).
pub(crate) fn setting_words(s: &str) -> &'static str {
    let l = s.to_lowercase();
    [
        ("edge", "edge of breakup"),
        ("breakup", "edge of breakup"),
        ("crunch", "crunch"),
        ("clean", "clean"),
        ("high gain", "high gain"),
        ("hi gain", "high gain"),
        ("hi-gain", "high gain"),
        ("lead", "lead"),
        ("dirty", "dirty"),
        ("drive", "driven"),
        ("boost", "boosted"),
        ("fuzz", "fuzz"),
    ]
    .iter()
    .filter_map(|(w, say)| l.find(w).map(|i| (i, *say)))
    .min_by_key(|x| x.0)
    .map_or("", |x| x.1)
}

/// A bass unit of ours (its id says so, or it's the bass cabs and the octaver).
pub fn is_bass_model(id: &str) -> bool {
    id.contains("bass")
        || matches!(
            id,
            "amp_b15"
                | "cab_8x10"
                | "cab_1x15"
                | "cab_4x10"
                | "cab_2x10"
                | "cab_4x15"
                | "octaver"
                | "env_filter"
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(ids: &[&str]) -> Board {
        Board::new(ids.iter().map(|id| Block::of(id).unwrap()).collect())
    }

    #[test]
    fn a_rig_reads_as_one_plain_line() {
        let s = chain_words(&board(&["green", "amp_crunch", "cab_4x12"]));
        let amp = if catalog::SHOW_BRANDS {
            "Marshall-style amp"
        } else {
            "British crunch amp"
        };
        assert_eq!(
            s,
            format!("Overdrive pedal \u{2192} {amp} \u{2192} 4x12 speaker box")
        );
        // off units aren't heard, so they aren't said
        let mut b = board(&["gate", "amp_clean", "cab_2x12", "spring"]);
        b.blocks[3].on = false;
        assert!(chain_words(&b).starts_with("Noise gate \u{2192} "));
        assert!(!chain_words(&b).contains("reverb"));
        assert_eq!(
            chain_words(&Board::default()),
            "Nothing on: you hear yourself dry"
        );
    }

    #[test]
    fn every_model_has_plain_words() {
        for d in MODELS {
            let w = model_words(d.id);
            assert!(!w.is_empty() && w != "unit", "{}", d.id);
        }
        // no brand in the shared build's words
        if !catalog::SHOW_BRANDS {
            for d in MODELS {
                assert!(!model_words(d.id).contains("Marshall"), "{}", d.id);
            }
        }
    }

    #[test]
    fn capture_names_are_short() {
        assert_eq!(
            short_capture_name("1976 Fender Deluxe Reverb \u{b7} edge SFDR Sweet Spot V4 T5 B5"),
            "Fender Deluxe Reverb \u{b7} edge of breakup"
        );
        assert_eq!(
            short_capture_name("AMPEG SVT-CL \u{b7} crunch SANS HAIRY DRIVE"),
            "AMPEG SVT-CL \u{b7} crunch"
        );
        assert_eq!(
            short_capture_name("Jekyll & Hyde - TONE3000 pack (v2)"),
            "Jekyll & Hyde"
        );
        assert_eq!(short_capture_name("SVT-CL"), "SVT-CL");
        assert!(
            short_capture_name("A very long capture name without any separators at all")
                .chars()
                .count()
                <= 40
        );
    }
}
