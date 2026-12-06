//! The click on the song's beats (new in quickRS, P54.9, D262): a metronome that follows the chart's own beat grid
//! (its tempo changes too) at whatever speed the song plays, mixed on the output thread beside the song.
//!
//! The app hands over the beats (song seconds, each marked when it starts a bar) with the two click sounds made off
//! the audio thread (`SongClick::new`). Each block the output says which stretch of song time it played; every beat
//! in it starts a voice on the frame it falls on (a beat at song time `t` is heard where the song's own `t` is, at any
//! speed, since the song and the click leave in the same block). Voices are a fixed pool; a click is 40 ms. The click
//! isn't under the song's volume, so turning the song down leaves the click (click only). No allocation, no locks.

use std::sync::Arc;

use super::{Trash, discard};

/// Voices sounding at once (a click lasts 40 ms: four is more than any tempo needs).
const VOICES: usize = 4;
/// A click's length (seconds).
const LEN: f64 = 0.04;

/// The beats and their sounds, made off the audio thread.
pub struct SongClick {
    pub rate: u32,
    /// (song seconds, starts a bar), in time order.
    pub beats: Vec<(f64, bool)>,
    /// A beat, and a bar's first beat (higher and louder).
    pub tick: Vec<f32>,
    pub accent: Vec<f32>,
}

/// A short blip (a cosine, so its first sample isn't silent) with a 1 ms rise and an exponential fall.
fn blip(rate: u32, freq: f64, level: f32) -> Vec<f32> {
    let n = (LEN * rate as f64) as usize;
    let rise = (0.001 * rate as f64).max(1.0);
    (0..n)
        .map(|i| {
            let t = i as f64 / rate as f64;
            let env = ((i + 1) as f64 / rise).min(1.0) * (-t / 0.008).exp();
            (level as f64 * env * (std::f64::consts::TAU * freq * t).cos()) as f32
        })
        .collect()
}

