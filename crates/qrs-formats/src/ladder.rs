//! A part's difficulty ladder, phrase by phrase (new in quickRS, P54.28; no Python source: the Python app picks one
//! fraction for the whole song). RS charts carry every phrase at each of its levels; `Ladder` holds them in memory so
//! the player can show each phrase at its own level and change one without reading the file again.
//!
//! - One `LadderPhrase` per phrase iteration, in time order, with the iteration at each level (easiest first).
//! - `group`: iterations that level together: the iterations of one phrase, the phrases RS links (the SNG / XML
//!   "new linked difficulty" lists), and phrases that are the same riff: the same strings and frets in the same
//!   order at the full level, with the same number of levels (RS's own charts often give each repeat of a verse a
//!   phrase of its own; without this a riff played clean would rise in one verse only). A source without phrase
//!   ids (an older feedpak) gets them from the notes. A link with a level break (RS's NLD `levelBreak` >= 0, below
//!   some phrase's top) doesn't join groups: its phrases carry `link`, and the dd engine keeps them level only up to
//!   the break (round-3 E5, D620).
//! - `hero`: RS's own Easy / Medium / Hard level for the iteration (thirds of the ladder when the chart has none).
//! - `arrangement` stitches a chart from a level per iteration, exactly as the loaders do for one mastery.

use std::collections::HashMap;

use crate::model::{Anchor, Arrangement, Chord, HandShape, Note, anchors_end_at_next};

/// The highest level a phrase may have (round-3 review E1): a song file's `max_difficulty` sets loops and
/// allocations, so a hostile value would hang or abort. RS charts go to 29 (the owner's 4,627 parts).
pub const MAX_LEVEL: i32 = 63;

/// A phrase's top level from a file's max difficulty: inside 0..=MAX_LEVEL.
pub fn cap_level(max_difficulty: i64) -> i32 {
    max_difficulty.clamp(0, MAX_LEVEL as i64) as i32
}

/// One phrase iteration at one level.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LadderLevel {
    pub notes: Vec<Note>,
    pub chords: Vec<Chord>,
    /// (an anchor that runs until the next one, as feedpaks have them, ends at infinity here)
    pub anchors: Vec<Anchor>,
    pub handshapes: Vec<HandShape>,
}

impl LadderLevel {
    /// Notes and chords to play.
    pub fn count(&self) -> usize {
        self.notes.len() + self.chords.len()
    }
}

/// One phrase iteration and its levels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LadderPhrase {
    pub start: f64,
    pub end: f64,
    /// The phrase this is an iteration of (the chart's phrase id; -1 when the source gives none).
    pub phrase: i32,
    pub name: String,
    /// The phrase's top level (its max difficulty); 0 = one level, nothing to pick.
    pub top: i32,
    /// RS's Easy / Medium / Hard level for the iteration.
    pub hero: [i32; 3],
    /// The group it levels with (an index, numbered in order of first appearance).
    pub group: usize,
    /// (which link, its level break): RS links this phrase with others only up to that level (an NLD list with a
    /// level break; one linked throughout joins the groups instead). None: no such link.
    pub link: Option<(usize, i32)>,
    /// The iteration at each level: `levels[k]` is level k, `levels[top]` every note.
    pub levels: Vec<LadderLevel>,
}

impl LadderPhrase {
    /// The level shown for a wanted level: inside 0..=top.
    pub fn clamp(&self, level: i32) -> i32 {
        level.clamp(0, self.top.max(0))
    }

    pub fn at(&self, level: i32) -> Option<&LadderLevel> {
        self.levels.get(self.clamp(level) as usize).or(self.levels.last())
    }

    /// Notes and chords at the top level.
    pub fn full_count(&self) -> usize {
        self.levels.last().map_or(0, LadderLevel::count)
    }
}

/// A part's ladder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ladder {
    pub phrases: Vec<LadderPhrase>,
}

/// Python's round(): half to even (how every loader picks a phrase's level from a mastery).
fn py_round(x: f64) -> i32 {
    x.round_ties_even() as i32
}

