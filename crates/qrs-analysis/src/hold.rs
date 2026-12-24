//! How to hold a stretch of a part (P52, new in quickRS; D188): the shape the fretting hand keeps down while it picks
//! a riff, a finger for each note. Two sources, side by side in the note widget's HOLD strip:
//!
//! - `from_chart`: the chart's own hand shapes (RS's handShapes, with the fingers its chord templates give), as the
//!   charter wrote them. Not every chart has them over its riffs; most have one over each chord.
//! - `deduce`: worked out here from the notes alone. The part goes bar by bar (a bar that won't fit one hand is
//!   split where it stops fitting, and where a chord changes the shape on two strings or more); the hand sits in a
//!   four-fret box (`BOX`: first position, over the nut or the capo, when the notes stay in its four frets and start
//!   on its first fret or play open strings, else the index finger on the lowest fret played); the shape held is, on
//!   each string, the fret played most there (the first one on a tie), the rest of the notes are played around it
//!   with a finger that isn't holding another string; one finger a fret. A line picked one note at a time that moves
//!   about a string as much as it stays (a scale run) holds nothing: a position, with no barre and no name.
//!   Neighbouring bars in the same box whose shapes agree are one hold, so a riff that repeats is held throughout.

use qrs_formats::model::{Arrangement, HandShape};

use crate::chordname::{self, HeardNote};

/// The frets a hand covers above its index finger's (the index on `pos`, the pinky on `pos + BOX`).
pub const BOX: i32 = 3;
/// A rest longer than this lets the hand go: the next note starts a new hold.
const LET_GO: f64 = 1.5;

/// A note played while a shape is held: when, where, and the finger on it (-1 an open string).
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub time: f64,
    pub string: usize,
    pub fret: i32,
    pub finger: i32,
}

/// A shape the hand holds from `start` to `end`.
#[derive(Clone, Debug, PartialEq)]
pub struct Hold {
    pub start: f64,
    pub end: f64,
    /// The chart's name for it, or the chord its held notes make ("Fm7"); empty when they make none.
    pub name: String,
    /// The shape, per string (low first): the fret held (0 an open string), -1 a string it doesn't hold.
    pub frets: Vec<i32>,
    /// The finger on each string: 1-4 index to pinky, 0 the thumb, -1 none.
    pub fingers: Vec<i32>,
    /// The index finger's fret: the hand covers `pos` to `pos + BOX`.
    pub pos: i32,
    /// The chart marks it an arpeggio (its notes picked one by one).
    pub arpeggio: bool,
    /// Every note played while it's held, in time order.
    pub notes: Vec<Played>,
}

impl Hold {
    /// The notes played that aren't in the shape held (the ones the fingers add around it).
    pub fn around(&self) -> impl Iterator<Item = &Played> {
        self.notes
            .iter()
            .filter(|n| self.frets.get(n.string) != Some(&n.fret))
    }

    /// Strings held by one finger at one fret (a barre): (fret, finger, lowest string, highest string).
    pub fn barre(&self) -> Option<(i32, i32, usize, usize)> {
        barre_of(&self.frets, &self.fingers)
    }

    /// Nothing held: a single-note line played in a position, one finger a fret (P53.1), not a chord shape.
    pub fn is_position(&self) -> bool {
        self.frets.iter().all(|&f| f < 0)
    }
}

/// See `Hold::barre`. Never across a string ringing open between the barred ones (a barre would mute it).
fn barre_of(frets: &[i32], fingers: &[i32]) -> Option<(i32, i32, usize, usize)> {
    let mut best: Option<(i32, i32, usize, usize)> = None;
    for (s, (&f, &g)) in frets.iter().zip(fingers).enumerate() {
        if f <= 0 || g <= 0 {
            continue;
        }
        let on: Vec<usize> = (0..frets.len())
            .filter(|&o| frets[o] == f && fingers.get(o) == Some(&g))
            .collect();
        if on.len() >= 2 && on[0] == s {
            let (lo, hi) = (on[0], on[on.len() - 1]);
            if (lo..=hi).any(|o| frets[o] == 0) {
                continue;
            }
            if best.is_none_or(|b| hi - lo > b.3 - b.2) {
                best = Some((f, g, lo, hi));
            }
        }
    }
    best
}

