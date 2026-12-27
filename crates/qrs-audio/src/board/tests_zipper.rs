//! P58.8 (D882): changes to a running board without zipper noise or clicks, measured the way the sound review did
//! (sound-dsp.md finding 3): the high-frequency burst a change makes on a held clean chord, against the same board's
//! own high frequencies when nothing changes. A knob dragged or jumped, a switch flipped, blocks reordered, a scene.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::rt::ToneProcessor;

const RATE: u32 = 48000;
/// Where a burst above 8 kHz counts as unheard under a held chord (dB re the signal): 5 dB under the quietest
/// static floor the review measured on a real rig (-55); its bursts were -21 to -50.
pub(super) const LINE: f32 = -60.0;

/// A held chord (G, B, D) with a first three harmonics, steady: the board's own high frequencies
/// on it are the floor a change's burst is measured against.
pub(crate) fn chord(seconds: f32) -> Vec<f32> {
    let r = RATE as f32;
    (0..(seconds * r) as usize)
        .map(|n| {
            let t = n as f32 / r;
            let mut s = 0.0;
            for f in [196.0f32, 246.94, 293.66] {
                for h in 1..4 {
                    let fh = f * h as f32;
                    if fh < 4000.0 {
                        s += 0.06 / h as f32 * (std::f32::consts::TAU * fh * t + h as f32).sin();
                    }
                }
            }
            s
        })
        .collect()
}

/// What's above 8 kHz (a 4th-order high-pass), its level in 5 ms windows.
fn hf(y: &[f32]) -> Vec<f32> {
    use super::dsp::{Biquad, Filter};
    let mut f = [
        Biquad::new(RATE as f32, Filter::HighPass { f: 8000.0, q: 0.54 }),
        Biquad::new(RATE as f32, Filter::HighPass { f: 8000.0, q: 1.31 }),
    ];
    let d: Vec<f32> = y
        .iter()
        .map(|&v| {
            let a = f[0].tick(v);
            f[1].tick(a)
        })
        .collect();
    d.chunks(240)
        .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt())
        .collect()
}

fn block(id: &str) -> Block {
    Block::new(catalog::find(id).unwrap())
}

fn set(b: &mut Block, key: &str, v: f32) {
    let k = b.def().knob_index(key).unwrap();
    b.v[k] = v;
}

/// The board `from` playing a held chord (nothing allocated on the audio thread), turned into `to` 0.6 s in, the way the engine does it (`diff`'s commands;
/// a knob dragged arrives as `steps` commands over 100 ms). The burst: the loudest high-frequency window in the
/// 150 ms after the change over the loudest one of the board standing still before it and after it has settled (dB).
pub(super) fn burst(from: &Board, to: &Board, steps: usize) -> (f32, f32) {
    let x = chord(1.6);
    let mut p = BoardProcessor::new(from, RATE);
    let mut y = x.clone();
    let at = (0.6 * RATE as f32) as usize;
    let mut i = 0;
    let mut sent = 0;
    for c in y.chunks_mut(128) {
        // (a drag: the knobs part of the way there, one step a block)
        while sent < steps && i >= at + sent * (RATE as usize / 10 / steps.max(1)) {
            sent += 1;
            let mut mid = from.clone();
            for (m, t) in mid.blocks.iter_mut().zip(&to.blocks) {
                if m.uid == t.uid && m.model == t.model {
                    for k in 0..MAX_KNOBS {
                        let choice = matches!(m.def().knobs.get(k).map(|d| d.unit), Some(Unit::Choice(_)));
                        m.v[k] = if choice || sent == steps {
                            t.v[k]
                        } else {
                            m.v[k] + (t.v[k] - m.v[k]) * sent as f32 / steps as f32
                        };
                    }
                }
            }
            if sent == steps {
                mid = to.clone();
            }
            let prev = if sent == 1 { from.clone() } else { p_board(&p) };
            let mut cmds = diff(&prev, &mid, RATE).expect("an edit in place");
            // (what the board hands back is freed later, off the audio thread)
            let mut spare = Vec::with_capacity(cmds.len());
            crate::alloc_count::watch();
            for cmd in cmds.drain(..) {
                spare.push(p.board(cmd));
            }
            assert_eq!(
                crate::alloc_count::calls(),
                0,
                "allocator calls on the audio thread"
            );
            drop(spare);
            set_board(&mut p, mid);
        }
        crate::alloc_count::watch();
        p.process(c);
        assert_eq!(
            crate::alloc_count::calls(),
            0,
            "allocator calls on the audio thread"
        );
        i += c.len();
    }
    let h = hf(&y);
    let w = |s: f32| (s * RATE as f32 / 240.0) as usize;
    let still = h[w(0.3)..w(0.58)]
        .iter()
        .chain(&h[w(1.2)..w(1.55)])
        .fold(0f32, |m, v| m.max(*v));
    let change = h[w(0.59)..w(0.6 + 0.1 + 0.15)]
        .iter()
        .fold(0f32, |m, v| m.max(*v));
    let level = (y.iter().map(|v| v * v).sum::<f32>() / y.len() as f32).sqrt();
    let db = |v: f32| 20.0 * (v / level).max(1e-12).log10();
    (db(change), db(still))
}

thread_local! {
    /// The board the processor was last turned into (a drag diffs from where it is, as the engine does).
    static LAST: std::cell::RefCell<Option<Board>> = const { std::cell::RefCell::new(None) };
}

fn p_board(_p: &BoardProcessor) -> Board {
    LAST.with(|l| l.borrow().clone().unwrap())
}

fn set_board(_p: &mut BoardProcessor, b: Board) {
    LAST.with(|l| *l.borrow_mut() = Some(b));
}

