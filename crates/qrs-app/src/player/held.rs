//! The song waiting while the amp room is over it (PLAN.md P63.7): its sound fades out and it's held at the bar it was
//! in; back in it, it starts at that bar after one bar's count-in, if it was playing. New code (no Python source).
//!
//! Going back to the bar's start is no seek of the player's: the notes already played there keep what they were judged,
//! so the score and the streak are as they were left, and a note isn't counted twice.

use std::time::{Duration, Instant};

use super::PlayerView;
use super::tab::TabView;

/// How long the song takes to fade out. (The frames set where the engine's own ramp goes: no step is heard.)
pub(super) const FADE: Duration = Duration::from_millis(250);
/// Its own volume again this long after it stopped, so that the last block isn't heard at it.
const RESTORE: Duration = Duration::from_millis(80);
/// A count-in of one bar is between these (seconds): a longer bar counts half its beats, a shorter one two bars.
const LONGEST: f64 = 6.0;
const SHORTEST: f64 = 1.5;

/// A song that waits.
#[derive(Clone, Copy, Debug)]
pub(super) struct Held {
    /// It was playing, or counting in.
    playing: bool,
    /// Where it plays on from (song seconds): the start of its bar.
    from: f64,
    /// The bar's number (None: before the first).
    bar: Option<i32>,
    /// It's fading: since when, from what volume.
    fading: Option<(Instant, f32)>,
}

/// A count-in by the song's own beats: how long one lasts and how many there are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BarCount {
    pub beat: f64,
    pub beats: u32,
}

impl BarCount {
    /// One bar of `beats` beats that lasts `secs`, as it's heard at `speed`.
    pub fn of(secs: f64, beats: u32, speed: f64) -> BarCount {
        let beats = beats.max(1);
        let beat = (secs / f64::from(beats) / speed.max(0.05)).clamp(0.1, 3.0);
        let mut n = beats;
        while n > 2 && f64::from(n) * beat > LONGEST {
            n = n.div_ceil(2);
        }
        while f64::from(n) * beat < SHORTEST {
            n += beats;
        }
        BarCount { beat, beats: n }
    }

    pub fn secs(&self) -> f64 {
        self.beat * f64::from(self.beats)
    }

    /// The number shown with `left` seconds to go.
    pub fn number(&self, left: f64) -> u32 {
        ((left / self.beat).ceil() as u32).clamp(1, self.beats)
    }
}

impl PlayerView {
    /// The song waits for the room. Its bar, for the room to say.
    pub fn hold_at_bar(&mut self) -> Option<i32> {
        if let Some(h) = &self.held {
            return h.bar;
        }
        let playing = self.transport.playing() || self.countdown_until.is_some() || self.waiting.is_some();
        let sounding = self.transport.playing();
        let at = self.transport.position();
        let (from, bar) = self.bar_at(at);
        self.stop_synth();
        // (what `hold` stops, but the song itself, which fades)
        let volume = self.transport.volume();
        self.let_go();
        self.count_bar = None;
        self.held = Some(Held {
            playing,
            // (paused it stays exactly where it is)
            from: if playing { from } else { at },
            bar,
            fading: sounding.then(|| (Instant::now(), volume)),
        });
        bar
    }

    /// The start of the bar at song time `at`, and its number. Never before the range that's practised.
    fn bar_at(&self, at: f64) -> (f64, Option<i32>) {
        let t = at - self.offset;
        let bars = TabView::measures_of(&self.chart);
        let Some(m) = bars.iter().rev().find(|m| m.start <= t + 1e-3) else {
            return (at, None);
        };
        let start = match self.range() {
            Some((a, b)) if a <= t && t < b => m.start.max(a),
            _ => m.start,
        };
        (
            (start + self.offset).clamp(0.0, at.max(0.0)),
            (m.number > 0).then_some(m.number),
        )
    }

    /// The fade goes on by a frame (whoever draws: the player isn't while the room is up). True: it isn't over.
    pub fn held_tick(&mut self) -> bool {
        let Some((since, volume)) = self.held.as_ref().and_then(|h| h.fading) else {
            return false;
        };
        let el = since.elapsed();
        if el < FADE {
            let x = el.as_secs_f32() / FADE.as_secs_f32();
            self.transport.set_volume(volume * (1.0 - x) * (1.0 - x));
            return true;
        }
        if self.transport.playing() {
            self.transport.set_volume(0.0);
            self.transport.pause();
            return true;
        }
        if el < FADE + RESTORE {
            return true;
        }
        self.fade_over();
        false
    }

    /// The fade ends now, wherever it is: the song stands still, at its own volume from here on.
    fn fade_over(&mut self) {
        if let Some((_, volume)) = self.held.as_mut().and_then(|h| h.fading.take()) {
            if self.transport.playing() {
                self.transport.pause();
            }
            self.transport.set_volume(volume);
        }
    }

    /// The song isn't waiting any more, and doesn't go on (it's closed).
    pub fn held_drop(&mut self) {
        self.fade_over();
        self.held = None;
    }

    /// Back in the song: at the start of its bar and, if it was playing, a bar's count-in that starts `after` from now;
    /// else as it was left. The bar.
    pub fn back_at_bar(&mut self, after: Duration) -> Option<i32> {
        self.fade_over();
        let h = self.held.take()?;
        if let Some(e) = self.engine() {
            let _ = e.take_onsets(); // (what was played in the room isn't the song's)
        }
        if !h.playing {
            return h.bar;
        }
        self.transport.seek(h.from);
        let t = h.from - self.offset;
        self.sec_jump = None;
        self.loop_prev = None;
        self.tab.follow = true;
        self.ears.moved(t);
        if !self.countdown_on {
            self.transport.play();
            return h.bar;
        }
        let bars = TabView::measures_of(&self.chart);
        let m = bars.iter().rev().find(|m| m.start <= t + 1e-3).or(bars.first());
        let count = m.map_or(BarCount::of(2.0, 4, self.speed()), |m| {
            BarCount::of(m.end - m.start, m.beats as u32, self.speed())
        });
        self.count_bar = Some(count);
        self.countdown_until = Some(Instant::now() + after + Duration::from_secs_f64(count.secs()));
        h.bar
    }
}
