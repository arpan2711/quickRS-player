//! P62.22 (D1118): two cab IRs together. They are an even mix lined up at their peaks and as loud as one, whatever
//! sits between them, and one coming or going makes no burst.

use super::tests::guitar;
use super::tests_zipper::{LINE, burst};
use super::*;
use crate::rt::ToneProcessor;

const RATE: u32 = 48000;

/// A made-up speaker's impulse response: a few ringing resonances, `late` samples in, as recorded (`turned`: with the
/// mic's wires the other way round).
fn speaker(tones: &[(f32, f32)], late: usize, turned: bool) -> Vec<f32> {
    let mut h = vec![0.0f32; 6000];
    for (i, v) in h.iter_mut().skip(late).enumerate() {
        let t = i as f32 / RATE as f32;
        *v = tones
            .iter()
            .map(|(f, ms)| {
                (std::f32::consts::TAU * f * t).cos()
                    * (-t / (ms * 1e-3)).exp()
                    * if turned { -0.2 } else { 0.2 }
            })
            .sum();
    }
    h
}

const A: [(f32, f32); 4] = [(120.0, 12.0), (800.0, 2.0), (2400.0, 0.9), (4100.0, 0.5)];
const B: [(f32, f32); 4] = [(95.0, 14.0), (650.0, 2.5), (1900.0, 1.0), (3300.0, 0.7)];

