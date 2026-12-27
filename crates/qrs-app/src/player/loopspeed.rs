//! The speed a loop took you to is given back when you leave it (P61 H1, D1015): one place, looked at every frame
//! (`loop_speed_step`), so every way out does it: the loop cleared, replaced or left behind by a seek, the song's end. A speed
//! you set by hand in the loop is yours and stays.

use std::time::Instant;

use super::{LOOP_LEAD_IN, PlayerView, continuous, take};

/// The loop that's set, and the speed before it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LoopSpeed {
    key: (i64, i64),
    before: f64,
    /// Its speed was set by hand: nothing to give back.
    by_hand: bool,
    /// The song is outside the loop, back at `before`: the loop's speed, for when it's in it again.
    away: Option<f64>,
}

const EPS: f64 = 1e-6;

impl LoopSpeed {
    /// The loop's speed while the song is outside it.
    pub(super) fn away(&self) -> Option<f64> {
        self.away
    }
}

impl PlayerView {
    fn loop_key_now(&self) -> Option<(i64, i64)> {
        self.range().map(|(a, b)| continuous::loop_key(a, b))
    }

    /// The loop changed, or the playhead left it or came back: the speed goes with it.
    pub(super) fn loop_speed_step(&mut self) {
        let key = self.loop_key_now();
        if self.loop_speed.map(|l| l.key) != key {
            self.loop_speed_back();
            self.loop_speed = key.map(|key| LoopSpeed {
                key,
                before: self.speed(),
                by_hand: false,
                away: None,
            });
            return;
        }
        let (Some(l), Some((a, b))) = (self.loop_speed, self.range()) else {
            return;
        };
        if l.by_hand || self.seek_drag.is_some() || self.take.as_ref().is_some_and(take::Session::going) {
            return;
        }
        let now = self.now();
        let inside = a - LOOP_LEAD_IN - 1.0 <= now && now < b;
        match l.away {
            None if !inside && (self.speed() - l.before).abs() > EPS => {
                let speed = self.speed();
                self.loop_speed_back();
                if let Some(l) = &mut self.loop_speed {
                    l.away = Some(speed);
                }
            }
            Some(speed) if inside => {
                if let Some(l) = &mut self.loop_speed {
                    l.away = None;
                }
                self.speed_goes_to(speed);
                self.say_also(format!("{}% in the loop", (speed * 100.0).round() as i64));
            }
            _ => {}
        }
    }

    /// Back to the speed before the loop (unless its speed was set by hand, or it's there already).
    pub(super) fn loop_speed_back(&mut self) {
        let Some(l) = self.loop_speed.filter(|l| !l.by_hand) else {
            return;
        };
        let in_loop = l.away.unwrap_or(self.speed());
        if (l.before - in_loop).abs() > EPS {
            self.loop_left.insert(l.key, in_loop);
        }
        if (l.before - self.speed()).abs() > EPS {
            self.speed_goes_to(l.before);
            self.say_also(format!("speed back to {}%", (l.before * 100.0).round() as i64));
        }
    }

    /// Auto's loop set again in the same session: the speed it had got to when it was left.
    pub(super) fn loop_speed_again(&mut self, key: (i64, i64)) {
        if let Some(speed) = self.loop_left.remove(&key) {
            self.speed_goes_to(speed);
            self.say_also(format!("{}% in the loop", (speed * 100.0).round() as i64));
        }
    }

    /// The speed was set by hand: in the loop it's kept from here on; outside it, it's the one to come back to.
    pub(super) fn loop_speed_by_hand(&mut self, new: f64) {
        self.loop_speed_step(); // (a loop set in this frame starts from the speed before)
        if let Some(l) = &mut self.loop_speed {
            if l.away.is_some() {
                l.before = new;
            } else {
                l.by_hand = true;
            }
        }
    }

    /// A practice speed is about to be set for the loop: what's played at now is what to come back to.
    pub(super) fn loop_speed_from_here(&mut self) {
        self.loop_speed_step();
        let speed = self.speed();
        if let Some(l) = &mut self.loop_speed
            && l.by_hand
        {
            (l.before, l.by_hand) = (speed, false);
        }
    }

