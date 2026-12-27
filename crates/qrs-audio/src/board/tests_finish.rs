//! P56.1's tests: song tones finished by measuring the board that plays, the limiter at a board's end, captures that
//! build, the input trim and the plausible noise floor.

use super::finish::{self, Measured};
use super::nam::tests::tiny_capture;
use super::played::Di;
use super::tests::guitar;
use super::*;
use crate::rt::ToneProcessor;
use qrs_formats::rig::{Gear, RigTone};

const RATE: u32 = 48000;

fn gear(slot: &str, key: &str, knobs: &[(&str, f32)]) -> Gear {
    Gear {
        slot: slot.into(),
        key: key.into(),
        knobs: knobs.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
    }
}

fn tone(name: &str, desc: &[&str], volume_db: f32, gear: Vec<Gear>) -> RigTone {
    RigTone {
        key: name.into(),
        name: name.into(),
        descriptors: desc.iter().map(|d| d.to_string()).collect(),
        volume_db,
        gear,
        played: None,
    }
}

/// The tones of `tests_levels.rs` and three more (a crunch, a cranked Marshall, RS's own gate pedal).
fn fixtures() -> Vec<RigTone> {
    let ca = || gear("Cabinet", "Cab_CA412C_Ribbon_Cone", &[]);
    let tw = || gear("Cabinet", "Cab_TW112C_57_Edge", &[]);
    let ma = || gear("Cabinet", "Cab_Marshall1960TV_57_Edge", &[]);
    vec![
        tone(
            "spirit clean",
            &["CLEAN"],
            -18.0,
            vec![
                gear("Amp", "Amp_TW40", &[("Gain", 72.0), ("Treble", 60.0)]),
                gear("PostPedal1", "Pedal_SpringReverb", &[("Mix", 25.0)]),
                ca(),
            ],
        ),
        tone(
            "spirit chorus",
            &["CLEAN", "CHORUS"],
            -22.0,
            vec![
                gear("PrePedal1", "Pedal_Chorus", &[("Mix", 50.0), ("Depth", 50.0)]),
                gear("Amp", "Amp_CA85", &[("Gain", 12.0)]),
                ca(),
            ],
        ),
        tone(
            "spirit dist",
            &["DISTORTION"],
            -20.0,
            vec![
                gear("PrePedal1", "Pedal_GermaniumDrive", &[("Gain", 72.0)]),
                gear("Amp", "Amp_CA85", &[("Gain", 12.0)]),
                ca(),
            ],
        ),
        tone(
            "creep clean",
            &["CLEAN"],
            -20.0,
            vec![gear("Amp", "Amp_TW22", &[("Gain", 30.0)]), tw()],
        ),
        tone(
            "creep dist",
            &["DISTORTION"],
            -20.0,
            vec![
                gear("PrePedal1", "Pedal_MetalDistortion", &[("Gain", 80.0)]),
                gear("Amp", "Amp_TW22", &[("Gain", 30.0)]),
                tw(),
            ],
        ),
        tone(
            "hot bass",
            &["BASS", "DISTORTION"],
            -20.0,
            vec![
                gear("Amp", "Bass_Amp_CH350B", &[("Gain", 80.0)]),
                gear("PostPedal1", "Bass_Pedal_BassOverdrive", &[("Gain", 100.0)]),
                gear("Cabinet", "Bass_Cab_BT212BC_Tube_Cone", &[]),
            ],
        ),
        tone(
            "bridge lead",
            &["CLEAN"],
            -20.0,
            vec![
                gear("Amp", "Amp_CS90", &[("Gain", 40.0)]),
                gear("PostPedal1", "Pedal_RangeBooster", &[("Boost", 80.0)]),
                gear("Cabinet", "Cab_Marshall1936_57_Edge", &[]),
            ],
        ),
        tone(
            "boosted plexi",
            &["LEAD"],
            -20.0,
            vec![
                gear("PrePedal1", "Pedal_RangeBooster", &[("Boost", 80.0)]),
                gear("Amp", "Amp_MarshallPlexi", &[("Gain", 70.0)]),
                ma(),
            ],
        ),
        tone(
            "rotomod",
            &["OVERDRIVE"],
            -20.0,
            vec![gear("Amp", "Amp_CA85", &[("Gain", 1.0)]), ca()],
        ),
        tone(
            "dust bass",
            &["BASS"],
            -20.0,
            vec![
                gear("Amp", "Bass_Amp_CS75B", &[("Gain", 40.0)]),
                gear("Cabinet", "Cab_CS1120C_57_Cone", &[]),
            ],
        ),
        tone(
            "seven nation",
            &["DISTORTION"],
            -20.0,
            vec![
                gear("Amp", "Amp_AT20", &[("Gain", 50.0)]),
                gear("Cabinet", "Cab_AT1121C_57_Cone", &[]),
            ],
        ),
        tone(
            "purple haze",
            &["FUZZ"],
            -20.0,
            vec![
                gear("PrePedal1", "Pedal_OctaveUp", &[("Mix", 100.0)]),
                gear("PrePedal2", "Pedal_CaptFuzzle", &[("Gain", 85.0)]),
                gear("Amp", "Amp_MarshallPlexi", &[("Gain", 74.0)]),
                ma(),
            ],
        ),
        tone(
            "crunch",
            &["OVERDRIVE"],
            -20.0,
            vec![gear("Amp", "Amp_MarshallJCM800", &[("Gain", 35.0)]), ma()],
        ),
        tone(
            "high gain",
            &["HIGH GAIN"],
            -20.0,
            vec![gear("Amp", "Amp_MarshallJCM800", &[("Gain", 90.0)]), ma()],
        ),
        tone(
            "quiet twin",
            &["CLEAN"],
            -14.0,
            vec![gear("Amp", "Amp_CS90", &[("Gain", 10.0)]), tw()],
        ),
    ]
}

/// The fixtures that had no gate and now get one (D706), and those whose gate is deeper than D162's, with their Range, on a
/// guitar whose floor isn't measured.
const NEW_GATES: [(&str, f32); 5] = [
    // (round 3: two a dB from then, with their levels)
    ("spirit clean", -31.0),
    ("spirit dist", -23.0),
    ("creep clean", -15.0),
    ("rotomod", -11.0),
    ("seven nation", -11.0),
];
const DEEPER_GATES: [(&str, f32); 1] = [("purple haze", -31.0)];

