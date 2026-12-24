//! Dynamic difficulty, phrase by phrase (new in quickRS, P54.28, D460-D463; RS's Dynamic Difficulty is the model,
//! its rules were never published, so these are ours: see `../quickRS-reviews-2026-12-05/round2/
//! dynamic-difficulty-design.md`).
//!
//! A chart's phrases come in groups that level together (`qrs_formats::Ladder`: the iterations of one phrase and
//! the phrases RS links). Each group has one level, 0 to the top level of its hardest phrase; a phrase shows
//! `min(level, its own top)`. `Dd` holds the levels and decides, after each phrase iteration played through, whether
//! its group steps:
//!
//! - a pass at `CLEAN` or better: up one step (`up_step`: a fifth of the ladder); two steps when every note was hit
//!   on time and there were `PERFECT_NOTES` or more; a phrase with nothing to play at its level also steps up;
//! - `ROUGH_NEED` passes in a row under `ROUGH`: down one small step (`down_step`: a tenth of the ladder), and the
//!   next step up then needs `GUARD_NEED` clean passes in a row (so a level doesn't swing);
//! - between the two it stays: that is where the player is learning.
//!
//! RS's links with a level break (`LadderPhrase::link`, round-3 E5, D620) join no groups; instead, when a pass or the
//! hand moves a group, the other groups of the link follow it up to the break: a rise pulls them up to
//! `min(new level, break)`, a fall under the break brings them down to it. Above the break each goes its own way.
//! (A group RS links throughout takes the top of its hardest phrase; each phrase shows its group's level inside its
//! own ladder, D620.)
//!
//! A locked group is left alone by the passes; the hand can always move it. With `auto` off nothing moves by itself.
//! A group is mastered when it's at its top and the last pass there was clean. Everything is deterministic: no
//! clock, no randomness.

use qrs_formats::Ladder;

/// A pass this accurate is clean.
pub const CLEAN: f64 = 0.9;
/// A pass under this is rough.
pub const ROUGH: f64 = 0.6;
/// Rough passes in a row before a step down.
pub const ROUGH_NEED: u32 = 2;
/// Clean passes in a row for a step up after a step down.
pub const GUARD_NEED: u32 = 2;
/// A perfect pass counts double from this many notes (a one-note phrase hit proves little).
pub const PERFECT_NOTES: u32 = 4;

/// One phrase iteration played through: its notes hit on time, hit late or early, and all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pass {
    pub hit: u32,
    pub off: u32,
    pub total: u32,
}

impl Pass {
    /// Hits, and half for late or early, over the notes (1.0 with nothing to play).
    pub fn accuracy(&self) -> f64 {
        if self.total == 0 {
            1.0
        } else {
            (self.hit as f64 + 0.5 * self.off as f64) / self.total as f64
        }
    }

    fn perfect(&self) -> bool {
        self.total >= PERFECT_NOTES && self.hit == self.total
    }
}

/// What a pass or a key did to a group: levels moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Up(i32),
    Down(i32),
    Stay,
}

impl Step {
    pub fn moved(&self) -> bool {
        !matches!(self, Step::Stay)
    }
}

/// A group of phrases that level together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub level: i32,
    /// The top level of its hardest phrase; 0 = nothing to pick (not in play).
    pub top: i32,
    /// Clean passes in a row toward the next step up.
    pub clean: u32,
    /// Rough passes in a row toward a step down.
    pub rough: u32,
    /// It stepped down last: the next step up needs `GUARD_NEED` clean passes.
    pub guard: bool,
    pub locked: bool,
    pub mastered: bool,
}

impl Group {
    /// Clean passes in a row the next step up takes.
    pub fn need(&self) -> u32 {
        if self.guard { GUARD_NEED } else { 1 }
    }

    pub fn at_top(&self) -> bool {
        self.level >= self.top
    }
}

/// Levels a clean pass adds: a fifth of the ladder (five clean passes from nothing to every note).
pub fn up_step(top: i32) -> i32 {
    ((top.max(0) + 4) / 5).max(1)
}

/// Levels a step down takes, and one press of − / +: a tenth of the ladder.
pub fn down_step(top: i32) -> i32 {
    ((top.max(0) + 9) / 10).max(1)
}