    /// The speed goes to `new`, applied after a short pause (so tapping three times builds one version).
    pub(super) fn speed_goes_to(&mut self, new: f64) {
        if self.engine().is_some() {
            self.pending_speed = Some(new);
            self.speed_at = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::rules::RangeFrom;
    use super::super::scenarios::H;

    /// A song at 90%, a loop of bars 5-7 set by the card's way (slowed), settled in it.
    fn slowed() -> H {
        let mut h = H::new();
        h.settle();
        h.p.set_speed_to(0.9);
        h.settle();
        h.p.practise_loop(16.0, 24.0, RangeFrom::Marks, 0.3, 0.9);
        h.settle();
        assert!((h.speed() - 0.7).abs() < 1e-9, "{}", h.speed());
        h
    }

    type Exit = (&'static str, fn(&mut H));

    /// Every way out of a slowed loop.
    const EXITS: &[Exit] = &[
        ("backslash", |h| h.key(eframe::egui::Key::Backslash)),
        ("the chip's x", |h| h.act("clear_loop")),
        ("Esc on a selection's loop", |h| {
            h.p.tab.sel = h.range();
            h.p.range_from = Some(RangeFrom::Selection);
            h.key(eframe::egui::Key::Escape);
            assert!(h.range().is_none());
        }),
        ("a new loop", |h| h.select(32.0, 40.0)),
        ("seeking out", |h| h.p.seek(50.0)),
        ("the song's end", |h| {
            let d = h.p.transport.duration();
            h.p.seek(d);
        }),
        ("the whole song", |h| h.p.whole_song()),
        ("another section", |h| h.act("loop_section")),
    ];

    #[test]
    fn every_way_out_of_a_slowed_loop_gives_the_speed_back() {
        for (name, exit) in EXITS {
            let mut h = slowed();
            exit(&mut h);
            h.settle();
            assert!((h.speed() - 0.9).abs() < 1e-9, "{name}: {}", h.speed());
        }
    }

    #[test]
    fn a_speed_set_by_hand_in_the_loop_stays_yours() {
        for (name, exit) in EXITS {
            let mut h = slowed();
            h.act("faster");
            h.settle();
            let mine = h.speed();
            assert!((mine - 0.7).abs() > 1e-6);
            exit(&mut h);
            h.settle();
            assert!(
                (h.speed() - mine).abs() < 1e-9,
                "{name}: {} from {mine}",
                h.speed()
            );
        }
    }

    #[test]
    fn the_results_cards_loop_gives_it_back_too_and_says_so() {
        let mut h = H::new();
        h.settle();
        h.played_to(100.0, (20.0, 44.0));
        let d = h.p.transport.duration();
        h.p.transport.seek(d);
        h.p.transport.pause();
        h.p.countdown_until = None;
        h.tick(0.1);
        h.act("sum_worst");
        h.settle();
        assert!(h.speed() < 1.0);
        h.act("clear_loop");
        h.tick(0.1);
        assert!(h.toast().contains("speed back to 100%"), "{}", h.toast());
        h.settle();
        assert_eq!(h.speed(), 1.0);
    }

    /// Auto on: the loop cleared, then set again, carries on at the speed it had got to.
    #[test]
    fn autos_loop_set_again_is_at_its_speed_again() {
        let mut h = slowed();
        h.p.practice.ladder_on = true;
        for _ in 0..2 {
            h.act("clear_loop");
            h.settle();
            assert!((h.speed() - 0.9).abs() < 1e-9, "{}", h.speed());
            h.select(16.0, 24.0);
            h.settle();
            assert!((h.speed() - 0.7).abs() < 1e-9, "{}", h.speed());
        }
    }

    #[test]
    fn back_in_the_loop_its_speed_is_back() {
        let mut h = slowed();
        h.p.seek(50.0);
        h.settle();
        assert!((h.speed() - 0.9).abs() < 1e-9);
        h.p.seek(17.0);
        h.settle();
        assert!((h.speed() - 0.7).abs() < 1e-9, "{}", h.speed());
        h.act("clear_loop");
        h.settle();
        assert!((h.speed() - 0.9).abs() < 1e-9);
    }
}
