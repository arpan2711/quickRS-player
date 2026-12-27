//! Compare (PLAN.md P63.8): the rig as you have it now against the rig as it was put on (`Bench::base`), at one
//! loudness. New code (no Python source). There is always another side; a tap flips it, and while a loop runs "Back and
//! forth" flips it by itself every 4 s, on a note of the loop. Any edit or another rig ends it on your side, whoever
//! made the change: the board on the page isn't the one that was measured. Nothing is saved, and nothing of the rig is
//! touched: the other side is a board heard in its place (`Rack::board.audition`).
//!
//! The page: `tap` for the key, `back_and_forth` for the menu's, and every frame `watch`, `tick`, then `put`.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use eframe::egui;
use qrs_audio::board::Board;

use super::bench::{self, Bench};
use super::riff::State as Loop;
use super::{level_matched, on_captures, rigs};
use crate::player::board::Rack;
use crate::state::AppState;

pub const LABEL: &str = "Compare";
pub const BACK_AND_FORTH: &str = "Back and forth";
/// Each side is heard this long at least, and then until the loop's next note, but no longer than that again and half.
const EACH: Duration = Duration::from_secs(4);
const AT_MOST: Duration = Duration::from_secs(6);
/// A note this close (s) is the one to flip on: the new sound takes about that long to come in.
const NOTE_NEAR: f32 = 0.05;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    /// The rig as it is now.
    #[default]
    Mine,
    /// The rig as it was put on.
    AsPutOn,
}

/// The two boards compared: what was measured, and the other side brought to the loudness of the player's.
struct Pair {
    now: Board,
    base: Board,
    other: Board,
}

struct Waiting {
    rx: Receiver<Board>,
    now: Board,
    base: Board,
}

#[derive(Default)]
pub struct Compare {
    side: Side,
    pair: Option<Pair>,
    /// Its loudness is being measured (captures take a third of a second).
    waiting: Option<Waiting>,
    /// Going back and forth, since the last flip.
    auto: Option<Instant>,
    /// The other side is in the rack.
    placed: bool,
}

impl Compare {
    #[cfg(test)]
    pub fn side(&self) -> Side {
        self.side
    }

    /// It's being used: the page shows which side is heard (`words`).
    pub fn on(&self) -> bool {
        self.pair.is_some() || self.waiting.is_some()
    }

    pub fn going(&self) -> bool {
        self.auto.is_some()
    }

    /// What sounds instead of the player's rig (None: that sounds). The page draws this one too, while it does.
    pub fn heard(&self) -> Option<&Board> {
        match self.side {
            Side::AsPutOn => self.pair.as_ref().map(|p| &p.other),
            Side::Mine => None,
        }
    }

    /// What the page says of what's heard ("" when it isn't comparing).
    pub fn words(&self, bench: &Bench) -> String {
        if self.waiting.is_some() {
            return "Matching the loudness\u{2026}".into();
        }
        match (self.side, &self.pair) {
            (_, None) => String::new(),
            (Side::Mine, _) => format!("Hearing {} as you have it now", bench.name),
            (Side::AsPutOn, _) => format!("Hearing {} as you put it on, just as loud", bench.name),
        }
    }

    /// The key: the other side. What to say when there's nothing to hear.
    pub fn tap(&mut self, now: &Board, bench: &Bench, bass: bool, ctx: &egui::Context) -> Option<String> {
        self.watch(now, bench);
        if self.auto.take().is_some() && self.waiting.is_none() {
            // (the hand takes over: the side that sounds stays)
            return Some("Back and forth off".into());
        }
        if self.waiting.is_some() {
            self.end();
            return None;
        }
        self.flip(now, bench, bass, ctx)
    }

    /// "Back and forth", on or off. It needs a loop (`riff`: `Looper::state`): without one there's nothing to hear it on.
    pub fn back_and_forth(
        &mut self,
        now: &Board,
        bench: &Bench,
        bass: bool,
        riff: Loop,
        ctx: &egui::Context,
    ) -> Option<String> {
        self.watch(now, bench);
        if self.auto.is_some() {
            self.end();
            return Some("Back and forth off".into());
        }
        if riff == Loop::Off || riff == Loop::Getting {
            return Some("Back and forth needs a loop: play something, then press L".into());
        }
        if self.waiting.is_none()
            && let Some(why) = self.flip(now, bench, bass, ctx)
        {
            return Some(why);
        }
        self.auto = Some(Instant::now());
        None
    }

