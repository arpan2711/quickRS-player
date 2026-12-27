//! A riff held (P63, the amp room's "Loop my riff"): the player's last phrase cut out of the capture ring, or an old one
//! from a file, to go round through the rig in place of the live guitar while they turn the knobs. New in quickRS.
//!
//! Everything here runs off the audio thread: finding the phrase, trimming it, joining its end to its start, bringing it
//! to another rate. The input side (`rt::input`) only reads the finished samples round and round.
//!
//! The phrase is what lies between two quiets of `GAP`. Quiet is a level near the noise floor, or one that doesn't move
//! at all (hum, louder or softer as a hand touches the strings: a string always dies away). A note counts when it is
//! well over the floor, sings for a moment and has a pitch: a knock, a crackle or a hand on the strings doesn't start a
//! phrase or end one. Scratched strings beside notes of the same loudness are part of it.

use std::io;
use std::ops::Range;
use std::path::Path;

use crate::decode::{decode_symphonia, resample};
use crate::recorder::write_dry;
use crate::rt::CaptureRing;
use crate::rt::onset::OnsetDetector;

/// This much quiet (s) ends one phrase and begins another.
pub const GAP: f32 = 1.5;
/// The longest and the shortest phrase (s). A longer one keeps its end.
pub const LONGEST: f32 = 30.0;
pub const SHORTEST: f32 = 0.5;
/// A riff's file is this long (s) at most.
const LONGEST_FILE: f32 = 600.0;

/// Levels are looked at every `HOP`, over `SPAN` round it: whole periods of 50 and 60 Hz, so hum is a flat line.
const HOP: f32 = 0.01;
const SPAN: f32 = 0.05;
/// A level that stays within this (1.2 dB) for `FLAT` hops isn't a string.
const STEADY: f32 = 1.15;
const FLAT: usize = 70;
/// Under this (RMS, -66 dBFS) it's quiet, whatever the floor.
const SILENCE: f32 = 0.0005;
/// The phrase has died away this far under its loudest (-40 dB): what's left goes under the note it starts with.
const GONE: f32 = 0.01;
/// The riff starts this long (s) before the pick.
const LEAD: f32 = 0.008;
/// Its end is crossed into its start over this (s).
const SEAM: f32 = 0.02;

/// A phrase that goes round without a join: after the last sample comes the first.
#[derive(Clone, Debug, PartialEq)]
pub struct Riff {
    pub rate: u32,
    /// The dry guitar as it came in, before the input gain and the rig.
    pub samples: Vec<f32>,
    /// Where each note begins, just before the pick; the first is 0.
    pub starts: Vec<u32>,
    /// How hard it's picked (the notes' RMS, the middle one).
    pub level: f32,
}

impl Riff {
    pub fn seconds(&self) -> f64 {
        self.samples.len() as f64 / self.rate.max(1) as f64
    }

    /// The start of the note that sounds at sample `at`.
    pub fn note_at(&self, at: usize) -> usize {
        let i = self.starts.partition_point(|&s| s as usize <= at);
        i.checked_sub(1).map_or(0, |i| self.starts[i] as usize)
    }

    /// `x[r]` made to go round: the last `SEAM` of it runs into what came before its start.
    fn looped(x: &[f32], rate: u32, notes: &[Note], r: Range<usize>) -> Riff {
        let mut samples = x[r.clone()].to_vec();
        let seam = ((SEAM * rate as f32) as usize).min(samples.len() / 2);
        let tail = samples.len() - seam;
        for (i, v) in samples[tail..].iter_mut().enumerate() {
            let w = (i + 1) as f32 / (seam + 1) as f32;
            // (nothing before the start, in a file that begins on a note: silence)
            let before = (r.start + i).checked_sub(seam).map_or(0.0, |k| x[k]);
            *v += (before - *v) * w;
        }
        let mut starts: Vec<u32> = notes
            .iter()
            .filter(|n| r.contains(&n.start))
            .map(|n| (n.start - r.start) as u32)
            .collect();
        // (the detector finds a strum's strings one by one, or a chord's first beat again)
        let near = (0.12 * rate as f32) as u32;
        starts.insert(0, 0);
        starts.dedup_by(|b, a| *b < *a + near);
        let mut levels: Vec<f32> = notes.iter().map(|n| n.level).collect();
        levels.sort_by(f32::total_cmp);
        Riff {
            rate,
            samples,
            starts,
            level: levels.get(levels.len() / 2).copied().unwrap_or(0.0),
        }
    }

