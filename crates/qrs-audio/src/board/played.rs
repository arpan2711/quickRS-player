//! What a song tone is levelled on (P61, D920). New code. A tone used to be brought to one loudness on one reference DI
//! (`level::reference`: strummed open chords, then a short line). A clean tone follows how hard and how many strings are
//! played and a driven one hardly does, so a clean tone playing single notes came out quieter than the driven chords
//! after it, and the other way round, by several dB. Here each tone gets a few seconds of what the part really plays on it
//! (`mark`), and is levelled on that.
//!
//! The chart's notes are played by the synth's dry strings, voiced as a pickup hears real ones (`synth::dry_real`, round 3: on
//! the synth's own voice clean tones came out up to several dB off on a real guitar), at one picking strength: single notes
//! and strums keep their real difference, on the scale where `level::reference`'s loudest strum peaks at -10 dBFS.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

use qrs_formats::Arrangement;
use qrs_formats::model::Techs;
use qrs_formats::rig::{Played, PlayedNote, RigTone};
use qrs_formats::sane;

use super::level::{self, RATE};
use crate::synth::{self, SynthNote};

/// An excerpt: this many windows of this many seconds. (Measured on real songs: as many seconds in windows half as long put
/// tones up to 2 dB off, from the notes cut short at their ends.)
const WINDOWS: usize = 8;
pub const WINDOW: f64 = 1.8;
/// A long one is played in pieces of this (s; whole windows), several at a time.
pub const PIECE: f64 = 2.0 * WINDOW;
/// Fewer notes and chords than this on a tone tell nothing: it's levelled on the reference.
const LEAST: usize = 4;

/// The DI a tone is measured on.
#[derive(Clone, Debug)]
pub enum Di {
    /// `level::reference`, for a bass or a guitar.
    Reference(bool),
    Played(Arc<Played>),
    /// `level::reference_old`: what tones were levelled on before round 3, for a bass or a guitar.
    Old(bool),
}

impl Default for Di {
    fn default() -> Di {
        Di::Reference(false)
    }
}

impl Di {
    /// What the song plays on the tone, else the reference.
    pub fn of(tone: &RigTone) -> Di {
        match &tone.played {
            Some(p) => Di::Played(p.clone()),
            None => Di::Reference(super::rs_gear::is_bass_tone(tone)),
        }
    }

    pub fn bass(&self) -> bool {
        match self {
            Di::Reference(bass) | Di::Old(bass) => *bass,
            Di::Played(p) => p.bass,
        }
    }

    /// How hard it's picked (dB): the player's hand on a guitar (`level::hand_db`); a bass as it is.
    pub fn hand_db(&self) -> f32 {
        if self.bass() || matches!(self, Di::Old(_)) {
            0.0
        } else {
            level::hand_db()
        }
    }

    /// Its name in a kept measurement's key: the notes and the hand they're picked with.
    pub fn key(&self) -> String {
        let hand = self.hand_db();
        match self {
            Di::Reference(bass) => format!("{bass}{hand:+.0}"),
            Di::Old(bass) => format!("old {bass}"),
            Di::Played(p) => format!("{:016x}{hand:+.0}", id(p)),
        }
    }

    /// The sound (kept for the last few asked for).
    pub fn samples(&self) -> Arc<[f32]> {
        type Made = VecDeque<(u64, Arc<[f32]>)>;
        static MADE: Mutex<Made> = Mutex::new(VecDeque::new());
        let hand = self.hand_db();
        let id = match self {
            Di::Reference(bass) => *bass as u64,
            Di::Old(bass) => 2 + *bass as u64,
            Di::Played(p) => id(p),
        };
        let id = id.wrapping_mul(0x0100_0000_01b3) ^ (hand as i64 as u64);
        let made = || MADE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, x)) = made().iter().find(|m| m.0 == id) {
            return x.clone();
        }
        let g = 10f32.powf(hand / 20.0);
        let x: Arc<[f32]> = match self {
            Di::Reference(bass) => level::reference(*bass).iter().map(|v| v * g).collect(),
            Di::Old(bass) => level::reference_old(*bass).into(),
            Di::Played(p) => render(p).into_iter().map(|v| v * g).collect(),
        };
        let mut m = made();
        m.push_back((id, x.clone()));
        while m.len() > 26 {
            m.pop_front();
        }
        x
    }
}