    fn flip(&mut self, now: &Board, bench: &Bench, bass: bool, ctx: &egui::Context) -> Option<String> {
        if self.pair.is_some() {
            self.side = match self.side {
                Side::Mine => Side::AsPutOn,
                Side::AsPutOn => Side::Mine,
            };
            return None;
        }
        if !bench.changed(now) {
            return Some(format!(
                "{} is just as you put it on: change something, then compare",
                bench.name
            ));
        }
        if rigs::same_but_level(now, &bench.base) {
            return Some("Only the level is different, and Compare plays both just as loud".into());
        }
        let (mine, other) = (now.clone(), bench::put_back(bench));
        if !on_captures(&mine) && !on_captures(&other) {
            let other = level_matched(&mine, other, bass);
            self.found(mine, bench.base.clone(), other);
            return None;
        }
        // (a capture is rendered to be measured: not on the page's time)
        let (tx, rx) = channel();
        let wake = ctx.clone();
        let started = std::thread::Builder::new()
            .name("qrs-compare-level".into())
            .spawn(move || {
                let _ = tx.send(level_matched(&mine, other, bass));
                wake.request_repaint();
            });
        if started.is_err() {
            return Some("Couldn't compare: try again".into());
        }
        self.waiting = Some(Waiting {
            rx,
            now: now.clone(),
            base: bench.base.clone(),
        });
        None
    }

    fn found(&mut self, now: Board, base: Board, other: Board) {
        self.pair = Some(Pair { now, base, other });
        self.side = Side::AsPutOn;
    }

    /// Every frame, before the page is drawn, and before any key: a compare whose rig was changed or left is over, on the
    /// player's side. True when that ended one.
    pub fn watch(&mut self, now: &Board, bench: &Bench) -> bool {
        let of = match (&self.pair, &self.waiting) {
            (Some(p), _) => Some((&p.now, &p.base)),
            (_, Some(w)) => Some((&w.now, &w.base)),
            _ => None,
        };
        // (a board read again from the disk is the same rig with other uids)
        let differ = |a: &Board, b: &Board| a != b && !rigs::same_sound(a, b);
        let over = of.is_some_and(|(n, b)| differ(n, now) || differ(b, &bench.base));
        if over {
            self.end();
        }
        over
    }

    /// Over, on the player's side (leaving the room; `watch` does it for an edit).
    pub fn end(&mut self) {
        *self = Compare {
            placed: self.placed,
            ..Default::default()
        };
    }

    /// Every frame after `watch`, at `t`: a loudness that was waited for, and the next flip of "Back and forth". `riff` and
    /// `note_in` are the loop's (`Looper::state`, `next_note_in`): it goes on only while that sounds, and ends with it.
    /// True when what's heard changed.
    pub fn tick(&mut self, t: Instant, riff: Loop, note_in: Option<f32>) -> bool {
        if let Some(w) = &self.waiting {
            match w.rx.try_recv() {
                Ok(other) => {
                    if let Some(w) = self.waiting.take() {
                        self.found(w.now, w.base, other);
                    }
                    self.auto = self.auto.map(|_| t);
                    return true;
                }
                Err(TryRecvError::Disconnected) => self.end(),
                Err(TryRecvError::Empty) => {}
            }
            return false;
        }
        let Some(since) = self.auto else { return false };
        match riff {
            Loop::On => {}
            Loop::Off => {
                self.end();
                return true;
            }
            // (the player plays, or it can't be heard: this side stays, and gets its whole time after)
            _ => {
                self.auto = Some(t);
                return false;
            }
        }
        let been = t.saturating_duration_since(since);
        let on_note = note_in.is_none_or(|s| s <= NOTE_NEAR);
        if been < EACH || (!on_note && been < AT_MOST) {
            return false;
        }
        self.side = match self.side {
            Side::Mine => Side::AsPutOn,
            Side::AsPutOn => Side::Mine,
        };
        self.auto = Some(t);
        true
    }