fn load(id: u32, h: &[f32]) {
    let dir = std::env::temp_dir().join(format!("qrs-pair-{}-{id}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("ir.wav");
    let s: Vec<i16> = h.iter().map(|v| (v * 32000.0) as i16).collect();
    crate::decode::write_wav_i16(&path, RATE, 1, &s).unwrap();
    nam::register_ir(id, &std::fs::read(&path).unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

fn ir(id: u32) -> Block {
    let mut b = Block::of("cab_ir").unwrap();
    b.asset = id;
    b
}

fn play_through(blocks: Vec<Block>, x: &[f32]) -> Vec<f32> {
    let mut p = BoardProcessor::new(&Board::new(blocks), RATE);
    p.raw = true;
    let mut y = x.to_vec();
    p.process(&mut y);
    y
}

fn db(x: &[f32]) -> f32 {
    10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).log10()
}

/// How far `a` is from `b` (dB re `b`), with `b` held back `d` samples.
fn apart(a: &[f32], b: &[f32], d: usize) -> f32 {
    let e: Vec<f32> = a[d..].iter().zip(b).map(|(p, q)| p - q).collect();
    db(&e) - db(b)
}

#[test]
fn the_same_speaker_twice_is_the_speaker_however_the_files_were_cut() {
    load(9501, &speaker(&A, 20, false));
    load(9502, &speaker(&A, 230, false));
    load(9503, &speaker(&A, 90, true));
    let x = guitar(2.0);
    let alone = play_through(vec![ir(9501)], &x);
    for (other, d) in [(9502, 210), (9503, 70)] {
        for pair in [vec![ir(9501), ir(other)], vec![ir(other), ir(9501)]] {
            let turned = other == 9503 && pair[0].asset == 9503;
            let y = play_through(pair, &x);
            let y: Vec<f32> = y.iter().map(|v| if turned { -v } else { *v }).collect();
            let off = apart(&y, &alone, d);
            assert!(off < -40.0, "{other}: {off:.1} dB from the speaker alone");
        }
    }
    for id in 9501..=9503 {
        nam::unregister(id);
    }
}

#[test]
fn two_speakers_are_an_even_mix_as_loud_as_one() {
    load(9511, &speaker(&A, 20, false));
    load(9512, &speaker(&B, 140, false));
    let x = guitar(4.0);
    let (a, b) = (play_through(vec![ir(9511)], &x), play_through(vec![ir(9512)], &x));
    let y = play_through(vec![ir(9511), ir(9512)], &x);
    let one = 0.5 * (db(&a) + db(&b));
    println!("alone {:.1} and {:.1} dB, together {:.1}", db(&a), db(&b), db(&y));
    assert!((db(&y) - one).abs() < 1.5);
    // the order in the chain makes no odds, nor does which is first
    let z = play_through(vec![ir(9512), ir(9511)], &x);
    assert!(apart(&y, &z, 0) < -50.0);
    // one of them off: the other as it is alone
    let mut off = ir(9512);
    off.on = false;
    assert_eq!(play_through(vec![ir(9511), off], &x), a);
    // an empty IR unit isn't a cab: not the dry guitar beside the other
    assert_eq!(play_through(vec![ir(9511), ir(0)], &x), a);
    assert_eq!(play_through(vec![ir(0), ir(9511)], &x), a);
    nam::unregister(9511);
    nam::unregister(9512);
}

/// A second speaker is never fed the first one's sound: a delay switched off between them used to make it so, and a
/// pedal that's on is the first one's alone.
#[test]
fn nothing_between_them_puts_one_speaker_into_the_other() {
    load(9521, &speaker(&A, 20, false));
    load(9522, &speaker(&B, 20, false));
    let x = guitar(2.0);
    let y = play_through(vec![ir(9521), ir(9522)], &x);
    for id in ["digital_delay", "plate", "green"] {
        let mut between = Block::of(id).unwrap();
        between.on = false;
        assert_eq!(play_through(vec![ir(9521), between, ir(9522)], &x), y, "{id} off");
    }
    // one that's on works on the first alone
    let quiet = Block::of("eq5").unwrap().with("level", -12.0);
    let z = play_through(vec![ir(9521), quiet, ir(9522)], &x);
    let series = {
        let once = play_through(vec![ir(9521), quiet], &x);
        play_through(vec![ir(9522)], &once)
    };
    assert!(apart(&z, &series, 0) > -10.0, "one speaker into the other");
    nam::unregister(9521);
    nam::unregister(9522);
}

#[test]
fn a_second_speaker_comes_and_goes_without_a_burst() {
    load(9531, &speaker(&A, 20, false));
    load(9532, &speaker(&B, 180, false));
    load(9533, &speaker(&B, 60, true));
    let amp = Block::of("amp_clean").unwrap();
    let (a, b) = (ir(9531), ir(9532));
    let eq = Block::of("eq5").unwrap().with("level", -6.0);
    let off = |mut x: Block| {
        x.on = false;
        x
    };
    let swapped = Block { asset: 9533, ..b };
    let empty = ir(0);
    let filled = Block { asset: 9532, ..empty };
    let cases = [
        ("on", vec![amp, a, off(b)], vec![amp, a, b]),
        ("off", vec![amp, a, b], vec![amp, a, off(b)]),
        ("the first off", vec![amp, a, b], vec![amp, off(a), b]),
        ("the first on", vec![amp, off(a), b], vec![amp, a, b]),
        ("added", vec![amp, a], vec![amp, a, b]),
        ("removed", vec![amp, a, b], vec![amp, a]),
        ("an empty unit filled", vec![amp, a, empty], vec![amp, a, filled]),
        ("another file", vec![amp, a, b], vec![amp, a, swapped]),
        ("one for the other", vec![amp, a, off(b)], vec![amp, off(a), b]),
        (
            "a pedal between off",
            vec![amp, a, eq, b],
            vec![amp, a, off(eq), b],
        ),
        (
            "the first off, a pedal between",
            vec![amp, a, eq, b],
            vec![amp, off(a), eq, b],
        ),
        (
            "the first on, a pedal between",
            vec![amp, off(a), eq, b],
            vec![amp, a, eq, b],
        ),
    ];
    let mut bad = Vec::new();
    for (name, from, to) in cases {
        let (change, still) = burst(&Board::new(from), &Board::new(to), 1);
        println!("{name}: above 8 kHz {change:.1} dB re the signal (standing still {still:.1})");
        if change > (still + 6.0).max(LINE) {
            bad.push((name, change, still));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
    for id in 9531..=9533 {
        nam::unregister(id);
    }
}

/// The pairing goes with every edit that changes it, and only then.
#[test]
fn a_pair_is_lined_up_whenever_it_changes() {
    load(9541, &speaker(&A, 20, false));
    load(9542, &speaker(&A, 120, false));
    let (a, b) = (ir(9541), ir(9542));
    let holds = |from: &[Block], to: &[Block]| -> Vec<(u32, usize)> {
        diff(&Board::new(from.to_vec()), &Board::new(to.to_vec()), RATE)
            .unwrap()
            .iter()
            .filter_map(|c| match c {
                BoardCmd::Pair { uid, hold, .. } => Some((*uid, *hold)),
                _ => None,
            })
            .collect()
    };
    let mut off = b;
    off.on = false;
    assert_eq!(holds(&[a, off], &[a, b]), [(a.uid, 100), (b.uid, 0)]);
    assert_eq!(holds(&[a], &[a, b]), [(a.uid, 100), (b.uid, 0)]);
    assert_eq!(holds(&[a, b], &[a, off]), [(a.uid, 0), (b.uid, 0)]);
    assert_eq!(holds(&[a, b], &[a]), [(a.uid, 0)]);
    let mut louder = a;
    louder.v[0] = -3.0;
    assert!(holds(&[a, b], &[louder, b]).is_empty());
    assert!(holds(&[a, off], &[louder, off]).is_empty());
    // (a file not loaded yet isn't one of a pair: `refresh_files` lines them up once it is)
    assert!(holds(&[a], &[a, ir(9549)]).is_empty());
    nam::unregister(9541);
    nam::unregister(9542);
}