/// An excerpt's number: the same notes, the same number, on any day.
fn id(p: &Played) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |v: u64| {
        for b in v.to_le_bytes() {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    };
    eat(p.bass as u64);
    eat(p.seconds.to_bits());
    p.opens.iter().for_each(|o| eat(*o as u64));
    for n in &p.notes {
        eat(n.t.to_bits());
        eat(n.sus.to_bits());
        eat(((n.string as u64) << 32) | n.fret as u32 as u64);
        eat(((n.tech.0 as u64) << 1) | n.in_chord as u64);
    }
    h
}

fn render(p: &Played) -> Vec<f32> {
    render_on(p, synth::real_voice)
}

/// What `p` plays on strings no level was set with (`synth::other_voice`), picked as the player's hand does: for judging
/// the levels by (`--tone-steps`, `--tone-check`), never for setting them.
pub fn judged(p: &Played) -> Vec<f32> {
    let g = 10f32.powf(if p.bass { 0.0 } else { level::hand_db() } / 20.0);
    render_on(p, synth::other_voice)
        .into_iter()
        .map(|v| v * g)
        .collect()
}

fn render_on(p: &Played, voice: fn(f64) -> synth::Voice) -> Vec<f32> {
    let notes: Vec<SynthNote> = p
        .notes
        .iter()
        .map(|n| SynthNote {
            t: n.t,
            string: n.string,
            fret: n.fret,
            sus: n.sus,
            tech: n.tech,
            slide_to: -1,
            bend: 0.0,
            in_chord: n.in_chord,
        })
        .collect();
    let g = level::scale(p.bass);
    let mut x = synth::dry_voiced(&notes, &p.opens, p.seconds, p.bass, RATE, voice);
    x.iter_mut().for_each(|v| *v *= g);
    x
}

/// A note as it rings in the song (until the next ones, as the synth plays it), its pitch (MIDI) and how hard it is on
/// the synth.
#[derive(Clone, Copy, Debug)]
struct Rung {
    t: f64,
    len: f64,
    midi: f64,
    gain: f64,
    n: PlayedNote,
}

/// Every tone of the part gets what it plays (`RigTone::played`), from the full chart.
pub fn mark(arr: &mut Arrangement) {
    for i in 0..arr.rig.len() {
        arr.rig[i].played = None;
    }
    if arr.rig.is_empty() {
        return;
    }
    let on = by_tone(arr);
    for (i, rung) in on.iter().enumerate() {
        arr.rig[i].played = excerpt(rung, arr).map(Arc::new);
    }
}

/// More of what tone `i` plays, spread over the song: up to `chunks` stretches of `secs` seconds. For checking the levels
/// against, not for setting them.
pub fn at_length(arr: &Arrangement, i: usize, chunks: usize, secs: f64) -> Option<Played> {
    let mut rung = by_tone(arr).into_iter().nth(i)?;
    // (as it runs, but for the rests: once nothing rings the next note follows)
    let (mut out, mut end) = (0.0, f64::NEG_INFINITY);
    for r in &mut rung {
        out += if end.is_finite() {
            (r.t - end).max(0.0)
        } else {
            r.t
        };
        end = end.max(r.t + r.len);
        r.t -= out;
    }
    if onsets(&rung) < LEAST {
        return None;
    }
    let all = windows(&rung, secs);
    let n = all.len().min(chunks);
    let pick: Vec<f64> = (0..n).map(|k| all[k * all.len() / n]).collect();
    Some(join(&rung, &pick, secs, arr))
}