/// The review's clean rig: a clean amp, a 4x12, a tremolo, a room.
fn clean() -> Board {
    let mut trem = block("tremolo");
    set(&mut trem, "depth", 3.0);
    let mut room = block("room");
    set(&mut room, "mix", 30.0);
    Board::new(vec![block("amp_clean"), block("cab_4x12"), trem, room])
}

#[test]
fn knob_changes_switches_and_reorders_make_no_burst() {
    let base = clean();
    let edit = |f: &dyn Fn(&mut Board)| {
        let mut b = base.clone();
        f(&mut b);
        b
    };
    let cases: Vec<(&str, Board, usize)> = vec![
        (
            "cab distance jumped",
            edit(&|b| set(&mut b.blocks[1], "distance", 9.0)),
            1,
        ),
        (
            "cab distance dragged",
            edit(&|b| set(&mut b.blocks[1], "distance", 9.0)),
            6,
        ),
        (
            "cab high cut jumped",
            edit(&|b| set(&mut b.blocks[1], "high_cut", 2600.0)),
            1,
        ),
        (
            "cab mic type",
            edit(&|b| set(&mut b.blocks[1], "mic_type", 2.0)),
            1,
        ),
        (
            "cab mic model",
            edit(&|b| set(&mut b.blocks[1], "mic_model", 2.0)),
            1,
        ),
        (
            "amp treble jumped",
            edit(&|b| set(&mut b.blocks[0], "treble", 1.0)),
            1,
        ),
        ("amp bright", edit(&|b| set(&mut b.blocks[0], "bright", 1.0)), 1),
        ("tremolo wave", edit(&|b| set(&mut b.blocks[2], "wave", 2.0)), 1),
        (
            "room size dragged",
            edit(&|b| set(&mut b.blocks[3], "size", 9.0)),
            6,
        ),
        (
            "room size jumped",
            edit(&|b| set(&mut b.blocks[3], "size", 9.0)),
            1,
        ),
        ("blocks reordered", edit(&|b| b.blocks.swap(2, 3)), 1),
        (
            "a scene (five knobs at once)",
            edit(&|b| {
                set(&mut b.blocks[0], "treble", 2.0);
                set(&mut b.blocks[0], "gain", 6.0);
                set(&mut b.blocks[1], "distance", 7.0);
                set(&mut b.blocks[1], "high_cut", 4000.0);
                set(&mut b.blocks[3], "size", 8.0);
            }),
            1,
        ),
    ];
    let mut worst: Vec<(String, f32)> = Vec::new();
    for (name, to, steps) in &cases {
        let (db, still) = burst(&base, to, *steps);
        println!("{name}: above 8 kHz {db:.1} dB re the signal (standing still {still:.1})");
        worst.push((name.to_string(), db - (still + 6.0).max(LINE)));
    }
    // the review's line: a change's burst no more than 6 dB over the board's own high frequencies standing still;
    // on this clean chord those are far under anything heard, so under LINE passes too
    let bad: Vec<_> = worst.iter().filter(|(_, over)| *over > 0.0).collect();
    assert!(bad.is_empty(), "bursts: {bad:?}");
}

/// A pedal that only counts the pieces it's given.
struct Counter(Arc<AtomicUsize>);

impl Pedal for Counter {
    fn process(&mut self, _x: &mut [f32]) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
    fn set(&mut self, _v: &[f32; MAX_KNOBS]) {}
}

fn counter() -> (Box<dyn Pedal>, Arc<AtomicUsize>) {
    let n = Arc::new(AtomicUsize::new(0));
    (Box::new(Counter(n.clone())), n)
}

fn run_ms(p: &mut BoardProcessor, ms: usize) {
    let mut x = vec![0.1f32; RATE as usize * ms / 1000];
    p.process(&mut x);
}

/// P61: while one pedal's knob glides, only that pedal is run in 8-sample pieces. The whole board was, which cost a
/// NAM capture 3.5 to 6 times its CPU for as long as any knob was dragged.
#[test]
fn a_gliding_knob_splits_only_its_own_pedal() {
    let gate = block("gate");
    let other = block("studio_comp");
    let board = Board {
        blocks: vec![gate, other],
        level_db: 0.0,
    };
    let mut p = BoardProcessor::new(&board, RATE);
    let (pedal, calls) = counter();
    p.board(BoardCmd::Replace { block: other, pedal });
    run_ms(&mut p, 100);
    p.board(BoardCmd::Knob {
        uid: gate.uid,
        knob: gate.def().knob_index("threshold").unwrap(),
        value: -30.0,
    });
    let before = calls.load(Ordering::Relaxed);
    let mut x = vec![0.1f32; CHUNK];
    p.process(&mut x);
    assert_eq!(calls.load(Ordering::Relaxed) - before, 1);
}

/// P61: a pedal removed just before the tone changes is dropped once faded, which moved every later slot up while the
/// ring-out still counted the old places: the amp before the delay went on playing the guitar.
#[test]
fn a_removed_pedal_does_not_leave_the_old_amp_playing_as_the_tone_rings_out() {
    let first = block("gate");
    let amp = block("studio_comp");
    let delay = block("digital_delay");
    let board = Board {
        blocks: vec![first, amp, delay],
        level_db: 0.0,
    };
    let mut p = BoardProcessor::new(&board, RATE);
    let (pedal, calls) = counter();
    p.board(BoardCmd::Replace { block: amp, pedal });
    run_ms(&mut p, 100);
    p.board(BoardCmd::Remove { uid: first.uid });
    assert!(p.spill());
    run_ms(&mut p, 200);
    let after = calls.load(Ordering::Relaxed);
    run_ms(&mut p, 100);
    assert_eq!(calls.load(Ordering::Relaxed), after);
}
