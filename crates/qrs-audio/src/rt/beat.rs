//! The beat on the output audio thread (`crate::beat`): a click or a drum loop timed by frames of the output, so a hit
//! lands on the exact sample its beat falls on: beat `b` sounds at frame `ceil(start + b * frames per beat)`. The
//! sounds are one-shot voices (a fixed pool) reading the kit's clips.
//!
//! No allocation, locks or I/O: everything new comes in through `BeatCmd`, everything let go goes to the trash.

use std::sync::Arc;

use super::{Trash, discard};
use crate::beat::{BeatKind, BeatParams, GROOVE, Inst, Kit, STEPS, STEPS_PER_BEAT, velocity};
use crate::clock::{ClockCell, SongClock};

const MAX_VOICES: usize = 16;
/// The kit's level under its volume: a full groove peaks near -6 dBFS, under the guitar.
const KIT_LEVEL: f32 = 0.5;
/// The click's under its own (0.7: what an unaccented click always was).
const CLICK_LEVEL: f32 = 0.7;

/// Commands for the beat (inside `OutCmd::Beat`).
pub enum BeatCmd {
    /// From beat 0, now.
    Start(BeatParams),
    /// No more hits (the ones sounding ring out).
    Stop,
    Kit(Arc<Kit>),
}

#[derive(Clone, Copy, Default)]
struct Voice {
    active: bool,
    inst: u8,
    /// Samples into the sound.
    pos: usize,
    /// Frame in the current block it starts at (0 once it's playing).
    start: usize,
    /// Left and right.
    gain: (f32, f32),
}

pub struct Beat {
    rate: u32,
    /// Output frames since this began (its timeline), and where beat 0 is on it.
    t: u64,
    start: u64,
    playing: Option<BeatParams>,
    /// The beat it stopped at.
    stopped_at: f64,
    kit: Option<Arc<Kit>>,
    voices: [Voice; MAX_VOICES],
}

impl Beat {
    pub fn new(rate: u32) -> Beat {
        Beat {
            rate,
            t: 0,
            start: 0,
            playing: None,
            stopped_at: 0.0,
            kit: None,
            voices: [Voice::default(); MAX_VOICES],
        }
    }

    /// Frames per beat.
    fn spb(&self, p: &BeatParams) -> f64 {
        60.0 * self.rate as f64 / p.bpm
    }

    /// The beat at frame `t` (stopped: where it stopped).
    fn beat_at(&self, t: u64) -> f64 {
        match &self.playing {
            Some(p) => (t - self.start) as f64 / self.spb(p),
            None => self.stopped_at,
        }
    }

    pub fn command(&mut self, cmd: BeatCmd, trash: &mut rtrb::Producer<Trash>) {
        match cmd {
            BeatCmd::Start(p) => {
                self.start = self.t;
                self.playing = Some(BeatParams {
                    bpm: p.bpm.clamp(20.0, 400.0),
                    ..p
                });
            }
            BeatCmd::Stop => {
                self.stopped_at = self.beat_at(self.t);
                self.playing = None;
            }
            BeatCmd::Kit(k) => {
                if let Some(old) = self.kit.replace(k) {
                    discard(trash, Trash::Kit(old));
                }
            }
        }
    }

    fn trigger(&mut self, inst: Inst, gain: f32, at: usize) {
        // a free voice, or the one furthest into its sound
        let slot = self.voices.iter().position(|v| !v.active).unwrap_or_else(|| {
            let mut best = 0;
            for (i, v) in self.voices.iter().enumerate() {
                if v.pos > self.voices[best].pos {
                    best = i;
                }
            }
            best
        });
        self.voices[slot] = Voice {
            active: true,
            inst: inst as u8,
            pos: 0,
            start: at,
            // (the hat a little to the left, as a drummer sees it)
            gain: if inst == Inst::Hat {
                (gain, gain * 0.7)
            } else {
                (gain, gain)
            },
        };
    }