/// The finger on a note played around a held shape (`frets`, `fingers`), the hand's index on `pos`: the barre's
/// finger when the shape bars that fret across the string, a neighbouring string's finger at the same fret (a roll);
/// else, from one finger a fret, the nearest finger that isn't holding another string and keeps the fingers in fret
/// order (P53.1: C's riff note on the high E 3 had the ring that holds the A string's 3rd).
fn around_finger(s: usize, f: i32, pos: i32, frets: &[i32], fingers: &[i32]) -> i32 {
    if f <= 0 {
        return -1;
    }
    if let Some((bf, bg, lo, hi)) = barre_of(frets, fingers)
        && bf == f
        && (lo..=hi).contains(&s)
    {
        return bg;
    }
    for o in [s.wrapping_sub(1), s + 1] {
        if frets.get(o) == Some(&f) && fingers.get(o).is_some_and(|&g| g > 0) {
            return fingers[o];
        }
    }
    // (the same string's held finger too, at its other fret: P53.9, the pinky on a string's 3 and 4, a 3-4
    // hammer-on with one finger)
    let busy: Vec<(i32, i32)> = (0..frets.len().min(fingers.len()))
        .filter(|&o| frets[o] > 0 && fingers[o] > 0 && (o != s || frets[o] != f))
        .map(|o| (frets[o], fingers[o]))
        .collect();
    let base = finger_for(f, pos);
    let ok = |g: i32| {
        (1..=4).contains(&g)
            && !busy
                .iter()
                .any(|&(bf, bg)| bg == g || (bf < f && bg >= g) || (bf > f && bg <= g))
    };
    // (under the string's held fret, the lower finger first)
    let lower = frets.get(s).is_some_and(|&h| h > f);
    (0..4)
        .flat_map(|d| {
            if lower {
                [base - d, base + d]
            } else {
                [base + d, base - d]
            }
        })
        .find(|&g| ok(g))
        .unwrap_or(base)
}

/// The hold at time `t` (the last one started by then, if it hasn't ended), and the index into `holds`.
pub fn at(holds: &[Hold], t: f64) -> Option<(usize, &Hold)> {
    let i = holds.partition_point(|h| h.start <= t);
    let i = i.checked_sub(1)?;
    let h = &holds[i];
    (t < h.end).then_some((i, h))
}

/// The hold starting next after `t`.
pub fn next(holds: &[Hold], t: f64) -> Option<&Hold> {
    holds.get(holds.partition_point(|h| h.start <= t))
}

/// Every note and chord note of the part, in time order: (time, string, fret, sustain).
fn played(arr: &Arrangement, n: usize) -> Vec<(f64, usize, i32, f64)> {
    let mut v = Vec::with_capacity(arr.notes.len() + 3 * arr.chords.len());
    let mut add = |t: f64, s: i32, f: i32, sus: f64| {
        if s >= 0 && (s as usize) < n && f >= 0 {
            v.push((t, s as usize, f, sus));
        }
    };
    for note in &arr.notes {
        add(note.time, note.string, note.fret, note.sustain);
    }
    for c in &arr.chords {
        if c.notes.is_empty() {
            for (s, &f) in c.frets.iter().enumerate() {
                add(c.time, s as i32, f, c.sustain);
            }
        } else {
            for note in &c.notes {
                add(c.time, note.string, note.fret, note.sustain.max(c.sustain));
            }
        }
    }
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    v
}

/// The pitch a string sounds at a fret (the capo's fret for an open string: RS counts frets from the nut).
fn midi_at(opens: &[i32], capo: i32, s: usize, f: i32) -> i32 {
    opens.get(s).copied().unwrap_or(40) + if f == 0 { capo.max(0) } else { f }
}

/// The chord some notes make ("Fm7"), or "" when they make none.
fn chord_name(midis: impl IntoIterator<Item = i32>) -> String {
    let heard: Vec<HeardNote> = midis
        .into_iter()
        .map(|midi| HeardNote { midi, strength: 1.0 })
        .collect();
    chordname::name(&heard).map(|g| g.name()).unwrap_or_default()
}

/// The finger on a fret with the hand's index on `pos` (one finger a fret; -1 an open string).
fn finger_for(f: i32, pos: i32) -> i32 {
    if f <= 0 { -1 } else { (f - pos + 1).clamp(1, 4) }
}