/// Which tone is on at `t` for each tone of the rig, and the notes under it.
fn by_tone(arr: &Arrangement) -> Vec<Vec<Rung>> {
    let mut out = vec![Vec::new(); arr.rig.len()];
    let find = |n: &str| arr.rig.iter().position(|t| t.key == n || t.label() == n);
    let base = find(&arr.base_tone).unwrap_or(0);
    let mut changes: Vec<(f64, usize)> = arr
        .tones
        .iter()
        .filter_map(|c| find(&c.name).map(|i| (c.time, i)))
        .collect();
    changes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let notes = synth::notes_of(arr);
    let opens = arr.open_string_midi();
    let mut next_same = [f64::INFINITY; 16];
    let (mut later, mut now) = (f64::INFINITY, f64::INFINITY);
    let mut at = changes.len();
    for n in notes.iter().rev() {
        // (every bin up to the last note is allocated: a time no song has is left out, round 2 H1)
        if n.tech.has(Techs::IGNORE) || !sane::time_ok(n.t) || !n.sus.is_finite() || n.sus > sane::MAX_SUSTAIN
        {
            continue;
        }
        if n.t < now {
            (later, now) = (now, n.t);
        }
        while at > 0 && changes[at - 1].0 > n.t + 1e-6 {
            at -= 1;
        }
        let same = &mut next_same[(n.string.max(0) as usize).min(15)];
        // (as the synth rings it: its sustain, else until the next notes)
        let mut len = if n.sus > 0.05 {
            n.sus + 0.12
        } else {
            ((later - n.t) + if n.in_chord { 0.5 } else { 0.15 }).min(1.6)
        };
        len = len.min(*same - n.t).max(0.03);
        *same = n.t;
        let tone = if at > 0 { changes[at - 1].1 } else { base };
        // (a note rings on past a tone change, but not in this tone)
        if let Some((t, _)) = changes.get(at) {
            len = len.min(t - n.t).max(0.03);
        }
        out[tone].push(Rung {
            t: n.t,
            len,
            midi: synth::note_pitch(n, &opens),
            gain: gain(n, arr.is_bass),
            n: PlayedNote {
                t: n.t,
                string: n.string,
                fret: n.fret,
                sus: n.sus,
                tech: n.tech,
                in_chord: n.in_chord,
            },
        });
    }
    for v in &mut out {
        v.reverse();
    }
    out
}

/// How hard the synth plays a note (`synth::pluck_notes`).
fn gain(n: &SynthNote, bass: bool) -> f64 {
    let mut g: f64 = if n.in_chord { 0.7 } else { 1.0 };
    if n.tech.has(Techs::HAMMER_ON) || n.tech.has(Techs::PULL_OFF) || n.tech.has(Techs::TAP) {
        g *= 0.6;
    }
    if n.tech.has(Techs::ACCENT) {
        g *= 1.3;
    }
    if n.tech.has(Techs::HARMONIC) {
        g *= 0.7;
    }
    if bass && (n.tech.has(Techs::SLAP) || n.tech.has(Techs::POP)) {
        g *= 1.2;
    }
    g
}

/// A tenth of a second: what a part's loudness is worked out in, without playing it.
const BIN: f64 = 0.1;
/// What a part is weighed through, as an amp and a speaker may leave its strings: whole, only their lows, only their highs.
/// (A dark capture plays a low chord much louder than a high one, and one passage is not as low as another.)
const EARS: usize = 3;
/// Where the lows end and the highs start (Hz; 12 dB an octave beyond).
const DARK_HZ: f64 = 250.0;
const BRIGHT_HZ: f64 = 1200.0;
/// The energy in a `BIN`, by ear.
type Bin = [f64; EARS];

/// `x` as an ear hears it.
fn through(ear: usize, x: &[f64]) -> Vec<f64> {
    let hz = match ear {
        1 => DARK_HZ,
        2 => BRIGHT_HZ,
        _ => return x.to_vec(),
    };
    let a = 1.0 - (-std::f64::consts::TAU * hz / RATE as f64).exp();
    let mut low = [0.0; 2];
    x.iter()
        .map(|v| {
            let mut v = *v;
            for l in &mut low {
                *l += a * (v - *l);
                v = if ear == 1 { *l } else { v - *l };
            }
            v
        })
        .collect()
}