/// What the tile says is next for a phrase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    /// The chart gives this phrase one level.
    OneLevel,
    Locked,
    /// At the top and played clean there.
    Mastered,
    /// At the top; a clean pass masters it.
    Top,
    /// Auto is off: it moves when you move it.
    ByHand,
    /// This many clean passes more for a step up; `easing`: one more rough pass steps it down.
    Clean {
        more: u32,
        easing: bool,
    },
}

/// The levels as they're kept between sessions (per group, in the chart's group order).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    /// Each group's top: the chart's own shape, which a saved entry must still match.
    pub tops: Vec<i32>,
    pub levels: Vec<i32>,
    pub locked: Vec<usize>,
    pub mastered: Vec<usize>,
}

/// A part's levels and the rules that move them.
#[derive(Clone, Debug, PartialEq)]
pub struct Dd {
    groups: Vec<Group>,
    /// Each phrase iteration's group.
    of: Vec<usize>,
    /// Each phrase iteration's own top level.
    tops: Vec<i32>,
    /// The iteration a group's level is read from when levels are given per phrase (its hardest, first).
    lead: Vec<usize>,
    /// RS's links with a level break: (break, the groups linked up to it).
    links: Vec<(i32, Vec<usize>)>,
    /// Passes move the levels.
    pub auto: bool,
}

impl Dd {
    /// Every group at its top (the full chart), auto on.
    pub fn new(ladder: &Ladder) -> Dd {
        let n = ladder.groups();
        let mut groups = vec![Group::default(); n];
        let mut lead = vec![usize::MAX; n];
        for (i, p) in ladder.phrases.iter().enumerate() {
            let g = &mut groups[p.group];
            if lead[p.group] == usize::MAX || p.top > g.top {
                lead[p.group] = i;
            }
            g.top = g.top.max(p.top.max(0));
        }
        for g in &mut groups {
            g.level = g.top;
        }
        let mut links: Vec<(usize, i32, Vec<usize>)> = Vec::new();
        for p in &ladder.phrases {
            let Some((k, brk)) = p.link else { continue };
            match links.iter_mut().find(|l| l.0 == k) {
                Some(l) if !l.2.contains(&p.group) => l.2.push(p.group),
                Some(_) => {}
                None => links.push((k, brk, vec![p.group])),
            }
        }
        Dd {
            groups,
            of: ladder.phrases.iter().map(|p| p.group).collect(),
            tops: ladder.phrases.iter().map(|p| p.top.max(0)).collect(),
            lead,
            links: links
                .into_iter()
                .filter(|l| l.2.len() > 1)
                .map(|(_, brk, gs)| (brk, gs))
                .collect(),
            auto: true,
        }
    }

    pub fn phrases(&self) -> usize {
        self.of.len()
    }

    /// The group of phrase iteration `i`.
    pub fn group(&self, i: usize) -> Option<&Group> {
        self.groups.get(*self.of.get(i)?)
    }

    pub fn group_index(&self, i: usize) -> Option<usize> {
        self.of.get(i).copied()
    }

    /// The level phrase iteration `i` shows: its group's, inside its own ladder.
    pub fn level(&self, i: usize) -> i32 {
        match (self.group(i), self.tops.get(i)) {
            (Some(g), Some(&top)) => g.level.clamp(0, top),
            _ => 0,
        }
    }

    /// Each phrase iteration's own top level.
    pub fn top(&self, i: usize) -> i32 {
        self.tops.get(i).copied().unwrap_or(0)
    }

    /// The level every phrase iteration shows.
    pub fn levels(&self) -> Vec<i32> {
        (0..self.of.len()).map(|i| self.level(i)).collect()
    }

    /// Whether any phrase has a level to pick.
    pub fn in_play(&self) -> bool {
        self.groups.iter().any(|g| g.top > 0)
    }

    /// Whether every phrase is at its top.
    pub fn full(&self) -> bool {
        self.groups.iter().all(Group::at_top)
    }

    /// (groups mastered, groups in play).
    pub fn mastered(&self) -> (usize, usize) {
        let in_play = self.groups.iter().filter(|g| g.top > 0);
        (in_play.clone().filter(|g| g.mastered).count(), in_play.count())
    }