    /// The playing in a whole recording of the dry guitar, first note to last, as a riff (a take's dry file put through
    /// another rig). None: no playing in it.
    pub fn of_take(x: &[f32], rate: u32) -> Option<Riff> {
        let h = Heard::new(x, rate, false, 0.0);
        let r = h.first_to_last(&h.notes)?;
        Some(Riff::looped(x, rate, &h.notes, r))
    }

    /// The same riff at another rate, still without a join. None if it can't be done.
    pub fn at_rate(&self, rate: u32) -> Option<Riff> {
        let n = self.samples.len();
        if rate == self.rate || n == 0 {
            return Some(self.clone());
        }
        let (from, to) = (self.rate as usize, rate as usize);
        let gcd = |mut a: usize, mut b: usize| {
            while b > 0 {
                (a, b) = (b, a % b);
            }
            a.max(1)
        };
        // the resampler hears what goes round either side of it (a whole number of samples at both rates), so the join
        // is one there too
        let g = gcd(from, to);
        let k = 4096usize.div_ceil(from / g);
        let (pad, skip) = (k * from / g, k * to / g);
        let round: Vec<f32> = (0..n + 2 * pad)
            .map(|i| self.samples[(i + n - pad % n) % n])
            .collect();
        let y = resample(round, 1, self.rate, rate).ok()?;
        let len = (n as f64 * to as f64 / from as f64).round() as usize;
        Some(Riff {
            rate,
            samples: y.get(skip..skip + len)?.to_vec(),
            starts: self
                .starts
                .iter()
                .map(|&s| (s as u64 * to as u64 / from as u64) as u32)
                .collect(),
            level: self.level,
        })
    }

    /// Save it as a WAV (24-bit mono at its own rate), whole or not at all.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let part = path.with_extension("part");
        write_dry(&part, self.rate, &self.samples)
            .and_then(|_| std::fs::rename(&part, path))
            .inspect_err(|_| {
                let _ = std::fs::remove_file(&part);
            })
    }

    /// A riff saved by `save`. (Any mono WAV that goes round by itself will do; for a take there is `of_take`.)
    pub fn load(path: &Path) -> io::Result<Riff> {
        let (samples, rate) = read_mono(path)?;
        let h = Heard::new(&samples, rate, false, 0.0);
        let all = 0..samples.len();
        if samples.len() < (SHORTEST * 0.5 * rate as f32) as usize {
            return Err(io::Error::other("too short to be a riff"));
        }
        let mut r = Riff::looped(&samples, rate, &h.notes, all);
        // (its join is made already)
        r.samples = samples;
        Ok(r)
    }
}

/// A WAV's first channel, and its rate.
pub fn read_mono(path: &Path) -> io::Result<(Vec<f32>, u32)> {
    // (192 kHz at 8 bytes a frame: far more than a riff or a take's dry guitar here)
    if std::fs::metadata(path)?.len() as f32 > LONGEST_FILE * 192_000.0 * 8.0 {
        return Err(io::Error::other("too long"));
    }
    let pcm = decode_symphonia(&std::fs::read(path)?, "wav").map_err(io::Error::other)?;
    let x: Vec<f32> = pcm
        .samples
        .iter()
        .step_by(pcm.channels.max(1) as usize)
        .map(|v| if v.is_finite() { v.clamp(-4.0, 4.0) } else { 0.0 })
        .collect();
    if pcm.rate < 8000 || x.len() as f32 > LONGEST_FILE * pcm.rate as f32 {
        return Err(io::Error::other("not a recording of a guitar"));
    }
    Ok((x, pcm.rate))
}

/// The last phrase played, out of what the ring still holds at the input's present rate. `bass` and `floor` are the pluck
/// detector's settings. Takes tens of milliseconds: not for a frame, and never on an audio thread.
pub fn last_phrase(ring: &CaptureRing, bass: bool, floor: f32) -> Option<Riff> {
    let (since, rate) = ring.era();
    let now = ring.written();
    // (a quarter of a second off the oldest: the input writes on while this is copied)
    let from = since.max((now + rate as u64 / 4).saturating_sub(ring.window()));
    let mut x = vec![0.0f32; now.checked_sub(from)? as usize];
    if !ring.read(from, &mut x) {
        return None;
    }
    let h = Heard::new(&x, rate, bass, floor);
    let (first, r) = h.last_phrase()?;
    Some(Riff::looped(&x, rate, &h.notes[first..], r))
}

