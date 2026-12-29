//! A guitar synth for hearing one passage of the tab on its own. Port of rsplay/guitarsynth.py.
//!
//! Each note is a Karplus-Strong pluck (a short burst fed back through a delay line one string-period long, which
//! rings and darkens like a plucked string). Bends, slides and vibrato read the pluck back at a varying speed. The
//! passage goes through the guitar tone (clean when the tone is "as is", and for bass) so it sounds like you.
//!
//! Changes from the Python version (docs/BUGS.md, "Selection synth sound"; FEEDPAK.md "Bend units"):
//! - chart bends are in half steps (RS and feedpak alike), so they're no longer doubled;
//! - looping folds the whole ring-out back onto the start with a fade, so there's no click at the loop point;
//! - a render that has been superseded stops early (`cancel`);
//! - the engine cross-fades a replaced clip (no pop when restarting).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use parking_lot::Mutex;
use qrs_formats::model::Techs;

use crate::rt::Clip;
use crate::rt::ToneProcessor;
use crate::tone::{Preset, ToneChain, ToneParams};

/// Seconds between strings when a chord is strummed (low string first).
pub const STRUM: f64 = 0.008;
/// Seconds of ring-out after the last note (folded back onto the start when looping).
pub const TAIL: f64 = 1.0;
pub const MAX_SECONDS: f64 = 60.0;
/// Harmonic nodes: fret → semitones above the open string.
const HARMONIC_NODES: [(i32, f64); 10] = [
    (12, 12.0),
    (7, 19.0),
    (19, 19.0),
    (5, 24.0),
    (24, 24.0),
    (4, 28.0),
    (9, 28.0),
    (16, 28.0),
    (3, 31.0),
    (15, 31.0),
];

/// How long an open or fretted string rings (s to 60 dB down), and how bright it's picked.
pub(crate) fn ring(f_hz: f64, bass: bool) -> (f64, f64) {
    let t60 = match f_hz {
        _ if bass => return (3.5, 0.35),
        f if f < 200.0 => 4.0,
        f if f < 500.0 => 2.6,
        _ => 1.6,
    };
    (t60, 0.6)
}

/// A note as the tab draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct SynthNote {
    pub t: f64,
    pub string: i32,
    pub fret: i32,
    pub sus: f64,
    pub tech: Techs,
    pub slide_to: i32,
    /// Half steps.
    pub bend: f64,
    pub in_chord: bool,
}

/// The notes of an arrangement in time order, chord notes flagged.
pub fn notes_of(arr: &qrs_formats::Arrangement) -> Vec<SynthNote> {
    // an unpitched slide still goes somewhere (it fades as it goes)
    let slide = |n: &qrs_formats::Note| {
        if n.slide_to >= 0 {
            n.slide_to
        } else {
            n.slide_unpitch_to
        }
    };
    let mut v: Vec<SynthNote> = Vec::new();
    // (the synth plays frets from the nut: an open string under a capo at the capo's fret, P54.14)
    for n in &arr.notes {
        v.push(SynthNote {
            t: n.time,
            string: n.string,
            fret: arr.sounding_fret(n.fret),
            sus: n.sustain,
            tech: n.techniques,
            slide_to: slide(n),
            bend: n.bend,
            in_chord: false,
        });
    }
    for c in &arr.chords {
        for n in &c.notes {
            v.push(SynthNote {
                t: n.time,
                string: n.string,
                fret: arr.sounding_fret(n.fret),
                sus: n.sustain.max(c.sustain),
                tech: n.techniques | c.techniques,
                slide_to: slide(n),
                bend: n.bend,
                in_chord: true,
            });
        }
    }
    v.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.string.cmp(&b.string)));
    v
}

pub fn midi_hz(m: f64) -> f64 {
    440.0 * 2f64.powf((m - 69.0) / 12.0)
}

/// A small fast RNG (xorshift64*).
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
    }
    pub fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// How a string is plucked (`pluck_voiced`): how long it rings (s to 60 dB down), where the pick burst's high end rolls
/// off (Hz), how fast its harmonics fall (their number to minus this), and how far apart their phases are (0: all in step,
/// the sharp peak of a real pluck; 1: anywhere).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    pub t60: f64,
    pub cut: f64,
    pub tilt: f64,
    pub spread: f64,
    /// How steeply the burst rolls off above `cut` (6 dB an octave times this).
    pub steep: f64,
}

impl Voice {
    /// The synth's own: `bright` (0..1) is how much of the pick's high end the burst keeps.
    pub fn of(t60: f64, bright: f64) -> Voice {
        Voice {
            t60,
            cut: 900.0 + 4500.0 * bright,
            tilt: 0.9,
            spread: 1.0,
            steep: 2.0,
        }
    }
}

/// A guitar string as a pickup hears it, by pitch (MIDI): fitted to recorded clean DI notes (EGFxSet's Stratocaster,
/// bridge and middle pickups, 276 notes: each one's loudness against its peak over 0.1, 0.3 and 1 s, how far it has died
/// after 0.75 and 1.25 s, and its shares under 250 Hz, over 1.2 kHz, at 0.8 to 2 and at 2 to 4 kHz, most within 1 dB,
/// the shares within 2). Against the synth's own voice a real note has a sharper peak (2 to 3 dB less loudness for the
/// same peak), rings longer (low strings 7 dB a second, not 15; high ones 22, not 45), is darker on the wound strings and
/// keeps more at 2 to 4 kHz on the plain ones, where a bright clean amp is loudest. Song tones are levelled on it
/// (`board::played`, P61 round 3): a clean amp follows all of these, a driven one hardly any, so on the synth's voice
/// the two came out apart.
pub fn real_voice(midi: f64) -> Voice {
    // (pitch, t60, cut, tilt, spread)
    const FIT: [(f64, f64, f64, f64, f64); 8] = [
        (40.0, 6.85, 695.0, 1.0, 0.2),
        (46.0, 6.5, 20000.0, 1.32, 0.22),
        (52.0, 5.7, 20000.0, 1.32, 0.22),
        (58.0, 4.4, 441.0, 0.52, 0.26),
        (64.0, 4.85, 20000.0, 1.02, 0.43),
        (70.0, 4.5, 4232.0, 0.75, 0.43),
        (76.0, 7.5, 20000.0, 0.62, 0.65),
        (82.0, 12.0, 5913.0, 0.48, 0.76),
    ];
    voice_of(&FIT, midi)
}