    fn set(g: &mut Group, level: i32) -> Step {
        let new = level.clamp(0, g.top);
        let d = new - g.level;
        g.level = new;
        g.clean = 0;
        g.rough = 0;
        if new < g.top {
            g.mastered = false;
        }
        match d {
            0 => Step::Stay,
            d if d > 0 => Step::Up(d),
            d => Step::Down(-d),
        }
    }

    /// Group `k` moved from `old`: the groups RS links with it up to a level break follow (see the module's words).
    /// Locked groups stay.
    fn follow(&mut self, k: usize, old: i32) {
        let new = self.groups[k].level;
        if new == old {
            return;
        }
        for (brk, gs) in &self.links {
            if !gs.contains(&k) {
                continue;
            }
            for &j in gs.iter().filter(|&&j| j != k) {
                let g = &mut self.groups[j];
                if g.locked || g.top <= 0 {
                    continue;
                }
                let to = if new > old {
                    let up = new.min(*brk);
                    (g.level < up).then_some(up)
                } else {
                    (new < *brk && g.level > new).then_some(new)
                };
                if let Some(to) = to {
                    Self::set(g, to);
                }
            }
        }
    }

    /// Levels given per phrase iteration (a mastery's, RS's presets): each group takes its lead phrase's. Locks
    /// and passes counted so far are forgotten (a fresh start).
    pub fn start(&mut self, per_phrase: &[i32]) {
        for (k, g) in self.groups.iter_mut().enumerate() {
            let top = g.top;
            *g = Group {
                top,
                level: self
                    .lead
                    .get(k)
                    .and_then(|&i| per_phrase.get(i))
                    .copied()
                    .unwrap_or(top)
                    .clamp(0, top),
                ..Default::default()
            };
        }
    }

    /// Every group that isn't locked to a fraction of its ladder (the Difficulty slider). True when one moved.
    pub fn set_all(&mut self, fraction: f64) -> bool {
        let m = fraction.clamp(0.0, 1.0);
        let mut moved = false;
        for g in self.groups.iter_mut().filter(|g| !g.locked && g.top > 0) {
            let level = (m * g.top as f64).round_ties_even() as i32;
            moved |= Self::set(g, level).moved();
            g.guard = false;
        }
        moved
    }

    /// Every group that isn't locked a tenth of its ladder up (dir > 0) or down. True when one moved.
    pub fn nudge_all(&mut self, dir: i32) -> bool {
        let mut moved = false;
        for g in self.groups.iter_mut().filter(|g| !g.locked && g.top > 0) {
            let level = g.level + dir.signum() * down_step(g.top);
            moved |= Self::set(g, level).moved();
            g.guard = false;
        }
        moved
    }

    /// The group of phrase iteration `i` a tenth of its ladder up or down, by hand (a locked one too).
    pub fn nudge(&mut self, i: usize, dir: i32) -> Step {
        let Some(k) = self.of.get(i).copied().filter(|&k| k < self.groups.len()) else {
            return Step::Stay;
        };
        let g = &mut self.groups[k];
        if g.top <= 0 {
            return Step::Stay;
        }
        g.guard = false;
        let (old, level) = (g.level, g.level + dir.signum() * down_step(g.top));
        let step = Self::set(g, level);
        self.follow(k, old);
        step
    }

    /// The groups of these phrase iterations up one step each (the loop's ladder: two clean loop passes at full
    /// speed), locked ones left. True when one moved.
    pub fn raise(&mut self, phrases: &[usize]) -> bool {
        self.shift(phrases, 1)
    }

    /// The groups of these phrase iterations down the step `raise` takes (the loop's ladder undoing its level step
    /// after rough passes, P54.39b), locked ones left. True when one moved.
    pub fn lower(&mut self, phrases: &[usize]) -> bool {
        self.shift(phrases, -1)
    }

    fn shift(&mut self, phrases: &[usize], dir: i32) -> bool {
        let mut ks: Vec<usize> = phrases.iter().filter_map(|&i| self.of.get(i).copied()).collect();
        ks.sort_unstable();
        ks.dedup();
        let mut moved = false;
        for k in ks {
            let g = &mut self.groups[k];
            if g.locked || g.top <= 0 {
                continue;
            }
            let (old, level) = (g.level, g.level + dir * up_step(g.top));
            moved |= Self::set(g, level).moved();
            g.guard = false;
            self.follow(k, old);
        }
        moved
    }