/// The synth's strings, K-weighted: for every `EVERY` semitones from `LOWEST`, the energy (of samples squared, seconds) out by
/// each `BIN` of its ringing.
const LOWEST: f64 = 22.0;
const EVERY: f64 = 3.0;
const PITCHES: usize = 25;
const BINS: usize = 41;

fn ringing(bass: bool, midi: f64, t: f64) -> Bin {
    static T: [OnceLock<Vec<[Bin; BINS]>>; 2] = [OnceLock::new(), OnceLock::new()];
    let tab = T[bass as usize].get_or_init(|| {
        let mut rng = synth::Rng::new(3);
        (0..PITCHES)
            .map(|k| {
                let midi = LOWEST + k as f64 * EVERY;
                let f = synth::midi_hz(midi);
                let (t60, bright) = synth::ring(f, bass);
                let len = (BINS - 1) as f64 * BIN;
                // (as `synth::dry_real` plays them)
                let v = match bass {
                    true => synth::Voice::of(t60, bright),
                    false => synth::real_voice(midi),
                };
                let y = synth::string_tone_voiced(f, len, RATE, None, v, &mut rng);
                let w = (BIN * RATE as f64) as usize;
                let mut out = [[0.0; EARS]; BINS];
                for ear in 0..EARS {
                    let y: Vec<f32> = through(ear, &y).iter().map(|v| *v as f32).collect();
                    let k = level::k_weighted(&y);
                    for i in 1..BINS {
                        let bin = &k[((i - 1) * w).min(k.len())..(i * w).min(k.len())];
                        out[i][ear] = out[i - 1][ear] + bin.iter().sum::<f64>() / RATE as f64;
                    }
                }
                out
            })
            .collect()
    });
    let at = |v: f64, n: usize| {
        let v = v.clamp(0.0, (n - 1) as f64);
        let i = (v as usize).min(n - 2);
        (i, v - i as f64)
    };
    let (p, pf) = at((midi - LOWEST) / EVERY, PITCHES);
    let (b, bf) = at(t / BIN, BINS);
    std::array::from_fn(|e| {
        let row = |r: &[Bin; BINS]| r[b][e] + (r[b + 1][e] - r[b][e]) * bf;
        row(&tab[p]) * (1.0 - pf) + row(&tab[p + 1]) * pf
    })
}

/// Add a note at `t` seconds to a part's energy, ringing no further than `len`.
fn ring_into(bins: &mut [Bin], r: &Rung, t: f64, len: f64, bass: bool) {
    let count = bins.len();
    let over = count as f64 * BIN;
    let mut put = |i: usize, by: f64, e: Bin| {
        if let Some(b) = bins.get_mut(i) {
            (0..EARS).for_each(|k| b[k] += by * e[k] * r.gain * r.gain);
        }
    };
    let first = (t / BIN) as usize;
    if r.n.tech.has(Techs::FRET_HAND_MUTE) {
        put(first, 0.36 * 0.06, ringing(bass, r.midi, BIN));
    } else if r.n.tech.has(Techs::PALM_MUTE) {
        // (over in a fifth of a second, and darker)
        put(first, 0.35, ringing(bass, r.midi, BIN));
        put(first + 1, 0.02, ringing(bass, r.midi, BIN));
    } else if r.n.tech.has(Techs::TREMOLO) {
        // (picked over and over: every bin has its attack)
        for i in first..(((t + len) / BIN).ceil() as usize).min(count) {
            put(i, 1.0, ringing(bass, r.midi, BIN));
        }
    } else {
        let end = (t + len).min(over);
        let (mut a, mut i) = (t, first);
        while a < end - 1e-9 {
            let b = ((i + 1) as f64 * BIN).min(end);
            let (to, from) = (ringing(bass, r.midi, b - t), ringing(bass, r.midi, a - t));
            put(i, 1.0, std::array::from_fn(|k| to[k] - from[k]));
            (a, i) = (b, i + 1);
        }
    }
}