/// The fingers on a shape held with the index on `pos`: one finger a fret, but several strings at one fret take
/// neighbouring fingers that are free (Am's D and G strings 2 and 3, A-shape barre's three strings 2, 3, 4; D's G and
/// high E strings 1 and 2 under the B string's 3); several at the index's fret, or with no free fingers, are barred
/// (but not across an open string between them). A shape wider than the box (a stretch) takes a finger for each of
/// its frets in order, not the pinky on two.
fn shape_fingers(frets: &[i32], pos: i32) -> Vec<i32> {
    let mut distinct: Vec<i32> = frets.iter().copied().filter(|&f| f > 0).collect();
    distinct.sort_unstable();
    distinct.dedup();
    let stretch = distinct.last().is_some_and(|&hi| hi - pos > BOX) && distinct.len() <= 4;
    let shift = distinct
        .first()
        .map_or(0, |&lo| (finger_for(lo, pos) - 1).min(4 - distinct.len() as i32));
    let base_of = |f: i32| match distinct.iter().position(|&d| d == f) {
        Some(i) if stretch => i as i32 + 1 + shift,
        _ => finger_for(f, pos),
    };
    let mut fingers: Vec<i32> = frets
        .iter()
        .map(|&f| if f <= 0 { -1 } else { base_of(f) })
        .collect();
    let mut groups: Vec<(i32, Vec<usize>)> = Vec::new();
    for (s, &f) in frets.iter().enumerate().filter(|x| *x.1 > 0) {
        match groups.iter_mut().find(|g| g.0 == f) {
            Some(g) => g.1.push(s),
            None => groups.push((f, vec![s])),
        }
    }
    for (f, strings) in groups.iter().filter(|g| g.1.len() >= 2) {
        let base = base_of(*f);
        let open_between = (strings[0]..=strings[strings.len() - 1]).any(|o| frets[o] == 0);
        if base == 1 && !open_between {
            continue; // the index barred across them
        }
        let k = strings.len() as i32;
        let taken: Vec<i32> = groups
            .iter()
            .filter(|g| g.0 != *f)
            .flat_map(|g| g.1.iter().map(|&s| fingers[s]))
            .collect();
        let free = |from: i32| (from..from + k).all(|g| (1..=4).contains(&g) && !taken.contains(&g));
        let start = (0..base)
            .map(|d| base - d)
            .chain(base + 1..=4)
            .find(|&from| free(from));
        if let Some(from) = start {
            for (i, &s) in strings.iter().enumerate() {
                fingers[s] = from + i as i32;
            }
        }
    }
    fingers
}

/// The chart's own hand shapes as holds, each with the notes played while it's held.
pub fn from_chart(arr: &Arrangement) -> Vec<Hold> {
    let opens = arr.open_string_midi();
    let n = opens.len();
    let notes = played(arr, n);
    let mut shapes: Vec<&HandShape> = arr.handshapes.iter().filter(|h| h.end > h.start).collect();
    shapes.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut out: Vec<Hold> = Vec::with_capacity(shapes.len());
    for hs in shapes {
        let mut frets = hs.frets.clone();
        frets.resize(n, -1);
        frets.truncate(n);
        let mut fingers = hs.fingers.clone();
        fingers.resize(n, -1);
        fingers.truncate(n);
        let fretted = || frets.iter().copied().filter(|&f| f > 0);
        // the index finger's fret: where the chart puts finger 1, else the lowest fret held
        let pos = (0..n)
            .filter(|&s| fingers[s] == 1 && frets[s] > 0)
            .map(|s| frets[s])
            .min()
            .or_else(|| fretted().min())
            .unwrap_or(1);
        // (a chart's finger for each fret held; one finger a fret from the index for the rest)
        for s in 0..n {
            if frets[s] > 0 && fingers[s] < 0 {
                fingers[s] = finger_for(frets[s], pos);
            }
        }
        let lo = notes.partition_point(|x| x.0 < hs.start - 1e-3);
        let hi = notes.partition_point(|x| x.0 < hs.end - 1e-3);
        let played: Vec<Played> = notes[lo..hi]
            .iter()
            .map(|&(time, string, fret, _)| {
                let finger = if frets[string] == fret {
                    fingers[string]
                } else {
                    around_finger(string, fret, pos, &frets, &fingers)
                };
                Played {
                    time,
                    string,
                    fret,
                    finger,
                }
            })
            .collect();
        let name = if hs.name.trim().is_empty() {
            chord_name(
                (0..n)
                    .filter(|&s| frets[s] >= 0)
                    .map(|s| midi_at(&opens, arr.capo, s, frets[s])),
            )
        } else {
            hs.name.trim().to_string()
        };
        out.push(Hold {
            start: hs.start,
            end: hs.end,
            name,
            frets,
            fingers,
            pos,
            arpeggio: hs.arpeggio,
            notes: played,
        });
    }
    // (a level's shapes can overlap the next one's when phrases are stitched: each ends where the next starts)
    for k in 1..out.len() {
        let next = out[k].start;
        if out[k - 1].end > next {
            out[k - 1].end = next;
        }
    }
    out
}

/// A run of notes one hand plays without moving: their (time, string, fret) and the box's frets so far.
struct Unit {
    notes: Vec<(f64, usize, i32)>,
    lo: Option<i32>,
    hi: Option<i32>,
    end: f64,
    /// Notes sound together in it (a chord or double stop, or a note still ringing as another string is played):
    /// something is held, not only a line picked in a position.
    together: bool,
    /// Each string's last note's end (the string, the time), for `together`.
    rings: Vec<(usize, f64)>,
}

impl Unit {
    fn new() -> Unit {
        Unit {
            notes: Vec::new(),
            lo: None,
            hi: None,
            end: 0.0,
            together: false,
            rings: Vec::new(),
        }
    }

    /// Whether a fret fits the box with the frets already in it.
    fn fits(&self, f: i32) -> bool {
        if f <= 0 {
            return true;
        }
        let lo = self.lo.map_or(f, |l| l.min(f));
        let hi = self.hi.map_or(f, |h| h.max(f));
        hi - lo <= BOX
    }