    /// Lock or free the group of phrase iteration `i`.
    pub fn lock(&mut self, i: usize, on: bool) {
        if let Some(g) = self.of.get(i).and_then(|&k| self.groups.get_mut(k)) {
            g.locked = on;
        }
    }

    pub fn locked(&self, i: usize) -> bool {
        self.group(i).is_some_and(|g| g.locked)
    }

    /// Phrase iteration `i` was played through at level `shown` (what the chart had for it). The pass counts only
    /// when that is the group's level now: an iteration still showing an older level proves nothing about the new
    /// one. Returns what the group did.
    pub fn pass(&mut self, i: usize, shown: i32, pass: Pass) -> Step {
        let Some(k) = self.of.get(i).copied().filter(|&k| k < self.groups.len()) else {
            return Step::Stay;
        };
        let old = self.groups[k].level;
        let step = self.pass_group(i, shown, pass);
        self.follow(k, old);
        step
    }

    fn pass_group(&mut self, i: usize, shown: i32, pass: Pass) -> Step {
        if !self.auto || shown != self.level(i) {
            return Step::Stay;
        }
        let own_top = self.top(i);
        let Some(g) = self.of.get(i).and_then(|&k| self.groups.get_mut(k)) else {
            return Step::Stay;
        };
        if g.locked || g.top <= 0 {
            return Step::Stay;
        }
        if pass.total == 0 && shown >= own_top {
            return Step::Stay; // (a rest in a linked group: nothing to learn from)
        }
        let acc = pass.accuracy();
        if acc >= CLEAN {
            g.rough = 0;
            if g.at_top() {
                g.clean = 0;
                g.mastered |= pass.total > 0;
                return Step::Stay;
            }
            g.clean += 1;
            if g.clean < g.need() {
                return Step::Stay;
            }
            let steps = if pass.perfect() { 2 } else { 1 };
            let level = g.level + steps * up_step(g.top);
            g.guard = false;
            return Self::set(g, level);
        }
        g.clean = 0;
        if acc >= ROUGH {
            g.rough = 0;
            return Step::Stay;
        }
        g.rough += 1;
        if g.rough < ROUGH_NEED || g.level <= 0 {
            g.rough = g.rough.min(ROUGH_NEED - 1);
            return Step::Stay;
        }
        let level = g.level - down_step(g.top);
        let step = Self::set(g, level);
        g.guard = true;
        g.mastered = false;
        step
    }

    /// What is next for phrase iteration `i`, for the tile's words.
    pub fn next(&self, i: usize) -> Next {
        let Some(g) = self.group(i) else {
            return Next::OneLevel;
        };
        if g.top <= 0 {
            Next::OneLevel
        } else if g.locked {
            Next::Locked
        } else if g.at_top() {
            if g.mastered { Next::Mastered } else { Next::Top }
        } else if !self.auto {
            Next::ByHand
        } else {
            Next::Clean {
                more: g.need().saturating_sub(g.clean).max(1),
                easing: g.rough + 1 >= ROUGH_NEED && g.level > 0,
            }
        }
    }

    /// The levels to keep.
    pub fn save(&self) -> Saved {
        let which = |f: fn(&Group) -> bool| -> Vec<usize> {
            self.groups
                .iter()
                .enumerate()
                .filter(|(_, g)| f(g))
                .map(|(k, _)| k)
                .collect()
        };
        Saved {
            tops: self.groups.iter().map(|g| g.top).collect(),
            levels: self.groups.iter().map(|g| g.level).collect(),
            locked: which(|g| g.locked),
            mastered: which(|g| g.mastered),
        }
    }

