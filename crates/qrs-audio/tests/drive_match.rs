//! P56.5: the gain in front of the pedalboard changes what the board plays and nothing that is listened to: the
//! recording note detection and scoring read, the plucks and the input meters are the same to the last bit.

use std::sync::Arc;

use qrs_audio::board::{Block, Board, BoardCmd, BoardProcessor};
use qrs_audio::rt::input::{InputConfig, InputSide, MonitorSink};
use qrs_audio::rt::{InCmd, Onset, Shared};

/// Half a minute of plucks on a few strings, soft and loud, over some hiss.
fn guitar() -> Vec<f32> {
    let mut noise = 1u32;
    (0..48000 * 30)
        .map(|i| {
            let t = i as f32 / 48000.0;
            let (k, b) = ((t / 0.31) as usize, t % 0.31);
            let f = [82.4f32, 110.0, 146.8, 196.0, 246.9][k % 5];
            let a = [0.5f32, 0.06, 0.25, 0.12][k % 4] * (-b * 7.0).exp();
            let w = std::f32::consts::TAU * t * f;
            noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
            a * (w.sin() + 0.5 * (2.0 * w).sin() + 0.3 * (3.0 * w).sin()) + (noise >> 20) as f32 * 1e-7
        })
        .collect()
}

struct Heard {
    out: Vec<f32>,
    recorded: Vec<f32>,
    plucks: Vec<Onset>,
    peak: f32,
    level: f32,
}

fn play(x: &[f32], trim: f32) -> Heard {
    let shared = Arc::new(Shared::new(21));
    let (mut cmd, commands) = rtrb::RingBuffer::new(16);
    let (trash, _bin) = rtrb::RingBuffer::new(16);
    let (onsets, mut plucks) = rtrb::RingBuffer::new(1024);
    let board = Board {
        blocks: vec![Block::of("gate").expect("gate")],
        ..Board::default()
    };
    let mut side = InputSide::new(
        InputConfig {
            rate: 48000,
            channel: 0,
            monitor: true,
            feed: false,
            input_gain: 1.0,
            board_trim_db: 0.0,
            onset_floor: 0.004,
            onset_bass: false,
            max_block: 512,
        },
        shared.clone(),
        commands,
        trash,
        onsets,
        MonitorSink::Duplex,
        Some(Box::new(BoardProcessor::new(&board, 48000))),
    );
    assert!(cmd.push(InCmd::Board(BoardCmd::InputTrim(trim))).is_ok());
    let mut out = Vec::with_capacity(x.len());
    for (i, b) in x.chunks(256).enumerate() {
        let t = (i * 256) as u64 * 1_000_000_000 / 48000;
        out.extend_from_slice(side.process_block(b, 1, t));
    }
    let mut recorded = vec![0.0; x.len()];
    assert!(shared.capture.latest(&mut recorded).is_some());
    Heard {
        out,
        recorded,
        plucks: std::iter::from_fn(|| plucks.pop().ok()).collect(),
        peak: shared.in_peak.get(),
        level: shared.in_level.get(),
    }
}

#[test]
fn drive_match_is_not_heard_by_scoring() {
    let x = guitar();
    let (a, b) = (play(&x, 0.0), play(&x, -10.0));
    assert!(a.plucks.len() > 60, "{} plucks", a.plucks.len());
    let facts = |h: &Heard| -> Vec<(u64, u64, u32)> {
        h.plucks
            .iter()
            .map(|o| (o.index, o.wall_ns, o.energy.to_bits()))
            .collect()
    };
    assert_eq!(facts(&a), facts(&b));
    assert!(a.recorded == b.recorded, "the recording differs");
    assert_eq!((a.peak, a.level), (b.peak, b.level));
    // (and the board does hear it, once the gain has glided there)
    let rms = |v: &[f32]| (v.iter().map(|s| s * s).sum::<f32>() / v.len() as f32).sqrt();
    let n = x.len() - 48000 * 10;
    let db = 20.0 * (rms(&b.out[n..]) / rms(&a.out[n..])).log10();
    assert!((db + 10.0).abs() < 0.5, "{db} dB at the board's output");
}