/// A note that counts: where it begins (just before the pick), its hop, and its level.
struct Note {
    start: usize,
    hop: usize,
    level: f32,
}

/// A recording listened through: its levels, what's quiet, and its notes.
struct Heard {
    rate: f32,
    len: usize,
    hop: usize,
    /// The RMS round each hop.
    level: Vec<f32>,
    /// Under this it's quiet.
    quiet: f32,
    steady: Vec<bool>,
    notes: Vec<Note>,
}

impl Heard {
    fn new(x: &[f32], rate: u32, bass: bool, floor: f32) -> Heard {
        let rf = rate as f32;
        let hop = ((HOP * rf) as usize).max(1);
        let level = levels(x, hop, (SPAN / HOP / 2.0) as usize);
        let (noise, quiet) = quiet_under(&level);
        let mut h = Heard {
            rate: rf,
            len: x.len(),
            hop,
            steady: steady(&level),
            level,
            quiet,
            notes: Vec::new(),
        };
        let mut found: Vec<(usize, f32, bool)> = Vec::new();
        let mut detector = OnsetDetector::new(rate);
        detector.bass = bass;
        if floor > 0.0 {
            detector.min_energy = floor;
        }
        for (k, c) in x.chunks(128).enumerate() {
            detector.feed(c, (k * 128) as u64, |i, _| {
                let i = (i as usize).min(x.len());
                let at = i / hop;
                let loud = h.loudest(at..at + 8);
                let over = loud > 3.0 * noise && loud > 3.0 * SILENCE;
                let still = h.steady.get(at + 8).copied().unwrap_or(false);
                if over && !still {
                    found.push((i, loud, sings(x, i, rf, loud.max(1e-9))));
                }
            });
        }
        found.sort_by_key(|f| f.0);
        // a scratch counts beside a note of its own loudness, or beside a scratch that does
        let near = (0.4 * rf) as usize;
        let beside = |a: &(usize, f32, bool), b: &(usize, f32, bool)| {
            b.2 && a.0.abs_diff(b.0) < near && a.1 > 0.25 * b.1
        };
        for i in 1..found.len() {
            found[i].2 |= beside(&found[i], &found[i - 1]);
        }
        for i in (1..found.len()).rev() {
            found[i - 1].2 |= beside(&found[i - 1], &found[i]);
        }
        h.notes = found
            .iter()
            .filter(|f| f.2)
            .filter_map(|&(i, level, _)| {
                Some(Note {
                    start: pick_of(x, i, rf)?.saturating_sub((LEAD * rf) as usize),
                    hop: i / hop,
                    level,
                })
            })
            .collect();
        h
    }

    fn loudest(&self, hops: Range<usize>) -> f32 {
        let end = hops.end.min(self.level.len());
        self.level[hops.start.min(end)..end]
            .iter()
            .fold(0.0, |m, &v| m.max(v))
    }

    fn is_quiet(&self, hop: usize, under: f32) -> bool {
        self.level[hop] < under || self.steady[hop]
    }

    /// Whether between two notes there was `GAP` of quiet.
    fn apart(&self, a: &Note, b: &Note) -> bool {
        let need = (GAP / HOP) as usize;
        let mut run = 0;
        (a.hop..b.hop).any(|h| {
            run = if self.is_quiet(h, self.quiet) { run + 1 } else { 0 };
            run >= need
        })
    }

    /// The samples of `notes`: the first one's start to where the last has died away.
    fn first_to_last(&self, notes: &[Note]) -> Option<Range<usize>> {
        let (first, last) = (notes.first()?, notes.last()?);
        let loud = notes.iter().fold(0.0f32, |m, n| m.max(n.level));
        let under = self.quiet.max(loud * GONE);
        // (0.1 s of it: a low string's own beat isn't its end)
        let mut run = 0;
        let end = (last.hop + 8..self.level.len())
            .find(|&h| {
                run = if self.is_quiet(h, under) { run + 1 } else { 0 };
                run >= 10
            })
            .map_or(self.len, |h| (h - 9) * self.hop);
        let r = first.start..end;
        (r.len() as f32 >= SHORTEST * self.rate).then_some(r)
    }