/// The same string on the neck pickup (fitted as `real_voice`, to that pickup's 138 notes): rounder, with more of the
/// fundamental. Nothing is levelled on it: `--tone-steps` plays every tone on it, so the survey hears strings the levels
/// weren't set with (`board::played::judged`).
pub fn other_voice(midi: f64) -> Voice {
    const FIT: [(f64, f64, f64, f64, f64); 8] = [
        (40.0, 5.9, 892.0, 0.79, 0.27),
        (46.0, 6.95, 20000.0, 1.27, 0.24),
        (52.0, 5.9, 20000.0, 1.26, 0.26),
        (58.0, 5.1, 20000.0, 1.26, 0.34),
        (64.0, 6.1, 15800.0, 0.97, 0.43),
        (70.0, 5.7, 20000.0, 0.62, 0.64),
        (76.0, 6.95, 20000.0, 0.69, 0.56),
        (82.0, 6.4, 12400.0, 0.48, 0.85),
    ];
    voice_of(&FIT, midi)
}

/// A fitted table (pitch, t60, cut, tilt, spread; 6 half steps apart) at a pitch.
fn voice_of(fit: &[(f64, f64, f64, f64, f64); 8], midi: f64) -> Voice {
    let m = midi.clamp(fit[0].0, fit[7].0);
    let i = (((m - fit[0].0) / 6.0) as usize).min(6);
    let (a, b) = (fit[i], fit[i + 1]);
    let f = (m - a.0) / 6.0;
    let mix = |x: f64, y: f64| x + (y - x) * f;
    Voice {
        t60: mix(a.1, b.1),
        cut: mix(a.2.ln(), b.2.ln()).exp(),
        tilt: mix(a.3, b.3),
        spread: mix(a.4, b.4),
        steep: 1.0,
    }
}

/// Karplus-Strong: n samples of a string whose loop is `period` samples, ringing down 60 dB in t60 s. `bright`
/// (0..1) is how much of the pick's high end the burst keeps.
pub fn pluck(period: usize, n: usize, t60: f64, bright: f64, rng: &mut Rng, rate: u32) -> Vec<f64> {
    pluck_voiced(period, n, Voice::of(t60, bright), rng, rate)
}

/// `pluck`, the string as `v` has it.
pub fn pluck_voiced(period: usize, n: usize, v: Voice, rng: &mut Rng, rate: u32) -> Vec<f64> {
    let t60 = v.t60;
    let period = period.max(2);
    let f0 = rate as f64 / (period as f64 + 0.5);
    // the pick burst from its harmonics: falling off like a plucked string, rolled off above a cutoff set by
    // `bright`, with a dip where picking near the bridge cancels them; random phases (an inverse DFT)
    let half = period / 2;
    let mut exc = vec![0.0f64; period];
    for k in 1..=half {
        let kf = k as f64;
        let mut amp = kf.powf(-v.tilt) / (1.0 + (kf * f0 / v.cut).powi(2)).powf(0.5 * v.steep);
        amp *= 0.4 + 0.6 * (std::f64::consts::PI * kf * 0.14).sin().abs();
        let ph = std::f64::consts::TAU * v.spread * rng.uniform();
        for (i, e) in exc.iter_mut().enumerate() {
            *e += amp * (std::f64::consts::TAU * kf * i as f64 / period as f64 + ph).cos();
        }
    }
    let peak = exc.iter().fold(1e-9f64, |m, v| m.max(v.abs()));
    for e in &mut exc {
        *e /= peak;
    }
    let rho = if t60 > 0.0 {
        10f64.powf(-3.0 / (t60 * f0).max(0.02))
    } else {
        0.0
    };
    let mut y = vec![0.0f64; n + period + 1];
    y[1..=period].copy_from_slice(&exc);
    for i in period + 1..n + 1 {
        y[i] = rho * 0.5 * (y[i - period] + y[i - period - 1]);
    }
    y[1..n + 1].to_vec()
}

/// One plucked note, `seconds` long, following the pitch curve `semis` (semitones, one per sample).
pub fn string_tone(
    f_hz: f64,
    seconds: f64,
    rate: u32,
    semis: Option<&[f64]>,
    t60: f64,
    bright: f64,
    rng: &mut Rng,
) -> Vec<f64> {
    string_tone_voiced(f_hz, seconds, rate, semis, Voice::of(t60, bright), rng)
}

