//! A song tone on captures that doesn't hiss far more than it does on our models (P56.2, D712). New code. A capture's
//! gain says little about its noise: a Bassman within a point of the song's gain can raise an idle guitar 25 dB more
//! than our amp at the same loudness, and a gate hides that only while nothing is played. So each finished board is
//! held against the same tone on our models (`Tried::fine`); one that's far noisier, or can't be brought to its
//! loudness, gets the next-best capture for the block to blame, then our own model for it (`settle`).

use qrs_audio::board::Board;
use qrs_audio::board::finish::Report;

/// A board on captures may raise an idle guitar's noise this much more than our models, both at the song's loudness
/// (dB), ...
pub const NOISIER_DB: f32 = 12.0;
/// A bass tone less: what's measured is the louder of hiss and mains buzz, and a bass amp's buzz covers some of the hiss a
/// pedal's capture adds (two SansAmp tones measured under 12 that were 15.5 dB noisier on a mix of both).
pub const NOISIER_BASS_DB: f32 = 8.0;
/// ... and any board may raise it this much: nobody hears the difference under it.
pub const NOISE_DB: f32 = 22.0;
/// A board this far from its loudness after finishing (LU) doesn't play.
pub const OUT_OF_REACH_LU: f32 = 2.0;
/// Next-best captures tried for a block before our model plays it.
const TRIES: usize = 3;

/// What the picker leaves out for one tone: captures at a block (its place on our modelled board), and blocks that stay
/// ours.
#[derive(Clone, Debug, Default)]
pub struct Skip {
    pub captures: Vec<(usize, u32)>,
    pub blocks: Vec<usize>,
}

impl Skip {
    pub fn has(&self, block: usize, id: u32) -> bool {
        self.blocks.contains(&block) || self.captures.contains(&(block, id))
    }
}

/// A tone's board with some captures, finished.
#[derive(Clone, Debug)]
pub struct Tried {
    /// Before its level, gate and make-up.
    pub made: Board,
    pub report: Report,
    /// How much it raises an idle guitar's noise, its gate open, at the level it plays at (dB).
    pub noise_db: f32,
    pub bass: bool,
    /// The amp and pedal captures on it: the block's place on our modelled board, the capture.
    pub picks: Vec<(usize, u32)>,
    /// A capture or an IR plays on it.
    pub files: bool,
}

impl Tried {
    /// It plays at its loudness, and isn't far noisier than our models (`ours_db`).
    pub fn fine(&self, ours_db: f32) -> bool {
        let over = if self.bass { NOISIER_BASS_DB } else { NOISIER_DB };
        self.in_reach() && (self.noise_db <= NOISE_DB || self.noise_db - ours_db <= over)
    }

    pub fn in_reach(&self) -> bool {
        !self.report.silent && (self.report.lufs - self.report.want_lufs).abs() <= OUT_OF_REACH_LU
    }
}

/// How a tone came to the board it plays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Came {
    /// The captures picked first.
    #[default]
    First,
    /// Another capture for a block.
    Next,
    /// Our model for a block, a capture left on another.
    Partly,
    /// Our amp and pedals, through a cab's IR.
    Cab,
    /// Our models alone.
    Models,
}