    /// The hits on the steps that fall in this block.
    fn schedule(&mut self, p: BeatParams, frames: usize) {
        let spb = self.spb(&p);
        let (t0, end) = (self.t, self.t + frames as u64);
        let mut step = ((self.beat_at(t0) * STEPS_PER_BEAT as f64).floor() as i64 - 1).max(0);
        loop {
            let f = self.start + (step as f64 / STEPS_PER_BEAT as f64 * spb - 1e-6).ceil().max(0.0) as u64;
            if f >= end {
                break;
            }
            if f >= t0 {
                let at = (f - t0) as usize;
                match p.kind {
                    BeatKind::Click if step % STEPS_PER_BEAT == 0 => {
                        self.trigger(Inst::Click, CLICK_LEVEL * p.volume, at);
                    }
                    BeatKind::Click => {}
                    BeatKind::Drums => {
                        for (inst, row) in GROOVE {
                            let v = velocity(row[step as usize % STEPS]);
                            if v > 0.0 {
                                self.trigger(inst, v * KIT_LEVEL * p.volume, at);
                            }
                        }
                    }
                }
            }
            step += 1;
        }
    }

    fn render(&mut self, mix: &mut [f32], frames: usize) {
        let Some(kit) = self.kit.as_ref() else {
            self.voices = [Voice::default(); MAX_VOICES];
            return;
        };
        for v in self.voices.iter_mut().filter(|v| v.active) {
            let s = &kit.sounds[v.inst as usize];
            let (from, pos) = (v.start.min(frames), v.pos.min(s.len()));
            let n = (frames - from).min(s.len() - pos);
            for (f, x) in mix[2 * from..2 * (from + n)]
                .chunks_exact_mut(2)
                .zip(&s[pos..pos + n])
            {
                f[0] += x * v.gain.0;
                f[1] += x * v.gain.1;
            }
            v.pos = pos + n;
            v.start = 0;
            v.active = v.pos < s.len();
        }
    }

