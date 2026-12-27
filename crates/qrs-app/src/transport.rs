//! What the player plays on: the audio engine with the song loaded, or a silent clock (no engine, or the song's
//! audio couldn't be read) that runs the chart on its own. Port of the Python app's `audio` object (the engine or
//! `SilentClock`).

use std::sync::Arc;
use std::time::Instant;

use qrs_audio::Engine;
use qrs_audio::clock::{SongClock, now_ns};
use qrs_audio::decode::SongBuffer;

pub struct SilentClock {
    pub duration: f64,
    started: Option<(Instant, f64)>,
    pos: f64,
    pub volume: f32,
}

impl SilentClock {
    pub fn new(duration: f64) -> SilentClock {
        SilentClock {
            duration,
            started: None,
            pos: 0.0,
            volume: 0.8,
        }
    }

    fn now(&self) -> f64 {
        match self.started {
            Some((t0, p0)) => (p0 + t0.elapsed().as_secs_f64()).min(self.duration),
            None => self.pos,
        }
    }
}

pub enum Source {
    Engine { e: Arc<Engine>, song: Arc<SongBuffer> },
    Silent(SilentClock),
}

/// The song time the picture shows (D967). The song's own clock is stamped by each block of audio, a little early or
/// late: drawn as it comes, notes that should glide shiver. This moves on by the frame's length at the song's speed,
/// and only leans towards the clock.
#[derive(Clone, Copy, Debug)]
pub struct Shown {
    pub pos: f64,
    wall: f64,
    /// The song was running: from a standstill it starts where the clock is.
    ran: bool,
}

impl Shown {
    /// Further from the clock than this (seconds) it goes straight there: a seek, a loop going round.
    const JUMP: f64 = 0.05;
    /// How much of the distance a frame takes back, and the most, as a share of the frame's own step.
    const LEAN: f64 = 0.04;
    const MOST: f64 = 0.1;

    /// The time shown at `wall` (ns), after `last`; `c` is the song's clock at that moment.
    pub fn next(last: Option<Shown>, wall: f64, c: &SongClock) -> Shown {
        let ran = c.playing && c.rate > 0.0;
        let pos = match last {
            Some(l) if l.ran && ran => {
                let step = ((wall - l.wall) * 1e-9 * c.rate).max(0.0);
                let off = c.song_time - (l.pos + step);
                if off.abs() > Self::JUMP {
                    c.song_time
                } else {
                    let lean = (off * Self::LEAN).clamp(-Self::MOST * step, Self::MOST * step);
                    // (never past what has been given to the speakers; nor back)
                    (l.pos + step + lean).min(c.limit).max(l.pos)
                }
            }
            _ => c.song_time,
        };
        Shown { pos, wall, ran }
    }
}

pub struct Transport {
    pub source: Source,
    /// Screenshot mode only: the song held at this time, playing or paused, so nothing moves and a shot is
    /// exact (tools/parity/py_shots.py holds the Python app's song the same way). Play, pause and seek still
    /// reach the engine; only the clock the player reads stands still.
    held: Option<(f64, bool)>,
    shown: Option<Shown>,
}

impl Transport {
    pub fn new(source: Source) -> Transport {
        Transport {
            source,
            held: None,
            shown: None,
        }
    }

    /// Once a frame, before drawing: the frame shows the moment `wall` (`repaint::picture_ns`).
    pub fn show(&mut self, wall: f64) {
        let c = match (&self.source, self.held) {
            (_, Some((t, _))) => SongClock {
                song_time: t,
                ..Default::default()
            },
            (Source::Engine { e, .. }, _) => e.heard_at(wall),
            (Source::Silent(c), _) => {
                let ahead = if self.playing() {
                    (wall - now_ns() as f64) * 1e-9
                } else {
                    0.0
                };
                SongClock {
                    wall_ns: wall as u64,
                    song_time: (c.now() + ahead).clamp(0.0, c.duration),
                    rate: 1.0,
                    limit: c.duration,
                    playing: self.playing(),
                }
            }
        };
        self.shown = Some(Shown::next(self.shown, wall, &c));
    }