/// `string_tone`, the string as `v` has it.
pub fn string_tone_voiced(
    f_hz: f64,
    seconds: f64,
    rate: u32,
    semis: Option<&[f64]>,
    v: Voice,
    rng: &mut Rng,
) -> Vec<f64> {
    let n = ((seconds * rate as f64) as usize).max(1);
    let period = ((rate as f64 / f_hz - 0.5) as usize).max(2);
    let ratio = f_hz * (period as f64 + 0.5) / rate as f64;
    let mut pos = Vec::with_capacity(n);
    match semis {
        None => pos.extend((0..n).map(|i| i as f64 * ratio)),
        Some(s) => {
            let mut acc = 0.0;
            for i in 0..n {
                pos.push(acc);
                acc += ratio * 2f64.powf(s.get(i).copied().unwrap_or(0.0) / 12.0);
            }
        }
    }
    let src = pluck_voiced(period, *pos.last().unwrap() as usize + 3, v, rng, rate);
    pos.iter()
        .map(|&p| {
            let i = p.floor() as usize;
            let f = p - i as f64;
            let a = src.get(i).copied().unwrap_or(0.0);
            let b = src.get(i + 1).copied().unwrap_or(0.0);
            a + (b - a) * f
        })
        .collect()
}

fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Semitone offsets over the note for bends, slides and vibrato (None when the pitch stays put).
pub fn pitch_curve(g: &SynthNote, dur: f64, rate: u32) -> Option<Vec<f64>> {
    let bend = if g.tech.has(Techs::BEND) && g.bend > 0.0 {
        g.bend
    } else {
        0.0
    };
    let slide = if g.slide_to >= 0 && g.slide_to != g.fret {
        (g.slide_to - g.fret) as f64
    } else {
        0.0
    };
    let vib = g.tech.has(Techs::VIBRATO);
    if bend == 0.0 && slide == 0.0 && !vib {
        return None;
    }
    let n = ((dur * rate as f64) as usize).max(1);
    let rise = (0.35 * dur).clamp(0.06, 0.2);
    let (a, b) = (0.25 * dur, 0.75 * dur); // a slide arrives with time left to hear the target fret
    Some(
        (0..n)
            .map(|i| {
                let t = i as f64 / rate as f64;
                let mut v = 0.0;
                if bend > 0.0 {
                    v += bend * smooth((t - 0.02) / rise);
                }
                if slide != 0.0 {
                    let prog = ((t - a) / (b - a).max(1e-3)).clamp(0.0, 1.0);
                    v += (prog * slide).round_ties_even(); // fret by fret
                }
                if vib {
                    v += 0.35 * (std::f64::consts::TAU * 5.5 * t).sin() * smooth((t - 0.12) / 0.2);
                }
                v
            })
            .collect(),
    )
}

pub(crate) fn note_pitch(g: &SynthNote, opens: &[i32]) -> f64 {
    let open = opens.get(g.string.max(0) as usize).copied().unwrap_or(40) as f64;
    if g.tech.has(Techs::HARMONIC) {
        return open
            + HARMONIC_NODES
                .iter()
                .find(|(f, _)| *f == g.fret)
                .map(|x| x.1)
                .unwrap_or(12.0);
    }
    open + g.fret as f64
}

pub struct RenderOptions<'a> {
    pub rate: u32,
    /// Fraction of the chart's tempo (pitch unchanged).
    pub speed: f64,
    pub bass: bool,
    /// The tone to play through (None: dry).
    pub tone: Option<ToneParams>,
    /// The clip is exactly the selection long and its ring-out wraps round onto the start.
    pub looped: bool,
    pub seed: u64,
    /// Where a note is drawn (the tab snaps notes onto the beat): a note is in the selection when its drawn time
    /// is, so what you hear matches what's highlighted.
    pub place: &'a dyn Fn(f64) -> f64,
    /// Set when the render is no longer wanted.
    pub cancel: &'a AtomicBool,
}

/// The notes in [start, end) as interleaved stereo f32 (None if cancelled).
pub fn render(
    notes: &[SynthNote],
    opens: &[i32],
    start: f64,
    end: f64,
    o: &RenderOptions,
) -> Option<Vec<f32>> {
    let rate = o.rate;
    let rf = rate as f64;
    let end = end.min(start + MAX_SECONDS);
    let mut rng = Rng::new(o.seed);
    let sel: Vec<&SynthNote> = notes
        .iter()
        .filter(|g| start <= (o.place)(g.t) && (o.place)(g.t) < end)
        .collect();
    let length = ((end - start) / o.speed * rf) as usize;
    let mut buf = vec![0.0f64; length + (TAIL * rf) as usize + rate as usize];
    let ok = pluck_notes(
        &sel,
        opens,
        0.0,
        start,
        o.speed,
        o.bass,
        rate,
        &mut rng,
        o.cancel,
        None,
        None,
        |k, v| {
            if let Some(slot) = buf.get_mut(k) {
                *slot += v;
            }
        },
    );
    if !ok {
        return None;
    }
    let peak = buf.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if peak > 0.0 {
        for v in &mut buf {
            *v *= 0.35 / peak; // about guitar-input level, which the tones are voiced for
        }
    }
    let mut mono: Vec<f32> = buf.iter().map(|&v| v as f32).collect();
    if let Some(p) = o.tone {
        let mut chain = ToneChain::new(rate, p);
        for c in mono.chunks_mut(512) {
            chain.process(c);
        }
    }
    let total = length + (TAIL * rf) as usize;
    let mut out: Vec<f32> = if o.looped && length > 0 {
        // the clip is the selection; everything that rings past the end wraps round onto the start, faded out
        // over the wrapped part so the loop point is seamless
        let mut clip = mono[..length.min(mono.len())].to_vec();
        clip.resize(length, 0.0);
        let tail = &mono[length.min(mono.len())..total.min(mono.len())];
        let fold = tail.len();
        for (k, v) in tail.iter().enumerate() {
            let w = if fold > 1 {
                1.0 - k as f32 / fold as f32
            } else {
                1.0
            };
            clip[k % length] += v * w;
        }
        clip
    } else {
        let mut v = mono[..total.min(mono.len())].to_vec();
        let fade = v.len().min((0.3 * rf) as usize);
        let n = v.len();
        for k in 0..fade {
            v[n - fade + k] *= 1.0 - k as f32 / fade.max(1) as f32;
        }
        v
    };
    let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    if peak > 0.0 {
        for v in &mut out {
            *v *= 0.8 / peak;
        }
    }
    Some(out.iter().flat_map(|&v| [v, v]).collect())
}

