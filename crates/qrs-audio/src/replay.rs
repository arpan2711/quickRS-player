//! A recorded take played through the live scorer (detect.rs `Scorer`) as if it were being played now: the input's
//! own pluck detector (`rt::onset`) finds the plucks as the audio comes in, 10 ms at a time, and the scorer judges
//! them exactly as it does in the app. A take's report (`take::report`) is made from what it judged, so the tests,
//! `quickrs-cli take` and `take-check`, the chord bench's `--take` and the corpus all score as the app does. (In
//! the app a take's report comes from the scorer that judged it live, not from a replay.)

use qrs_analysis::detect::{Judgement, Live, LiveTake, Pluck, SampleSource, Scorer};
use qrs_analysis::instrument::Instrument;
use qrs_analysis::take::{self, TakeInput, TakeReport, TakeTiming};
use qrs_formats::Arrangement;

use crate::rt::onset::OnsetDetector;

/// How a take is replayed.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Expect every note this many semitones from where it's charted (`Scorer::transpose`): `--transpose`'s null
    /// test (the chart a fret off, so every note credited is a false accept).
    pub transpose: i32,
    /// The plucks (take samples) instead of the pluck detector's: where they really were (a synth's), to tell a
    /// pluck not found from a sound refused.
    pub plucks: Option<Vec<u64>>,
    /// The instrument heard (default: a bass for a bass part, else a guitar).
    pub instrument: Option<Instrument>,
    /// Chords judged as before D960 (`Scorer::one_string_passes`): a bench's "before".
    pub one_string_passes: bool,
}

/// A replay's result: the scorer as it stands at the take's end, and the plucks it was given (take samples).
pub struct Replay {
    pub scorer: Scorer,
    pub plucks: Vec<u64>,
}

impl Replay {
    /// Each scorer group's judgement (None: before or after the take).
    pub fn states(&self) -> Vec<Option<Judgement>> {
        self.scorer.groups.iter().map(|g| g.state).collect()
    }
}

/// The recording up to `now` (what the capture ring would hold at that moment).
struct Upto<'a> {
    x: &'a [f32],
    rate: u32,
    now: usize,
}

impl SampleSource for Upto<'_> {
    fn rate(&self) -> u32 {
        self.rate
    }
    fn written(&self) -> u64 {
        self.now as u64
    }
    fn read(&self, start: u64, out: &mut [f32]) -> bool {
        let (s, n) = (start as usize, out.len());
        if s + n > self.now {
            return false;
        }
        out.copy_from_slice(&self.x[s..s + n]);
        true
    }
    fn latest(&self, out: &mut [f32]) -> bool {
        let n = out.len();
        if n > self.now {
            return false;
        }
        out.copy_from_slice(&self.x[self.now - n..self.now]);
        true
    }
}

/// The plucks the input's detector finds in `x` (samples), fed as the app feeds it.
pub fn plucks(x: &[f32], rate: u32, bass: bool) -> Vec<u64> {
    let mut det = OnsetDetector::new(rate);
    det.bass = bass;
    let mut out = Vec::new();
    for (k, c) in x.chunks(128).enumerate() {
        det.feed(c, (k * 128) as u64, |i, _| out.push(i));
    }
    out.sort_unstable();
    out
}

fn instrument_of(arr: &Arrangement, opts: &Options) -> Instrument {
    opts.instrument.unwrap_or(if arr.is_bass {
        Instrument::Bass
    } else {
        Instrument::Guitar
    })
}

/// Play `x` (mono at `timing.rate`; sample i at chart time `timing.chart_time(i)`) through a scorer of `arr`.
pub fn replay(arr: &Arrangement, x: &[f32], timing: &TakeTiming, opts: &Options) -> Replay {
    let rate = timing.rate.max(1);
    let inst = instrument_of(arr, opts);
    let plucks = opts
        .plucks
        .clone()
        .unwrap_or_else(|| plucks(x, rate, inst.is_bass()));
    let mut s = Scorer::new(arr);
    s.set_instrument(inst);
    s.set_speed(timing.speed);
    s.transpose(opts.transpose);
    s.one_string_passes = opts.one_string_passes;
    s.reset_from(timing.chart_time(0.0));
    let step = (0.01 * rate as f64) as usize;
    let (mut fed, mut now) = (0, 0);
    while now < x.len() {
        now = (now + step).min(x.len());
        // (a pluck is told 256 samples after it, as the detector decides)
        let new: Vec<Pluck> = plucks[fed..]
            .iter()
            .take_while(|&&i| (i as usize) + 256 <= now)
            .map(|&i| Pluck {
                index: i,
                song_time: timing.chart_time(i as f64),
            })
            .collect();
        fed += new.len();
        s.feed(new);
        let src = Upto { x, rate, now };
        let live = Live {
            source: &src,
            level: 0.05,
            latency: 0.0,
        };
        let t = timing.chart_time(now as f64);
        s.update(t, Some(&live), now as f64 / rate as f64);
    }
    Replay { scorer: s, plucks }
}

/// What the live scorer judges in a recorded take (`Scorer::outcome` over its stretch).
pub fn live_take(input: &TakeInput, opts: &Options) -> LiveTake {
    replay(&input.arr, &input.samples, &input.timing, opts)
        .scorer
        .outcome(input.from, input.to, 0)
}

/// A recorded take's report, scored by the live scorer (`live_take`, then `take::report`).
pub fn take_report(input: &TakeInput, opts: &Options) -> TakeReport {
    let live = live_take(input, opts);
    take::report(input, &live, &|_| {}, &std::sync::atomic::AtomicBool::new(false)).expect("not cancelled")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bass_parts_take_is_heard_as_a_bass() {
        let mut arr = Arrangement::new("Bass");
        arr.is_bass = true;
        assert_eq!(instrument_of(&arr, &Options::default()), Instrument::Bass);
        arr.is_bass = false;
        assert_eq!(instrument_of(&arr, &Options::default()), Instrument::Guitar);
        arr.is_bass = true;
        let five = Options {
            instrument: Some(Instrument::Bass5),
            ..Default::default()
        };
        assert_eq!(instrument_of(&arr, &five), Instrument::Bass5);
    }
}
