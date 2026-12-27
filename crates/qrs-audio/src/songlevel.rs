//! Songs at an even level (P57.15, D731). New code. A song's integrated loudness (ITU-R BS.1770-4: K-weighting at the
//! song's rate, both channels summed, 400 ms blocks every 100 ms, the -70 LUFS and relative -10 LU gates) measured
//! once from the buffer the engine plays, `SONG_MAKEUP` given back so it reads as heard (D800). A stemmed song is
//! measured on the full mix as the pack sets it (its stems summed), and its cut stays whatever stems are muted.
//!
//! The cut brings a song down toward a target, never up: `cut_db`. Off the audio thread: a 5-minute song takes about
//! 0.1 s in a release build (the app measures it on a worker after the song opens, and keeps it).

use crate::decode::{SONG_MAKEUP, SongBuffer};

/// The targets offered (LUFS), loudest first.
pub const TARGETS: [f32; 4] = [-14.0, -16.0, -18.0, -20.0];
/// The default target: the owner's pick in a blind listening test (2026-12-17, D875), over -16/-18/-20 (sound-mix.md
/// had proposed -16, 2.5 LU over the song tones' -18.5, D704).
pub const DEFAULT_TARGET: f32 = -14.0;

/// What was measured of a song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongLevel {
    /// Integrated loudness (LUFS) as heard at unity.
    pub lufs: f32,
    /// Sample peak (dBFS) as heard at unity.
    pub peak_db: f32,
}

/// The cut (dB, 0 or less) that brings a song at `lufs` to `target`: never a boost, and nothing for silence.
pub fn cut_db(lufs: f32, target: f32) -> f32 {
    if !lufs.is_finite() || lufs <= -69.0 {
        return 0.0;
    }
    (target - lufs).min(0.0)
}

/// A cut as a gain.
pub fn gain(cut_db: f32) -> f32 {
    10f32.powf(cut_db.min(0.0) / 20.0)
}

/// The nearest offered target to `t` (a config value that isn't one).
pub fn snap_target(t: f32) -> f32 {
    *TARGETS
        .iter()
        .min_by(|a, b| (*a - t).abs().total_cmp(&(*b - t).abs()))
        .unwrap_or(&DEFAULT_TARGET)
}

/// A biquad's (b0, b1, b2, a1, a2), normalised.
type Coefs = [f64; 5];

/// BS.1770's two K-weighting stages designed for `rate` (the standard's 48 kHz pair, generalised as libebur128 does).
fn k_weighting(rate: u32) -> [Coefs; 2] {
    let fs = rate as f64;
    // stage 1: the head's high shelf (libebur128's design: the standard's coefficients exactly at 48 kHz)
    let (g, q, fc) = (
        3.999_843_853_973_347,
        0.707_175_236_955_419_6,
        1_681.974_450_955_533,
    );
    let k = (std::f64::consts::PI * fc / fs).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.499_666_774_154_541_6);
    let a0 = 1.0 + k / q + k * k;
    let shelf = [
        (vh + vb * k / q + k * k) / a0,
        2.0 * (k * k - vh) / a0,
        (vh - vb * k / q + k * k) / a0,
        2.0 * (k * k - 1.0) / a0,
        (1.0 - k / q + k * k) / a0,
    ];
    // stage 2: the RLB high pass (b = [1, -2, 1], as the standard gives it)
    let (q, fc) = (0.500_327_037_323_877_3, 38.135_470_876_024_44);
    let k = (std::f64::consts::PI * fc / fs).tan();
    let a0 = 1.0 + k / q + k * k;
    let hp = [
        1.0,
        -2.0,
        1.0,
        2.0 * (k * k - 1.0) / a0,
        (1.0 - k / q + k * k) / a0,
    ];
    [shelf, hp]
}

/// One channel through both stages (direct form I state: x1, x2, y1, y2 per stage).
#[inline]
fn kw(v: f64, f: &[Coefs; 2], z: &mut [[f64; 4]; 2]) -> f64 {
    let mut y = v;
    for (st, c) in z.iter_mut().zip(f.iter()) {
        let out = c[0] * y + c[1] * st[0] + c[2] * st[1] - c[3] * st[2] - c[4] * st[3];
        st[1] = st[0];
        st[0] = y;
        st[3] = st[2];
        st[2] = out;
        y = out;
    }
    y
}