/// The notes from 0 to `end` seconds as a dry mono guitar, not scaled: a part's strums and single notes keep their
/// levels against each other whatever is in it (`board::played` levels song tones on it). Off the audio thread.
pub fn dry_mono(notes: &[SynthNote], opens: &[i32], end: f64, bass: bool, rate: u32) -> Vec<f32> {
    dry_strings(notes, opens, end, bass, rate, None)
}

/// `dry_mono` on strings as a pickup hears them (`real_voice`; a bass keeps the synth's): what tones are levelled on.
pub fn dry_real(notes: &[SynthNote], opens: &[i32], end: f64, bass: bool, rate: u32) -> Vec<f32> {
    dry_voiced(notes, opens, end, bass, rate, real_voice)
}

/// `dry_mono` on strings as `voice` has them by pitch (MIDI; a bass keeps the synth's).
pub fn dry_voiced(
    notes: &[SynthNote],
    opens: &[i32],
    end: f64,
    bass: bool,
    rate: u32,
    voice: fn(f64) -> Voice,
) -> Vec<f32> {
    dry_strings(notes, opens, end, bass, rate, (!bass).then_some(voice))
}

fn dry_strings(
    notes: &[SynthNote],
    opens: &[i32],
    end: f64,
    bass: bool,
    rate: u32,
    real: Option<fn(f64) -> Voice>,
) -> Vec<f32> {
    let mut sel: Vec<&SynthNote> = notes.iter().collect();
    sel.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.string.cmp(&b.string)));
    let mut buf = vec![0.0f32; (end * rate as f64) as usize];
    pluck_notes(
        &sel,
        opens,
        0.0,
        0.0,
        1.0,
        bass,
        rate,
        &mut Rng::new(7),
        &AtomicBool::new(false),
        None,
        real,
        |k, v| {
            if let Some(slot) = buf.get_mut(k) {
                *slot += v as f32;
            }
        },
    );
    buf
}

/// Plucks each of `sel` (in time order) into `add(sample, value)`: a note at chart time t lands at
/// (t - start) / speed seconds (a chord's notes strummed), `tune` semitones off its pitch. `progress` (if any) counts up to 1000 as it goes. False
/// if cancelled.
#[allow(clippy::too_many_arguments)]
fn pluck_notes(
    sel: &[&SynthNote],
    opens: &[i32],
    tune: f64,
    start: f64,
    speed: f64,
    bass: bool,
    rate: u32,
    rng: &mut Rng,
    cancel: &AtomicBool,
    progress: Option<&AtomicU32>,
    real: Option<fn(f64) -> Voice>,
    mut add: impl FnMut(usize, f64),
) -> bool {
    let rf = rate as f64;
    let mut onsets: Vec<f64> = sel.iter().map(|g| g.t).collect();
    onsets.dedup_by(|a, b| a == b);
    // chord strums: notes sharing a time are spread low string → high string
    let mut order = vec![0usize; sel.len()];
    for i in 1..sel.len() {
        if sel[i - 1].t == sel[i].t {
            order[i] = order[i - 1] + 1;
        }
    }
    for (i, g) in sel.iter().enumerate() {
        if let Some(p) = progress {
            p.store((i * 1000 / sel.len().max(1)) as u32, Ordering::Relaxed);
        }
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let tech = g.tech;
        if tech.has(Techs::IGNORE) {
            continue;
        }
        let nxt_same = sel[i + 1..]
            .iter()
            .find(|h| h.string == g.string && h.t > g.t)
            .map(|h| h.t);
        let j = onsets.partition_point(|&t| t <= g.t);
        let nxt_any = onsets.get(j).copied();
        // how long it rings (chart seconds): its sustain, else until the next notes come in (chords and sustains
        // ring on a little), never past the next note on the same string
        let mut dur = if g.sus > 0.05 {
            g.sus + 0.12
        } else if let Some(n) = nxt_any {
            ((n - g.t) + if g.in_chord { 0.5 } else { 0.15 }).min(1.6)
        } else {
            1.6
        };
        if let Some(n) = nxt_same {
            dur = dur.min(n - g.t + 0.01);
        }
        if tech.has(Techs::PALM_MUTE) {
            dur = dur.min(0.22);
        }
        let dur_s = (dur / speed).max(0.03);
        let f = midi_hz(note_pitch(g, opens) + tune);
        let legato = tech.has(Techs::HAMMER_ON) || tech.has(Techs::PULL_OFF) || tech.has(Techs::TAP);
        let (mut t60, mut bright, mut gain) = if bass {
            if tech.has(Techs::SLAP) || tech.has(Techs::POP) {
                (3.5, 0.85, 1.2)
            } else {
                let (t60, bright) = ring(f, true);
                (t60, bright, 1.0)
            }
        } else {
            let (t60, bright) = ring(f, false);
            (t60, bright, 1.0)
        };
        if g.in_chord {
            gain *= 0.7;
        }
        if legato {
            bright *= 0.5;
            gain *= 0.6;
        }
        if tech.has(Techs::PALM_MUTE) {
            t60 = 0.22;
            bright = 0.2;
        }
        // (the string itself: the synth's, or a real one's with the same done to it)
        let voice = if let Some(of) = real {
            let mut v = of(note_pitch(g, opens));
            if legato {
                v.cut *= 0.6;
            }
            if tech.has(Techs::PALM_MUTE) {
                (v.t60, v.cut) = (0.22, v.cut.min(1800.0));
            }
            v
        } else {
            Voice::of(t60, bright)
        };
        if tech.has(Techs::ACCENT) {
            gain *= 1.3;
        }
        let at = ((g.t - start) / speed).max(0.0) + order[i] as f64 * STRUM;
        let mut tone: Vec<f64> = if tech.has(Techs::FRET_HAND_MUTE) {
            // a dead "chk": a fast-dying, dark burst
            string_tone(f, 0.05, rate, None, 0.04, 0.25, rng)
                .iter()
                .map(|v| v * 0.6 * gain)
                .collect()
        } else if tech.has(Techs::TREMOLO) {
            let hits = ((dur_s / 0.075) as usize).max(1);
            (0..hits)
                .flat_map(|_| string_tone_voiced(f, 0.075, rate, None, voice, rng))
                .map(|v| v * gain)
                .collect()
        } else {
            let semis = pitch_curve(g, dur_s, rate);
            let mut t = if tech.has(Techs::HARMONIC) {
                string_tone(f, dur_s, rate, semis.as_deref(), t60 * 1.3, 0.9, rng)
                    .iter()
                    .map(|v| v * 0.7 * gain)
                    .collect::<Vec<_>>()
            } else {
                let mut t: Vec<f64> = string_tone_voiced(f, dur_s, rate, semis.as_deref(), voice, rng)
                    .iter()
                    .map(|v| v * gain)
                    .collect();
                if tech.has(Techs::PINCH_HARMONIC) {
                    // the squeal rides on top of the fretted note
                    let sq = string_tone(
                        f * 2f64.powf(19.0 / 12.0),
                        dur_s,
                        rate,
                        semis.as_deref(),
                        t60,
                        0.95,
                        rng,
                    );
                    for (a, b) in t.iter_mut().zip(sq) {
                        *a += b * 0.6 * gain;
                    }
                }
                t
            };
            if tech.has(Techs::UNPITCHED_SLIDE) {
                let n = t.len().max(1);
                for (k, v) in t.iter_mut().enumerate() {
                    *v *= (1.0 - k as f64 / n as f64).sqrt();
                }
            }
            t
        };
        // a short release so cut-off notes don't click
        let rel = tone.len().min((0.03 * rf) as usize);
        if rel > 1 {
            let n = tone.len();
            for k in 0..rel {
                tone[n - rel + k] *= 1.0 - k as f64 / (rel - 1) as f64;
            }
        }
        let a = (at * rf) as usize;
        for (k, v) in tone.iter().enumerate() {
            add(a + k, *v);
        }
    }
    true
}