impl Ladder {
    /// Whether any phrase has more than one level.
    pub fn has_levels(&self) -> bool {
        self.phrases.iter().any(|p| p.top > 0)
    }

    /// How many groups there are.
    pub fn groups(&self) -> usize {
        self.phrases.iter().map(|p| p.group + 1).max().unwrap_or(0)
    }

    /// Each phrase's level at a mastery between 0 and 1: that fraction of its own top level, as the loaders pick.
    pub fn levels_at(&self, mastery: f64) -> Vec<i32> {
        let m = mastery.clamp(0.0, 1.0);
        self.phrases
            .iter()
            .map(|p| p.clamp(py_round(m * p.top as f64)))
            .collect()
    }

    /// RS's preset for each phrase: 0 Easy, 1 Medium, 2 Hard.
    pub fn levels_hero(&self, which: usize) -> Vec<i32> {
        self.phrases
            .iter()
            .map(|p| p.clamp(p.hero[which.min(2)]))
            .collect()
    }

    /// The song's level for a level per phrase, 0..1: the mean of level / top over the phrases that have levels,
    /// each weighted by its full note count (1.0 for a chart with no levels to pick).
    pub fn fraction(&self, levels: &[i32]) -> f64 {
        let (mut sum, mut weight) = (0.0, 0.0);
        for (i, p) in self.phrases.iter().enumerate() {
            if p.top <= 0 {
                continue;
            }
            let w = p.full_count().max(1) as f64;
            let lv = p.clamp(levels.get(i).copied().unwrap_or(p.top));
            sum += w * lv as f64 / p.top as f64;
            weight += w;
        }
        if weight > 0.0 { sum / weight } else { 1.0 }
    }

    /// (notes and chords shown, notes and chords in the full chart) for a level per phrase.
    pub fn shown(&self, levels: &[i32]) -> (usize, usize) {
        let mut shown = 0;
        let mut full = 0;
        for (i, p) in self.phrases.iter().enumerate() {
            let lv = levels.get(i).copied().unwrap_or(p.top);
            shown += p.at(lv).map_or(0, LadderLevel::count);
            full += p.full_count();
        }
        (shown, full)
    }

    /// The phrase iteration playing at `t` (the last one that has started; the first before any has).
    pub fn at_time(&self, t: f64) -> Option<usize> {
        if self.phrases.is_empty() {
            return None;
        }
        let i = self.phrases.partition_point(|p| p.start <= t + 1e-6);
        Some(i.saturating_sub(1))
    }

    /// `base` (the part at any difficulty: its beats, sections, tones and the rest are kept) with each phrase's
    /// notes, chords, anchors and hand shapes at `levels[i]` (a missing entry is the top level).
    pub fn arrangement(&self, base: &Arrangement, levels: &[i32]) -> Arrangement {
        let mut arr = base.clone();
        arr.notes.clear();
        arr.chords.clear();
        arr.anchors.clear();
        arr.handshapes.clear();
        for (i, p) in self.phrases.iter().enumerate() {
            let Some(l) = p.at(levels.get(i).copied().unwrap_or(p.top)) else {
                continue;
            };
            arr.notes.extend(l.notes.iter().cloned());
            arr.chords.extend(l.chords.iter().cloned());
            arr.anchors.extend(l.anchors.iter().cloned());
            arr.handshapes.extend(l.handshapes.iter().cloned());
        }
        arr.notes
            .sort_by(|a, b| a.time.total_cmp(&b.time).then(a.string.cmp(&b.string)));
        anchors_end_at_next(&mut arr.anchors);
        for a in &mut arr.anchors {
            if !a.end.is_finite() {
                a.end = base.song_length.max(a.start);
            }
        }
        arr.mastery = self.fraction(levels);
        arr.has_levels = self.has_levels();
        arr
    }

    /// Fill in what a source left out, then number the groups: phrase ids from the notes when there are none (the
    /// same full notes, the same phrase), hero levels as thirds of the ladder when no iteration has any, and the
    /// groups from the phrase ids and `linked` (lists of phrase ids RS levels together, at every level).
    pub fn link(&mut self, linked: &[Vec<i32>]) {
        let all: Vec<(i32, Vec<i32>)> = linked.iter().map(|l| (-1, l.clone())).collect();
        self.link_with_breaks(&all);
    }