    /// One block into `mix` (stereo, 2 x frames); `wall_ns`: when its first frame is heard. `clock` tells the pages
    /// the beat heard at a wall time (its `song_time` is the beat).
    pub fn process(&mut self, mix: &mut [f32], frames: usize, wall_ns: u64, clock: &ClockCell) {
        if let Some(p) = self.playing {
            self.schedule(p, frames);
        }
        self.render(mix, frames);
        let end = self.t + frames as u64;
        clock.store(&SongClock {
            wall_ns,
            song_time: self.beat_at(self.t),
            rate: self.playing.map_or(0.0, |p| p.bpm / 60.0),
            limit: self.beat_at(end),
            playing: self.playing.is_some(),
        });
        self.t = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rig {
        beat: Beat,
        clock: ClockCell,
        trash: rtrb::Producer<Trash>,
        _trash_rx: rtrb::Consumer<Trash>,
    }

    impl Rig {
        fn new(rate: u32) -> Rig {
            let (trash, _trash_rx) = rtrb::RingBuffer::new(16);
            Rig {
                beat: Beat::new(rate),
                clock: ClockCell::default(),
                trash,
                _trash_rx,
            }
        }

        fn cmd(&mut self, c: BeatCmd) {
            self.beat.command(c, &mut self.trash);
        }

        /// The hits (frame, left) of `frames` of output in blocks of `block`.
        fn hits(&mut self, frames: usize, block: usize) -> Vec<(usize, f32)> {
            let mut out: Vec<f32> = Vec::with_capacity(frames);
            let mut mix = vec![0.0f32; block * 2];
            while out.len() < frames {
                let n = block.min(frames - out.len());
                mix.fill(0.0);
                self.beat.process(&mut mix[..2 * n], n, 0, &self.clock);
                out.extend(mix[..2 * n].chunks(2).map(|f| f[0]));
            }
            let hit = |(i, v): (usize, &f32)| (v.abs() > 1e-6).then_some((i, *v));
            out.iter().enumerate().filter_map(hit).collect()
        }
    }

    /// A kit whose chosen sounds are a single sample of 1.0 (the rest silent): each hit is one exact sample.
    fn impulse_kit(rate: u32, only: &[Inst]) -> Arc<Kit> {
        let mut k = Kit::new(rate);
        for (i, s) in k.sounds.iter_mut().enumerate() {
            *s = vec![1.0; only.iter().any(|&x| x as usize == i) as usize];
        }
        Arc::new(k)
    }

    fn params(kind: BeatKind, bpm: f64) -> BeatParams {
        BeatParams {
            kind,
            bpm,
            volume: 1.0,
        }
    }

    /// Frame of beat `b` from a start at frame 0: the first frame at or after it.
    fn frame(b: f64, bpm: f64, rate: u32) -> usize {
        (b * 60.0 * rate as f64 / bpm - 1e-6).ceil() as usize
    }

    #[test]
    fn the_click_lands_on_exact_samples() {
        let rate = 48000;
        for (bpm, block) in [(75.0, 256), (113.0, 333), (87.5, 97)] {
            let mut r = Rig::new(rate);
            r.cmd(BeatCmd::Kit(impulse_kit(rate, &[Inst::Click])));
            r.cmd(BeatCmd::Start(params(BeatKind::Click, bpm)));
            let h = r.hits(rate as usize * 6, block);
            assert!(
                h.len() >= (6.0 * bpm / 60.0) as usize,
                "{bpm}: {} clicks",
                h.len()
            );
            for (k, &(at, v)) in h.iter().enumerate() {
                assert_eq!(at, frame(k as f64, bpm, rate), "{bpm} bpm, beat {k}");
                assert!((v - CLICK_LEVEL).abs() < 1e-6, "beat {k}: {v}");
            }
            let c = r.clock.load();
            assert!(c.playing && (c.rate - bpm / 60.0).abs() < 1e-9);
            // stopped: no more of it, the beat where it was; started again: from beat 0
            r.cmd(BeatCmd::Stop);
            assert!(r.hits(rate as usize, block).is_empty());
            let c = r.clock.load();
            assert!(
                !c.playing && (c.song_time - bpm / 10.0).abs() < 1e-6,
                "{}",
                c.song_time
            );
            r.cmd(BeatCmd::Start(params(BeatKind::Click, bpm)));
            assert_eq!(r.hits(1000, block)[0].0, 0);
        }
    }

    #[test]
    fn the_groove_plays_on_its_steps() {
        let (rate, bpm) = (48000, 100.0);
        // kick on 1, 3 and the and of 3; snare on 2 and 4; hats on every eighth
        let want: [(Inst, &[f64]); 3] = [
            (Inst::Kick, &[0.0, 2.0, 2.5]),
            (Inst::Snare, &[1.0, 3.0]),
            (Inst::Hat, &[0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5]),
        ];
        for (inst, beats) in want {
            let mut r = Rig::new(rate);
            r.cmd(BeatCmd::Kit(impulse_kit(rate, &[inst])));
            r.cmd(BeatCmd::Start(params(BeatKind::Drums, bpm)));
            // two bars
            let got: Vec<usize> = r.hits(frame(8.0, bpm, rate), 256).iter().map(|h| h.0).collect();
            let want: Vec<usize> = (0..2)
                .flat_map(|bar| beats.iter().map(move |b| frame(bar as f64 * 4.0 + b, bpm, rate)))
                .collect();
            assert_eq!(got, want, "{inst:?}");
        }
    }

    #[test]
    fn nothing_allocates_or_frees_on_the_audio_thread() {
        let rate = 48000;
        let mut r = Rig::new(rate);
        // everything built first, as the engine does
        let mut cmds = vec![
            BeatCmd::Kit(Arc::new(Kit::new(rate))),
            BeatCmd::Start(params(BeatKind::Drums, 400.0)),
            BeatCmd::Start(params(BeatKind::Click, 97.0)),
            BeatCmd::Kit(Arc::new(Kit::new(rate))),
            BeatCmd::Stop,
        ];
        cmds.reverse();
        let mut mix = vec![0.0f32; 512 * 2];
        crate::alloc_count::watch();
        for block in 0..600 {
            if block % 60 == 0
                && let Some(c) = cmds.pop()
            {
                r.beat.command(c, &mut r.trash);
            }
            let n = 128 + (block * 37) % 384;
            r.beat.process(&mut mix[..2 * n], n, 0, &r.clock);
        }
        let calls = crate::alloc_count::calls();
        assert!(cmds.is_empty());
        assert_eq!(calls, 0, "{calls} allocator calls on the audio thread");
    }
}