    /// The last phrase that's long enough: the first of its notes, and its samples.
    fn last_phrase(&self) -> Option<(usize, Range<usize>)> {
        let mut to = self.notes.len();
        while to > 0 {
            let mut from = to - 1;
            while from > 0 && !self.apart(&self.notes[from - 1], &self.notes[from]) {
                from -= 1;
            }
            if let Some(r) = self.first_to_last(&self.notes[from..to]) {
                // (too long: from a note, still)
                let most = (LONGEST * self.rate) as usize;
                let first = (from..to).find(|&i| self.notes[i].start + most >= r.end);
                return first.map(|i| (i, self.notes[i].start..r.end));
            }
            to = from;
        }
        None
    }
}

/// The RMS every `hop` samples, over `side` hops either way.
fn levels(x: &[f32], hop: usize, side: usize) -> Vec<f32> {
    let sums: Vec<f64> = x
        .chunks(hop)
        .map(|c| c.iter().map(|v| (*v as f64).powi(2)).sum())
        .collect();
    (0..sums.len())
        .map(|i| {
            let r = i.saturating_sub(side)..(i + side).min(sums.len()).max(i + 1);
            let n = (r.len() * hop).min(x.len()) as f64;
            (sums[r].iter().sum::<f64>() / n).sqrt() as f32
        })
        .collect()
}

/// The noise floor, and the level under which it's quiet: twice the floor. Neither is ever near the playing (20 and 12 dB
/// under it): someone who never stopped leaves no floor to find.
fn quiet_under(level: &[f32]) -> (f32, f32) {
    // (exact silence is an input that wasn't there yet)
    let mut v: Vec<f32> = level
        .windows(30)
        .map(|w| w.iter().sum::<f32>() / 30.0)
        .filter(|&l| l > 1e-6)
        .collect();
    v.sort_by(f32::total_cmp);
    let at = |q: usize| v.get(v.len() * q / 100).copied().unwrap_or(0.0);
    let (noise, loud) = (at(5), at(95));
    let quiet = (2.0 * noise).min(loud * 0.25).max(SILENCE);
    (noise.min(loud * 0.1), quiet)
}

/// The hops that belong to a stretch as flat as hum.
fn steady(level: &[f32]) -> Vec<bool> {
    let mut out = vec![false; level.len()];
    for (i, w) in level.windows(FLAT).enumerate() {
        let (lo, hi) = w
            .iter()
            .fold((f32::MAX, 0.0f32), |(l, h), &v| (l.min(v), h.max(v)));
        if hi < lo * STEADY {
            out[i..i + FLAT].fill(true);
        }
    }
    out
}

/// Whether the sound after the pluck at `at` is a string's: still there 50 to 90 ms on, and with a pitch.
fn sings(x: &[f32], at: usize, rate: f32, loud: f32) -> bool {
    let s = |ms: f32| (at + (ms * 1e-3 * rate) as usize).min(x.len());
    // (about 8 kHz is plenty for a pitch, and leaves most of a scratch's hiss out)
    let step = ((rate / 8000.0) as usize).max(1);
    let y: Vec<f32> = x[s(15.0)..s(90.0)]
        .chunks_exact(step)
        .map(|c| c.iter().sum::<f32>() / step as f32)
        .collect();
    let rms = |y: &[f32]| (y.iter().map(|v| v * v).sum::<f32>() / y.len().max(1) as f32).sqrt();
    if y.len() < 300 || rms(&y[y.len() / 2..]) < loud * 0.2 {
        return false;
    }
    let mean = y.iter().sum::<f32>() / y.len() as f32;
    // the best match with itself a period later (30 Hz and up), past the first dip: a thud matches only itself
    let mut dipped = false;
    (1..y.len() * 45 / 100).any(|lag| {
        let (mut ab, mut aa, mut bb) = (0.0f32, 0.0f32, 0.0f32);
        for (a, b) in y.iter().zip(&y[lag..]) {
            let (a, b) = (a - mean, b - mean);
            ab += a * b;
            aa += a * a;
            bb += b * b;
        }
        let r = ab / (aa * bb).sqrt().max(1e-12);
        dipped |= r < 0.2;
        dipped && r > 0.45
    })
}