/// The integrated loudness of a part's energy, `level::lufs`' blocks and gates (LU, on a scale of its own), by ear: as it
/// is, and as an amp that evens it out would have it (a driven one gives some 3 dB for 10).
fn loudness(bins: &[Bin]) -> [[f64; 2]; EARS] {
    let db = |e: f64| 10.0 * e.max(1e-12).log10();
    std::array::from_fn(|k| {
        let blocks: Vec<f64> = bins
            .windows(4)
            .map(|w| w.iter().map(|b| b[k]).sum::<f64>())
            .filter(|e| *e > 1e-9)
            .collect();
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        let gate = mean(&blocks) * 0.1;
        let loud: Vec<f64> = blocks.into_iter().filter(|e| *e > gate).collect();
        let even: Vec<f64> = loud.iter().map(|e| e.powf(0.3)).collect();
        [db(mean(&loud)), db(mean(&even)) / 0.3]
    })
}

/// How far two loudnesses are apart (LU).
fn apart(a: [[f64; 2]; EARS], b: [[f64; 2]; EARS]) -> f64 {
    const COUNTS: Bin = [1.0, 0.7, 0.3];
    (0..EARS)
        .map(|k| COUNTS[k] * ((a[k][0] - b[k][0]).abs() + (a[k][1] - b[k][1]).abs()))
        .sum()
}

fn onsets(rung: &[Rung]) -> usize {
    let mut n = 0;
    let mut last = f64::NEG_INFINITY;
    for r in rung {
        if r.t > last + 1e-4 {
            n += 1;
            last = r.t;
        }
    }
    n
}

/// Stretches of `secs` seconds, one after another, each from a note: their starts.
fn windows(rung: &[Rung], secs: f64) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for r in rung {
        if out.last().is_none_or(|t| r.t >= *t + secs - 1e-6) {
            out.push(r.t);
        }
    }
    out
}

/// The energy of the notes from `s` for `secs` seconds.
fn stretch(rung: &[Rung], s: f64, secs: f64, bass: bool) -> Vec<Bin> {
    let mut bins = vec![[0.0; EARS]; (secs / BIN).round() as usize];
    let from = rung.partition_point(|r| r.t < s - 1e-9);
    for r in rung[from..].iter().take_while(|r| r.t < s + secs - 1e-6) {
        ring_into(&mut bins, r, r.t - s, r.len, bass);
    }
    bins
}

/// Windows that together are as loud as all the part plays on the tone, spread over it.
fn excerpt(rung: &[Rung], arr: &Arrangement) -> Option<Played> {
    if onsets(rung) < LEAST {
        return None;
    }
    let bass = arr.is_bass;
    let (from, to) = (rung[0].t, rung[rung.len() - 1].t + (BINS - 1) as f64 * BIN);
    let mut all = vec![[0.0; EARS]; ((to - from) / BIN) as usize + 1];
    for r in rung {
        ring_into(&mut all, r, r.t - from, r.len, bass);
    }
    let want = loudness(&all);
    // (one from every half window: a part that goes to and fro in step with them has both its sides to choose from)
    let w: Vec<(f64, Vec<Bin>)> = windows(rung, WINDOW * 0.5)
        .into_iter()
        .map(|s| (s, stretch(rung, s, WINDOW, bass)))
        .collect();
    let n = windows(rung, WINDOW).len().min(WINDOWS);
    // (of each stretch of the part the one nearest to it, then others in their places while that brings them nearer together)
    let of: Vec<Vec<usize>> = (0..n)
        .map(|k| {
            let mut v: Vec<usize> = (k * w.len() / n..(k + 1) * w.len() / n).collect();
            v.sort_by_cached_key(|i| (apart(loudness(&w[*i].1), want) * 1e6) as i64);
            v.truncate(12);
            v
        })
        .collect();
    let off = |pick: &[usize]| {
        let bins: Vec<Bin> = pick.iter().flat_map(|&i| w[i].1.iter().copied()).collect();
        apart(loudness(&bins), want)
    };
    let mut pick: Vec<usize> = of.iter().map(|v| v[0]).collect();
    let mut best = off(&pick);
    for _ in 0..3 {
        for (k, v) in of.iter().enumerate() {
            for &i in v {
                let was = std::mem::replace(&mut pick[k], i);
                let now = off(&pick);
                if now < best - 1e-6 {
                    best = now;
                } else {
                    pick[k] = was;
                }
            }
        }
    }
    let pick: Vec<f64> = pick.iter().map(|&i| w[i].0).collect();
    Some(join(rung, &pick, WINDOW, arr))
}