    fn add(&mut self, t: f64, s: usize, f: i32, sus: f64) {
        if f > 0 {
            self.lo = Some(self.lo.map_or(f, |l| l.min(f)));
            self.hi = Some(self.hi.map_or(f, |h| h.max(f)));
        }
        self.notes.push((t, s, f));
        self.end = self.end.max(t + sus.max(0.25));
        if self.rings.iter().any(|&(o, e)| o != s && e > t + 0.05) {
            self.together = true;
        }
        self.rings.retain(|r| r.0 != s);
        self.rings.push((s, t + sus.max(0.0)));
    }

    /// The box's index finger: first position (the fret over the nut, or over the capo) while the notes stay in its
    /// four frets and start on its first or play open strings, else the lowest fret (P53.1: F#m, Bm and B5 on the
    /// 2nd fret were fingered from the 1st, with a middle-finger barre).
    fn pos(&self, capo: i32) -> i32 {
        let first = capo.max(0) + 1;
        match (self.lo, self.hi) {
            (Some(lo), Some(hi))
                if hi <= first + BOX && (lo <= first || self.notes.iter().any(|x| x.2 == 0)) =>
            {
                lo.min(first)
            }
            (Some(lo), _) => lo,
            _ => first,
        }
    }

    /// Whether a chord (`group`, two or more notes at once) changes the shape held on two strings or more: a new
    /// chord, so a new hold (P53.1: G then C in one bar was one hybrid shape). A string moved, added or let go each
    /// count once something is held (P53.9: E5 to A5, G5 to C5 in one box moved one string and added one, and
    /// merged); before, a riff's single notes then its first double stop are one hold. One string moving (a boogie's
    /// 5 to 6, Am to Asus4) stays the same hold; so does a chord on strings the shape doesn't hold yet that agrees
    /// with it (split here, the runs are joined again after).
    fn changed_by(&self, group: &[(f64, usize, i32, f64)], n: usize) -> bool {
        if group.len() < 2 || self.notes.is_empty() {
            return false;
        }
        let shape = self.shape(n);
        let moved = group
            .iter()
            .filter(|&&(_, s, f, _)| shape[s] >= 0 && shape[s] != f)
            .count();
        if !self.together {
            return moved >= 2;
        }
        let added = group.iter().filter(|&&(_, s, _, _)| shape[s] < 0).count();
        let let_go = (0..n)
            .filter(|&s| shape[s] > 0 && !group.iter().any(|x| x.1 == s))
            .count();
        moved + added + let_go >= 2
    }

    /// The shape held: on each string the fret played most (the first played on a tie), -1 where none is.
    fn shape(&self, n: usize) -> Vec<i32> {
        (0..n)
            .map(|s| {
                let mut seen: Vec<(i32, usize, usize)> = Vec::new(); // (fret, count, first)
                for (i, &(_, ns, f)) in self.notes.iter().enumerate() {
                    if ns != s {
                        continue;
                    }
                    match seen.iter_mut().find(|x| x.0 == f) {
                        Some(x) => x.1 += 1,
                        None => seen.push((f, 1, i)),
                    }
                }
                seen.iter()
                    .max_by(|a, b| a.1.cmp(&b.1).then(b.2.cmp(&a.2)))
                    .map_or(-1, |x| x.0)
            })
            .collect()
    }
}

/// Whether two shapes can be one hold: no string held at two different frets.
fn agree(a: &[i32], b: &[i32]) -> bool {
    a.iter().zip(b).all(|(&x, &y)| x < 0 || y < 0 || x == y)
}

