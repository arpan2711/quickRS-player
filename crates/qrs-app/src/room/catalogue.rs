//! Our gear as people look for it (P63.6): the four shelves of "All your gear" and what each piece does in a few words
//! (`ours`, `few_words`), found by its name, its sound, the players known for it and the records it's on. New code (no
//! Python source).

use qrs_audio::board::{Kind, MODELS, catalog};

use super::plain::is_bass_model;
use crate::player::gearinfo;

/// The four shelves.
pub const SHELVES: [&str; 4] = ["Amps", "Pedals", "Cabs", "Effects"];

/// Every piece of ours, by what it does: (its shelf, a heading, each with what it does in a few words). One of these for
/// each model, and nothing with a file of yours in it.
type Few = (&'static str, &'static str);
const OURS: &[(usize, &str, &[Few])] = &[
    (
        0,
        "Clean",
        &[
            ("amp_clean", "Huge, clean, sparkling"),
            ("amp_surrey", "Loud, clear and full"),
        ],
    ),
    (
        0,
        "Crunch",
        &[
            ("amp_tweed", "Small, warm and raw"),
            ("amp_chime", "Bright, with a chime"),
            ("amp_crunch", "The classic rock crunch"),
            ("amp_tangerine", "Thick, furry crunch"),
        ],
    ),
    (
        0,
        "Heavy and lead",
        &[
            ("amp_lead", "Tight, cutting rock"),
            ("amp_modern", "Huge, modern, heavy"),
            ("amp_cali", "Tight, singing solos"),
            ("amp_snake", "Smooth solos that hold"),
        ],
    ),
    (
        0,
        "Bass",
        &[
            ("amp_bass", "The big rock bass sound"),
            ("amp_b15", "Round, warm, vintage"),
            ("amp_bass_ss", "Clean, quick and punchy"),
            ("amp_bass_tube", "Warm, with a growl"),
        ],
    ),
    (
        1,
        "Boost and overdrive",
        &[
            ("boost", "Louder into the amp"),
            ("treble_boost", "Bite for a dark amp"),
            ("green", "Tightens a dirty amp"),
            ("blues", "Light, open dirt"),
            ("gold", "Your sound, but more"),
            ("germanium", "Soft, warm dirt"),
            ("bass_drive", "Dirty, but still deep"),
            ("bass_grind", "Bright, grinding bass"),
        ],
    ),
    (
        1,
        "Distortion",
        &[
            ("orange", "Hard and simple"),
            ("rodent", "Rough, or nearly fuzz"),
            ("metal", "A wall of gain"),
        ],
    ),
    (
        1,
        "Fuzz",
        &[
            ("round_fuzz", "Warm, woolly fuzz"),
            ("big_pi", "Smooth fuzz that sings"),
            ("bender", "Rude and buzzing"),
            ("octave_fuzz", "Fuzz, with a note above"),
            ("bass_muff", "Thick fuzz for a bass"),
        ],
    ),
    (
        1,
        "Compressors and gate",
        &[
            ("squeeze", "Evens out your picking"),
            ("opto_comp", "Gentle and smooth"),
            ("studio_comp", "Exact, with no colour"),
            ("bass_comp", "Evens out a bass"),
            ("gate", "Quiet when you stop"),
        ],
    ),
    (
        1,
        "Wah and filters",
        &[
            ("wah", "The talking pedal"),
            ("env_filter", "A wah that follows you"),
            ("lofi", "Old radio, or a phone"),
            ("acoustic", "Makes it an acoustic"),
        ],
    ),
    (1, "Octave", &[("octaver", "A note below yours")]),
    (
        1,
        "EQ",
        &[
            ("eq5", "Five quick sliders"),
            ("eq8", "Eight sliders, finer"),
            ("bass_eq8", "Eight sliders, for bass"),
            ("studio_eq", "Broad, smooth shaping"),
        ],
    ),
    (
        2,
        "Guitar cabs",
        &[
            ("cab_1x10", "Small and boxy"),
            ("cab_1x12", "Warm and direct"),
            ("cab_2x12", "Open, wide and clean"),
            ("cab_4x12", "The rock and metal cab"),
            ("cab_4x10_open", "Bright and open"),
        ],
    ),
    (
        2,
        "Bass cabs",
        &[
            ("cab_8x10", "The big stage cab"),
            ("cab_4x10", "Punchy and quick"),
            ("cab_2x10", "Small and tight"),
            ("cab_1x15", "Deep and round"),
            ("cab_4x15", "The deepest of them"),
        ],
    ),
    (
        3,
        "Chorus and movement",
        &[
            ("chorus", "Shimmer and width"),
            ("flanger", "A jet passing over"),
            ("phaser", "A slow, soft swirl"),
            ("tremolo", "It comes and goes"),
            ("vibe", "A watery throb"),
            ("rotary", "A spinning speaker"),
        ],
    ),
    (
        3,
        "Echo",
        &[
            ("analog_delay", "Dark, warm echoes"),
            ("tape_echo", "Old tape, with a wobble"),
            ("digital_delay", "Clear, exact echoes"),
            ("mod_delay", "Echoes that shimmer"),
        ],
    ),
    (
        3,
        "Reverb",
        &[
            ("room", "A small, plain room"),
            ("spring", "The splash in old amps"),
            ("plate", "Smooth and bright"),
            ("hall", "Long, for slow parts"),
        ],
    ),
];