    /// What's heard, sent to the engine (nothing is when it's the same). Every frame, last.
    pub fn put(&mut self, rack: &mut Rack, st: &AppState) {
        let heard = self.heard().cloned();
        if heard.is_some() || self.placed {
            self.placed = heard.is_some();
            rack.board.audition = heard;
            rack.board_send(st);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room::bench::Picked;
    use qrs_audio::board::{Block, level};

    fn crunch() -> Bench {
        Picked::ready("Crunch").unwrap().bench
    }

    /// `b` with a pedal in front: louder and dirtier.
    fn driven(b: &Bench) -> Board {
        let mut now = b.base.clone();
        now.blocks.insert(0, Block::of("green").unwrap());
        now.level_db += 5.0;
        now
    }

    fn loud(b: &Board) -> f32 {
        level::board_lufs(b, false) + b.level_db
    }

    fn ctx() -> egui::Context {
        egui::Context::default()
    }

    #[test]
    fn the_other_side_is_the_rig_as_it_was_put_on_just_as_loud() {
        let b = crunch();
        let now = driven(&b);
        assert!((loud(&now) - loud(&b.base)).abs() > 2.0);
        let mut c = Compare::default();
        assert_eq!(c.tap(&now, &b, false, &ctx()), None);
        let other = c.heard().expect("the other side").clone();
        assert!(rigs::same_but_level(&other, &b.base));
        assert!((loud(&other) - loud(&now)).abs() < 0.5);
        assert_eq!(c.words(&b), "Hearing Crunch as you put it on, just as loud");
        // and back, and again, without measuring
        c.tap(&now, &b, false, &ctx());
        assert_eq!((c.side(), c.heard()), (Side::Mine, None));
        assert_eq!(c.words(&b), "Hearing Crunch as you have it now");
        c.tap(&now, &b, false, &ctx());
        assert_eq!(c.heard(), Some(&other));
    }

    /// A rig built from nothing has another side too: the guitar with nothing on it.
    #[test]
    fn every_rig_has_another_side_once_it_is_changed() {
        let b = Picked::empty().bench;
        let mut now = b.base.clone();
        let mut c = Compare::default();
        let said = c.tap(&now, &b, false, &ctx()).unwrap();
        assert_eq!(
            said,
            "New rig is just as you put it on: change something, then compare"
        );
        assert!(!c.on());
        now.blocks.push(Block::of("amp_crunch").unwrap());
        assert_eq!(c.tap(&now, &b, false, &ctx()), None);
        assert!(c.heard().unwrap().blocks.is_empty());
        // louder and nothing else: there would be nothing to hear
        let b = crunch();
        let mut now = b.base.clone();
        now.level_db += 3.0;
        let said = Compare::default().tap(&now, &b, false, &ctx()).unwrap();
        assert!(said.starts_with("Only the level is different"));
    }

    #[test]
    fn an_edit_or_another_rig_ends_it_on_the_players_side() {
        let b = crunch();
        let mut now = driven(&b);
        let mut c = Compare::default();
        c.tap(&now, &b, false, &ctx());
        assert!(!c.watch(&now, &b) && !c.watch(&now.renewed(), &b), "the same rig");
        now.blocks[0].on = false;
        assert!(c.watch(&now, &b));
        assert_eq!((c.on(), c.heard(), c.side()), (false, None, Side::Mine));
        // the same board on another bench (saved, say)
        c.tap(&now, &b, false, &ctx());
        let clean = Picked::ready("Clean").unwrap().bench;
        assert!(c.watch(&now, &clean) && !c.on());
        assert!(!c.watch(&now, &clean), "once");
    }

    #[test]
    fn back_and_forth_flips_every_four_seconds_while_the_loop_sounds() {
        let b = crunch();
        let now = driven(&b);
        let mut c = Compare::default();
        for no in [Loop::Off, Loop::Getting] {
            let said = c.back_and_forth(&now, &b, false, no, &ctx()).unwrap();
            assert!(said.starts_with("Back and forth needs a loop"));
        }
        assert_eq!(c.back_and_forth(&now, &b, false, Loop::On, &ctx()), None);
        assert!(c.going());
        assert_eq!(c.side(), Side::AsPutOn);
        let t0 = Instant::now();
        let at = |s: f32| t0 + Duration::from_secs_f32(s);
        // not before its time, and then on a note
        assert!(!c.tick(at(3.9), Loop::On, Some(0.01)));
        assert!(!c.tick(at(4.2), Loop::On, Some(0.4)));
        assert!(c.tick(at(4.6), Loop::On, Some(0.03)));
        assert_eq!(c.side(), Side::Mine);
        // a chord that rings on: not for ever
        assert!(!c.tick(at(10.0), Loop::On, Some(2.0)));
        assert!(c.tick(at(10.7), Loop::On, Some(1.3)));
        assert_eq!(c.side(), Side::AsPutOn);
        // the player plays: this side stays, and its time starts over
        assert!(!c.tick(at(16.0), Loop::Aside, None));
        assert!(!c.tick(at(18.0), Loop::On, Some(0.0)));
        assert!(c.tick(at(20.1), Loop::On, Some(0.0)));
        // the loop ends, and so does this
        c.tick(at(25.0), Loop::On, Some(0.0));
        assert_eq!(c.side(), Side::AsPutOn);
        assert!(c.tick(at(25.1), Loop::Off, None));
        assert_eq!((c.going(), c.on(), c.side()), (false, false, Side::Mine));
    }

    #[test]
    fn the_key_stops_back_and_forth_on_the_side_that_sounds() {
        let b = crunch();
        let mut now = driven(&b);
        let mut c = Compare::default();
        c.back_and_forth(&now, &b, false, Loop::On, &ctx());
        assert_eq!(
            c.tap(&now, &b, false, &ctx()).as_deref(),
            Some("Back and forth off")
        );
        assert_eq!((c.going(), c.side()), (false, Side::AsPutOn));
        // an edit stops it too
        c.back_and_forth(&now, &b, false, Loop::On, &ctx());
        now.level_db -= 1.0;
        assert!(c.watch(&now, &b) && !c.going());
    }

    /// The loudness of a capture comes from a thread: nothing changes until it's there, and a change meanwhile ends it.
    #[test]
    fn a_loudness_that_is_waited_for_changes_nothing_until_it_comes() {
        let b = crunch();
        let now = driven(&b);
        let waiting = || {
            let (tx, rx) = channel();
            let c = Compare {
                waiting: Some(Waiting {
                    rx,
                    now: now.clone(),
                    base: b.base.clone(),
                }),
                ..Default::default()
            };
            (tx, c)
        };
        let (tx, mut c) = waiting();
        assert!(c.on() && c.heard().is_none());
        assert_eq!(c.words(&b), "Matching the loudness\u{2026}");
        assert!(!c.tick(Instant::now(), Loop::Off, None));
        tx.send(b.base.clone()).unwrap();
        assert!(c.tick(Instant::now(), Loop::Off, None));
        assert_eq!(c.side(), Side::AsPutOn);
        // pressed again meanwhile, or edited: not after all
        let (_tx, mut c) = waiting();
        assert_eq!(c.tap(&now, &b, false, &ctx()), None);
        assert!(!c.on());
        let (_tx, mut c) = waiting();
        assert!(c.watch(&b.base, &b) && !c.on());
    }

    /// For someone who has captures: the same compare, its loudness measured off the page.
    #[test]
    fn a_rig_with_a_capture_on_it_is_compared_just_as_loud() {
        let tiny = r#"{"version": "0.5.4", "architecture": "WaveNet", "sample_rate": 48000,
            "config": {"layers": [{"input_size": 1, "condition_size": 1, "channels": 1, "head_size": 1,
                "kernel_size": 1, "dilations": [1], "activation": "Tanh", "gated": false, "head_bias": false}],
                "head": null, "head_scale": 1.0},
            "weights": [1.0, 2.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0]}"#;
        qrs_audio::board::nam::register_nam(630_801, tiny).unwrap();
        let b = crunch();
        let mut now = driven(&b);
        let mut pedal = Block::of("pedal_nam").unwrap();
        pedal.asset = 630_801;
        now.blocks[0] = pedal;
        let mut c = Compare::default();
        assert_eq!(c.tap(&now, &b, false, &ctx()), None);
        assert!(c.on() && c.heard().is_none(), "not on this thread");
        super::super::riff::tests::until("measured", || c.tick(Instant::now(), Loop::Off, None));
        assert!((loud(c.heard().unwrap()) - loud(&now)).abs() < 0.5);
    }

    /// It's heard in the rig's place, and leaves nothing behind: not in the config, the user data or the rig.
    #[test]
    fn nothing_is_saved_by_comparing() {
        let dir = super::super::riff::tests::folder("compare");
        let mut st = AppState::for_test(&ctx(), dir.clone(), Default::default());
        let b = crunch();
        let now = driven(&b);
        crate::pedalboard::set_my_board(&mut st.config, &now);
        let before = (st.config.doc.clone(), st.userdata.version);
        let mut rack = Rack::new(None);
        let mut c = Compare::default();
        c.tap(&now, &b, false, &ctx());
        c.put(&mut rack, &st);
        let heard = rack.board.audition.as_ref();
        assert!(heard.is_some() && heard == c.heard());
        c.end();
        c.put(&mut rack, &st);
        assert!(rack.board.audition.is_none());
        assert!(rigs::same_sound(&rack.board_now(&st), &now));
        assert!(before == (st.config.doc.clone(), st.userdata.version));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