/// Integrated loudness of `frames` stereo frames at `rate` (`sample(i)` gives frame i as heard), and the sample
/// peak (dBFS).
fn measure_with(rate: u32, frames: usize, sample: impl Fn(usize) -> (f64, f64)) -> SongLevel {
    let f = k_weighting(rate.max(1));
    let (mut zl, mut zr) = ([[0.0f64; 4]; 2], [[0.0f64; 4]; 2]);
    let hop = (rate as usize / 10).max(1);
    // the mean square of each 100 ms hop (both channels summed, G = 1 for L and R)
    let mut hops = Vec::with_capacity(frames / hop + 1);
    let (mut acc, mut n, mut peak) = (0.0f64, 0usize, 0.0f64);
    for i in 0..frames {
        let (l, r) = sample(i);
        peak = peak.max(l.abs()).max(r.abs());
        let (yl, yr) = (kw(l, &f, &mut zl), kw(r, &f, &mut zr));
        acc += yl * yl + yr * yr;
        n += 1;
        if n == hop {
            hops.push(acc);
            acc = 0.0;
            n = 0;
        }
    }
    let blk = 4 * hop;
    let ms: Vec<f64> = hops
        .windows(4)
        .map(|w| w.iter().sum::<f64>() / blk as f64)
        .collect();
    let l = |m: f64| -0.691 + 10.0 * m.max(1e-20).log10();
    let peak_db = (20.0 * peak.max(1e-10).log10()) as f32;
    let abs: Vec<f64> = ms.into_iter().filter(|m| l(*m) > -70.0).collect();
    if abs.is_empty() {
        return SongLevel { lufs: -70.0, peak_db };
    }
    let gate = l(abs.iter().sum::<f64>() / abs.len() as f64) - 10.0;
    let rel: Vec<f64> = abs.into_iter().filter(|m| l(*m) > gate).collect();
    let lufs = if rel.is_empty() {
        -70.0
    } else {
        l(rel.iter().sum::<f64>() / rel.len() as f64) as f32
    };
    SongLevel { lufs, peak_db }
}

/// A song buffer's loudness as heard at unity (its `SONG_HEADROOM` given back).
pub fn measure(song: &SongBuffer) -> SongLevel {
    let s = &song.samples;
    let k = SONG_MAKEUP as f64 / 32768.0;
    measure_with(song.rate, song.frames(), |i| {
        (s[2 * i] as f64 * k, s[2 * i + 1] as f64 * k)
    })
}

/// Interleaved stereo f32 at `rate` (tools and tests).
pub fn measure_f32(rate: u32, stereo: &[f32]) -> SongLevel {
    measure_with(rate, stereo.len() / 2, |i| {
        (stereo[2 * i] as f64, stereo[2 * i + 1] as f64)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::song_i16;
    use std::sync::Arc;

    /// A song of a 1 kHz sine in both channels at `amp`, as the decoder stores it.
    fn sine_song(rate: u32, amp: f32, secs: f32) -> SongBuffer {
        let n = (rate as f32 * secs) as usize;
        let mut v = Vec::with_capacity(2 * n);
        for i in 0..n {
            let x = amp * (2.0 * std::f32::consts::PI * 997.0 * i as f32 / rate as f32).sin();
            v.push(song_i16(x));
            v.push(song_i16(x));
        }
        SongBuffer {
            rate,
            samples: Arc::new(v),
        }
    }

    /// The amplitude of a stereo 1 kHz sine reading `lufs` (a 0 dBFS one in both channels reads about 0 LUFS).
    fn amp_for(lufs: f32) -> f32 {
        10f32.powf(lufs / 20.0)
    }

    #[test]
    fn a_full_scale_sine_reads_zero() {
        for rate in [44100, 48000] {
            let m = measure_f32(rate, &{
                let n = rate as usize * 2;
                (0..n)
                    .flat_map(|i| {
                        let x = (2.0 * std::f32::consts::PI * 997.0 * i as f32 / rate as f32).sin();
                        [x, x]
                    })
                    .collect::<Vec<_>>()
            });
            assert!(m.lufs.abs() < 0.1, "{rate}: {}", m.lufs);
            assert!(m.peak_db.abs() < 0.05, "{rate}: {}", m.peak_db);
        }
    }

    #[test]
    fn a_loud_song_is_cut_to_the_target_and_a_quiet_one_is_left() {
        let loud = measure(&sine_song(48000, amp_for(-8.0), 3.0));
        assert!((loud.lufs + 8.0).abs() < 0.1, "{}", loud.lufs);
        assert!((cut_db(loud.lufs, -16.0) + 8.0).abs() < 0.1);
        let quiet = measure(&sine_song(48000, amp_for(-20.0), 3.0));
        assert!((quiet.lufs + 20.0).abs() < 0.1, "{}", quiet.lufs);
        assert_eq!(cut_db(quiet.lufs, -16.0), 0.0);
        assert_eq!(gain(0.0), 1.0);
        assert!((gain(-8.0) - 0.398).abs() < 0.001);
    }

    #[test]
    fn silence_and_short_songs_are_left_alone() {
        let m = measure(&SongBuffer::silent(48000, 2.0));
        assert_eq!(m.lufs, -70.0);
        assert_eq!(cut_db(m.lufs, -16.0), 0.0);
        let m = measure(&sine_song(48000, 0.5, 0.2));
        assert_eq!(cut_db(m.lufs, -16.0), 0.0);
        assert_eq!(cut_db(f32::NAN, -16.0), 0.0);
    }

    #[test]
    fn targets_snap() {
        assert_eq!(snap_target(-16.0), -16.0);
        assert_eq!(snap_target(-13.0), -14.0);
        assert_eq!(snap_target(-30.0), -20.0);
    }
}