    /// `link` with RS's level breaks: (level break, phrase ids). A list with a break under -1 or at least every
    /// listed phrase's top is linked throughout (one group); one with a break below that marks its phrases' `link`
    /// instead (round-3 E5).
    pub fn link_with_breaks(&mut self, linked: &[(i32, Vec<i32>)]) {
        for p in &mut self.phrases {
            p.link = None;
        }
        let mut throughout: Vec<Vec<i32>> = Vec::new();
        // (a file's lists, held to a size that stays quick to work through, P61)
        let mut left = crate::limits::MAX_LINKED;
        for (k, (brk, list)) in linked.iter().enumerate().take(crate::limits::MAX_PHRASES) {
            let ids: Vec<i32> = list.iter().copied().filter(|&id| id >= 0).take(left).collect();
            left -= ids.len();
            let top = self
                .phrases
                .iter()
                .filter(|p| ids.contains(&p.phrase))
                .map(|p| p.top)
                .max()
                .unwrap_or(0);
            if *brk < 0 || *brk >= top {
                throughout.push(ids);
                continue;
            }
            for p in self.phrases.iter_mut().filter(|p| ids.contains(&p.phrase)) {
                p.link.get_or_insert((k, *brk));
            }
        }
        self.join(&throughout);
    }

    fn join(&mut self, linked: &[Vec<i32>]) {
        // phrase ids for a source without them
        if self.phrases.iter().any(|p| p.phrase < 0) {
            let mut seen: HashMap<Vec<(i64, i32, i32)>, i32> = HashMap::new();
            let mut next = self.phrases.iter().map(|p| p.phrase).max().unwrap_or(-1).max(-1) + 1;
            for p in &mut self.phrases {
                if p.phrase >= 0 {
                    continue;
                }
                let mut key: Vec<(i64, i32, i32)> = vec![(p.top as i64, -1, -1)];
                if let Some(l) = p.levels.last() {
                    let rel = |t: f64| ((t - p.start) * 1000.0).round() as i64;
                    key.extend(l.notes.iter().map(|n| (rel(n.time), n.string, n.fret)));
                    key.extend(
                        l.chords
                            .iter()
                            .flat_map(|c| c.notes.iter().map(|n| (rel(c.time), n.string, n.fret))),
                    );
                }
                p.phrase = *seen.entry(key).or_insert_with(|| {
                    next += 1;
                    next - 1
                });
            }
        }
        if self.phrases.iter().all(|p| p.hero == [0, 0, 0]) {
            for p in &mut self.phrases {
                let t = p.top.max(0) as f64;
                p.hero = [py_round(t / 3.0), py_round(t * 2.0 / 3.0), p.top.max(0)];
            }
        }
        // union the phrase ids RS links, and the phrases that are the same riff
        let mut parent: HashMap<i32, i32> = HashMap::new();
        fn find(parent: &mut HashMap<i32, i32>, x: i32) -> i32 {
            let p = *parent.entry(x).or_insert(x);
            if p == x {
                return x;
            }
            let r = find(parent, p);
            parent.insert(x, r);
            r
        }
        for list in linked {
            let mut ids = list.iter().copied().filter(|&id| id >= 0);
            let Some(first) = ids.next() else { continue };
            for id in ids {
                let (a, b) = (find(&mut parent, first), find(&mut parent, id));
                if a != b {
                    parent.insert(b, a);
                }
            }
        }
        let mut riffs: HashMap<(i32, Vec<(i32, i32)>), i32> = HashMap::new();
        for p in &self.phrases {
            let Some(l) = p.levels.last().filter(|l| p.top > 0 && l.count() > 0) else {
                continue;
            };
            // (in time order: a chord's notes at its time, low string first)
            let mut seq: Vec<(f64, i32, i32)> = l
                .notes
                .iter()
                .map(|n| (n.time, n.string, n.fret))
                .chain(
                    l.chords
                        .iter()
                        .flat_map(|c| c.notes.iter().map(|n| (c.time, n.string, n.fret))),
                )
                .collect();
            seq.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let key = (p.top, seq.into_iter().map(|x| (x.1, x.2)).collect());
            let first = *riffs.entry(key).or_insert(p.phrase);
            let (a, b) = (find(&mut parent, first), find(&mut parent, p.phrase));
            if a != b {
                parent.insert(b, a);
            }
        }
        let mut numbers: HashMap<i32, usize> = HashMap::new();
        for p in &mut self.phrases {
            let root = find(&mut parent, p.phrase);
            let n = numbers.len();
            p.group = *numbers.entry(root).or_insert(n);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(times: &[f64]) -> LadderLevel {
        LadderLevel {
            notes: times.iter().map(|&t| Note::new(t, 0, 3)).collect(),
            ..Default::default()
        }
    }

    fn phrase(start: f64, id: i32, levels: Vec<LadderLevel>) -> LadderPhrase {
        LadderPhrase {
            start,
            end: start + 4.0,
            phrase: id,
            top: levels.len() as i32 - 1,
            levels,
            ..Default::default()
        }
    }

    fn two_riffs() -> Ladder {
        let riff = |s: f64| {
            vec![
                level(&[s]),
                level(&[s, s + 1.0]),
                level(&[s, s + 1.0, s + 2.0, s + 3.0]),
            ]
        };
        let mut l = Ladder {
            phrases: vec![
                phrase(0.0, 0, vec![level(&[])]),
                phrase(4.0, 1, riff(4.0)),
                phrase(8.0, 2, vec![level(&[8.0]), level(&[8.0, 9.0])]),
                phrase(12.0, 1, riff(12.0)),
            ],
        };
        l.link(&[]);
        l
    }

    #[test]
    fn iterations_of_one_phrase_share_a_group_and_links_join_phrases() {
        let mut l = two_riffs();
        assert_eq!(
            l.phrases.iter().map(|p| p.group).collect::<Vec<_>>(),
            [0, 1, 2, 1]
        );
        assert_eq!(l.groups(), 3);
        l.link(&[vec![2, 1], vec![-1], vec![]]);
        assert_eq!(
            l.phrases.iter().map(|p| p.group).collect::<Vec<_>>(),
            [0, 1, 1, 1]
        );
        assert_eq!(l.groups(), 2);
    }

    #[test]
    fn a_source_without_phrase_ids_links_iterations_with_the_same_notes() {
        let mut l = two_riffs();
        for p in &mut l.phrases {
            p.phrase = -1;
        }
        l.link(&[]);
        let g: Vec<usize> = l.phrases.iter().map(|p| p.group).collect();
        assert_eq!(g[1], g[3], "the riff's two iterations");
        assert_ne!(g[1], g[2]);
        assert_ne!(g[0], g[1]);
    }

    #[test]
    fn phrases_that_are_the_same_riff_level_together() {
        // RS's own charts often give each repeat of a verse its own phrase: the same strings and frets in the same
        // order (the timing a little different, as played) is the same riff
        let riff = |s: f64, id: i32, swing: f64| {
            let mut p = phrase(s, id, vec![level(&[s]), level(&[s, s + 1.0 + swing, s + 2.0])]);
            p.levels[1].notes[1].fret = 5;
            p
        };
        let mut other = riff(16.0, 9, 0.0);
        other.levels[1].notes[2].fret = 7;
        let mut longer = riff(20.0, 4, 0.0);
        longer.levels.push(longer.levels[1].clone());
        longer.top = 2;
        let mut l = Ladder {
            phrases: vec![
                riff(0.0, 1, 0.0),
                riff(4.0, 2, 0.013),
                riff(8.0, 3, -0.02),
                other,
                longer,
            ],
        };
        l.link(&[]);
        assert_eq!(
            l.phrases.iter().map(|p| p.group).collect::<Vec<_>>(),
            [0, 0, 0, 1, 2],
            "the three verses together; another fret, or another number of levels, is another riff"
        );
        // phrases with one level are never joined by their notes
        let mut flat = Ladder {
            phrases: vec![
                phrase(0.0, 0, vec![level(&[0.5])]),
                phrase(4.0, 1, vec![level(&[4.5])]),
            ],
        };
        flat.link(&[]);
        assert_eq!(flat.groups(), 2);
    }

    #[test]
    fn hero_levels_fall_back_to_thirds() {
        let l = two_riffs();
        assert_eq!(l.phrases[1].hero, [1, 1, 2]);
        assert_eq!(l.phrases[0].hero, [0, 0, 0]);
        assert_eq!(l.levels_hero(0), [0, 1, 0, 1]);
        assert_eq!(l.levels_hero(2), [0, 2, 1, 2]);
        // a chart that gives them keeps them
        let mut own = two_riffs();
        own.phrases[1].hero = [0, 1, 2];
        own.link(&[]);
        assert_eq!(own.phrases[1].hero, [0, 1, 2]);
        assert_eq!(own.phrases[3].hero, [1, 1, 2], "set by the first pass, kept");
    }

    #[test]
    fn levels_at_a_mastery_round_as_the_loaders_do() {
        let l = two_riffs();
        assert_eq!(l.levels_at(1.0), [0, 2, 1, 2]);
        assert_eq!(l.levels_at(0.0), [0, 0, 0, 0]);
        // half of 2 is 1; half of 1 is 0.5, which rounds to even (0)
        assert_eq!(l.levels_at(0.5), [0, 1, 0, 1]);
    }

    #[test]
    fn the_song_level_is_weighted_by_the_notes() {
        let l = two_riffs();
        assert_eq!(l.fraction(&l.levels_at(1.0)), 1.0);
        assert_eq!(l.fraction(&[0, 0, 0, 0]), 0.0);
        // riffs (4 notes each) at 1 of 2, the middle phrase (2 notes) at its top: (4*0.5 + 2*1 + 4*0.5) / 10
        assert!((l.fraction(&[0, 1, 1, 1]) - 0.6).abs() < 1e-9);
        assert_eq!(l.shown(&[0, 1, 1, 1]), (6, 10));
        assert_eq!(Ladder::default().fraction(&[]), 1.0);
    }

    #[test]
    fn the_chart_is_stitched_from_a_level_per_phrase() {
        let l = two_riffs();
        let mut base = Arrangement::new("Lead");
        base.song_length = 16.0;
        base.notes = vec![Note::new(99.0, 0, 0)];
        let a = l.arrangement(&base, &[0, 2, 0, 1]);
        let times: Vec<f64> = a.notes.iter().map(|n| n.time).collect();
        assert_eq!(times, [4.0, 5.0, 6.0, 7.0, 8.0, 12.0, 13.0]);
        assert!(a.has_levels);
        // a level past the top or below 0 is clamped; a missing one is the top
        let b = l.arrangement(&base, &[5, 9, -3]);
        assert_eq!(b.notes.len(), 4 + 1 + 4);
        assert_eq!(l.at_time(-1.0), Some(0));
        assert_eq!(l.at_time(4.0), Some(1));
        assert_eq!(l.at_time(11.9), Some(2));
        assert_eq!(l.at_time(99.0), Some(3));
    }

    #[test]
    fn an_anchor_without_an_end_runs_to_the_next_or_the_song_end() {
        let mut l = two_riffs();
        let anchor = |t: f64| Anchor {
            start: t,
            end: f64::INFINITY,
            fret: 3,
            width: 4,
        };
        l.phrases[1].levels[2].anchors = vec![anchor(4.0)];
        l.phrases[3].levels[2].anchors = vec![anchor(12.0)];
        let mut base = Arrangement::new("Lead");
        base.song_length = 16.0;
        let a = l.arrangement(&base, &l.levels_at(1.0));
        assert_eq!(
            a.anchors.iter().map(|x| (x.start, x.end)).collect::<Vec<_>>(),
            [(4.0, 12.0), (12.0, 16.0)]
        );
    }
}