/// `make` for each, at the same time.
fn all(make: &(dyn Fn(&Skip) -> Tried + Sync), skips: &[Skip]) -> Vec<Tried> {
    std::thread::scope(|s| {
        let running: Vec<_> = skips.iter().map(|k| s.spawn(move || make(k))).collect();
        running
            .into_iter()
            .map(|r| r.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

fn ours_at(blocks: &[usize]) -> Skip {
    Skip {
        blocks: blocks.to_vec(),
        ..Default::default()
    }
}

/// The first board that's `fine`: the picker's own, then with the next-best captures for the block that makes the noise,
/// then with our model there, then with our amp and pedals. None: our models alone. `picks` says which amp and pedal
/// captures a board gets, reading and rendering nothing; `make` builds and finishes one (measurements are kept, so the
/// same answer comes without rendering the next time). Boards that don't wait for each other are made together.
pub fn settle(
    picks: &dyn Fn(&Skip) -> Vec<(usize, u32)>,
    make: &(dyn Fn(&Skip) -> Tried + Sync),
    ours_db: f32,
) -> Option<(Tried, Came)> {
    let first = make(&Skip::default());
    if first.fine(ours_db) {
        return Some((first, Came::First));
    }
    let mut blocks: Vec<usize> = first.picks.iter().map(|p| p.0).collect();
    // (which one: the noise without it says)
    if blocks.len() > 1 {
        let skips: Vec<Skip> = blocks.iter().map(|&b| ours_at(&[b])).collect();
        let noise = |t: &Tried| if t.in_reach() { t.noise_db } else { f32::INFINITY };
        let mut without: Vec<(f32, usize)> = all(make, &skips).iter().map(noise).zip(blocks).collect();
        without.sort_by(|a, b| a.0.total_cmp(&b.0));
        blocks = without.into_iter().map(|w| w.1).collect();
    }
    let block = *blocks.first()?;
    let at = |p: &[(usize, u32)]| p.iter().find(|p| p.0 == block).copied();
    let mut skip = Skip::default();
    let mut tries = Vec::new();
    let mut now = at(&first.picks);
    while let Some(p) = now {
        skip.captures.push(p);
        now = at(&picks(&skip)).filter(|_| tries.len() < TRIES);
        if now.is_some() {
            tries.push(skip.clone());
        }
    }
    if let Some(t) = all(make, &tries).into_iter().find(|t| t.fine(ours_db)) {
        return Some((t, Came::Next));
    }
    // (one block ours, then all of them; a capture that moves on to a drive that had none is in the way there too)
    let mut next = 0;
    while next < blocks.len() {
        next += 1;
        let t = make(&ours_at(&blocks[..next]));
        if t.fine(ours_db) && t.files {
            let came = if t.picks.is_empty() {
                Came::Cab
            } else {
                Came::Partly
            };
            return Some((t, came));
        }
        for p in &t.picks {
            if !blocks.contains(&p.0) {
                blocks.push(p.0);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pretend tone: an amp (block 1) and a pedal (block 0), each with captures from the best on: (id, noise it adds).
    fn made(pedals: &[(u32, f32)], amps: &[(u32, f32)], ir: bool, skip: &Skip) -> Tried {
        let (mut noise, mut picks) = (10.0, Vec::new());
        for (block, caps) in [(0, pedals), (1, amps)] {
            if let Some(c) = caps.iter().find(|c| !skip.has(block, c.0)) {
                noise += c.1;
                picks.push((block, c.0));
            }
        }
        Tried {
            made: Board::default(),
            report: Report {
                lufs: -18.5,
                want_lufs: -18.5,
                ..Default::default()
            },
            noise_db: noise,
            bass: false,
            files: ir || !picks.is_empty(),
            picks,
        }
    }

    fn ids(t: &Tried) -> Vec<u32> {
        t.picks.iter().map(|p| p.1).collect()
    }

    #[test]
    fn a_noisy_capture_gives_way_to_the_next_and_then_to_our_model() {
        let go = |pedals: &[(u32, f32)], amps: &[(u32, f32)], ir: bool| {
            settle(
                &|s| made(pedals, amps, ir, s).picks,
                &|s| made(pedals, amps, ir, s),
                10.0,
            )
        };
        // quiet enough: the picker's own
        let (t, c) = go(&[(1, 2.0)], &[(2, 8.0)], false).unwrap();
        assert_eq!((ids(&t), c), (vec![1, 2], Came::First));
        // the amp hisses, the one after it doesn't; the pedal stays
        let (t, c) = go(&[(1, 2.0)], &[(2, 30.0), (3, 20.0), (4, 5.0)], false).unwrap();
        assert_eq!((ids(&t), c), (vec![1, 4], Came::Next));
        // the pedal hisses and nothing replaces it: ours there, the amp's capture stays
        let (t, c) = go(&[(1, 30.0)], &[(2, 5.0)], false).unwrap();
        assert_eq!((ids(&t), c), (vec![2], Came::Partly));
        // both do: our amp and pedals through the IR, or our models when there's none
        let (t, c) = go(&[(1, 30.0)], &[(2, 30.0)], true).unwrap();
        assert_eq!((ids(&t), c), (vec![], Came::Cab));
        assert!(go(&[(1, 30.0)], &[(2, 30.0)], false).is_none());
    }

    #[test]
    fn noise_counts_only_when_it_is_loud_and_more_than_ours() {
        let t = |noise_db: f32, lufs: f32| Tried {
            noise_db,
            report: Report {
                lufs,
                want_lufs: -18.5,
                ..Default::default()
            },
            ..made(&[], &[], false, &Skip::default())
        };
        assert!(t(NOISE_DB, -18.5).fine(-5.0), "too quiet to hear");
        assert!(t(50.0, -18.5).fine(45.0), "ours hisses as much");
        assert!(!t(40.0, -18.5).fine(20.0));
        let bass = |noise_db: f32| Tried {
            bass: true,
            ..t(noise_db, -18.5)
        };
        assert!(t(30.0, -18.5).fine(20.0) && !bass(30.0).fine(20.0) && bass(27.0).fine(20.0));
        assert!(!t(10.0, -22.0).fine(10.0), "out of reach");
    }
}
