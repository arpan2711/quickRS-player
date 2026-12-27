//! The ready-made rigs (P37, P63.R): what a player starts from, in the order they'd want them. The first five are one
//! ladder from clean to heavy; then flavours, then rigs that live on an effect, then odd ones; the bass set last (first
//! on a bass input). None needs a capture. Names are what saved rigs say they're based on, so a name never changes.

use super::{Block, Board};

/// The ready-made rigs: (name, board).
pub fn presets() -> Vec<(&'static str, Board)> {
    let b = |id: &str| Block::of(id).expect("catalogue model");
    let mut boards = vec![
        (
            "Clean",
            Board::new(vec![
                b("squeeze").with("sustain", 3.5).with("level", 5.5),
                b("amp_clean").with("gain", 3.5).with("treble", 6.5),
                b("cab_2x12").with("mic", 5.0),
                b("spring").with("dwell", 5.0).with("mix", 22.0),
            ]),
        ),
        (
            "Edge",
            Board::new(vec![
                b("amp_tweed").with("volume", 4.5).with("tone", 6.0),
                b("cab_1x12"),
                b("room").with("mix", 12.0),
            ]),
        ),
        (
            "Crunch",
            Board::new(vec![
                // (P38.2: a gentle gate: the Plexi at 6 raises an idle guitar's buzz ~20 dB; P41.1: after the amp,
                // keyed on the input, turning the hiss down 30 dB)
                b("amp_crunch").with("gain", 6.0).with("mid", 6.5),
                b("gate").with("threshold", -62.0).with("release", 150.0),
                b("cab_4x12").with("mic", 4.0),
                b("room").with("mix", 14.0),
            ]),
        ),
        (
            "Lead",
            Board::new(vec![
                b("green").with("drive", 3.0).with("level", 7.0),
                b("amp_lead").with("gain", 7.0),
                b("gate")
                    .with("threshold", -54.0)
                    .with("release", 120.0)
                    .with("range", -60.0),
                b("cab_4x12"),
                b("analog_delay").with("time", 380.0).with("mix", 22.0),
                b("plate").with("mix", 16.0),
            ]),
        ),
        (
            "Metal",
            Board::new(vec![
                b("green").with("drive", 0.5).with("tone", 6.0).with("level", 8.0),
                b("amp_modern").with("gain", 7.5),
                b("gate").with("threshold", -50.0).with("range", -60.0),
                b("cab_4x12").with("mic", 3.5),
            ]),
        ),
        (
            "Blues",
            Board::new(vec![
                b("blues").with("gain", 4.0),
                b("amp_tweed").with("volume", 6.0),
                b("gate").with("threshold", -62.0).with("release", 150.0),
                b("cab_1x12"),
                b("spring").with("mix", 20.0),
            ]),
        ),
        (
            "Jangle",
            Board::new(vec![
                b("amp_chime")
                    .with("gain", 4.0)
                    .with("treble", 6.5)
                    .with("cut", 3.5),
                b("cab_2x12").with("mic", 5.0),
                b("room").with("mix", 14.0),
            ]),
        ),
        (
            "Garage",
            Board::new(vec![
                b("amp_tangerine")
                    .with("gain", 5.5)
                    .with("mid", 6.0)
                    .with("bass", 6.0),
                b("gate").with("threshold", -60.0).with("release", 150.0),
                b("cab_4x12"),
                b("room").with("mix", 10.0),
            ]),
        ),
        (
            "Grunge",
            Board::new(vec![
                b("orange").with("dist", 6.5).with("tone", 5.5),
                b("amp_clean").with("gain", 3.5),
                b("gate").with("threshold", -56.0).with("range", -60.0),
                b("cab_4x12"),
            ]),
        ),
        (
            "Fuzz",
            Board::new(vec![
                b("big_pi"),
                b("amp_clean").with("gain", 5.0),
                b("gate")
                    .with("threshold", -54.0)
                    .with("release", 120.0)
                    .with("range", -60.0),
                b("cab_4x12"),
            ]),
        ),
        (
            "Thrash",
            Board::new(vec![
                b("green").with("drive", 0.5).with("level", 8.0),
                b("amp_cali").with("gain", 7.0),
                b("gate").with("threshold", -50.0).with("range", -60.0),
                b("cab_4x12").with("mic", 3.5),
            ]),
        ),
        (
            "Solo",
            Board::new(vec![
                b("amp_snake").with("gain", 7.0),
                b("gate").with("threshold", -54.0).with("range", -60.0),
                b("cab_4x12"),
                b("digital_delay")
                    .with("time", 420.0)
                    .with("repeats", 3.5)
                    .with("mix", 20.0),
                b("plate").with("mix", 14.0),
            ]),
        ),
        (
            "Chorus clean",
            Board::new(vec![
                b("squeeze").with("sustain", 3.5),
                b("chorus").with("rate", 3.0).with("depth", 6.0).with("mix", 50.0),
                b("amp_clean").with("gain", 3.5),
                b("cab_2x12"),
                b("plate").with("mix", 18.0),
            ]),
        ),
        (
            "Funk",
            Board::new(vec![
                b("squeeze").with("sustain", 5.5).with("attack", 6.0),
                b("amp_clean")
                    .with("bright", 1.0)
                    .with("gain", 3.0)
                    .with("treble", 7.0)
                    .with("mid", 4.0),
                // (the compressor brings an idle guitar's hiss up 21 dB: a gentle gate that lets go slowly)
                b("gate").with("threshold", -62.0).with("release", 150.0),
                b("cab_2x12").with("mic", 6.0),
            ]),
        ),
        (
            "Surf",
            Board::new(vec![
                b("amp_clean").with("gain", 4.0).with("treble", 7.0),
                b("cab_2x12"),
                b("tremolo").with("speed", 6.0).with("depth", 5.0),
                b("spring").with("dwell", 8.0).with("mix", 45.0),
            ]),
        ),
        (
            "Slapback",
            Board::new(vec![
                b("amp_tweed").with("volume", 5.5),
                b("cab_1x12"),
                b("tape_echo")
                    .with("time", 120.0)
                    .with("repeats", 1.5)
                    .with("mix", 35.0),
                b("spring").with("mix", 15.0),
            ]),
        ),
        (
            "Dotted 8th",
            Board::new(vec![
                b("squeeze").with("sustain", 3.0),
                b("amp_clean").with("gain", 3.5).with("treble", 6.5),
                b("cab_2x12"),
                // a dotted eighth at the song's tempo (380 ms without one)
                b("digital_delay")
                    .with("sync", 2.0)
                    .with("repeats", 4.5)
                    .with("mix", 32.0),
                b("plate").with("mix", 14.0),
            ]),
        ),
        (
            "Ambient",
            Board::new(vec![
                b("squeeze").with("sustain", 4.0),
                b("amp_clean").with("gain", 3.0),
                b("cab_2x12"),
                b("mod_delay")
                    .with("time", 480.0)
                    .with("repeats", 5.5)
                    .with("mix", 35.0),
                b("hall").with("time", 5.0).with("mix", 35.0),
            ]),
        ),
        (
            "Shoegaze",
            Board::new(vec![
                b("big_pi").with("sustain", 6.0),
                b("amp_chime").with("gain", 4.0),
                b("gate").with("threshold", -56.0).with("range", -60.0),
                b("cab_2x12"),
                b("mod_delay").with("mix", 30.0),
                b("hall").with("time", 5.0).with("mix", 45.0),
            ]),
        ),
        (
            "Vibe",
            Board::new(vec![
                b("round_fuzz").with("fuzz", 6.0),
                b("vibe").with("speed", 4.0).with("intensity", 7.0),
                b("amp_crunch").with("gain", 5.0),
                b("gate").with("threshold", -56.0).with("range", -60.0),
                b("cab_4x12"),
                b("room").with("mix", 12.0),
            ]),
        ),
        (
            "Acoustic",
            Board::new(vec![
                b("acoustic"),
                b("studio_comp").with("threshold", -22.0).with("ratio", 3.0),
                b("room").with("mix", 18.0),
            ]),
        ),
        (
            "Old radio",
            Board::new(vec![
                b("amp_tweed").with("volume", 5.0),
                b("cab_1x10"),
                b("lofi").with("type", 0.0).with("mix", 100.0),
            ]),
        ),
        (
            "Bass",
            Board::new(vec![b("bass_comp"), b("amp_bass"), b("cab_8x10")]),
        ),
        (
            "Bass Rock pick",
            Board::new(vec![
                b("bass_comp").with("compress", 5.0),
                b("amp_bass")
                    .with("gain", 5.0)
                    .with("mid", 6.5)
                    .with("freq", 800.0),
                b("cab_8x10").with("di", 40.0),
            ]),
        ),
        (
            "Bass Motown",
            Board::new(vec![
                b("opto_comp").with("peak", 5.0),
                b("amp_b15")
                    .with("volume", 3.5)
                    .with("treble", 4.0)
                    .with("bass", 6.0),
                b("cab_1x15").with("mic_type", 1.0).with("di", 30.0),
            ]),
        ),
        (
            "Bass Funk",
            Board::new(vec![
                b("env_filter")
                    .with("range", 1.0)
                    .with("mix", 70.0)
                    .with("sens", 6.0)
                    .with("boost", 6.0),
                b("amp_bass_ss").with("mid", -3.0),
                b("cab_4x10").with("di", 40.0),
            ]),
        ),
        (
            "Bass Slap",
            Board::new(vec![
                b("studio_comp")
                    .with("threshold", -24.0)
                    .with("ratio", 4.0)
                    .with("attack", 2.0)
                    .with("release", 90.0)
                    .with("makeup", 6.0),
                b("amp_bass_ss")
                    .with("contour", 1.0)
                    .with("bass", 3.0)
                    .with("treble", 4.0),
                b("cab_4x10").with("horn", 6.0).with("di", 60.0),
            ]),
        ),
        (
            "Bass Metal grind",
            Board::new(vec![
                b("gate").with("threshold", -58.0).with("range", -90.0),
                b("bass_grind")
                    .with("drive", 6.0)
                    .with("blend", 50.0)
                    .with("level", 7.0)
                    .with("grunt", 0.0)
                    .with("clean_low", 2.0),
                b("amp_bass").with("gain", 2.0),
                b("cab_4x10").with("di", 50.0),
            ]),
        ),
        (
            "Bass Dub",
            Board::new(vec![
                b("opto_comp").with("peak", 6.0),
                b("amp_bass").with("bass", 8.0).with("treble", 2.0),
                b("cab_1x15").with("high_cut", 3000.0),
                b("tape_echo").with("mix", 18.0).with("repeats", 4.5),
            ]),
        ),
        (
            "Bass Octave fuzz",
            Board::new(vec![
                b("gate").with("threshold", -60.0).with("range", -90.0),
                b("octaver").with("sub", 6.0).with("dry", 7.0),
                b("bass_muff").with("blend", 60.0),
                b("amp_bass").with("gain", 3.0),
                b("cab_8x10").with("di", 30.0),
            ]),
        ),
    ];
    // output levels: every one plays at the loudness of the song tones (`level::TARGET_LUFS` on the reference DI, a bass
    // one's on the bass's), so going from one to the next, or into a song, never jumps (P61, D923; a test holds them there)
    for (name, board) in &mut boards {
        board.level_db = match *name {
            "Clean" => 0.6,
            "Edge" => 1.8,
            "Crunch" => 3.6,
            "Lead" => 1.3,
            "Metal" => -0.7,
            "Blues" => 1.0,
            "Jangle" => 2.5,
            "Garage" => 3.1,
            "Grunge" => -3.3,
            "Fuzz" => -2.4,
            "Thrash" => 0.6,
            "Solo" => 1.4,
            "Chorus clean" => 2.5,
            "Funk" => 4.9,
            "Surf" => 2.5,
            "Slapback" => 1.2,
            "Dotted 8th" => 0.5,
            "Ambient" => 3.5,
            "Shoegaze" => -1.0,
            "Vibe" => 4.9,
            "Acoustic" => 6.3,
            "Old radio" => -2.8,
            "Bass" => 1.5,
            "Bass Rock pick" => -0.2,
            "Bass Motown" => 0.3,
            "Bass Funk" => 4.4,
            "Bass Slap" => 7.7,
            "Bass Metal grind" => 1.9,
            "Bass Dub" => -0.3,
            "Bass Octave fuzz" => -0.3,
            _ => 0.0,
        };
    }
    boards
}

/// One ready-made rig by its name.
pub fn preset(name: &str) -> Option<Board> {
    presets().into_iter().find(|p| p.0 == name).map(|p| p.1)
}

/// A starting board for a bass (P37.2): the app offers these first on a bass input.
pub fn preset_is_bass(name: &str) -> bool {
    name.starts_with("Bass")
}