/// The tone the synth plays through: your monitoring tone, or Clean when that is "as is" (and for bass).
pub fn synth_tone(spec: &crate::tone::ToneSpec, bass: bool) -> ToneParams {
    match spec.params() {
        Some(p) if !bass => p,
        _ => Preset::Clean.params(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SynthState {
    Idle,
    Rendering,
    Playing,
}

/// Plays a tab selection through the synth (or from the song's own track), rendering in the background; the
/// newest request wins and older renders are cancelled.
pub struct SynthPlayer {
    pub state: SynthState,
    pub looped: bool,
    pub a: f64,
    pub b: f64,
    pub speed: f64,
    pub error: String,
    generation: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    ready: Arc<Mutex<Option<(u64, Result<Clip, String>)>>>,
    /// The engine's id for the clip playing.
    clip_id: u64,
}

impl Default for SynthPlayer {
    fn default() -> Self {
        SynthPlayer {
            state: SynthState::Idle,
            looped: false,
            a: 0.0,
            b: 0.0,
            speed: 1.0,
            error: String::new(),
            generation: Arc::new(AtomicU64::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            ready: Arc::new(Mutex::new(None)),
            clip_id: 0,
        }
    }
}

impl SynthPlayer {
    fn begin(&mut self, a: f64, b: f64, speed: f64, looped: bool) -> (u64, Arc<AtomicBool>) {
        self.cancel.store(true, Ordering::Release); // stop the previous render
        self.cancel = Arc::new(AtomicBool::new(false));
        let generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.a = a;
        self.b = b.min(a + MAX_SECONDS);
        self.speed = speed;
        self.looped = looped;
        self.state = SynthState::Rendering;
        self.error.clear();
        (generation, self.cancel.clone())
    }

    /// Render the notes of [a, b) at `speed` through `tone` and play them.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        &mut self,
        notes: Vec<SynthNote>,
        opens: Vec<i32>,
        a: f64,
        b: f64,
        speed: f64,
        bass: bool,
        looped: bool,
        tone: ToneParams,
        rate: u32,
        place: Arc<dyn Fn(f64) -> f64 + Send + Sync>,
    ) {
        let (generation, cancel) = self.begin(a, b, speed, looped);
        let ready = self.ready.clone();
        let (a, b) = (self.a, self.b);
        let spawned = std::thread::Builder::new()
            .name("qrs-synth".into())
            .spawn(move || {
                let o = RenderOptions {
                    rate,
                    speed,
                    bass,
                    tone: Some(tone),
                    looped,
                    seed: 1,
                    place: &*place,
                    cancel: &cancel,
                };
                if let Some(samples) = render(&notes, &opens, a, b, &o) {
                    *ready.lock() = Some((generation, Ok(Clip { rate, samples })));
                }
            });
        if let Err(e) = spawned {
            self.error = e.to_string();
            self.state = SynthState::Idle;
        }
    }

    /// Play chart time [a, b) from the song itself (`offset` = song time - chart time), slowed when speed < 1 and
    /// shifted by `semitones`.
    #[allow(clippy::too_many_arguments)]
    pub fn start_track(
        &mut self,
        song: Arc<crate::decode::SongBuffer>,
        a: f64,
        b: f64,
        offset: f64,
        speed: f64,
        semitones: f32,
        looped: bool,
    ) {
        let (generation, cancel) = self.begin(a, b, speed, looped);
        let ready = self.ready.clone();
        let (a, b) = (self.a, self.b);
        let spawned = std::thread::Builder::new()
            .name("qrs-synth".into())
            .spawn(move || {
                let samples = track_clip(&song, a + offset, b + offset, speed, semitones);
                if !cancel.load(Ordering::Relaxed) {
                    *ready.lock() = Some((
                        generation,
                        Ok(Clip {
                            rate: song.rate,
                            samples,
                        }),
                    ));
                }
            });
        if let Err(e) = spawned {
            self.error = e.to_string();
            self.state = SynthState::Idle;
        }
    }

    /// Call every frame: starts a finished render, notices the end of playback.
    pub fn update(&mut self, engine: &crate::Engine) {
        match self.state {
            SynthState::Rendering => {
                let done = self.ready.lock().take();
                if let Some((generation, res)) = done
                    && generation == self.generation.load(Ordering::Acquire)
                {
                    match res {
                        Ok(clip) => {
                            self.clip_id = engine.play_preview(clip, false, self.looped);
                            self.state = SynthState::Playing;
                        }
                        Err(e) => {
                            self.error = e;
                            self.state = SynthState::Idle;
                        }
                    }
                }
            }
            SynthState::Playing => {
                if engine.preview_state(self.clip_id) == crate::PreviewState::Over {
                    self.state = SynthState::Idle;
                }
            }
            SynthState::Idle => {}
        }
    }

    /// Where in the chart the synth is (seconds), or None when it isn't playing.
    pub fn position(&self, engine: &crate::Engine) -> Option<f64> {
        self.heard_at(engine, crate::clock::now_ns() as f64)
            .map(|c| c.song_time)
    }

    /// Its clock in chart time at wall time `t_ns`, for drawing (which smooths it, as the song's).
    pub fn heard_at(&self, engine: &crate::Engine, t_ns: f64) -> Option<crate::clock::SongClock> {
        if self.state != SynthState::Playing {
            return None;
        }
        match engine.preview_state(self.clip_id) {
            crate::PreviewState::Pending => Some(crate::clock::SongClock {
                wall_ns: t_ns.max(0.0) as u64,
                song_time: self.a,
                rate: 0.0,
                limit: self.a,
                playing: false,
            }),
            crate::PreviewState::Playing => {
                let mut c = engine.preview_heard_at(t_ns).0;
                c.song_time = self.a + c.song_time * self.speed;
                c.limit = self.a + c.limit * self.speed;
                c.rate = self.speed;
                (c.song_time <= self.b).then_some(c)
            }
            crate::PreviewState::Over => None,
        }
    }

    /// Stop rendering, and fade out what's playing when there's an engine.
    pub fn stop_maybe(&mut self, engine: Option<&crate::Engine>) {
        match engine {
            Some(e) => self.stop(e),
            None => {
                self.cancel.store(true, Ordering::Release);
                self.generation.fetch_add(1, Ordering::AcqRel);
                self.state = SynthState::Idle;
            }
        }
    }

    /// Stop rendering and fade out what's playing.
    pub fn stop(&mut self, engine: &crate::Engine) {
        self.cancel.store(true, Ordering::Release);
        self.generation.fetch_add(1, Ordering::AcqRel);
        if self.state == SynthState::Playing
            && engine.preview_state(self.clip_id) != crate::PreviewState::Over
        {
            engine.stop_preview(false);
        }
        self.state = SynthState::Idle;
    }
}

/// A part's passage [from, to) played on the synth as one mono take at `speed`, any length (rendered in
/// pieces of under a minute, each note in exactly one piece, their ring-outs overlapping), for checking the take
/// analysis (`quickrs-cli take-check`, the take tests). Sample 0 is chart time `from`.
pub fn render_mono(
    arr: &qrs_formats::Arrangement,
    from: f64,
    to: f64,
    speed: f64,
    tone: Option<ToneParams>,
    rate: u32,
) -> Vec<f32> {
    let notes = notes_of(arr);
    let opens = arr.open_string_midi();
    let cancel = AtomicBool::new(false);
    let place = |t: f64| t;
    let o = RenderOptions {
        rate,
        speed,
        bass: arr.is_bass,
        tone,
        looped: false,
        seed: 7,
        place: &place,
        cancel: &cancel,
    };
    let piece = (MAX_SECONDS - 10.0) * speed.min(1.0);
    let mut out: Vec<f32> = Vec::new();
    let mut a = from;
    while a < to {
        let b = (a + piece).min(to);
        let st = render(&notes, &opens, a, b, &o).unwrap_or_default();
        let at = ((a - from) / speed * rate as f64).round() as usize;
        let n = st.len() / 2;
        if out.len() < at + n {
            out.resize(at + n, 0.0);
        }
        for (k, f) in st.chunks_exact(2).enumerate() {
            out[at + k] += 0.5 * (f[0] + f[1]);
        }
        a = b;
    }
    out
}

/// A whole part on the synth, to play in place of the song's guitar (P23.11): mono at `rate`, `frames` long, chart
/// time t at sample (t + offset) x rate (`offset` = song time - chart time), at the chart's tempo, `tune` semitones
/// off A440 (a recording's own tuning), through `tone` (dry when None). Unlike `render` it has no length limit and doesn't loop; it's left at about guitar-input level
/// (the dry peak at 0.35 before the tone) for the caller to set against the song. `progress` counts to 1000.
/// None if cancelled. Off the audio thread (it allocates the whole part).
#[allow(clippy::too_many_arguments)]
pub fn render_part(
    notes: &[SynthNote],
    opens: &[i32],
    tune: f64,
    bass: bool,
    tone: Option<ToneParams>,
    rate: u32,
    frames: usize,
    offset: f64,
    cancel: &AtomicBool,
    progress: &AtomicU32,
) -> Option<Vec<f32>> {
    let mut sel: Vec<&SynthNote> = notes.iter().collect();
    sel.sort_by(|a, b| a.t.total_cmp(&b.t).then(a.string.cmp(&b.string)));
    let mut rng = Rng::new(1);
    let mut buf = vec![0.0f32; frames];
    let ok = pluck_notes(
        &sel,
        opens,
        tune,
        -offset,
        1.0,
        bass,
        rate,
        &mut rng,
        cancel,
        Some(progress),
        None,
        |k, v| {
            if let Some(slot) = buf.get_mut(k) {
                *slot += v as f32;
            }
        },
    );
    if !ok {
        return None;
    }
    let peak = buf.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    if peak > 0.0 {
        for v in &mut buf {
            *v *= 0.35 / peak;
        }
    }
    if let Some(p) = tone {
        let mut chain = ToneChain::new(rate, p);
        for (i, c) in buf.chunks_mut(512).enumerate() {
            if i % 256 == 0 && cancel.load(Ordering::Relaxed) {
                return None;
            }
            chain.process(c);
        }
    }
    // a short fade at the very end, so a part that rings past the song's end doesn't click off
    let n = buf.len();
    let fade = n.min((0.05 * rate as f64) as usize);
    for k in 0..fade {
        buf[n - fade + k] *= 1.0 - k as f32 / fade as f32;
    }
    progress.store(1000, Ordering::Relaxed);
    Some(buf)
}

/// Song seconds [t0, t1) of the song's own audio as a stereo clip, slowed to `speed` and shifted by `semitones`,
/// with short fades at the ends so neither end (nor a loop coming round) clicks.
pub fn track_clip(
    song: &crate::decode::SongBuffer,
    t0: f64,
    t1: f64,
    speed: f64,
    semitones: f32,
) -> Vec<f32> {
    let rate = song.rate as f64;
    let i0 = ((t0 * rate).max(0.0) as usize).min(song.frames());
    let i1 = ((t1 * rate).max(0.0) as usize).clamp(i0, song.frames());
    let mut clip: Vec<f32> = song.samples[2 * i0..2 * i1]
        .iter()
        .map(|&s| s as f32 * (crate::decode::SONG_MAKEUP / 32768.0))
        .collect();
    // slower or faster (a take listened back at 105-150% too), and shifted
    if ((speed - 1.0).abs() > 1e-3 || semitones != 0.0) && !clip.is_empty() {
        clip = crate::stretch::stretch_clip(&clip, song.rate, speed, semitones);
    }
    let frames = clip.len() / 2;
    let n = (frames / 2).min((0.006 * rate) as usize);
    for k in 0..n {
        let w = k as f32 / n as f32;
        for c in 0..2 {
            clip[2 * k + c] *= w;
            clip[2 * (frames - 1 - k) + c] *= w;
        }
    }
    clip
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_clip_is_stretched_faster_too() {
        let song = crate::decode::SongBuffer {
            rate: 48000,
            samples: std::sync::Arc::new(vec![1000i16; 48000 * 2 * 2]),
        };
        for (speed, want) in [(1.0, 1.0), (0.5, 2.0), (1.25, 0.8), (1.5, 1.0 / 1.5)] {
            let clip = track_clip(&song, 0.5, 1.5, speed, 0.0);
            let secs = clip.len() as f64 / 2.0 / 48000.0;
            assert!((secs - want).abs() < 0.01, "{speed}: {secs}");
        }
    }

    fn n(t: f64, string: i32, fret: i32, tech: Techs) -> SynthNote {
        SynthNote {
            t,
            string,
            fret,
            sus: 0.0,
            tech,
            slide_to: -1,
            bend: 0.0,
            in_chord: false,
        }
    }

    #[test]
    fn pluck_has_the_right_pitch() {
        let mut rng = Rng::new(3);
        let rate = 48000;
        let x = string_tone(110.0, 0.5, rate, None, 2.0, 0.6, &mut rng);
        let xf: Vec<f32> = x[4000..12192].iter().map(|&v| v as f32).collect();
        let mut sp = qrs_analysis::Spectra::new();
        let (f, _) = qrs_analysis::pitch::pitch(&mut sp, &xf, rate);
        assert!((1200.0 * (f / 110.0).log2()).abs() < 5.0, "{f}");
    }

    /// Plucked strings through the clean amp, each read as its note just after it: Smoke on the Water's riff on the G
    /// string at a chart's timing, the quick 6-5 included.
    #[test]
    fn a_plucked_riff_reads_as_its_notes() {
        let rate = 48000;
        let riff: [(f64, i32); 12] = [
            (0.0, 0),
            (0.537, 3),
            (1.093, 5),
            (1.906, 0),
            (2.448, 3),
            (2.990, 6),
            (3.261, 5),
            (4.309, 0),
            (4.851, 3),
            (5.419, 5),
            (6.218, 3),
            (6.752, 0),
        ];
        let notes: Vec<SynthNote> = riff
            .iter()
            .map(|&(t, fret)| SynthNote {
                sus: 0.5,
                ..n(1.0 + t, 3, fret, Techs::NONE)
            })
            .collect();
        let cancel = AtomicBool::new(false);
        let place = |t: f64| t;
        let o = RenderOptions {
            rate,
            speed: 1.0,
            bass: false,
            tone: Some(Preset::Clean.params()),
            looped: false,
            seed: 7,
            place: &place,
            cancel: &cancel,
        };
        let opens = [40, 45, 50, 55, 59, 64];
        let clip = render(&notes, &opens, 1.0, 9.0, &o).unwrap();
        let mono: Vec<f32> = clip.chunks(2).map(|f| f[0]).collect();
        let mut sp = qrs_analysis::Spectra::new();
        for &(t, fret) in &riff {
            // (past the pick's attack; again a little later while it isn't clear)
            let heard = (0..3).map(|k| t + 0.03 + 0.05 * k as f64).find_map(|t| {
                let i = (t * rate as f64) as usize;
                let (hz, clarity) = qrs_analysis::pitch::pitch(&mut sp, &mono[i..i + 4080], rate);
                (clarity >= 0.8).then(|| qrs_analysis::pitch::hz_to_midi(hz))
            });
            let m = heard.unwrap_or_else(|| panic!("the pluck at {t} s wasn't read"));
            assert_eq!(m.round() as i32, 55 + fret, "the pluck at {t} s read as {m:.2}");
        }
    }

    #[test]
    fn render_selection_and_loop() {
        let notes = vec![
            n(1.0, 0, 3, Techs::NONE),
            n(1.5, 1, 5, Techs::BEND),
            n(2.0, 2, 7, Techs::PALM_MUTE),
            n(5.0, 0, 0, Techs::NONE),
        ];
        let cancel = AtomicBool::new(false);
        let place = |t: f64| t;
        let o = RenderOptions {
            rate: 48000,
            speed: 1.0,
            bass: false,
            tone: Some(Preset::Clean.params()),
            looped: false,
            seed: 1,
            place: &place,
            cancel: &cancel,
        };
        let clip = render(&notes, &[40, 45, 50, 55, 59, 64], 1.0, 3.0, &o).unwrap();
        assert_eq!(clip.len() / 2, (2.0 * 48000.0) as usize + 48000);
        assert!(clip.iter().all(|v| v.is_finite() && v.abs() <= 0.8001));
        let o2 = RenderOptions { looped: true, ..o };
        let lc = render(&notes, &[40, 45, 50, 55, 59, 64], 1.0, 3.0, &o2).unwrap();
        assert_eq!(lc.len() / 2, 96000);
        // the end of the loop meets its start without a jump
        let jump = (lc[lc.len() - 2] - lc[0]).abs();
        assert!(jump < 0.1, "{jump}");
    }

    #[test]
    fn cancelled_render_stops() {
        let notes: Vec<SynthNote> = (0..200).map(|i| n(i as f64 * 0.1, 0, 3, Techs::NONE)).collect();
        let cancel = AtomicBool::new(true);
        let place = |t: f64| t;
        let o = RenderOptions {
            rate: 48000,
            speed: 1.0,
            bass: false,
            tone: None,
            looped: false,
            seed: 1,
            place: &place,
            cancel: &cancel,
        };
        assert!(render(&notes, &[40, 45, 50, 55, 59, 64], 0.0, 20.0, &o).is_none());
    }

    #[test]
    fn a_whole_part_plays_on_the_song_s_clock() {
        // two notes, the song 0.5 s ahead of the chart, longer than a selection can be
        let rate = 48000;
        let notes = vec![n(1.0, 0, 5, Techs::NONE), n(70.0, 0, 7, Techs::NONE)];
        let opens = [40, 45, 50, 55, 59, 64];
        let (cancel, prog) = (AtomicBool::new(false), AtomicU32::new(0));
        let frames = 75 * rate as usize;
        let out = render_part(
            &notes, &opens, 0.0, false, None, rate, frames, 0.5, &cancel, &prog,
        )
        .unwrap();
        assert_eq!(out.len(), frames, "as long as the song");
        assert_eq!(prog.load(Ordering::Relaxed), 1000);
        let first = out.iter().position(|v| v.abs() > 1e-3).unwrap();
        assert!((first as f64 / rate as f64 - 1.5).abs() < 0.01, "{first}");
        // silent between the notes, then the second at 70.5 s with its pitch (string 0 fret 7: B2)
        let gap = &out[(5 * rate) as usize..(70 * rate) as usize];
        assert!(gap.iter().all(|v| v.abs() < 1e-3));
        let at = (70.6 * rate as f64) as usize;
        let xf = &out[at..at + 8192];
        let mut sp = qrs_analysis::Spectra::new();
        let (f, _) = qrs_analysis::pitch::pitch(&mut sp, xf, rate);
        assert!((1200.0 * (f / midi_hz(47.0)).log2()).abs() < 10.0, "{f}");
        assert!(out.iter().all(|v| v.is_finite() && v.abs() < 1.0));
        // tuned with a recording at A = 425 Hz
        let tune = 12.0 * (425.0f64 / 440.0).log2();
        let low = render_part(
            &notes, &opens, tune, false, None, rate, frames, 0.5, &cancel, &prog,
        )
        .unwrap();
        let (f, _) = qrs_analysis::pitch::pitch(&mut sp, &low[at..at + 8192], rate);
        assert!((1200.0 * (f / midi_hz(47.0 + tune)).log2()).abs() < 10.0, "{f}");
        // cancelled: nothing
        cancel.store(true, Ordering::Relaxed);
        assert!(
            render_part(
                &notes, &opens, 0.0, false, None, rate, frames, 0.5, &cancel, &prog
            )
            .is_none()
        );
    }

    #[test]
    fn bends_are_half_steps() {
        let mut g = n(0.0, 0, 5, Techs::BEND);
        g.bend = 2.0; // a full-step bend in the chart
        let c = pitch_curve(&g, 1.0, 48000).unwrap();
        assert!((c[40000] - 2.0).abs() < 1e-6, "{}", c[40000]);
    }
}