#[test]
#[ignore]
fn print_fixtures() {
    for t in fixtures() {
        let b = rs_gear::board_for(&t);
        let mut open = b.clone();
        open.blocks.retain(|x| x.def().id != "gate");
        open.level_db = 0.0;
        let g = b.blocks.iter().find(|x| x.def().id == "gate");
        let ids: Vec<_> = b.blocks.iter().map(|x| x.def().id).collect();
        println!(
            "(\"{}\", {:.1}, {:?}), // hiss {:.1} clean {} {}",
            t.name,
            b.level_db,
            g.map(|g| (
                g.get("threshold").unwrap(),
                g.get("release").unwrap(),
                g.get("range").unwrap()
            )),
            hiss_gain_db(&open),
            rs_gear::clean_tone(&open),
            ids.join(" ")
        );
    }
}

/// The noise floor for a test (put back to "not measured" at its end).
struct Floor;

fn floor_at(db: Option<f32>) -> impl Drop {
    set_noise_floor(db);
    Floor
}

impl Drop for Floor {
    fn drop(&mut self) {
        set_noise_floor(None);
    }
}

fn gate_of(b: &Board) -> Option<(f32, f32, f32)> {
    let g = b.blocks.iter().find(|x| x.def().id == "gate")?;
    Some((g.get("threshold")?, g.get("release")?, g.get("range")?))
}

/// Our boards' level and gate as they were before P56.1 (printed by `print_fixtures` on 3f309a9; five levels since
/// round 3, 0.4 to 1.0 dB from then: the reference is on strings as a pickup hears them), and what changed: the
/// clean or barely driven tones that now get a shallow gate, and the one the level knob couldn't bring up.
#[test]
fn our_boards_keep_their_level_and_gate() {
    let _f = floor_at(None);
    type Gate = Option<(f32, f32, f32)>;
    const FIRM: Gate = Some((-54.0, 120.0, -60.0));
    const GENTLE: Gate = Some((-62.0, 150.0, -30.0));
    let before: [(&str, f32, Gate); 15] = [
        ("spirit clean", 2.1, None),
        ("spirit chorus", 6.1, None),
        ("spirit dist", 1.2, None),
        ("creep clean", 3.1, None),
        ("creep dist", 1.2, FIRM),
        ("hot bass", -8.7, FIRM),
        ("bridge lead", -5.0, None),
        ("boosted plexi", 3.7, FIRM),
        ("rotomod", 5.6, None),
        ("dust bass", 3.1, None),
        ("seven nation", -1.0, None),
        ("purple haze", 4.0, GENTLE),
        ("crunch", 2.4, GENTLE),
        ("high gain", 3.1, FIRM),
        ("quiet twin", 12.0, None),
    ];
    let (mut new, mut deeper, mut moved) = (Vec::new(), Vec::new(), Vec::new());
    for (t, (name, level, gate)) in fixtures().iter().zip(before) {
        assert_eq!(t.name, name);
        let b = rs_gear::board_for(t);
        if name != "quiet twin" && (b.level_db - level).abs() >= 0.35 {
            moved.push(format!("{name}: {:.1} was {level}", b.level_db));
        }
        match (gate_of(&b), gate) {
            (None, None) => {}
            (Some(now), None) => new.push((name, now.2)),
            (Some(now), Some(was)) => {
                assert_eq!((now.0, now.1), (was.0, was.1), "{name}");
                if now.2 != was.2 {
                    deeper.push((name, now.2));
                }
            }
            (None, Some(_)) => panic!("{name} lost its gate"),
        }
    }
    assert!(moved.is_empty(), "{moved:#?}");
    assert_eq!(new, NEW_GATES);
    assert_eq!(deeper, DEEPER_GATES);
}

#[test]
fn a_twin_turned_down_is_brought_up() {
    // at gain 1 the level knob's +12 left it under the target
    let t = fixtures().into_iter().find(|t| t.name == "quiet twin").unwrap();
    let b = rs_gear::board_for(&t);
    let want = level::TARGET_LUFS;
    let at = level::board_lufs(&b, false) + b.level_db;
    assert!((at - want).abs() < 0.5, "{at}, wanted {want}");
    assert!(b.level_db <= 9.0, "{}", b.level_db);
}

