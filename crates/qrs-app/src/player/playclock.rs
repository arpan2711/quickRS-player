//! The time a song plays, for `practice.jsonl` (P54.39c, round-3 long-term review #7, D598): counted while the song
//! plays, written as a line when a whole run ends (with its accuracy) and when the song is closed (the time since).

use std::time::Instant;

use qrs_library::practicelog::{self, Entry};

#[derive(Default)]
pub struct PlayClock {
    secs: f64,
    last: Option<Instant>,
}

impl PlayClock {
    /// Every frame: the time since the last frame counts while the song plays (a stall counts at most a second).
    pub fn tick(&mut self, playing: bool) {
        self.tick_at(playing, Instant::now());
    }

    fn tick_at(&mut self, playing: bool, now: Instant) {
        if playing {
            if let Some(l) = self.last {
                self.secs += now.saturating_duration_since(l).as_secs_f64().min(1.0);
            }
            self.last = Some(now);
        } else {
            self.last = None;
        }
    }

    /// The seconds counted since the last take.
    pub fn take(&mut self) -> f64 {
        std::mem::take(&mut self.secs)
    }
}

/// Write a line to `<data>/practice.jsonl` (one small append, here: at exit a thread could be cut off).
pub fn log(
    root: &std::path::Path,
    sid: &str,
    part: &str,
    secs: f64,
    speed: f64,
    level: f64,
    acc: Option<f64>,
) {
    let e = Entry {
        day: chrono::Local::now().format("%Y-%m-%d").to_string(),
        at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64()),
        sid: sid.to_string(),
        part: part.to_string(),
        secs,
        speed: (speed * 100.0).round().max(0.0) as u32,
        level: (level * 100.0).round().max(0.0) as u32,
        acc,
        whole: acc.is_some(),
    };
    if let Err(err) = practicelog::append(&practicelog::path(root), &e) {
        crate::applog::write(&format!("practice.jsonl: couldn't add a line: {err}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn only_playing_time_counts_and_stalls_are_capped() {
        let t0 = Instant::now();
        let mut c = PlayClock::default();
        c.tick_at(true, t0);
        c.tick_at(true, t0 + Duration::from_millis(500));
        c.tick_at(false, t0 + Duration::from_secs(10)); // paused: not counted
        c.tick_at(true, t0 + Duration::from_secs(20));
        c.tick_at(true, t0 + Duration::from_secs(25)); // a 5 s stall counts 1 s
        assert!((c.take() - 1.5).abs() < 1e-9);
        assert_eq!(c.take(), 0.0);
    }
}