/// Where the pluck found at `at` begins: its first millisecond clearly over what was there before. (By how fast the signal
/// moves: a pick snaps, where the note before it, still ringing under it, only hums.) None: nothing snapped, it's that note swelling as its strings beat.
fn pick_of(x: &[f32], at: usize, rate: f32) -> Option<usize> {
    let ms = ((rate / 1000.0) as usize).max(1);
    let from = at.saturating_sub(80 * ms);
    let peaks: Vec<f32> = x[from..(at + 40 * ms).min(x.len())]
        .chunks(ms)
        .map(|c| c.windows(2).fold(0.0f32, |m, v| m.max((v[1] - v[0]).abs())))
        .collect();
    let top = |p: &[f32]| p.iter().fold(0.0f32, |m, &v| m.max(v));
    // (25 ms of before: two turns of a low string)
    let over = (top(&peaks) * 0.1).max(1.5 * top(&peaks[..peaks.len().min(25)]));
    let i = peaks.iter().position(|&p| p > over)?;
    Some(from + i * ms)
}

/// Two bars of a minor riff on synthesised strings, its last note left to ring, from its first pick on (about 3.5 s): for
/// tests and pictures, where a phrase must sound like one.
pub fn test_phrase(rate: u32) -> Vec<f32> {
    use crate::synth::{SynthNote, dry_real};
    let note = |t: f64, string: i32, fret: i32| SynthNote {
        t,
        string,
        fret,
        sus: 0.0,
        tech: qrs_formats::Techs::NONE,
        slide_to: -1,
        bend: 0.0,
        in_chord: false,
    };
    // (time, string, fret): E minor, ending on an E chord
    let mut notes: Vec<SynthNote> = [
        (0.0, 0, 0),
        (0.25, 0, 3),
        (0.5, 1, 0),
        (0.75, 1, 2),
        (1.0, 2, 0),
        (1.25, 1, 2),
        (1.5, 1, 0),
        (1.75, 0, 3),
    ]
    .map(|(t, s, f)| note(t, s, f))
    .to_vec();
    for (s, f) in [(0, 0), (1, 2), (2, 2)] {
        let mut n = note(2.0, s, f);
        n.sus = 1.4;
        notes.push(n);
    }
    let mut x = dry_real(&notes, &[40, 45, 50, 55, 59, 64], 3.6, false, rate);
    let peak = x.iter().fold(1e-9f32, |m, v| m.max(v.abs()));
    for v in &mut x {
        *v *= 0.3 / peak;
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::Rng;

    const RATE: u32 = 48000;

    /// A room: `secs` of hiss at `hiss` and mains hum at `hum` (peak), 50 Hz with its harmonics.
    fn room(secs: f32, hiss: f32, hum: f32, rate: u32) -> Vec<f32> {
        let mut rng = Rng::new(3);
        (0..(secs * rate as f32) as usize)
            .map(|n| {
                let w = std::f32::consts::TAU * 50.0 * n as f32 / rate as f32;
                let h = (1..8)
                    .map(|k| (w * k as f32 + k as f32).sin() / k as f32)
                    .sum::<f32>();
                hiss * (rng.uniform() as f32 * 2.0 - 1.0) + hum * h
            })
            .collect()
    }

    fn add(x: &mut [f32], at: f32, rate: u32, y: &[f32]) {
        for (o, v) in x[(at * rate as f32) as usize..].iter_mut().zip(y) {
            *o += v;
        }
    }

    fn ring_of(x: &[f32], rate: u32) -> CaptureRing {
        let r = CaptureRing::new(21);
        r.set_rate(rate);
        for c in x.chunks(256) {
            r.write(c);
        }
        r
    }

    fn cut(x: &[f32], rate: u32) -> Option<Riff> {
        last_phrase(&ring_of(x, rate), false, 0.004)
    }

    /// A phrase of `test_phrase` with its last chord stopped by the hand at `stop` s.
    fn phrase(stop: f32, rate: u32) -> Vec<f32> {
        let mut x = test_phrase(rate);
        let (at, over) = ((stop * rate as f32) as usize, rate as usize / 50);
        x.truncate(at + over);
        for (i, v) in x[at..].iter_mut().enumerate() {
            *v *= 1.0 - i as f32 / over as f32;
        }
        x
    }

    /// Where `y`'s first 0.4 s sits in `x`.
    fn found_at(x: &[f32], y: &Riff) -> f32 {
        let head = &y.samples[..y.rate as usize / 5];
        let far = |at: usize| {
            head.iter()
                .step_by(7)
                .zip(x[at..].iter().step_by(7))
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f32>()
        };
        let at = (0..x.len() - head.len()).min_by(|&a, &b| far(a).total_cmp(&far(b)));
        at.unwrap() as f32 / y.rate as f32
    }

    #[test]
    fn the_last_phrase_is_cut_from_silence_to_silence() {
        // an older phrase, two quiet seconds, then the last one from 9 s, stopped at 11.6 s; L pressed at 14 s
        for (hiss, hum) in [(0.0, 0.0), (0.0005, 0.0), (0.0003, 0.002)] {
            let mut x = room(14.0, hiss, hum, RATE);
            let older: Vec<f32> = phrase(3.0, RATE).iter().map(|v| 0.5 * v).collect();
            add(&mut x, 3.0, RATE, &older);
            add(&mut x, 9.0, RATE, &phrase(2.6, RATE));
            let t = std::time::Instant::now();
            let r = cut(&x, RATE).expect("a phrase");
            let took = t.elapsed();
            let at = found_at(&x, &r);
            println!(
                "hiss {hiss}, hum {hum}: from {at:.3} s, {:.3} s long, {} notes, level {:.3}, found in {took:?}",
                r.seconds(),
                r.starts.len(),
                r.level
            );
            assert!((8.97..9.0).contains(&at), "just before the first pick: {at}");
            assert!(
                (r.seconds() - 2.6).abs() < 0.12,
                "to where the last note stopped: {}",
                r.seconds()
            );
            assert_eq!(r.starts.len(), 9, "{:?}", r.starts);
            assert_eq!(r.starts[0], 0);
            for (k, s) in r.starts.iter().enumerate() {
                let want = k as f32 * 0.25;
                assert!(
                    (*s as f32 / RATE as f32 - want).abs() < 0.005,
                    "note {k}: {:?}",
                    r.starts
                );
            }
        }
        // still ringing when it's asked for: up to now
        let mut x = room(12.0, 0.0005, 0.0, RATE);
        add(&mut x, 9.0, RATE, &test_phrase(RATE)[..3 * RATE as usize]);
        let r = cut(&x, RATE).unwrap();
        assert!((r.seconds() - 3.0).abs() < 0.05, "{}", r.seconds());
    }

    #[test]
    fn a_pause_inside_a_phrase_does_not_cut_it_and_a_long_one_does() {
        for (gap, notes) in [(1.0, 18), (2.2, 9)] {
            let mut x = room(14.0, 0.0005, 0.001, RATE);
            add(&mut x, 2.0, RATE, &phrase(2.4, RATE));
            add(&mut x, 4.4 + gap, RATE, &phrase(2.4, RATE));
            let r = cut(&x, RATE).unwrap();
            assert_eq!(r.starts.len(), notes, "a pause of {gap} s");
        }
    }

    #[test]
    fn hum_alone_is_not_a_phrase() {
        assert!(cut(&room(20.0, 0.0, 0.0, RATE), RATE).is_none(), "silence");
        assert!(cut(&room(20.0, 0.001, 0.0, RATE), RATE).is_none(), "hiss");
        assert!(cut(&room(20.0, 0.0002, 0.02, RATE), RATE).is_none(), "hum");
        // the hum of a hand let go of the strings and back on them, 20 dB up and down, five times over
        let (low, high) = (room(20.0, 0.0002, 0.002, RATE), room(20.0, 0.0002, 0.02, RATE));
        let x: Vec<f32> = (0..low.len())
            .map(|n| {
                if (n / (2 * RATE as usize)).is_multiple_of(2) {
                    low[n]
                } else {
                    high[n]
                }
            })
            .collect();
        assert!(cut(&x, RATE).is_none(), "hum that comes and goes");
        // and it doesn't hide a phrase, or become part of one
        let mut y = x;
        add(&mut y, 9.0, RATE, &phrase(2.6, RATE));
        let r = cut(&y, RATE).expect("the phrase in it");
        let at = found_at(&y, &r);
        println!("in hum that comes and goes: from {at:.3} s, {:.2} s", r.seconds());
        assert!((8.9..9.0).contains(&at) && (2.4..3.2).contains(&r.seconds()));
    }

    /// Hands on the guitar: knocks on the body, a crackling plug, strings scraped, before, after and long after.
    #[test]
    fn handling_the_guitar_is_not_playing() {
        let mut rng = Rng::new(9);
        let n = RATE as usize / 4;
        let knock: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                0.2 * (-t * 45.0).exp() * (std::f32::consts::TAU * 95.0 * t).sin()
            })
            .collect();
        let crackle: Vec<f32> = (0..n)
            .map(|i| {
                let on = (i / 200) % 5 == 0;
                if on {
                    0.15 * (rng.uniform() as f32 * 2.0 - 1.0)
                } else {
                    0.0
                }
            })
            .collect();
        let scrape: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                0.05 * (-t * 12.0).exp() * (rng.uniform() as f32 * 2.0 - 1.0)
            })
            .collect();
        let mut x = room(20.0, 0.0004, 0.0005, RATE);
        for (at, y) in [
            (1.0, &knock),
            (2.0, &crackle),
            (3.0, &scrape),
            (4.0, &knock),
            (4.3, &scrape),
        ] {
            add(&mut x, at, RATE, y);
        }
        assert!(cut(&x, RATE).is_none(), "nothing played yet");
        add(&mut x, 9.0, RATE, &phrase(2.6, RATE));
        for (at, y) in [
            (8.2, &scrape),
            (12.5, &knock),
            (13.1, &crackle),
            (16.0, &knock),
            (17.0, &scrape),
        ] {
            add(&mut x, at, RATE, y);
        }
        let r = cut(&x, RATE).unwrap();
        let at = found_at(&x, &r);
        println!(
            "among knocks and scrapes: from {at:.3} s, {:.2} s, {:?}",
            r.seconds(),
            r.starts.len()
        );
        assert!((8.97..9.0).contains(&at), "{at}");
        assert!((r.seconds() - 2.6).abs() < 0.12, "{}", r.seconds());
    }

    #[test]
    fn a_phrase_is_30_s_at_most_and_half_a_second_at_least() {
        // forty seconds without a stop
        let one = phrase(2.4, RATE);
        let mut x = room(42.5, 0.0004, 0.0, RATE);
        for k in 0..16 {
            add(&mut x, 1.0 + 2.5 * k as f32, RATE, &one);
        }
        let r = cut(&x, RATE).unwrap();
        println!("the end of 40 s: {:.2} s, {} notes", r.seconds(), r.starts.len());
        assert!((28.0..=30.0).contains(&r.seconds()), "{}", r.seconds());
        let end = found_at(&x, &r) + r.seconds() as f32;
        assert!((end - 40.95).abs() < 0.1, "it keeps the end: {end}");
        // one short note after the phrase is no phrase: the one before it is still the last
        let mut x = room(12.0, 0.0004, 0.0, RATE);
        add(&mut x, 2.0, RATE, &one);
        add(&mut x, 8.0, RATE, &phrase(0.2, RATE));
        let r = cut(&x, RATE).unwrap();
        assert!((found_at(&x, &r) - 2.0).abs() < 0.03 && (r.seconds() - 2.4).abs() < 0.1);
    }

    /// Clean, quiet, on a bass, at other rates: the strings a phrase may be played on.
    #[test]
    fn phrases_are_found_quiet_or_loud_at_any_rate() {
        for rate in [44100, 48000, 96000] {
            for gain in [0.05, 0.3, 2.0] {
                let mut x = room(10.0, 0.0002, 0.0, rate);
                let y: Vec<f32> = phrase(2.6, rate).iter().map(|v| v * gain).collect();
                add(&mut x, 5.0, rate, &y);
                let r = cut(&x, rate).unwrap_or_else(|| panic!("{rate} Hz, {gain}"));
                assert_eq!(r.rate, rate);
                assert!(
                    (r.seconds() - 2.6).abs() < 0.15,
                    "{rate} Hz, {gain}: {}",
                    r.seconds()
                );
                assert_eq!(r.starts.len(), 9, "{rate} Hz, {gain}: {:?}", r.starts);
            }
        }
    }

    /// What was recorded before the input opened at another rate isn't this input's.
    #[test]
    fn a_phrase_from_before_the_rate_changed_is_not_cut_at_the_wrong_one() {
        let mut x = room(5.0, 0.0004, 0.0, RATE);
        add(&mut x, 1.0, RATE, &phrase(2.6, RATE));
        let ring = ring_of(&x, RATE);
        ring.set_rate(96000);
        ring.write(&room(2.0, 0.0004, 0.0, 96000));
        assert!(last_phrase(&ring, false, 0.004).is_none());
        assert!(
            last_phrase(&CaptureRing::new(12), false, 0.004).is_none(),
            "nothing recorded"
        );
    }

    /// The largest step round the join (up to where the first pick comes in again), and the largest anywhere else.
    fn steps(r: &Riff) -> (f32, f32) {
        let n = r.samples.len();
        let step = |i: usize| (r.samples[(i + 1) % n] - r.samples[i % n]).abs();
        let (before, after) = (r.rate as usize / 40, r.rate as usize / 200);
        let join = (n - before..n + after).map(step).fold(0.0, f32::max);
        (join, (after..n - before).map(step).fold(0.0, f32::max))
    }

    #[test]
    fn a_riff_goes_round_without_a_step_and_stays_so_at_another_rate() {
        // one stopped, one cut off while its last chord rings
        for end in [2.6f32, 0.0] {
            let mut x = room(12.0, 0.0005, 0.001, RATE);
            let y = if end > 0.0 {
                phrase(end, RATE)
            } else {
                test_phrase(RATE)[..3 * RATE as usize].to_vec()
            };
            add(&mut x, 9.0, RATE, &y);
            let r = cut(&x, RATE).unwrap();
            for to in [48000, 44100, 96000, 88200] {
                let q = r.at_rate(to).unwrap();
                let (join, own) = steps(&q);
                println!("{to} Hz: {join:.4} at the join, {own:.4} in the playing");
                assert!(join < own * 0.2, "{to}: {join} against {own}");
                assert!((q.seconds() - r.seconds()).abs() < 1e-4);
                assert_eq!((q.rate, q.starts.len()), (to, r.starts.len()));
                let rms =
                    |r: &Riff| (r.samples.iter().map(|v| v * v).sum::<f32>() / r.samples.len() as f32).sqrt();
                assert!((rms(&q) / rms(&r) - 1.0).abs() < 0.01, "as loud");
                // there and back it's the same riff
                let b = q.at_rate(RATE).unwrap();
                let off = b
                    .samples
                    .iter()
                    .zip(&r.samples)
                    .map(|(a, b)| (a - b).powi(2))
                    .sum::<f32>();
                let all = r.samples.iter().map(|v| v * v).sum::<f32>();
                assert!(
                    10.0 * (off / all).log10() < -30.0,
                    "{to}: {} dB",
                    10.0 * (off / all).log10()
                );
            }
        }
    }

    #[test]
    fn a_riff_is_saved_and_comes_back_the_same() {
        let dir = std::env::temp_dir().join(format!("qrs-riff-{}", std::process::id()));
        let path = dir.join("last riff.wav");
        let mut x = room(12.0, 0.0005, 0.0, RATE);
        add(&mut x, 8.0, RATE, &phrase(2.6, RATE));
        let r = cut(&x, RATE).unwrap();
        r.save(&path).unwrap();
        r.save(&path).unwrap();
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "nothing left beside it"
        );
        let b = Riff::load(&path).unwrap();
        assert_eq!((b.rate, b.samples.len()), (r.rate, r.samples.len()));
        assert!(
            b.samples
                .iter()
                .zip(&r.samples)
                .all(|(a, b)| (a - b).abs() < 1.3e-7),
            "to 24 bits"
        );
        assert_eq!(b.starts.len(), r.starts.len(), "{:?} {:?}", b.starts, r.starts);
        assert!((b.level / r.level - 1.0).abs() < 0.05);
        // a take's dry guitar, noodling and all: its playing, first note to last
        let whole = dir.join("take (dry).wav");
        write_dry(&whole, RATE, &x).unwrap();
        let (y, rate) = read_mono(&whole).unwrap();
        let t = Riff::of_take(&y, rate).unwrap();
        assert!((t.seconds() - r.seconds()).abs() < 0.02);
        // not a riff
        std::fs::write(&path, b"RIFF nonsense").unwrap();
        assert!(Riff::load(&path).is_err() && Riff::load(&dir.join("gone.wav")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_riff_comes_back_at_the_start_of_a_note() {
        let r = Riff {
            rate: RATE,
            samples: vec![0.0; 100],
            starts: vec![0, 30, 60],
            level: 0.1,
        };
        assert_eq!([0, 29, 30, 59, 99].map(|a| r.note_at(a)), [0, 0, 30, 30, 60]);
    }
}