    /// Take kept levels back. False (and nothing changed) when they're for another chart: the groups' tops differ.
    pub fn restore(&mut self, s: &Saved) -> bool {
        if s.tops.len() != self.groups.len()
            || s.levels.len() != self.groups.len()
            || s.tops.iter().zip(&self.groups).any(|(t, g)| *t != g.top)
        {
            return false;
        }
        for (k, g) in self.groups.iter_mut().enumerate() {
            let top = g.top;
            *g = Group {
                top,
                level: s.levels[k].clamp(0, top),
                locked: s.locked.contains(&k),
                ..Default::default()
            };
            g.mastered = s.mastered.contains(&k) && g.at_top() && top > 0;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::{LadderLevel, LadderPhrase, Note};

    /// A phrase iteration with `top + 1` levels, level k holding k + 1 notes.
    fn phrase(start: f64, id: i32, top: i32) -> LadderPhrase {
        LadderPhrase {
            start,
            end: start + 4.0,
            phrase: id,
            top,
            levels: (0..=top)
                .map(|k| LadderLevel {
                    notes: (0..=k).map(|n| Note::new(start + n as f64 * 0.1, 0, 3)).collect(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    /// COUNT (one level), a riff (top 10) twice, a solo (top 20), a bridge (top 4) linked to the riff.
    fn song() -> (Ladder, Dd) {
        let mut l = Ladder {
            phrases: vec![
                phrase(0.0, 0, 0),
                phrase(4.0, 1, 10),
                phrase(8.0, 2, 20),
                phrase(12.0, 1, 10),
                phrase(16.0, 3, 4),
            ],
        };
        l.link(&[vec![1, 3]]);
        let dd = Dd::new(&l);
        (l, dd)
    }

    const CLEAN_PASS: Pass = Pass {
        hit: 9,
        off: 0,
        total: 10,
    };
    const PERFECT: Pass = Pass {
        hit: 10,
        off: 0,
        total: 10,
    };
    const OK_PASS: Pass = Pass {
        hit: 7,
        off: 0,
        total: 10,
    };
    const ROUGH_PASS: Pass = Pass {
        hit: 4,
        off: 2,
        total: 10,
    };

    #[test]
    fn a_new_part_is_the_full_chart_and_steps_are_fractions_of_the_ladder() {
        let (l, dd) = song();
        assert_eq!(dd.levels(), [0, 10, 20, 10, 4]);
        assert!(dd.full() && dd.in_play());
        assert_eq!(dd.levels(), l.levels_at(1.0));
        assert_eq!((up_step(10), up_step(20), up_step(4), up_step(1)), (2, 4, 1, 1));
        assert_eq!(
            (down_step(10), down_step(20), down_step(4), down_step(25)),
            (1, 2, 1, 3)
        );
        assert_eq!(dd.mastered(), (0, 2), "the riff's group and the solo");
    }

    #[test]
    fn clean_passes_raise_a_phrase_and_its_linked_phrases_together() {
        let (l, mut dd) = song();
        dd.start(&l.levels_at(0.5));
        assert_eq!(
            dd.levels(),
            [0, 5, 10, 5, 4],
            "the bridge shows min(5, its top 4)"
        );
        // a clean pass of the riff: up a fifth of its ladder, in its second iteration and the bridge too
        assert_eq!(dd.pass(1, 5, CLEAN_PASS), Step::Up(2));
        assert_eq!(dd.levels(), [0, 7, 10, 7, 4]);
        // a perfect pass: two steps, stopping at the top
        assert_eq!(dd.pass(3, 7, PERFECT), Step::Up(3));
        assert_eq!(dd.level(1), 10);
        // the solo is its own group: untouched
        assert_eq!(dd.level(2), 10);
    }

    #[test]
    fn a_pass_at_an_older_level_does_not_count() {
        let (l, mut dd) = song();
        dd.start(&l.levels_at(0.5));
        assert_eq!(dd.pass(1, 5, CLEAN_PASS), Step::Up(2));
        // the riff's next iteration was still charted at 5 when it was played
        assert_eq!(dd.pass(3, 5, PERFECT), Step::Stay);
        assert_eq!(dd.level(3), 7);
    }

    #[test]
    fn it_takes_two_rough_passes_to_step_down_and_two_clean_to_come_back() {
        let (l, mut dd) = song();
        dd.start(&l.levels_at(0.5));
        assert_eq!(dd.pass(2, 10, ROUGH_PASS), Step::Stay);
        assert_eq!(
            dd.next(2),
            Next::Clean {
                more: 1,
                easing: true
            }
        );
        // a middling pass between two rough ones starts the count again
        assert_eq!(dd.pass(2, 10, OK_PASS), Step::Stay);
        assert_eq!(dd.pass(2, 10, ROUGH_PASS), Step::Stay);
        assert_eq!(dd.pass(2, 10, ROUGH_PASS), Step::Down(2));
        assert_eq!(dd.level(2), 8);
        // hysteresis: one clean pass isn't enough now
        assert_eq!(
            dd.next(2),
            Next::Clean {
                more: 2,
                easing: false
            }
        );
        assert_eq!(dd.pass(2, 8, CLEAN_PASS), Step::Stay);
        assert_eq!(
            dd.next(2),
            Next::Clean {
                more: 1,
                easing: false
            }
        );
        assert_eq!(dd.pass(2, 8, CLEAN_PASS), Step::Up(4));
        // and after that one is again
        assert_eq!(dd.pass(2, 12, CLEAN_PASS), Step::Up(4));
        // the 60-90% band never moves it
        for _ in 0..10 {
            assert_eq!(dd.pass(2, 16, OK_PASS), Step::Stay);
        }
        assert_eq!(dd.level(2), 16);
    }

    #[test]
    fn it_never_steps_below_zero_and_an_empty_phrase_rises() {
        let (l, mut dd) = song();
        dd.start(&l.levels_at(0.0));
        assert_eq!(dd.levels(), [0, 0, 0, 0, 0]);
        for _ in 0..4 {
            assert_eq!(dd.pass(2, 0, ROUGH_PASS), Step::Stay);
        }
        // nothing to play at this level: it rises so there is
        assert_eq!(dd.pass(2, 0, Pass::default()), Step::Up(4));
        // the one-level phrase never moves
        assert_eq!(dd.pass(0, 0, PERFECT), Step::Stay);
        assert_eq!(dd.next(0), Next::OneLevel);
    }

    #[test]
    fn a_locked_phrase_ignores_passes_but_not_the_hand() {
        let (l, mut dd) = song();
        dd.start(&l.levels_at(0.5));
        dd.lock(1, true);
        assert!(dd.locked(3), "the lock is the group's");
        assert_eq!(dd.pass(1, 5, PERFECT), Step::Stay);
        assert_eq!(dd.next(1), Next::Locked);
        assert_eq!(dd.nudge(1, 1), Step::Up(1));
        assert_eq!(dd.nudge(1, -1), Step::Down(1));
        // the song's − / + and the slider leave it too
        assert!(dd.nudge_all(1));
        assert_eq!(dd.levels(), [0, 5, 12, 5, 4]);
        assert!(dd.set_all(1.0));
        assert_eq!(dd.levels(), [0, 5, 20, 5, 4]);
        assert!(!dd.raise(&[1, 3]));
        dd.lock(3, false);
        assert!(dd.raise(&[1, 3]), "one step for the group, not one per iteration");
        assert_eq!(dd.level(1), 7);
        // the loop's ladder takes its step back the same size (P54.39b)
        assert!(dd.lower(&[1, 3]));
        assert_eq!(dd.level(1), 5);
    }

    #[test]
    fn with_auto_off_only_the_hand_moves_it() {
        let (l, mut dd) = song();
        dd.start(&l.levels_at(0.5));
        dd.auto = false;
        assert_eq!(dd.pass(1, 5, PERFECT), Step::Stay);
        assert_eq!(dd.pass(1, 5, ROUGH_PASS), Step::Stay);
        assert_eq!(dd.pass(1, 5, ROUGH_PASS), Step::Stay);
        assert_eq!(dd.next(1), Next::ByHand);
        assert_eq!(dd.nudge(2, -1), Step::Down(2));
        assert_eq!(dd.nudge(0, 1), Step::Stay);
    }

    #[test]
    fn mastered_is_the_top_played_clean_and_is_lost_on_a_step_down() {
        let (l, mut dd) = song();
        dd.start(&l.levels_at(1.0));
        assert_eq!(dd.next(1), Next::Top);
        assert_eq!(dd.pass(1, 10, CLEAN_PASS), Step::Stay);
        assert_eq!(dd.next(1), Next::Mastered);
        assert_eq!(dd.mastered(), (1, 2));
        assert_eq!(dd.pass(1, 10, ROUGH_PASS), Step::Stay);
        assert_eq!(dd.next(1), Next::Mastered, "one rough pass costs nothing");
        assert_eq!(dd.pass(3, 10, ROUGH_PASS), Step::Down(1));
        assert_eq!(dd.mastered(), (0, 2));
        // the bridge's pass (top 4, shown 4) counts for the group it's linked to
        assert_eq!(dd.pass(4, 4, CLEAN_PASS), Step::Stay);
        assert_eq!(dd.pass(4, 4, CLEAN_PASS), Step::Up(1));
        assert!(dd.full());
    }

    #[test]
    fn the_levels_are_kept_and_taken_back_only_for_the_same_chart() {
        let (l, mut dd) = song();
        dd.start(&l.levels_at(0.5));
        dd.pass(2, 10, CLEAN_PASS);
        dd.lock(2, true);
        dd.set_all(1.0);
        dd.pass(1, 10, CLEAN_PASS);
        let s = dd.save();
        assert_eq!(s.tops, [0, 10, 20]);
        assert_eq!(s.levels, [0, 10, 14]);
        assert_eq!((s.locked.as_slice(), s.mastered.as_slice()), (&[2][..], &[1][..]));
        let mut again = Dd::new(&l);
        assert!(again.restore(&s));
        assert_eq!(again.levels(), dd.levels());
        assert!(again.locked(2) && again.next(1) == Next::Mastered);
        // another chart (the solo's ladder changed): refused, untouched
        let mut other = l.clone();
        other.phrases[2] = phrase(8.0, 2, 12);
        other.link(&[vec![1, 3]]);
        let mut fresh = Dd::new(&other);
        assert!(!fresh.restore(&s));
        assert!(fresh.full());
    }

    /// Round-3 E5: RS's link with a level break keeps its phrases level up to the break; above it each goes its own
    /// way; a fall under it brings the others down; a locked one stays. A break at the top or none: one group.
    #[test]
    fn a_link_with_a_level_break_holds_its_phrases_together_only_up_to_it() {
        let mut l = Ladder {
            phrases: vec![phrase(0.0, 1, 10), phrase(4.0, 2, 12)],
        };
        l.link_with_breaks(&[(4, vec![1, 2])]);
        assert_eq!(l.groups(), 2);
        assert_eq!(l.phrases[1].link, Some((0, 4)));
        let mut dd = Dd::new(&l);
        dd.start(&[0, 0]);
        assert_eq!(dd.pass(0, 0, CLEAN_PASS), Step::Up(2));
        assert_eq!(dd.levels(), [2, 2], "under the break they rise together");
        dd.pass(0, 2, CLEAN_PASS);
        assert_eq!(dd.levels(), [4, 4]);
        dd.pass(0, 4, CLEAN_PASS);
        assert_eq!(dd.levels(), [6, 4], "above it, its own way");
        dd.pass(1, 4, CLEAN_PASS);
        assert_eq!(dd.levels(), [6, 7]);
        assert_eq!(dd.pass(1, 7, ROUGH_PASS), Step::Stay);
        assert_eq!(dd.pass(1, 7, ROUGH_PASS), Step::Down(2));
        assert_eq!(
            dd.levels(),
            [6, 5],
            "a fall that stays over the break moves only itself"
        );
        for _ in 0..3 {
            dd.nudge(0, -1);
        }
        assert_eq!(
            dd.levels(),
            [3, 3],
            "a fall under the break brings the other down"
        );
        dd.lock(1, true);
        dd.nudge(0, 1);
        assert_eq!(dd.levels(), [4, 3], "a locked one stays");
        // linked throughout: the break at the top or over it, or none
        for brk in [12, 20, -1] {
            let mut m = l.clone();
            m.link_with_breaks(&[(brk, vec![1, 2])]);
            assert_eq!(m.groups(), 1, "{brk}");
            assert!(m.phrases.iter().all(|p| p.link.is_none()));
        }
    }

    #[test]
    fn a_chart_with_one_level_is_not_in_play() {
        let mut l = Ladder {
            phrases: vec![phrase(0.0, 0, 0), phrase(4.0, 1, 0)],
        };
        l.link(&[]);
        let mut dd = Dd::new(&l);
        assert!(!dd.in_play() && dd.full());
        assert_eq!(dd.pass(1, 0, ROUGH_PASS), Step::Stay);
        assert!(!dd.nudge_all(-1) && !dd.set_all(0.0));
        assert_eq!(dd.mastered(), (0, 0));
        assert_eq!(Dd::new(&Ladder::default()).levels(), Vec::<i32>::new());
    }
}