    /// Song seconds the picture shows: one value for the whole frame, smoothed (only for drawing: `position` is what
    /// is heard).
    pub fn shown(&self) -> f64 {
        self.shown.map_or_else(|| self.position(), |s| s.pos)
    }

    #[cfg(any(test, feature = "shots"))]
    /// Hold the song at `at` seconds (`None`: let it run again), keeping whether it's playing.
    pub fn hold(&mut self, at: Option<f64>) {
        self.shown = None;
        self.held = None;
        let playing = self.playing();
        self.held = at.map(|t| (t.clamp(0.0, self.duration()), playing));
    }

    /// Tests: a held clock moves on `wall` seconds at the song's speed while it's playing (stopping at the end).
    #[cfg(test)]
    pub fn step_held(&mut self, wall: f64) {
        self.shown = None;
        let (speed, d) = (self.speed(), self.duration());
        if let Some((t, true)) = &mut self.held {
            *t = (*t + wall * speed).min(d);
        }
    }

    pub fn engine(&self) -> Option<&Arc<Engine>> {
        match &self.source {
            Source::Engine { e, .. } => Some(e),
            Source::Silent(_) => None,
        }
    }

    pub fn song(&self) -> Option<&Arc<SongBuffer>> {
        match &self.source {
            Source::Engine { song, .. } => Some(song),
            Source::Silent(_) => None,
        }
    }

    /// Song seconds heard now (never goes backwards while playing).
    pub fn position(&self) -> f64 {
        if let Some((t, _)) = self.held {
            return t;
        }
        match &self.source {
            Source::Engine { e, .. } => e.position(),
            Source::Silent(c) => c.now(),
        }
    }

    pub fn duration(&self) -> f64 {
        match &self.source {
            Source::Engine { e, .. } => e.duration(),
            Source::Silent(c) => c.duration,
        }
    }

    pub fn playing(&self) -> bool {
        if let Some((_, playing)) = self.held {
            return playing;
        }
        match &self.source {
            Source::Engine { e, .. } => e.playing(),
            Source::Silent(c) => c.started.is_some() && c.now() < c.duration,
        }
    }

    pub fn finished(&self) -> bool {
        if let Some((t, _)) = self.held {
            return t >= self.duration() - 1e-3;
        }
        match &self.source {
            Source::Engine { e, .. } => e.finished(),
            Source::Silent(c) => c.now() >= c.duration - 1e-3,
        }
    }

    pub fn play(&mut self) {
        self.shown = None;
        if let Some(h) = &mut self.held {
            h.1 = true;
        }
        match &mut self.source {
            Source::Engine { e, .. } => e.play(None),
            Source::Silent(c) => {
                if c.started.is_none() {
                    c.started = Some((Instant::now(), c.pos));
                }
            }
        }
    }

    pub fn pause(&mut self) {
        self.shown = None;
        if let Some(h) = &mut self.held {
            h.1 = false;
        }
        match &mut self.source {
            Source::Engine { e, .. } => e.pause(),
            Source::Silent(c) => {
                c.pos = c.now();
                c.started = None;
            }
        }
    }

    pub fn toggle(&mut self) {
        if self.playing() {
            self.pause();
        } else {
            self.play();
        }
    }

    pub fn seek(&mut self, t: f64) {
        let d = self.duration();
        self.shown = None;
        if let Some(h) = &mut self.held {
            h.0 = t.clamp(0.0, d);
        }
        match &mut self.source {
            Source::Engine { e, .. } => e.seek(t),
            Source::Silent(c) => {
                let t = t.clamp(0.0, c.duration);
                c.pos = t;
                if c.started.is_some() {
                    c.started = Some((Instant::now(), t));
                }
            }
        }
    }

