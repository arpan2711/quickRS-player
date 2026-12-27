//! What a block costs the input callback (P63.2): the guitar path as the app runs it, blocks of 64 at 48 kHz. Not a check:
//! run it before and after a change to `rt/input.rs` or the board, on the same machine:
//! `cargo test -p qrs-audio --test input_cost -- --ignored --nocapture`

use std::sync::Arc;
use std::time::Instant;

use qrs_audio::board::{Block, Board, make_board};
use qrs_audio::rt::input::{InputConfig, InputSide, MonitorSink};
use qrs_audio::rt::{Shared, ToneProcessor};

const RATE: u32 = 48000;
const BLOCK: usize = 64;

fn cost(name: &str, monitor: bool, tone: Option<Box<dyn ToneProcessor>>) {
    let (_ctx, crx) = rtrb::RingBuffer::new(16);
    let (ttx, _trx) = rtrb::RingBuffer::new(16);
    let (otx, mut orx) = rtrb::RingBuffer::new(4096);
    let mut side = InputSide::new(
        InputConfig {
            rate: RATE,
            channel: 0,
            monitor,
            feed: false,
            input_gain: 1.0,
            board_trim_db: 0.0,
            onset_floor: 0.004,
            onset_bass: false,
            max_block: 4096,
        },
        // (the ring the engine makes)
        Arc::new(Shared::new(21)),
        crx,
        ttx,
        otx,
        MonitorSink::Duplex,
        tone,
    );
    let x: Vec<f32> = (0..RATE as usize)
        .map(|n| {
            let t = (n % 24000) as f32 / RATE as f32;
            0.3 * (-5.0 * t).exp() * (std::f32::consts::TAU * 110.0 * t).sin()
        })
        .flat_map(|v| [v, 0.0])
        .collect();
    let mut ns: Vec<u64> = Vec::new();
    for _ in 0..60 {
        for b in x.chunks_exact(2 * BLOCK) {
            let t = Instant::now();
            std::hint::black_box(side.process_block(b, 2, 0));
            ns.push(t.elapsed().as_nanos() as u64);
        }
        while orx.pop().is_ok() {}
    }
    let mean = ns.iter().sum::<u64>() as f64 / ns.len() as f64;
    ns.sort_unstable();
    let at = |q: f64| ns[(q * (ns.len() - 1) as f64) as usize] as f64 / 1000.0;
    println!(
        "{name}: {:.2} us in the middle, {:.2} mean, {:.2} at 10 %, {:.2} at 99 % (a block lasts 1333)",
        at(0.5),
        mean / 1000.0,
        at(0.1),
        at(0.99)
    );
}

#[test]
#[ignore = "a measurement"]
fn a_blocks_cost() {
    let on = |ids: &[&str]| {
        let blocks = ids.iter().map(|id| Block::of(id).unwrap()).collect();
        Some(make_board(&Board::new(blocks), RATE))
    };
    for _ in 0..3 {
        cost("not heard", false, None);
        cost("heard as it is", true, None);
        cost(
            "a rig of six",
            true,
            on(&[
                "green",
                "amp_clean",
                "cab_4x12",
                "chorus",
                "digital_delay",
                "plate",
            ]),
        );
    }
}