/// The notes from each of `starts` for `secs` seconds, one stretch after the other.
fn join(rung: &[Rung], starts: &[f64], secs: f64, arr: &Arrangement) -> Played {
    let mut notes = Vec::new();
    for (k, &s) in starts.iter().enumerate() {
        let from = rung.partition_point(|r| r.t < s - 1e-9);
        for r in rung[from..].iter().take_while(|r| r.t < s + secs - 1e-6) {
            // (it stops with its stretch; the synth rings a held note 0.12 s on)
            let len = r.len.min(s + secs - r.t);
            // (to the ms: the same excerpt from the same chart, whatever it was read from)
            let ms = |v: f64| (v * 1000.0).round() / 1000.0;
            notes.push(PlayedNote {
                t: ms(k as f64 * secs + r.t - s),
                sus: ms((len - 0.12).max(0.051)),
                ..r.n
            });
        }
    }
    Played {
        bass: arr.is_bass,
        opens: arr.open_string_midi(),
        seconds: starts.len() as f64 * secs,
        notes,
        onsets: onsets(rung),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::model::{Chord, Note, ToneChange};

    /// Round 2 H1: a note at 10^12 s asked for 160 TB of bins, an endless tremolo never returned. The parsers leave
    /// such numbers out (`sane`); this holds for a chart that didn't come through one.
    #[test]
    fn absurd_times_cost_nothing() {
        let mut arr = part();
        arr.notes.push(Note::new(1e12, 1, 3));
        let mut long = Note::new(30.0, 1, 3);
        (long.sustain, long.techniques) = (1e13, Techs::TREMOLO);
        arr.notes.push(long);
        // (a tremolo to the sustain's limit)
        let mut held = Note::new(31.0, 2, 3);
        (held.sustain, held.techniques) = (sane::MAX_SUSTAIN, Techs::TREMOLO);
        arr.notes.push(held);
        let t = std::time::Instant::now();
        mark(&mut arr);
        assert!(arr.rig[0].played.is_some());
        assert!(t.elapsed() < std::time::Duration::from_secs(20));
    }

    /// Single notes on "a" for 20 s, open chords on "b" after it.
    fn part() -> Arrangement {
        let mut arr = Arrangement::new("Lead");
        arr.rig = ["x_a", "x_b", "x_c"]
            .iter()
            .map(|k| RigTone {
                key: k.to_string(),
                ..Default::default()
            })
            .collect();
        arr.base_tone = "x_a".into();
        arr.tones = vec![ToneChange {
            time: 20.0,
            name: "x_b".into(),
        }];
        for i in 0..60 {
            arr.notes.push(Note::new(i as f64 * 0.3, 3, 5));
        }
        for i in 0..40 {
            let t = 20.0 + i as f64 * 0.5;
            arr.chords.push(Chord {
                time: t,
                notes: (0..6).map(|s| Note::new(t, s, 2)).collect(),
                ..Default::default()
            });
        }
        arr
    }

    #[test]
    fn each_tone_gets_its_own_notes() {
        let mut arr = part();
        mark(&mut arr);
        let p = |i: usize| arr.rig[i].played.clone();
        let (a, b) = (p(0).unwrap(), p(1).unwrap());
        assert!(a.notes.iter().all(|n| !n.in_chord && n.string == 3));
        assert!(b.notes.iter().all(|n| n.in_chord));
        assert!((a.seconds - WINDOWS as f64 * WINDOW).abs() < 1e-9);
        assert!(p(2).is_none(), "never played: the reference");
        // strums are louder than single notes, by about what they are on a guitar
        let l = |p: &Arc<Played>| level::lufs(&Di::Played(p.clone()).samples());
        let d = l(&b) - l(&a);
        assert!((3.0..14.0).contains(&d), "{d}");
        // the same chart, the same key; another part, another
        let again = p(0).unwrap();
        mark(&mut arr);
        assert_eq!(Di::Played(again).key(), Di::of(&arr.rig[0]).key());
        assert_ne!(Di::of(&arr.rig[0]).key(), Di::of(&arr.rig[1]).key());
        assert_eq!(Di::of(&arr.rig[2]).key(), "false+0");
    }

    #[test]
    fn a_few_seconds_stand_for_the_whole() {
        let mut arr = part();
        // (a bar of chords in the single notes, and dead notes)
        for i in 0..6 {
            let mut n = Note::new(19.0 + i as f64 * 0.1, 2, 0);
            n.techniques = Techs::FRET_HAND_MUTE;
            arr.notes.push(n);
        }
        mark(&mut arr);
        for i in [0, 1] {
            let l = |d: Di| level::lufs(&d.samples());
            let short = l(Di::of(&arr.rig[i]));
            let long = l(Di::Played(Arc::new(at_length(&arr, i, 6, 3.0).unwrap())));
            assert!((short - long).abs() < 1.0, "{i}: {short} {long}");
        }
    }

    #[test]
    fn a_dark_or_a_bright_sound_hears_the_same_share_too() {
        // (Bittersweet Symphony: a few low chords among high notes, and a capture that plays the low ones much louder.
        // Its tone was levelled on seconds as loud as the whole, but not as low, and came out 3.7 dB off)
        let mut worst = [0.0f32; EARS];
        for seed in 1..9u64 {
            let mut rng = synth::Rng::new(seed);
            let mut roll = move |n: usize| (rng.uniform() * n as f64) as usize % n;
            let mut arr = part();
            (arr.chords, arr.tones) = Default::default();
            arr.notes.clear();
            let mut t = 0.0;
            while t < 100.0 {
                let low = roll(5) == 0;
                for _ in 0..if low { 1 + roll(4) } else { 8 + roll(20) } {
                    let mut n = match low {
                        true => Note::new(t, roll(2) as i32, roll(4) as i32),
                        false => Note::new(t, 3 + roll(3) as i32, 5 + roll(9) as i32),
                    };
                    n.sustain = if low { 0.9 } else { 0.0 };
                    t += if low { 1.0 } else { 0.2 };
                    arr.notes.push(n);
                }
            }
            mark(&mut arr);
            let short = Di::of(&arr.rig[0]).samples();
            let long = Di::Played(Arc::new(at_length(&arr, 0, 20, 5.0).unwrap())).samples();
            for (ear, worst) in worst.iter_mut().enumerate() {
                let l = |x: &[f32]| {
                    let x: Vec<f64> = x.iter().map(|v| *v as f64).collect();
                    let y: Vec<f32> = through(ear, &x).iter().map(|v| *v as f32).collect();
                    level::lufs(&y)
                };
                *worst = worst.max((l(&short) - l(&long)).abs());
            }
        }
        // (0.7: on strings as a pickup hears them, round 3, the high end changes more from one pitch to the next)
        assert!(worst.iter().all(|w| *w < 0.7), "{worst:?}");
    }

    #[test]
    fn tremolo_counts_as_loud_as_it_is() {
        // (You Only Live Once's chorus: half of it tremolo, which the choice of seconds took for one pluck dying away, so the
        // tone was levelled on the quiet half, 3 dB off)
        let mut arr = part();
        arr.chords.retain(|c| c.time < 20.0);
        for i in 0..16 {
            let t = 20.0 + i as f64 * 1.25;
            for s in 0..3 {
                let mut n = Note::new(t, s + 2, 7);
                n.sustain = 1.1;
                if i % 2 == 1 {
                    n.techniques = Techs::TREMOLO;
                }
                arr.notes.push(n);
            }
        }
        arr.notes.sort_by(|a, b| a.time.total_cmp(&b.time));
        mark(&mut arr);
        let l = |d: Di| level::lufs(&d.samples());
        let short = l(Di::of(&arr.rig[1]));
        let long = l(Di::Played(Arc::new(at_length(&arr, 1, 6, 3.0).unwrap())));
        assert!((short - long).abs() < 1.0, "{short} {long}");
    }
}