/// Holds worked out from the part's notes (see the module's note).
pub fn deduce(arr: &Arrangement) -> Vec<Hold> {
    let opens = arr.open_string_midi();
    let n = opens.len();
    let notes = played(arr, n);
    let bars: Vec<f64> = arr
        .beats
        .iter()
        .filter(|b| b.is_downbeat())
        .map(|b| b.time)
        .collect();
    // the runs of notes, bar by bar, split where a note won't fit the box or after a rest
    let mut units: Vec<Unit> = Vec::new();
    let mut cur = Unit::new();
    let mut bar = 0usize;
    let mut i = 0;
    while i < notes.len() {
        // a chord's notes (one time) go in together
        let t = notes[i].0;
        let mut j = i;
        while j < notes.len() && (notes[j].0 - t).abs() < 1e-3 {
            j += 1;
        }
        let group = &notes[i..j];
        let mut crossed = false;
        while bar < bars.len() && bars[bar] <= t + 1e-3 {
            bar += 1;
            crossed = true;
        }
        let fits = {
            let mut probe = Unit {
                lo: cur.lo,
                hi: cur.hi,
                ..Unit::new()
            };
            group.iter().all(|&(_, _, f, _)| {
                let ok = probe.fits(f);
                probe.add(0.0, 0, f, 0.0);
                ok
            })
        };
        let rest = !cur.notes.is_empty() && t - cur.end > LET_GO;
        if !cur.notes.is_empty() && (crossed || !fits || rest || cur.changed_by(group, n)) {
            units.push(std::mem::replace(&mut cur, Unit::new()));
        }
        for &(t, s, f, sus) in group {
            cur.add(t, s, f, sus);
        }
        cur.together |= group.len() >= 2;
        i = j;
    }
    if !cur.notes.is_empty() {
        units.push(cur);
    }
    // neighbouring runs in the same box whose shapes agree: one hold
    let mut merged: Vec<Unit> = Vec::new();
    for u in units {
        if let Some(last) = merged.last_mut()
            && last.pos(arr.capo) == u.pos(arr.capo)
            && u.notes.first().is_some_and(|x| x.0 - last.end <= LET_GO)
            && agree(&last.shape(n), &u.shape(n))
            && u.notes.iter().all(|&(_, _, f)| last.fits(f))
        {
            for (t, s, f) in u.notes {
                last.add(t, s, f, 0.0);
            }
            last.end = last.end.max(u.end);
            last.together |= u.together;
            continue;
        }
        merged.push(u);
    }
    let mut out: Vec<Hold> = merged
        .iter()
        .map(|u| {
            let pos = u.pos(arr.capo);
            let mut frets = u.shape(n);
            // a line picked one note at a time, about as many notes off any one fret a string as on it (a scale
            // run, not a chord's notes picked through): nothing held, no barre, no chord name (P53.1)
            let off = u.notes.iter().filter(|x| frets[x.1] != x.2).count();
            let position = !u.together && off * 2 >= u.notes.len();
            if position {
                frets = vec![-1; n];
            }
            let fingers = shape_fingers(&frets, pos);
            let held = (0..n).filter(|&s| frets[s] >= 0);
            let mut name = chord_name(held.map(|s| midi_at(&opens, arr.capo, s, frets[s])));
            if name.is_empty() && !position {
                name = chord_name(u.notes.iter().map(|&(_, s, f)| midi_at(&opens, arr.capo, s, f)));
            }
            let notes = u
                .notes
                .iter()
                .map(|&(time, string, fret)| Played {
                    time,
                    string,
                    fret,
                    // (a held note with the shape's finger; the others a finger free for it)
                    finger: if frets[string] == fret {
                        fingers[string]
                    } else {
                        around_finger(string, fret, pos, &frets, &fingers)
                    },
                })
                .collect();
            Hold {
                start: u.notes.first().map_or(0.0, |x| x.0),
                end: u.end,
                name,
                frets,
                fingers,
                pos,
                arpeggio: false,
                notes,
            }
        })
        .collect();
    // a short gap: the shape stays shown until the next one starts
    for k in 1..out.len() {
        let next = out[k].start;
        if next - out[k - 1].end <= LET_GO || out[k - 1].end > next {
            out[k - 1].end = next;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::model::{Beat, Chord, Note};

    fn part(notes: &[(f64, i32, i32)], bars: &[f64]) -> Arrangement {
        let mut a = Arrangement::new("Lead");
        a.notes = notes.iter().map(|&(t, s, f)| Note::new(t, s, f)).collect();
        a.beats = bars
            .iter()
            .enumerate()
            .map(|(i, &time)| Beat {
                time,
                measure: i as i32 + 1,
            })
            .collect();
        a
    }

    /// The intro riff of a song in F minor, in first position: index on fret 1, ring on 3, pinky on 4.
    #[test]
    fn a_riff_in_first_position_is_held_as_one_shape() {
        // D3, G1 + B4, D3, G1, B4, D3, B3, A1 (strings low E = 0)
        let bar = [
            (0.0, 2, 3),
            (0.6, 3, 1),
            (0.6, 4, 4),
            (0.9, 2, 3),
            (1.2, 3, 1),
            (1.5, 4, 4),
            (1.8, 2, 3),
            (2.1, 4, 3),
            (2.4, 1, 1),
        ];
        let mut notes: Vec<(f64, i32, i32)> = bar.to_vec();
        notes.extend(bar.iter().map(|&(t, s, f)| (t + 3.0, s, f)));
        let a = part(&notes, &[0.0, 3.0]);
        let holds = deduce(&a);
        assert_eq!(holds.len(), 1, "the bar repeats: one hold, {holds:#?}");
        let h = &holds[0];
        assert_eq!(h.pos, 1);
        assert_eq!(
            h.frets,
            vec![-1, 1, 3, 1, 4, -1],
            "B string: fret 4 twice, fret 3 once"
        );
        assert_eq!(h.fingers, vec![-1, 1, 3, 1, 4, -1]);
        assert_eq!(
            h.barre(),
            Some((1, 1, 1, 3)),
            "the index across the A to G strings"
        );
        let around: Vec<(usize, i32, i32)> = h.around().map(|p| (p.string, p.fret, p.finger)).collect();
        assert_eq!(
            around,
            vec![(4, 3, 2), (4, 3, 2)],
            "the B string's third fret: the middle (the ring holds the D string's 3rd, the pinky the B string's 4th)"
        );
        assert_eq!(h.notes.len(), 18);
        assert!(!h.name.is_empty());
        assert!(at(&holds, 2.0).is_some() && at(&holds, -1.0).is_none());
    }

    #[test]
    fn a_box_up_the_neck_puts_the_index_on_its_lowest_fret() {
        // an A minor pentatonic run at the fifth fret, then a jump to the 12th
        let a = part(
            &[
                (0.0, 0, 5),
                (0.2, 0, 8),
                (0.4, 1, 5),
                (0.6, 1, 7),
                (0.8, 2, 5),
                (1.0, 2, 7),
                (1.2, 3, 12),
                (1.4, 4, 13),
            ],
            &[0.0],
        );
        let holds = deduce(&a);
        assert_eq!(holds.len(), 2, "{holds:#?}");
        assert_eq!(holds[0].pos, 5);
        // (a scale run holds nothing: a position, one finger a fret, no barre and no chord name)
        assert!(holds[0].is_position() && holds[0].barre().is_none() && holds[0].name.is_empty());
        let finger = |fret: i32| holds[0].notes.iter().find(|p| p.fret == fret).map(|p| p.finger);
        assert_eq!(finger(5), Some(1), "index on the fifth");
        assert_eq!(finger(7), Some(3));
        assert_eq!(finger(8), Some(4));
        assert_eq!(holds[1].pos, 12);
        assert_eq!(holds[0].end, holds[1].start, "shown until the next one");
    }

    #[test]
    fn chords_change_the_hold_each_bar() {
        // C then Am then C again, a bar each, open position
        let mut a = part(&[], &[0.0, 2.0, 4.0]);
        let chord = |t: f64, frets: [i32; 6]| Chord {
            time: t,
            chord_id: 0,
            name: String::new(),
            notes: Vec::new(),
            techniques: Default::default(),
            sustain: 1.5,
            frets: frets.to_vec(),
            fingers: Vec::new(),
            high_density: false,
        };
        a.chords = vec![
            chord(0.0, [-1, 3, 2, 0, 1, 0]),
            chord(2.0, [-1, 0, 2, 2, 1, 0]),
            chord(4.0, [-1, 3, 2, 0, 1, 0]),
        ];
        let holds = deduce(&a);
        let names: Vec<&str> = holds.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, ["C", "Am", "C"], "{holds:#?}");
        assert_eq!(holds[0].frets, vec![-1, 3, 2, 0, 1, 0]);
        assert_eq!(
            holds[0].fingers,
            vec![-1, 3, 2, -1, 1, -1],
            "first position: a finger a fret"
        );
        assert_eq!(
            holds[1].fingers,
            vec![-1, -1, 2, 3, 1, -1],
            "Am: the second fret's two strings 2 and 3"
        );
        assert!(holds[1].barre().is_none());
    }

    #[test]
    fn shapes_get_the_fingers_players_use() {
        // E major, D major, an E-shape barre at the 5th (A), an A-shape barre at the 5th (D)
        assert_eq!(shape_fingers(&[0, 2, 2, 1, 0, 0], 1), [-1, 2, 3, 1, -1, -1]);
        assert_eq!(shape_fingers(&[-1, -1, 0, 2, 3, 2], 1), [-1, -1, -1, 1, 3, 2]);
        assert_eq!(shape_fingers(&[5, 7, 7, 6, 5, 5], 5), [1, 3, 4, 2, 1, 1]);
        assert_eq!(shape_fingers(&[-1, 5, 7, 7, 7, 5], 5), [-1, 1, 2, 3, 4, 1]);
        // a stretch wider than the box: a finger for each fret, not the pinky on two
        assert_eq!(shape_fingers(&[-1, 1, -1, 5, 6, -1], 1), [-1, 1, -1, 2, 3, -1]);
        // the index's fret on two strings with one ringing open between: no barre over it
        let (frets, fingers) = ([-1, 5, 0, 5, -1, -1], shape_fingers(&[-1, 5, 0, 5, -1, -1], 5));
        assert_eq!(fingers, [-1, 1, -1, 2, -1, -1]);
        assert!(barre_of(&frets, &fingers).is_none());
        assert!(
            barre_of(&frets, &[-1, 1, -1, 1, -1, -1]).is_none(),
            "nor the chart's"
        );
    }

    /// A chord part, a strum a beat (each its own chord event).
    fn strums(bars: &[f64], chords: &[(f64, [i32; 6])]) -> Arrangement {
        let mut a = part(&[], bars);
        a.chords = chords
            .iter()
            .map(|&(time, frets)| Chord {
                time,
                chord_id: 0,
                name: String::new(),
                notes: Vec::new(),
                techniques: Default::default(),
                sustain: 0.4,
                frets: frets.to_vec(),
                fingers: Vec::new(),
                high_density: false,
            })
            .collect();
        a
    }

    /// P53.1: shapes rooted on the 2nd fret are played with the index there, barring where needed.
    #[test]
    fn shapes_on_the_second_fret_put_the_index_there() {
        for (frets, fingers, name) in [
            ([2, 4, 4, 2, 2, 2], [1, 3, 4, 1, 1, 1], "F#m"),
            ([-1, 2, 4, 4, 3, 2], [-1, 1, 3, 4, 2, 1], "Bm"),
            ([-1, 2, 4, 4, 4, 2], [-1, 1, 2, 3, 4, 1], "B"),
            ([-1, 2, 4, 4, -1, -1], [-1, 1, 3, 4, -1, -1], "B5"),
            // open strings: still first position
            ([0, 2, 2, 0, 0, 0], [-1, 2, 3, -1, -1, -1], "Em"),
            ([-1, -1, 0, 2, 3, 2], [-1, -1, -1, 1, 3, 2], "D"),
        ] {
            let holds = deduce(&strums(&[0.0], &[(0.0, frets), (0.5, frets)]));
            assert_eq!(holds.len(), 1, "{name}");
            assert_eq!(holds[0].fingers, fingers, "{name}: {:?}", holds[0]);
            assert_eq!(holds[0].name, name);
        }
        let bm = &deduce(&strums(&[0.0], &[(0.0, [-1, 2, 4, 4, 3, 2])]))[0];
        assert_eq!((bm.pos, bm.barre()), (2, Some((2, 1, 1, 5))));
    }

    /// P53.1: under a capo, first position is the fret above it.
    #[test]
    fn under_a_capo_first_position_is_over_it() {
        let mut a = strums(&[0.0], &[(0.0, [-1, 0, 4, 4, 3, 0])]); // an Am shape, capo 2
        a.capo = 2;
        let h = &deduce(&a)[0];
        assert_eq!(h.pos, 3);
        assert_eq!(h.fingers, [-1, -1, 2, 3, 1, -1]);
        let mut a = strums(&[0.0], &[(0.0, [-1, 4, 3, 0, 2, 0])]); // a C shape, capo 1
        a.capo = 1;
        assert_eq!(deduce(&a)[0].fingers, [-1, 3, 2, -1, 1, -1]);
    }

    /// P53.1: two chords in a bar are two holds.
    #[test]
    fn a_chord_change_mid_bar_is_a_new_hold() {
        let (g, c) = ([3, 2, 0, 0, 0, 3], [-1, 3, 2, 0, 1, 0]);
        let a = strums(
            &[0.0, 2.0],
            &[(0.0, g), (0.5, g), (1.0, c), (1.5, c), (2.0, g), (2.5, g)],
        );
        let holds = deduce(&a);
        let names: Vec<&str> = holds.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, ["G", "C", "G"], "{holds:#?}");
        assert_eq!(holds[1].start, 1.0);
        // one string moving (A5 to A6, a boogie) stays one hold
        let (a5, a6) = ([-1, 0, 2, -1, -1, -1], [-1, 0, 4, -1, -1, -1]);
        let boogie = strums(&[0.0], &[(0.0, a5), (0.5, a6), (1.0, a5), (1.5, a6)]);
        assert_eq!(deduce(&boogie).len(), 1);
    }

    /// P53.1: a note around a shape doesn't take a finger holding another string.
    #[test]
    fn notes_around_a_shape_take_a_free_finger() {
        // open C, then the riff's high G on the high E string's 3rd: the pinky (the ring holds the A string's 3rd)
        let c = [-1, 3, 2, 0, 1, 0];
        let mut a = strums(&[0.0], &[(0.0, c), (1.0, c)]);
        a.notes = vec![Note::new(0.5, 5, 3)];
        let h = &deduce(&a)[0];
        assert_eq!(h.frets, c);
        let g = h.around().next().expect("the riff note");
        assert_eq!((g.string, g.fret, g.finger), (5, 3, 4));
        // the chart's G (2-1-x-x-x-3): a riff note on the D string's 3rd takes the pinky, not the middle on low E;
        // on the B string's 3rd, the high E's ring rolled over
        let mut a = part(&[(0.5, 2, 3), (0.8, 4, 3)], &[]);
        a.handshapes = vec![HandShape {
            start: 0.0,
            end: 2.0,
            name: "G".into(),
            frets: vec![3, 2, 0, 0, 0, 3],
            fingers: vec![2, 1, -1, -1, -1, 3],
            arpeggio: false,
        }];
        let h = &from_chart(&a)[0];
        assert_eq!((h.notes[0].finger, h.notes[1].finger), (4, 3));
        // a neighbouring string at the same fret: the same finger rolled over
        assert_eq!(
            around_finger(4, 2, 1, &[-1, -1, -1, 2, -1, -1], &[-1, -1, -1, 2, -1, -1]),
            2
        );
    }

    /// P53.9: a note on a string the shape holds at another fret doesn't take that string's finger.
    #[test]
    fn a_note_beside_a_held_fret_on_its_string_takes_another_finger() {
        // the pinky on the B string's 5th (clamped: index on 1): the 4th there is the ring, not the pinky again
        let (frets, fingers) = ([-1, -1, -1, -1, 5, -1], [-1, -1, -1, -1, 4, -1]);
        assert_eq!(around_finger(4, 4, 1, &frets, &fingers), 3);
        // the ring on the G string's 3rd: a 2 before it (a hammer-on from it) the middle
        let (frets, fingers) = ([-1, -1, -1, 3, -1, -1], [-1, -1, -1, 3, -1, -1]);
        assert_eq!(around_finger(3, 2, 1, &frets, &fingers), 2);
        // the index barring the 5th, the ring on the D string's 7th: its 8th the pinky
        let (frets, fingers) = ([5, 5, 7, -1, -1, -1], [1, 1, 3, -1, -1, -1]);
        assert_eq!(around_finger(2, 8, 5, &frets, &fingers), 4);
    }

    /// P53.9: power chords moving across the strings in one box are new holds.
    #[test]
    fn a_power_chord_moved_across_the_strings_is_a_new_hold() {
        let (e5, a5) = ([0, 2, 2, -1, -1, -1], [-1, 0, 2, 2, -1, -1]);
        let (g5, c5) = ([3, 5, 5, -1, -1, -1], [-1, 3, 5, 5, -1, -1]);
        for (x, y, names) in [(e5, a5, ["E5", "A5"]), (g5, c5, ["G5", "C5"])] {
            let holds = deduce(&strums(&[0.0], &[(0.0, x), (0.5, x), (1.0, y), (1.5, y)]));
            let got: Vec<&str> = holds.iter().map(|h| h.name.as_str()).collect();
            assert_eq!(got, names, "{holds:#?}");
            assert_eq!(holds[1].start, 1.0);
        }
        // a strum of only some of a chord's strings stays the same hold
        let c = [-1, 3, 2, 0, 1, 0];
        let part_of_c = [-1, -1, -1, 0, 1, 0];
        assert_eq!(
            deduce(&strums(&[0.0], &[(0.0, c), (0.5, part_of_c), (1.0, c)])).len(),
            1
        );
    }

    #[test]
    fn a_rest_lets_the_hand_go() {
        let a = part(&[(0.0, 2, 3), (0.5, 3, 2), (5.0, 2, 3), (5.5, 3, 2)], &[]);
        let holds = deduce(&a);
        assert_eq!(holds.len(), 2);
        assert!(holds[0].end < 5.0 && at(&holds, 4.0).is_none());
        assert_eq!(next(&holds, 4.0).map(|h| h.start), Some(5.0));
    }

    #[test]
    fn the_charts_shapes_keep_its_fingers() {
        let mut a = part(
            &[(1.0, 1, 3), (1.3, 2, 5), (1.6, 3, 5), (1.9, 4, 7), (3.0, 0, 3)],
            &[],
        );
        a.handshapes = vec![HandShape {
            start: 1.0,
            end: 2.5,
            name: "Cadd9".into(),
            frets: vec![-1, 3, 5, 5, 3, -1],
            fingers: vec![-1, 1, 3, 4, 1, -1],
            arpeggio: true,
        }];
        let holds = from_chart(&a);
        assert_eq!(holds.len(), 1);
        let h = &holds[0];
        assert_eq!((h.name.as_str(), h.pos, h.arpeggio), ("Cadd9", 3, true));
        assert_eq!(h.fingers, vec![-1, 1, 3, 4, 1, -1]);
        assert_eq!(h.barre(), Some((3, 1, 1, 4)));
        assert_eq!(h.notes.len(), 4, "the note at 3.0 s is after it");
        let b7 = h.notes.iter().find(|p| p.string == 4).unwrap();
        assert_eq!(
            (b7.fret, b7.finger),
            (7, 4),
            "off the shape: a finger a fret from the index (clamped)"
        );
        assert!(from_chart(&Arrangement::new("Lead")).is_empty());
    }

    #[test]
    fn an_open_string_under_a_capo_sounds_the_capo() {
        let opens = [40, 45, 50, 55, 59, 64];
        assert_eq!(midi_at(&opens, 1, 0, 0), 41);
        assert_eq!(midi_at(&opens, 1, 1, 3), 48);
        assert_eq!(midi_at(&opens, 0, 5, 0), 64);
    }
}