/// The tiny capture with its output `db` louder, and the loudness its file states.
fn scaled_capture(db: f32, loudness: Option<f32>) -> String {
    let l = loudness.map_or(String::new(), |l| format!(r#", "metadata": {{"loudness": {l}}}"#));
    tiny_capture(&format!(r#", "sample_rate": 48000{l}"#)).replace(
        // (a model's last weight is its output gain)
        "1.0, 1.0]",
        &format!("1.0, {:e}]", 10f32.powf(db / 20.0)),
    )
}

#[test]
fn a_capture_of_any_loudness_plays_at_the_target() {
    let _f = floor_at(None);
    let mut id = 9500;
    for db in [-20.0, 0.0, 20.0] {
        for loud in [None, Some(-18.0)] {
            for post in [false, true] {
                id += 1;
                nam::register_nam(id, &scaled_capture(db, loud)).unwrap();
                let mut amp = Block::of("amp_nam").unwrap();
                amp.set_asset(id);
                let mut b = Board::new(vec![amp, Block::of("cab_2x12").unwrap()]);
                if post {
                    // something after it that isn't linear
                    b.blocks.push(Block::of("studio_comp").unwrap());
                }
                let r = finish::song_tone(&mut b, &Di::Reference(false));
                // as it plays: the limiter in
                let (y, lim) = render_limited(&b, RATE, level::reference(false));
                let at = level::lufs(&y);
                eprintln!("{db:+} dB, states {loud:?}, comp {post}: {at:.2} LUFS, {lim:?}, {r:?}");
                // (0.75: a real string's peaks are sharper, round 3, and the limiter takes half a dB of the hottest)
                assert!(
                    (at - level::TARGET_LUFS).abs() < 0.75,
                    "{db} {loud:?} {post}: {at}"
                );
                assert!((r.lufs - level::TARGET_LUFS).abs() < 0.1, "{r:?}");
                nam::unregister(id);
            }
        }
    }
}

#[test]
fn a_silent_board_is_reported_and_left_alone() {
    nam::register_nam(9531, &scaled_capture(-200.0, None)).unwrap();
    let mut amp = Block::of("amp_nam").unwrap();
    amp.set_asset(9531);
    let mut b = Board::new(vec![amp]);
    let was = b.clone();
    assert!(finish::song_tone(&mut b, &Di::Reference(false)).silent);
    assert_eq!(b, was);
    nam::unregister(9531);
}

#[test]
fn measuring_twice_gives_the_same() {
    nam::register_nam(9541, &scaled_capture(3.0, None)).unwrap();
    let mut amp = Block::of("amp_nam").unwrap();
    amp.set_asset(9541);
    let mut boards: Vec<(Board, bool)> = presets()
        .into_iter()
        .map(|(n, b)| (b, preset_is_bass(n)))
        .collect();
    boards.push((Board::new(vec![amp, Block::of("cab_4x12").unwrap()]), false));
    for (b, bass) in boards {
        let (x, y): (Measured, Measured) = (
            finish::measure(&b, &Di::Reference(bass)),
            finish::measure(&b, &Di::Reference(bass)),
        );
        assert_eq!(x, y);
        // level and gates aren't part of it
        let mut c = b.clone();
        c.level_db = 5.0;
        c.blocks.retain(|x| x.def().id != "gate");
        assert_eq!(
            finish::signature(&b, &Di::Reference(bass)),
            finish::signature(&c, &Di::Reference(bass))
        );
        assert_eq!(finish::measure(&c, &Di::Reference(bass)), x);
    }
    nam::unregister(9541);
}

#[test]
fn a_kept_measurement_follows_the_capture() {
    nam::register_nam(9551, &scaled_capture(0.0, None)).unwrap();
    let mut amp = Block::of("amp_nam").unwrap();
    amp.set_asset(9551);
    let b = Board::new(vec![amp]);
    let a = finish::measure_kept(&b, &Di::Reference(false)).lufs;
    nam::set_trim(9551, 6.0);
    let c = finish::measure_kept(&b, &Di::Reference(false)).lufs;
    assert!((c - a - 6.0).abs() < 0.2, "{a} -> {c}");
    nam::register_nam(9551, &scaled_capture(-6.0, None)).unwrap();
    let d = finish::measure_kept(&b, &Di::Reference(false)).lufs;
    assert!((d - a).abs() < 0.2, "{a} -> {d}");
    nam::set_trim(9551, 0.0);
    nam::unregister(9551);
}

/// Short notes on one string, `every` seconds apart from the first on, for eight passages.
fn picked(every: f64) -> Di {
    picked_of(every, 200)
}

/// `picked`, on a tone the part plays `onsets` notes on in the whole song.
fn picked_of(every: f64, onsets: usize) -> Di {
    let n = (8.0 * super::played::WINDOW / every) as usize;
    Di::Played(std::sync::Arc::new(qrs_formats::rig::Played {
        onsets,
        bass: false,
        opens: vec![40, 45, 50, 55, 59, 64],
        seconds: 8.0 * super::played::WINDOW,
        notes: (0..n)
            .map(|i| qrs_formats::rig::PlayedNote {
                t: i as f64 * every,
                sus: 0.051,
                string: 3,
                fret: 7,
                tech: Default::default(),
                in_chord: false,
            })
            .collect(),
    }))
}

#[test]
fn a_part_too_quiet_for_the_level_knob_still_plays_at_the_target() {
    // (HAIM's Forever: a clean tone picked so sparsely that its level ended at +12 dB, 2 dB short on captures)
    nam::register_nam(9571, &scaled_capture(-20.0, None)).unwrap();
    let mut amp = Block::of("amp_nam").unwrap();
    amp.set_asset(9571);
    let mut b = Board::new(vec![amp, Block::of("cab_2x12").unwrap()]);
    // (the reference is 7 dB short, the part 18)
    let mut heard = |b: &Board, di: &Di| Measured {
        lufs: b.blocks[0].get("output").unwrap() + if matches!(di, Di::Played(_)) { -36.5 } else { -25.5 },
        peak_db: -20.0,
        hiss_db: 0.0,
    };
    let r = finish::song_tone_with(&mut b, &picked(0.9), &mut heard);
    assert!((r.lufs - level::TARGET_LUFS).abs() < 0.11, "{r:?}");
    nam::unregister(9571);
}

/// Round 3: Bohemian Rhapsody's clean, 24 quiet notes in the whole song, was lifted 11 dB over where the reference put
/// it and stepped 6 LU into the next tone. A tone hardly played on stays within 4 dB of the reference's level; one the
/// part really plays on goes where its own notes put it.
#[test]
fn a_tone_hardly_played_on_stays_near_the_reference() {
    let level = |onsets: usize, apart: f32| {
        let mut b = Board::new(vec![
            Block::of("amp_clean").unwrap(),
            Block::of("cab_2x12").unwrap(),
        ]);
        let mut heard = |_: &Board, di: &Di| Measured {
            lufs: if matches!(di, Di::Played(_)) {
                -20.0 + apart
            } else {
                -20.0
            },
            peak_db: -10.0,
            hiss_db: -80.0,
        };
        finish::song_tone_with(&mut b, &picked_of(0.9, onsets), &mut heard);
        b.level_db
    };
    let reference = level::TARGET_LUFS + 20.0;
    assert!(
        (level(24, -11.0) - (reference + 4.0)).abs() < 0.11,
        "{}",
        level(24, -11.0)
    );
    assert!(
        (level(24, 9.0) - (reference - 4.0)).abs() < 0.11,
        "{}",
        level(24, 9.0)
    );
    assert!(
        (level(24, -3.0) - (reference + 3.0)).abs() < 0.11,
        "{}",
        level(24, -3.0)
    );
    assert!(
        (level(200, -9.0) - (reference + 9.0)).abs() < 0.11,
        "{}",
        level(200, -9.0)
    );
}

#[test]
fn measuring_stops_when_nobody_waits_for_it() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let b = Board::new(vec![
        Block::of("amp_clean").unwrap(),
        Block::of("cab_2x12").unwrap(),
    ]);
    let di = picked(0.6);
    assert!(
        finish::measure_unless(&b, &di, &|| true).is_none(),
        "not even started"
    );
    // (the song is closed when it has hardly begun: each of its pieces stops at its next look)
    let looks = AtomicUsize::new(0);
    let stop = || looks.fetch_add(1, Ordering::Relaxed) >= 20;
    assert!(finish::measure_unless(&b, &di, &stop).is_none());
    assert!(looks.load(Ordering::Relaxed) <= 24, "{looks:?}");
    assert_eq!(
        finish::measure_unless(&b, &di, &|| false),
        Some(finish::measure(&b, &di))
    );
}

#[test]
fn a_tremolos_beat_does_not_set_the_level() {
    // 5 beats a second: every passage starts at the same place of the beat, and so does every note
    let mut trem = Block::of("tremolo").unwrap();
    trem.set("speed", 6.477);
    trem.set("depth", 9.0);
    trem.set("wave", 2.0);
    let b = Board::new(vec![trem]);
    for every in [0.6, 1.8] {
        let di = picked(every);
        let x = di.samples();
        let at = |lead: usize| {
            let mut y = vec![0.0; lead];
            y.extend_from_slice(&x);
            10f32.powf(level::lufs(&render_raw(&b, RATE, &y)[lead..]) / 10.0)
        };
        let mean = (0..8).map(|i| at(i * 1200)).sum::<f32>() / 8.0;
        let (m, want) = (finish::measure(&b, &di).lufs, 10.0 * mean.log10());
        assert!((m - want).abs() < 1.0, "every {every} s: {m} for {want}");
    }
}

#[test]
fn only_captures_that_build_are_runnable() {
    assert!(!nam::runnable(9561));
    nam::register_nam(9561, &tiny_capture(r#", "sample_rate": 48000"#)).unwrap();
    nam::register_nam(9562, &tiny_capture(r#", "sample_rate": 44100"#)).unwrap();
    assert!(nam::runnable(9561) && nam::runnable(9562));
    // in the list by its cached facts, but the file is gone
    let info = nam::capture_info(9561).unwrap();
    let gone = std::env::temp_dir().join("qrs-no-such-capture.nam");
    nam::register_nam_file(9561, &gone, Some(info)).unwrap();
    assert!(nam::is_registered(9561) && !nam::runnable(9561));
    nam::unregister(9561);
    nam::unregister(9562);
    assert!(!nam::runnable(9562));
}

#[test]
fn a_stated_input_level_is_believed_within_12_db() {
    let g = |r: f32, l: f32| 20.0 * nam::input_gain(r, Some(l)).log10();
    assert!((g(12.0, 3.5) - 8.5).abs() < 1e-3);
    assert!((g(12.0, -40.0) - 12.0).abs() < 1e-3);
    assert!((g(12.0, 60.0) + 12.0).abs() < 1e-3);
    // the player's own reference counts in full
    assert!((g(-7.78, 12.0) + 19.78).abs() < 1e-3);
}

// -- the limiter ---------------------------------------------------------------------------------------------------

fn through(x: &[f32]) -> (Vec<f32>, Limited) {
    render_limited(&Board::default(), RATE, x)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

/// The harmonics (2nd to 10th) of `f` beside the fundamental, as a share of it.
fn thd(y: &[f32], f: f32) -> f32 {
    let amp = |h: f32| {
        let w = std::f32::consts::TAU * f * h / RATE as f32;
        let (mut s, mut c) = (0.0f64, 0.0f64);
        for (i, v) in y.iter().enumerate() {
            s += (*v * (w * i as f32).sin()) as f64;
            c += (*v * (w * i as f32).cos()) as f64;
        }
        (s * s + c * c).sqrt()
    };
    let h: f64 = (2..=10).map(|h| amp(h as f32).powi(2)).sum();
    (h.sqrt() / amp(1.0)) as f32
}

#[test]
fn the_limiter_turns_a_hot_sine_down_without_distorting_it() {
    let top = 10f32.powf(-1.9 / 20.0);
    for f in [50.0f32, 80.0, 100.0, 200.0, 1000.0, 4000.0] {
        let x: Vec<f32> = (0..RATE as usize)
            .map(|i| 3.981 * (std::f32::consts::TAU * f * i as f32 / RATE as f32).sin())
            .collect();
        let (y, lim) = through(&x);
        // 5 ms, or the first half cycle of a lower note (its first crest has to come before it can be turned down)
        let from = (RATE as usize / 200).max((RATE as f32 / f * 0.5) as usize);
        let cycles = ((RATE as usize - from) as f32 * f / RATE as f32).floor();
        let n = (cycles * RATE as f32 / f) as usize;
        let t = thd(&y[from..from + n], f);
        eprintln!(
            "{f} Hz: peak {:.3}, THD {:.3}% {lim:?}",
            peak(&y[from..]),
            t * 100.0
        );
        assert!(peak(&y[from..]) <= top, "{f}: {}", peak(&y[from..]));
        assert!(peak(&y) <= 0.981, "{f}");
        assert!(t < 0.01, "{f} Hz: {:.2}%", t * 100.0);
        assert!((lim.max_db - 15.0).abs() < 0.3, "{lim:?}");
    }
}

#[test]
fn under_the_threshold_nothing_changes() {
    let g = guitar(2.0);
    let k = 0.707 / peak(&g);
    let x: Vec<f32> = g.iter().map(|v| v * k).collect();
    let (y, lim) = through(&x);
    assert!(x == y, "bit for bit");
    assert_eq!((lim.max_db, lim.over_1db, lim.samples), (0.0, 0, x.len() as u64));
}

/// What the limiter does to playing: a pick's click over the threshold doesn't hold the note down after it, a strummed
/// chord well over it keeps its own decay, and a held chord gets less added to it than the old clipping stage added.
#[test]
fn the_limiter_does_not_pump_on_plucks_or_chords() {
    let r = RATE as f32;
    // a 3 ms click 6 dB over the threshold on a note that stays under it
    let x: Vec<f32> = (0..RATE as usize)
        .map(|i| {
            let t = i as f32 / r;
            let note = 0.5 * (-t * 1.5).exp() * (std::f32::consts::TAU * 110.0 * t).sin();
            note + 1.0 * (-t / 0.003).exp() * (std::f32::consts::TAU * 2500.0 * t).sin()
        })
        .collect();
    let (y, lim) = through(&x);
    let gain = |from_ms: usize| {
        let (a, b) = (from_ms * 48, from_ms * 48 + 960);
        let rms = |v: &[f32]| (v.iter().map(|s| s * s).sum::<f32>() / v.len() as f32).sqrt();
        20.0 * (rms(&y[a..b]) / rms(&x[a..b])).log10()
    };
    let g: Vec<f32> = [20, 60, 120, 250, 400].iter().map(|m| gain(*m)).collect();
    eprintln!("after a click: {g:.1?} dB at 20, 60, 120, 250, 400 ms; {lim:?}");
    assert!(g[1] > -2.5 && g[2] > -1.5 && g[3] > -0.5 && g[4] > -0.1, "{g:?}");
    // strummed chords 6 dB over: from one 20 ms to the next the gain never moves more than 2 dB up
    let reference = level::reference(false);
    let k = 1.41 / peak(reference);
    let x: Vec<f32> = reference.iter().map(|v| v * k).collect();
    let (y, _) = through(&x);
    let db: Vec<f32> = x
        .chunks(960)
        .zip(y.chunks(960))
        .map(|(a, b)| {
            let e = |v: &[f32]| v.iter().map(|s| s * s).sum::<f32>().max(1e-12);
            10.0 * (e(b) / e(a)).log10()
        })
        .collect();
    let rise = db.windows(2).map(|w| w[1] - w[0]).fold(0.0f32, f32::max);
    eprintln!("strum 6 dB over: gain {db:.1?}, fastest rise {rise:.2} dB in 20 ms");
    assert!(rise < 2.0, "{rise}");
    // a held E chord: what is added outside its partials, limiter against the tanh alone
    let notes = [82.0f32, 123.0, 165.0, 208.0, 247.0, 330.0];
    let held: Vec<f32> = (0..RATE as usize * 2)
        .map(|i| {
            let t = i as f32 / r;
            notes
                .iter()
                .enumerate()
                .map(|(k, f)| (std::f32::consts::TAU * f * t + k as f32 * 1.7).sin())
                .sum::<f32>()
        })
        .collect();
    for over in [3.0f32, 9.0] {
        let k = 10f32.powf(over / 20.0) / peak(&held);
        let x: Vec<f32> = held.iter().map(|v| v * k).collect();
        let y = through(&x).0;
        let old: Vec<f32> = x.iter().map(|v| dsp::soft_limit(*v)).collect();
        let added = |y: &[f32]| {
            // over one second, all but the partials and 5 Hz each side of them (a slow change of level is not dirt)
            let y = &y[RATE as usize..];
            let n = y.len() as f64;
            let all: f64 = y.iter().map(|v| (*v as f64).powi(2)).sum();
            let own: f64 = notes
                .iter()
                .flat_map(|f| (-5..=5).map(move |d| *f as f64 + d as f64))
                .map(|f| {
                    let (mut s, mut c) = (0.0f64, 0.0f64);
                    for (i, v) in y.iter().enumerate() {
                        let w = std::f64::consts::TAU * f * i as f64 / RATE as f64;
                        s += *v as f64 * w.sin();
                        c += *v as f64 * w.cos();
                    }
                    (s * s + c * c) * 2.0 / n
                })
                .sum();
            10.0 * ((all - own).max(1e-12) / all).log10()
        };
        let (a, b) = (added(&y), added(&old));
        eprintln!(
            "held chord {over} dB over full scale: added {a:.1} dB, the clipping stage alone {b:.1} dB"
        );
        assert!(a < -25.0, "{a}");
        assert!(over < 6.0 || a < b - 10.0, "{a} against {b}");
    }
}

#[test]
fn a_block_gone_wrong_is_silence() {
    let (y, _) = through(&[0.1, f32::NAN, f32::INFINITY, 0.1]);
    assert_eq!(y, vec![0.1, 0.0, 0.0, 0.1]);
}

// -- the input trim ------------------------------------------------------------------------------------------------

#[test]
fn the_trim_sets_the_boards_input_and_glides() {
    let x = vec![0.1f32; RATE as usize];
    let mut p = BoardProcessor::new(&Board::default(), RATE);
    p.board(BoardCmd::InputTrim(-6.0));
    let mut y = x.clone();
    let mut z = x.clone();
    crate::alloc_count::watch();
    p.process(&mut y);
    p.board(BoardCmd::InputTrim(0.0));
    for c in z.chunks_mut(128) {
        p.process(c);
    }
    assert_eq!(crate::alloc_count::calls(), 0);
    // set before the first sample: there from the first sample
    assert!(
        (y[0] - 0.0501).abs() < 1e-3 && (y[40000] - 0.0501).abs() < 1e-3,
        "{}",
        y[0]
    );
    let step = z.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(step < 1e-4, "no jump: {step}");
    assert!(
        z[RATE as usize / 2..] == x[RATE as usize / 2..],
        "back to nothing at 0 dB"
    );
    // out of range and nonsense
    p.board(BoardCmd::InputTrim(f32::NAN));
    assert_eq!(p.trim_target, 1.0);
}

#[test]
fn gates_listen_before_the_trim() {
    // a note 6 dB over the threshold: open with the trim at 0 and at -18
    let board = Board::new(vec![new_gate(true).with("threshold", -50.0)]);
    let x: Vec<f32> = (0..RATE as usize)
        .map(|i| 0.0126 * (std::f32::consts::TAU * 500.0 * i as f32 / RATE as f32).sin())
        .collect();
    let out = |trim: f32| {
        let mut p = BoardProcessor::new(&board, RATE);
        p.board(BoardCmd::InputTrim(trim));
        let mut y = x.clone();
        p.process(&mut y);
        20.0 * peak(&y[RATE as usize / 2..]).log10()
    };
    let (a, b) = (out(0.0), out(-18.0));
    assert!((a - b - 18.0).abs() < 0.2, "{a} {b}");
}

// -- gates and the noise floor -------------------------------------------------------------------------------------

#[test]
fn an_implausible_floor_is_not_believed() {
    let _f = floor_at(Some(-36.3));
    assert!(!floor_plausible(-36.3) && floor_plausible(-50.0) && !floor_plausible(f32::NAN));
    for t in fixtures() {
        if let Some((thr, ..)) = gate_of(&rs_gear::board_for(&t)) {
            assert!(thr <= -50.0, "{}: opens at {thr}", t.name);
        }
    }
}

/// Idle noise at `floor` dBFS RMS: half its power hiss rolled off at 6 kHz, half mains buzz.
fn idle_noise(n: usize, floor: f32, mains: f32) -> Vec<f32> {
    let (mut seed, mut z) = (0x1234_5678u32, 0.0f32);
    let a = (-std::f32::consts::TAU * 6000.0 / RATE as f32).exp();
    let hiss: Vec<f32> = (0..n)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            z = (1.0 - a) * (seed as f32 / u32::MAX as f32 * 2.0 - 1.0) + a * z;
            z
        })
        .collect();
    let b = buzz(mains);
    // (whole cycles: 0.4 s of 50 or 60 Hz)
    let gain = |x: &[f32]| 10f32.powf((floor - 3.01 - rms_db(x)) / 20.0);
    let (gh, gb) = (gain(&hiss), gain(&b));
    hiss.iter()
        .zip(b.iter().cycle())
        .map(|(h, b)| h * gh + b * gb)
        .collect()
}

fn rms_db(v: &[f32]) -> f32 {
    10.0 * (v.iter().map(|s| s * s).sum::<f32>() / v.len() as f32)
        .max(1e-14)
        .log10()
}

/// What a clean tone's gate (its idle gain `hiss_db`) takes from a plucked note that loses `decay` nepers a second, over
/// noise at the floor: (until the note is at floor + 2 dB, until note and noise together are, at the end; dB).
fn decay_through_gate(open: &Board, hiss_db: f32, freq: f32, decay: f32, floor: f32) -> (f32, f32, f32) {
    let secs = (55.0 / (8.686 * decay) + 4.0).ceil() as usize;
    let note: Vec<f32> = (0..RATE as usize * secs)
        .map(|i| {
            let t = i as f64 / RATE as f64;
            let s: f64 = (1..8)
                .map(|h| {
                    let h = h as f64;
                    (std::f64::consts::TAU * freq as f64 * h * t).sin() / h * (-t * (h - 1.0) * 0.8).exp()
                })
                .sum();
            (0.16 * s * (-t * decay as f64).exp()) as f32
        })
        .collect();
    let x: Vec<f32> = note
        .iter()
        .zip(idle_noise(note.len(), floor, 50.0))
        .map(|(a, b)| a + b)
        .collect();
    let mut b = open.clone();
    let m = Measured {
        lufs: -18.5,
        peak_db: -6.0,
        hiss_db,
    };
    let r = finish::apply(&mut b, &m);
    let range = r.gate_db.expect("a gate");
    b.level_db = 0.0;
    let (y, o) = (render(&b, RATE, &x), render(open, RATE, &x));
    const W: usize = 4800;
    let taken: Vec<f32> = y
        .chunks(W)
        .zip(o.chunks(W))
        .map(|(y, o)| rms_db(o) - rms_db(y))
        .collect();
    // (from 100 ms on: the gate opening)
    let until = |x: &[f32]| {
        x.chunks(W)
            .skip(1)
            .take_while(|c| rms_db(c) >= floor + 2.0)
            .count()
            + 1
    };
    let most = |to: usize| taken[1..to].iter().cloned().fold(0.0f32, f32::max);
    let (n, all) = (until(&note), until(&x).min(taken.len()));
    let end = taken[taken.len() - 5..].iter().sum::<f32>() / 5.0;
    eprintln!(
        "{freq} Hz, range {range}: at most {:.2} dB taken until the note is at floor + 2 dB ({} ms), {:.2} dB until note \
         and noise together are ({} ms); at the end {end:.1} dB",
        most(n),
        n * 100,
        most(all),
        all * 100,
    );
    assert!(n > 5);
    (most(n), most(all), end)
}

/// Plucked notes dying away through the gate a clean tone gets, shallow and deep, a guitar's and a bass's, the bass's held
/// for ten seconds and more: until the note is down to floor + 2 dB the gate takes under 3 dB, and after it, it closes.
#[test]
fn a_clean_tones_gate_leaves_a_decay_alone() {
    let floor = -62.0f32;
    let _f = floor_at(Some(floor));
    let b = |id: &str| Block::of(id).unwrap();
    let guitar = Board::new(vec![b("amp_clean").with("gain", 3.5), b("cab_2x12")]);
    let bass = Board::new(vec![b("amp_b15").with("volume", 1.5), b("cab_4x10")]);
    for (open, freq, decay) in [
        (&guitar, 82.41f32, 1.6f32),
        (&guitar, 110.0, 2.5),
        (&guitar, 246.94, 4.0),
        (&bass, 30.87, 0.6),
        (&bass, 41.2, 0.5),
        (&bass, 55.0, 0.8),
    ] {
        for hiss in [18.0, 40.0] {
            let (note, _, end) = decay_through_gate(open, hiss, freq, decay, floor);
            assert!(note < 3.0, "{freq} Hz, hiss {hiss}: {note}");
            assert!(end > 8.0, "{freq} Hz: closed on the noise ({end})");
        }
    }
}

#[test]
fn a_floor_that_cant_be_one_gets_the_deeper_gate() {
    let _f = floor_at(None);
    let m = Measured {
        lufs: -18.5,
        peak_db: -6.0,
        hiss_db: 18.0,
    };
    let range = |floor: Option<f32>| {
        set_noise_floor(floor);
        let mut b = Board::new(vec![Block::of("amp_clean").unwrap().with("gain", 3.5)]);
        finish::apply(&mut b, &m).gate_db
    };
    assert_eq!(range(None), Some(-20.0));
    assert_eq!(range(Some(-36.3)), Some(-28.0), "as a floor of -62");
    assert_eq!(range(Some(-62.0)), Some(-28.0));
}

/// Strawberry Fields' bass (P56.2's check): hiss alone said it needed no gate, its mains buzz came out at -47 dBFS.
#[test]
fn a_bass_tones_buzz_is_heard_by_its_gate() {
    let _f = floor_at(Some(-62.0));
    let b = |id: &str| Block::of(id).unwrap();
    let mut board = Board::new(vec![
        b("amp_b15").with("volume", 1.5),
        b("cab_4x15"),
        b("studio_comp"),
    ]);
    let (hiss, idle) = (hiss_gain_db(&board), idle_gain_db(&board));
    let r = finish::song_tone(&mut board, &Di::Reference(true));
    eprintln!("hiss {hiss:.1} dB, with buzz {idle:.1} dB, {r:?}");
    assert!(idle > hiss + 5.0);
    assert!(r.gate_db.is_some());
}

/// What finishing promises: at a guitar's idle noise of -62 dBFS, half of it buzz, no song tone idles over -60 dBFS.
#[test]
fn finished_tones_are_quiet_between_notes() {
    let mut loud = Vec::new();
    for saved in [-62.0, -36.3] {
        let _f = floor_at(Some(saved));
        for mains in [50.0, 60.0] {
            let x = idle_noise(RATE as usize * 3, -62.0, mains);
            for t in fixtures() {
                let b = rs_gear::board_for(&t);
                let out = rms_db(&render(&b, RATE, &x)[RATE as usize * 2..]);
                eprintln!(
                    "{}, floor saved {saved}, {mains} Hz: {out:.1} dBFS, gate {:?}",
                    t.name,
                    gate_of(&b)
                );
                if out > -60.0 {
                    loud.push((t.name.clone(), saved, mains, out));
                }
            }
        }
    }
    assert!(loud.is_empty(), "{loud:?}");
}

/// A performance (DI) peaking at `peak_db`: strums, a line, then one note held 2.5 s, then 2 s of nothing; with where the
/// last note starts and ends (samples).
fn performance(peak_db: f32, bass: bool) -> (Vec<f32>, usize, usize) {
    let mut n = Vec::new();
    let (chords, line, held): (&[&[(i32, i32)]], &[(i32, i32)], (i32, i32)) = if bass {
        (
            &[&[(0, 0)], &[(1, 0)]],
            &[(0, 0), (0, 3), (1, 2), (1, 0), (0, 5)],
            (0, 0),
        )
    } else {
        (
            &[
                &[(0, 0), (1, 2), (2, 2), (3, 1), (4, 0), (5, 0)],
                &[(1, 0), (2, 2), (3, 2), (4, 2), (5, 0)],
            ],
            &[(3, 2), (3, 4), (4, 2), (4, 3), (3, 4)],
            (3, 7),
        )
    };
    for (i, shape) in chords.iter().enumerate() {
        for (k, &(s, f)) in shape.iter().enumerate() {
            n.push(level::note(
                i as f64 * 0.8 + k as f64 * 0.012,
                s,
                f,
                0.75,
                shape.len() > 1,
            ));
        }
    }
    for (i, &(s, f)) in line.iter().enumerate() {
        n.push(level::note(1.6 + i as f64 * 0.2, s, f, 0.18, false));
    }
    n.push(level::note(2.8, held.0, held.1, 2.5, false));
    let mut x = level::dry(&n, bass, 7.3);
    let k = 10f32.powf(peak_db / 20.0) / 0.316;
    x.iter_mut().for_each(|v| *v *= k);
    (x, (2.8 * RATE as f32) as usize, (5.3 * RATE as f32) as usize)
}

/// What a gate does to a performance over noise at `noise` dBFS, as `--tone-measure` counts it: the share of the playing
/// (20 ms windows within 30 dB of the loudest) it turns down by over 6 dB (%), how long the held note sounds before that
/// (ms), and the share of the last second, with nothing played, it stands open (%).
fn gate_over_playing(g: &Block, peak_db: f32, bass: bool, noise: f32) -> (f32, f32, f32) {
    let (clean, a, e) = performance(peak_db, bass);
    let x: Vec<f32> = clean
        .iter()
        .zip(idle_noise(clean.len(), noise, 50.0))
        .map(|(a, b)| a + b)
        .collect();
    let mut p = make_pedal(g, RATE);
    let mut y = vec![1.0f32; x.len()];
    for (o, k) in y.chunks_mut(128).zip(x.chunks(128)) {
        p.process_keyed(o, k);
    }
    const W: usize = 960;
    let lv: Vec<(f32, f32)> = clean[..e]
        .chunks(W)
        .zip(y.chunks(W))
        .map(|(c, g)| (rms_db(c), rms_db(g)))
        .collect();
    let top = lv.iter().fold(-200.0f32, |m, v| m.max(v.0));
    let heard: Vec<_> = lv.iter().filter(|v| v.0 > top - 30.0).collect();
    let cut = heard.iter().filter(|v| v.1 < -6.02).count() as f32 / heard.len() as f32 * 100.0;
    let lasts = (a + RATE as usize / 20..e).find(|&i| y[i] < 0.5).unwrap_or(e) - a;
    let tail = &y[y.len() - RATE as usize..];
    let open = tail.iter().filter(|v| **v > 0.5).count() as f32 / tail.len() as f32 * 100.0;
    (cut, lasts as f32 / 48.0, open)
}

/// A quiet guitar and bass (peaks at -24 dBFS) over real noise at -60, through the gates song tones get, with that noise
/// measured and with the -34.3 reading nobody believes (-36.3 after a -2 dB trim): the playing isn't cut, a note sounds
/// until it is down at the noise, and then the gate shuts. (An input with noise at -80 for comparison: its notes last until
/// they are down there.)
#[test]
fn a_quiet_guitar_is_not_cut_by_its_gate() {
    for bass in [false, true] {
        for firm in [false, true] {
            let run = |saved: f32, noise: f32| {
                let _f = floor_at(Some(saved));
                let g = new_gate(firm);
                let (cut, lasts, open) = gate_over_playing(&g, -24.0, bass, noise);
                let (clean, a, _) = performance(-24.0, bass);
                let at = a + (lasts * 48.0) as usize;
                let left = rms_db(&clean[at - 2400..at]);
                eprintln!(
                    "bass {bass}, firm {firm}, floor {saved}, noise {noise}: {cut:.0}% cut, the note lasts {lasts:.0} ms (down \
                     to {left:.1} dBFS), open {open:.0}% of the silence"
                );
                (cut, lasts, open, left)
            };
            let best = run(-80.0, -80.0);
            for saved in [-36.3, -60.0] {
                let (cut, lasts, open, left) = run(saved, -60.0);
                assert!(cut < 0.5, "{cut}% cut");
                assert!(left < -58.0, "the note was still at {left} dBFS");
                assert!(lasts > best.1 * 0.5, "{lasts} ms against {} ms", best.1);
                assert_eq!(open, 0.0, "the gate stands open on noise");
            }
        }
    }
}

/// Noise alone lets a gate shut after the playing, and stay shut: white, mains buzz, and both, at the measured floor and
/// 2 dB over it.
#[test]
fn a_gate_shuts_on_noise_at_the_floor() {
    let n = RATE as usize * 12;
    let mut seed = 0x9E37_79B9u32;
    let white: Vec<f32> = (0..n)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32 * 2.0 - 1.0
        })
        .collect();
    let bz = buzz(50.0);
    for louder in [0.0f32, 2.0] {
        for share in [1.0f32, 0.5, 0.0] {
            let g = |x: &[f32], k: f32| 10f32.powf((-60.0 + louder - rms_db(x)) / 20.0) * k.sqrt();
            let (gw, gb) = (g(&white, share), g(&bz, 1.0 - share));
            let mut x: Vec<f32> = white
                .iter()
                .zip(bz.iter().cycle())
                .map(|(w, b)| w * gw + b * gb)
                .collect();
            for (i, v) in x[..4800].iter_mut().enumerate() {
                *v += 0.1 * (i as f32 * 0.02).sin();
            }
            let _f = floor_at(Some(-60.0));
            let mut p = make_pedal(&new_gate(true), RATE);
            let mut y = vec![1.0f32; n];
            for (o, k) in y.chunks_mut(128).zip(x.chunks(128)) {
                p.process_keyed(o, k);
            }
            assert!(y[4000] > 0.9, "open while playing");
            let late = y[RATE as usize..].iter().fold(0.0f32, |m, v| m.max(*v));
            assert!(
                late < 0.1,
                "{louder} dB over the floor, white {share}: up to {late}"
            );
        }
    }
}

/// A song's own gate set under the noise floor (RS's pedal at -80) would stand open: it is raised to where the noise lets
/// it shut, and one the song set higher stays where it is.
#[test]
fn a_songs_own_gate_opens_over_the_noise() {
    let _f = floor_at(Some(-62.0));
    let b = |id: &str| Block::of(id).unwrap();
    let with = |thr: f32| {
        let mut x = Board::new(vec![
            b("amp_modern").with("gain", 8.0),
            b("gate")
                .with("threshold", thr)
                .with("range", -60.0)
                .with("key", 0.0),
            b("cab_4x12"),
        ]);
        finish::song_tone(&mut x, &Di::Reference(false));
        x
    };
    let low = with(-80.0);
    assert_eq!(gate_of(&low).unwrap().0, -56.0);
    assert_eq!(gate_of(&with(-40.0)).unwrap().0, -40.0);
    let noise = idle_noise(RATE as usize * 4, -62.0, 50.0);
    let y = render(&low, RATE, &noise);
    let idle = rms_db(&y[y.len() - RATE as usize..]);
    assert!(idle < -70.0, "idles at {idle} dBFS");
}

/// An acoustic tone with no amp and too quiet for the level knob: the rest goes into a studio compressor's Makeup, its own
/// or an added one that does nothing else.
#[test]
fn a_quiet_board_without_an_amp_reaches_the_target() {
    let _f = floor_at(Some(-85.0));
    let b = |id: &str| Block::of(id).unwrap();
    let quiet = || vec![b("acoustic").with("level", 1.0), b("room").with("mix", 15.0)];
    let mut own = quiet();
    own.push(b("studio_comp").with("makeup", 1.0));
    for blocks in [quiet(), own] {
        let mut x = Board::new(blocks);
        let r = finish::song_tone(&mut x, &Di::Reference(false));
        let got = finish::measure(&x, &Di::Reference(false)).lufs;
        eprintln!("{r:?}, plays {got}");
        assert!(r.makeup_db > 3.0);
        assert!((r.lufs - r.want_lufs).abs() < 0.5);
        assert_eq!(x.blocks.iter().filter(|b| b.def().id == "studio_comp").count(), 1);
    }
}

/// Every real amp capture of a library (a folder with its captures.json; `QRS_CAPTURES`) into our cab, finished as a song
/// tone: how far from the target it plays, and how long measuring takes. Run by hand: no real capture is in the repo.
#[test]
#[ignore]
fn real_captures_land_on_the_target() {
    let Some(dir) = std::env::var_os("QRS_CAPTURES").map(std::path::PathBuf::from) else {
        return;
    };
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("captures.json")).unwrap()).unwrap();
    let (mut off, mut n, mut slow) = (Vec::new(), 0, 0.0f64);
    let t0 = std::time::Instant::now();
    for it in v["items"].as_array().unwrap() {
        if it["kind"] != "nam" {
            continue;
        }
        let id = it["id"].as_u64().unwrap() as u32;
        let file = dir.join(it["file"].as_str().unwrap());
        if nam::register_nam_file(id, &file, None).is_err() || !nam::runnable(id) {
            println!("{id} {}: doesn't play", it["name"]);
            continue;
        }
        nam::set_trim(id, it["trim"].as_f64().unwrap_or(0.0) as f32);
        let bass = it["bass"] == true;
        let mut amp = Block::of("amp_nam").unwrap();
        amp.asset = id;
        let mut b = Board::new(vec![amp]);
        if it["cab"] != true {
            b.blocks
                .push(Block::of(if bass { "cab_8x10" } else { "cab_4x12" }).unwrap());
        }
        let t = std::time::Instant::now();
        let r = finish::song_tone(&mut b, &Di::Reference(bass));
        slow = slow.max(t.elapsed().as_secs_f64());
        let (y, lim) = render_limited(&b, RATE, level::reference(bass));
        let d = level::lufs(&y) - level::TARGET_LUFS;
        n += 1;
        if d.abs() > 0.5 || lim.max_db > 3.0 || r.makeup_db != 0.0 {
            println!("{id} {}: {d:+.2} LU, {lim:?}, {r:?}", it["name"]);
        }
        off.push(d.abs());
        nam::unregister(id);
    }
    off.sort_by(f32::total_cmp);
    println!(
        "{n} captures in {:.0} s (slowest measure {slow:.2} s): median {:.2} LU off, 95% {:.2}, worst {:.2}",
        t0.elapsed().as_secs_f64(),
        off[n / 2],
        off[n * 95 / 100],
        off[n - 1]
    );
}