impl SongClick {
    pub fn new(rate: u32, mut beats: Vec<(f64, bool)>) -> SongClick {
        beats.sort_by(|a, b| a.0.total_cmp(&b.0));
        SongClick {
            rate,
            beats,
            tick: blip(rate, 1500.0, 0.32),
            accent: blip(rate, 2000.0, 0.45),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Voice {
    live: bool,
    accent: bool,
    /// Samples of its sound already played.
    pos: usize,
}

/// The output side's click: the beats in use and the voices sounding.
#[derive(Default)]
pub struct ClickPlayer {
    click: Option<Arc<SongClick>>,
    voices: [Voice; VOICES],
    /// The voice the next beat takes when none is free (the oldest).
    next: usize,
}

impl ClickPlayer {
    /// New beats (None: no click); the old ones leave through the trash. A click sounding finishes.
    pub fn set(&mut self, c: Option<Arc<SongClick>>, trash: &mut rtrb::Producer<Trash>) {
        if let Some(old) = std::mem::replace(&mut self.click, c) {
            discard(trash, Trash::SongClick(old));
        }
        // (the sounds may be another rate's: start clean)
        self.voices = [Voice::default(); VOICES];
    }

    /// Mix the clicks into `mix` (stereo, `frames` frames). The song played song time `t0` onwards over the first
    /// `played` frames of the block, at `per_frame` song seconds a frame (speed / rate); 0 frames: it didn't move.
    pub fn mix(&mut self, mix: &mut [f32], frames: usize, t0: f64, per_frame: f64, played: usize) {
        let Some(c) = self.click.as_ref() else { return };
        let frames = frames.min(mix.len() / 2);
        // the voices already sounding go on from the block's start
        for v in self.voices.iter_mut().filter(|v| v.live) {
            let snd = if v.accent { &c.accent } else { &c.tick };
            v.live = add(mix, snd, v.pos, 0, frames);
            v.pos += frames;
        }
        if played == 0 || per_frame <= 0.0 {
            return;
        }
        let t1 = t0 + played as f64 * per_frame;
        let first = c.beats.partition_point(|b| b.0 < t0);
        for &(bt, bar) in c.beats[first..].iter().take_while(|b| b.0 < t1) {
            let at = (((bt - t0) / per_frame).round() as usize).min(frames);
            let snd = if bar { &c.accent } else { &c.tick };
            let live = add(mix, snd, 0, at, frames);
            let k = match self.voices.iter().position(|v| !v.live) {
                Some(k) => k,
                None => {
                    let k = self.next;
                    self.next = (self.next + 1) % VOICES;
                    k
                }
            };
            self.voices[k] = Voice {
                live,
                accent: bar,
                pos: frames - at,
            };
        }
    }
}

/// Add `snd` from sample `from` into the block from frame `at` to `frames` (both channels); whether any is left.
fn add(mix: &mut [f32], snd: &[f32], from: usize, at: usize, frames: usize) -> bool {
    let n = snd.len().saturating_sub(from).min(frames.saturating_sub(at));
    for i in 0..n {
        let s = snd[from + i];
        mix[2 * (at + i)] += s;
        mix[2 * (at + i) + 1] += s;
    }
    from + n < snd.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frames of a run of blocks where a click starts (a sample rising from silence).
    fn starts(out: &[f32]) -> Vec<usize> {
        let mono: Vec<f32> = out.chunks(2).map(|f| f[0]).collect();
        (0..mono.len())
            .filter(|&i| {
                mono[i].abs() > 1e-6 && (i == 0 || mono[i - 1] == 0.0) && (i < 2 || mono[i - 2] == 0.0)
            })
            .collect()
    }

    #[test]
    fn beats_land_on_their_frames_at_any_speed_and_bars_are_accented() {
        let rate = 8000;
        let beats = vec![(0.1, true), (0.35, false), (0.6, false)];
        for speed in [1.0, 0.5] {
            let (mut trash, mut trash_rx) = rtrb::RingBuffer::<Trash>::new(4);
            let mut p = ClickPlayer::default();
            p.set(Some(Arc::new(SongClick::new(rate, beats.clone()))), &mut trash);
            let block = 64;
            let total = (1.0 / speed * rate as f64) as usize;
            let mut out = vec![0.0f32; 2 * total];
            let mut f = 0;
            while f < total {
                let n = block.min(total - f);
                let t0 = f as f64 / rate as f64 * speed;
                p.mix(&mut out[2 * f..2 * (f + n)], n, t0, speed / rate as f64, n);
                f += n;
            }
            let want: Vec<usize> = beats
                .iter()
                .map(|b| (b.0 / speed * rate as f64).round() as usize)
                .collect();
            let got = starts(&out);
            assert_eq!(got, want, "speed {speed}");
            // the bar's click is the louder one
            let peak = |at: usize| {
                out[2 * at..2 * (at + 40)]
                    .iter()
                    .fold(0.0f32, |m, v| m.max(v.abs()))
            };
            assert!(peak(want[0]) > peak(want[1]) * 1.2, "speed {speed}");
            assert!(trash_rx.pop().is_err());
        }
    }

    #[test]
    fn a_paused_song_starts_no_click_and_one_sounding_finishes() {
        let rate = 1000;
        let (mut trash, mut trash_rx) = rtrb::RingBuffer::<Trash>::new(4);
        let mut p = ClickPlayer::default();
        p.set(
            Some(Arc::new(SongClick::new(rate, vec![(0.01, false)]))),
            &mut trash,
        );
        let mut a = vec![0.0f32; 2 * 20];
        p.mix(&mut a, 20, 0.0, 0.001, 20);
        assert!(a[2 * 10] != 0.0 || a[2 * 11] != 0.0, "the click starts at 10 ms");
        // paused (nothing played): the rest of the click, then silence
        let mut b = vec![0.0f32; 2 * 100];
        p.mix(&mut b, 100, 0.02, 0.001, 0);
        assert!(b[0] != 0.0, "it finishes");
        assert!(b[2 * 60..].iter().all(|v| *v == 0.0), "and stops");
        p.set(None, &mut trash);
        assert!(matches!(trash_rx.pop(), Ok(Trash::SongClick(_))));
    }
}