    pub fn volume(&self) -> f32 {
        match &self.source {
            Source::Engine { e, .. } => e.song_gain(),
            Source::Silent(c) => c.volume,
        }
    }

    pub fn set_volume(&mut self, v: f32) {
        match &mut self.source {
            Source::Engine { e, .. } => e.set_song_gain(v.clamp(0.0, 1.0)),
            Source::Silent(c) => c.volume = v.clamp(0.0, 1.0),
        }
    }

    pub fn speed(&self) -> f64 {
        match &self.source {
            Source::Engine { e, .. } => e.speed(),
            Source::Silent(_) => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(pos: f64, rate: f64) -> SongClock {
        SongClock {
            wall_ns: 0,
            song_time: pos,
            rate,
            limit: pos + 0.1,
            playing: rate > 0.0,
        }
    }

    /// D967: with the song's clock up to 4 ms early or late at each frame, the picture still moves by the refresh
    /// (within 0.2 ms), at any speed, and stays with the song.
    #[test]
    fn the_picture_moves_evenly_under_a_jittery_clock() {
        for (hz, rate) in [(60.0, 1.0), (140.0, 1.0), (144.0, 0.5), (120.0, 1.25)] {
            let refresh = 1.0 / hz;
            let mut s = None;
            for i in 0..3000u32 {
                let t = i as f64 * refresh;
                let jitter = ((i.wrapping_mul(2_654_435_761) >> 16) % 1000) as f64 / 1000.0 * 0.008 - 0.004;
                let n = Shown::next(s, t * 1e9, &clock(10.0 + (t + jitter) * rate, rate));
                if let Some(l) = s.filter(|_| i > 200) {
                    let step = (n.pos - l.pos) / rate;
                    assert!((step - refresh).abs() < 0.2e-3, "{hz} Hz at {rate}: {step}");
                    assert!((n.pos - 10.0 - t * rate).abs() < 2e-3);
                }
                s = Some(n);
            }
        }
    }

    #[test]
    fn the_picture_jumps_with_a_seek_and_stands_with_the_song() {
        let s = Shown::next(None, 0.0, &clock(10.0, 1.0));
        assert_eq!(s.pos, 10.0);
        // a loop going round, a seek the engine made
        let s = Shown::next(Some(s), 7e6, &clock(4.0, 1.0));
        assert_eq!(s.pos, 4.0);
        // paused: exactly the song's place, and from there again when it plays on
        let s = Shown::next(Some(s), 14e6, &clock(4.02, 0.0));
        assert_eq!(s.pos, 4.02);
        let s = Shown::next(Some(s), 21e6, &clock(4.01, 1.0));
        assert_eq!(s.pos, 4.01);
        // the audio stopped coming: no further than it was given, and never back
        let starved = SongClock {
            limit: 4.012,
            ..clock(4.012, 1.0)
        };
        let s = Shown::next(Some(s), 28e6, &starved);
        assert_eq!(s.pos, 4.012);
        assert_eq!(Shown::next(Some(s), 35e6, &starved).pos, 4.012);
        // the clock 30 ms behind: slower, not back
        let l = Shown::next(Some(s), 42e6, &clock(3.99, 1.0));
        assert!(l.pos > s.pos && l.pos < s.pos + 0.014);
    }

    /// The player's seeks show at once, and every reading in a frame is the same.
    #[test]
    fn a_seek_shows_at_once() {
        let mut t = Transport::new(Source::Silent(SilentClock::new(100.0)));
        t.play();
        t.show(now_ns() as f64);
        let a = t.shown();
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert_eq!(t.shown(), a);
        assert!(t.position() > a);
        t.seek(4.0);
        assert!((t.shown() - 4.0).abs() < 0.02, "{}", t.shown());
        t.seek(4.03);
        t.show(now_ns() as f64);
        assert!((t.shown() - 4.03).abs() < 0.02, "{}", t.shown());
    }
}
