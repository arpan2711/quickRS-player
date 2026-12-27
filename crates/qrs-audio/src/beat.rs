//! The beat two Settings pages play (all that is left of the jam engine, P22.4; the rest went in D1111): the click
//! the Screen timing test flashes with, and the drum loop the setup's BALANCE is played over. `Engine::beat_play`
//! starts one, `rt/beat.rs` plays it on the audio thread.
//!
//! Every sound is synthesised on the control thread into a short mono clip (no sample files): a kick (a sine swept
//! down, a beater click), a snare (two drum-head modes and filtered noise), a closed hat (six square waves at
//! inharmonic ratios, as the 808 does, high-passed, with noise) and the metronome's click.

use crate::synth::Rng;

/// What plays on the beat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BeatKind {
    /// A click on every beat.
    Click,
    /// A rock groove, one bar of 4/4 round and round.
    Drums,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatParams {
    pub kind: BeatKind,
    /// 20 to 400.
    pub bpm: f64,
    /// 0..1.
    pub volume: f32,
}

/// Steps in a beat (sixteenths), and in the groove's bar.
pub const STEPS_PER_BEAT: i64 = 4;
pub const STEPS: usize = 16;

/// The kit's sounds (indexes into `Kit::sounds`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Inst {
    Kick = 0,
    Snare,
    Hat,
    Click,
}

pub const N_INST: usize = 4;

/// The groove: `X` accent, `x` hit, `o` soft, `.` rest.
pub const GROOVE: [(Inst, &[u8; STEPS]); 3] = [
    (Inst::Kick, b"x.......x.x....."),
    (Inst::Snare, b"....X.......X..."),
    (Inst::Hat, b"x.o.x.o.x.o.x.o."),
];

/// How hard a step is hit (0: a rest).
pub fn velocity(step: u8) -> f32 {
    match step {
        b'X' => 1.0,
        b'x' => 0.8,
        b'o' => 0.5,
        _ => 0.0,
    }
}

/// Every sound at one sample rate. Built off the audio thread, shared with it read-only.
pub struct Kit {
    pub rate: u32,
    pub sounds: [Vec<f32>; N_INST],
}

impl Kit {
    pub fn new(rate: u32) -> Kit {
        let r = rate as f32;
        let mut rng = Rng::new(0x5eed_d2a3);
        Kit {
            rate,
            sounds: [kick(r), snare(r, &mut rng), hat(r, &mut rng), click(r)],
        }
    }
}

// -- the sounds ---------------------------------------------------------------------------------------------------

fn len(r: f32, seconds: f32) -> usize {
    (r * seconds) as usize
}

fn noise(rng: &mut Rng) -> f32 {
    (rng.uniform() * 2.0 - 1.0) as f32
}

/// Normalise to a peak of `peak`, the last eighth faded out (no cut at the end).
fn norm(mut x: Vec<f32>, peak: f32) -> Vec<f32> {
    let m = x.iter().fold(1e-9f32, |m, v| m.max(v.abs()));
    let n = x.len();
    let fade = (n / 8).max(1);
    for (i, v) in x.iter_mut().enumerate() {
        let left = (n - i) as f32 / fade as f32;
        // and a 0.5 ms rise: no step at the start
        let rise = (i as f32 / 24.0).min(1.0);
        *v *= peak / m * left.min(1.0).powi(2) * rise;
    }
    x
}

/// A two-pole state-variable filter (Chamberlin), for the noise parts.
struct Svf {
    f: f32,
    q: f32,
    low: f32,
    band: f32,
}

impl Svf {
    fn new(r: f32, hz: f32, q: f32) -> Svf {
        Svf {
            f: 2.0 * (std::f32::consts::PI * (hz / r).min(0.24)).sin(),
            q: 1.0 / q,
            low: 0.0,
            band: 0.0,
        }
    }
    /// (low, band, high)
    fn tick(&mut self, x: f32) -> (f32, f32, f32) {
        self.low += self.f * self.band;
        let high = x - self.low - self.q * self.band;
        self.band += self.f * high;
        (self.low, self.band, high)
    }
}

fn kick(r: f32) -> Vec<f32> {
    let n = len(r, 0.45);
    let mut ph = 0.0f32;
    let mut lp = Svf::new(r, 3000.0, 0.7);
    let x: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / r;
            let f = 48.0 + 110.0 * (-t / 0.035).exp();
            ph += std::f32::consts::TAU * f / r;
            let body = ph.sin() * (-t / 0.28).exp();
            // the beater: a few ms of a brighter thump
            let beater = (ph * 3.1).sin() * (-t / 0.004).exp() * 0.4;
            let (low, _, _) = lp.tick(body + beater);
            low * (1.0 - (-t / 0.0007).exp())
        })
        .collect();
    norm(x, 0.95)
}

fn snare(r: f32, rng: &mut Rng) -> Vec<f32> {
    let n = len(r, 0.32);
    let mut bp = Svf::new(r, 4200.0, 0.8);
    let mut hp = Svf::new(r, 900.0, 0.7);
    let (mut p1, mut p2) = (0.0f32, 0.0f32);
    let x: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / r;
            p1 += std::f32::consts::TAU * (185.0 + 40.0 * (-t / 0.01).exp()) / r;
            p2 += std::f32::consts::TAU * 330.0 / r;
            let head = (p1.sin() * 0.8 + p2.sin() * 0.35) * (-t / 0.06).exp();
            let (_, band, _) = bp.tick(noise(rng));
            let (_, _, high) = hp.tick(band);
            let wires = high * (-t / 0.12).exp() * 1.6;
            (head + wires) * (1.0 - (-t / 0.0005).exp())
        })
        .collect();
    norm(x, 0.9)
}

/// Six square waves at the 808's cymbal ratios (inharmonic: a metallic clang), in Hz.
const METAL: [f32; 6] = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];

fn hat(r: f32, rng: &mut Rng) -> Vec<f32> {
    let decay = 0.045;
    let n = len(r, decay * 5.0);
    let mut hp1 = Svf::new(r, 7000.0, 0.7);
    let mut hp2 = Svf::new(r, 7000.0, 0.7);
    let x: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / r;
            let clang = METAL
                .iter()
                .map(|f| if (t * f * 1.7).fract() < 0.5 { 1.0 } else { -1.0 })
                .sum::<f32>()
                / 6.0;
            let (_, _, h) = hp1.tick(clang * 0.7 + noise(rng) * 0.5);
            let (_, _, h) = hp2.tick(h);
            h * (-t / decay).exp()
        })
        .collect();
    norm(x, 0.8)
}

fn click(r: f32) -> Vec<f32> {
    let n = len(r, 0.04);
    let x: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / r;
            (std::f32::consts::TAU * 1175.0 * t).sin() * (-t / 0.008).exp() * (1.0 - (-t / 0.0004).exp())
        })
        .collect();
    norm(x, 0.8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_bounded_and_start_quietly() {
        let kit = Kit::new(48000);
        for (i, s) in kit.sounds.iter().enumerate() {
            assert!(!s.is_empty());
            let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak > 0.3 && peak <= 1.0, "sound {i}: peak {peak}");
            assert!(s[0].abs() < 0.05, "sound {i} starts with a step: {}", s[0]);
            assert!(s.iter().all(|v| v.is_finite()));
            let tail = s[s.len() - 16..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(tail < 0.05, "sound {i} ends with a cut: {tail}");
        }
    }
}