/// What a piece of ours does, in a few words ("" for one with a file of yours in it).
pub fn few_words(id: &str) -> &'static str {
    let mut all = OURS.iter().flat_map(|g| g.2);
    all.find(|x| x.0 == id).map_or("", |x| x.1)
}

/// The shelf a model of ours is on.
pub fn shelf_of(id: &str) -> Option<usize> {
    OURS.iter().find(|g| g.2.iter().any(|x| x.0 == id)).map(|g| g.0)
}

/// Our gear that a search finds ("": all of it), by shelf and heading. A bass player's own headings come first on their
/// shelf; a kind the search names ("fuzz") before the rest.
pub fn ours(bass: bool, query: &str) -> Vec<(usize, &'static str, Vec<usize>)> {
    let q = query.trim().to_lowercase();
    let named = |g: &str, few: &str| {
        let hay = format!("{g} {few}").to_lowercase();
        q.split_whitespace().all(|w| hay.contains(w))
    };
    let mut out: Vec<(usize, &str, Vec<usize>)> = OURS
        .iter()
        .map(|(shelf, head, all)| {
            let found = all.iter().filter_map(|(id, few)| {
                let m = catalog::find(id)?;
                (q.is_empty() || model_matches(&MODELS[m], &q) || named(head, few)).then_some(m)
            });
            (*shelf, *head, found.collect::<Vec<_>>())
        })
        .filter(|g| !g.2.is_empty())
        .collect();
    let want = wanted_group(&q);
    let its = |ms: &[usize]| want.is_some_and(|g| ms.iter().any(|m| model_group(*m) == g));
    out.sort_by_key(|(shelf, head, ms)| (!its(ms), *shelf, bass && !head.contains("Bass")));
    out
}

/// What a model is searched by (P41.3, D172): its name, family, brand (the `brands` build), what it's inspired by,
/// its sound, the players known for it and the records it's heard on ("jack white", "gilmour", "seven nation army"
/// find the Big Muff), every word of the search somewhere in it.
fn model_matches(d: &qrs_audio::board::ModelDef, q: &str) -> bool {
    let info = gearinfo::info(d.id);
    let about = gearinfo::about(d.id);
    let heard = about
        .map(|a| {
            a.heard
                .iter()
                .map(|h| format!("{} {}", h.song, h.artist))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    let hay = format!(
        "{} {} {} {} {} {} {}",
        d.name,
        d.family().label(),
        if catalog::SHOW_BRANDS {
            catalog::brand(d.id)
        } else {
            ""
        },
        info.map_or("", |i| i.inspired_by),
        info.map_or("", |i| i.character),
        info.map_or(String::new(), |i| i.players.join(" ")),
        heard,
    )
    .to_lowercase();
    let flat = |s: &str| s.replace(['\'', '"', '.', ','], "");
    let hay = flat(&hay);
    q.split_whitespace().all(|w| hay.contains(&flat(w)))
}

/// The family a search names ("fuzz", "delay", "cab"...), to show first.
fn wanted_group(q: &str) -> Option<usize> {
    q.split_whitespace().find_map(|w| {
        Some(match w.trim_end_matches('s') {
            "amp" | "head" => 0,
            "cab" | "cabinet" | "speaker" => 2,
            "drive" | "overdrive" | "distortion" | "dist" | "boost" => 3,
            "fuzz" | "fuzze" => 4,
            "comp" | "compressor" | "gate" | "dynamic" => 5,
            "eq" => 6,
            "wah" | "filter" => 7,
            "chorus" | "phaser" | "flanger" | "tremolo" | "trem" | "vibe" | "modulation" => 8,
            "octave" | "pitch" => 9,
            "delay" | "echo" => 10,
            "reverb" | "verb" => 11,
            _ => return None,
        })
    })
}

/// A pitch unit (octaver, pitch shifter): a family of its own, whatever its kind.
fn is_pitch(id: &str) -> bool {
    id.contains("octav") || id.contains("pitch") || id.contains("whammy") || id.contains("harmon")
}

/// The family a model is in, by number, as `wanted_group` names them (1, 13 and 14 are the bass amps, cabs and drives).
fn model_group(m: usize) -> usize {
    let d = &MODELS[m];
    if is_pitch(d.id) {
        return 9;
    }
    match d.family() {
        Kind::Amp if is_bass_model(d.id) => 1,
        Kind::Amp => 0,
        Kind::Cab if is_bass_model(d.id) => 13,
        Kind::Cab => 2,
        Kind::Drive | Kind::Fuzz if is_bass_model(d.id) => 14,
        Kind::Drive => 3,
        Kind::Fuzz => 4,
        Kind::Dynamics => 5,
        Kind::Eq => 6,
        Kind::Filter => 7,
        Kind::Modulation => 8,
        Kind::Delay => 10,
        Kind::Reverb => 11,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_gear_is_found_by_players_and_songs_and_its_family_first() {
        let find = |q: &str| {
            let all = ours(false, q).into_iter().flat_map(|g| g.2);
            all.map(|m| MODELS[m].id).collect::<Vec<_>>()
        };
        for q in ["jack white", "Gilmour", "seven nation army"] {
            assert!(find(q).contains(&"big_pi"), "{q}: {:?}", find(q));
        }
        // "fuzz": the fuzzes first, before a drive whose words say fuzz
        assert_eq!(ours(false, "fuzz").first().map(|g| g.1), Some("Fuzz"));
        assert_eq!(wanted_group("delay pedal"), Some(10));
        assert_eq!(wanted_group("jack white"), None);
    }
}
