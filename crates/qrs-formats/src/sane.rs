//! Numbers from a chart made safe to use (P61 round 2, H1). A chart's numbers end up as sizes, indexes and loop
//! bounds far from the parser (a note at 10^12 s asked the tone levelling for 160 TB, a string number of 2^31 the
//! tab for as many strings), so every parsed chart passes through here once: an item that's nowhere a song has
//! anything is left out, and a length or a knob past its range is pulled back into it. A real chart is well inside
//! every bound and comes through as it was.

use std::ops::RangeInclusive;

use crate::ladder::Ladder;
use crate::model::{Anchor, Arrangement, Chord, HandShape, Note};
use crate::package::ArrangementInfo;

/// Seconds: no song is near six hours; a little before 0 is left to a chart that leads in.
pub const MAX_TIME: f64 = 6.0 * 3600.0;
pub const MIN_TIME: f64 = -60.0;
/// The longest one note rings (s).
pub const MAX_SUSTAIN: f64 = 600.0;
/// Strings are numbered from 0; frets from the nut.
pub const MAX_STRINGS: i32 = 8;
/// (a byte in an sng; real charts hold an 80 and an anchor 75 frets wide)
pub const MAX_FRET: i32 = 127;
const FRETS: RangeInclusive<i32> = -1..=MAX_FRET;
/// Half steps of a bend or a string's tuning.
const MAX_STEPS: f64 = 48.0;
const MAX_BEND_POINTS: usize = 256;
const MAX_CENTS: f64 = 4800.0;
const MAX_NUMBER: i32 = 100_000;
/// Characters of a chord's name (copied into every chord that uses the shape).
pub const MAX_NAME: usize = 128;

pub fn name(s: &str) -> String {
    s.chars().take(MAX_NAME).collect()
}

/// A time a song can have.
pub fn time_ok(t: f64) -> bool {
    (MIN_TIME..=MAX_TIME).contains(&t)
}

/// `t` brought into range (not a number: 0).
pub fn time(t: f64) -> f64 {
    if t.is_nan() {
        0.0
    } else {
        t.clamp(MIN_TIME, MAX_TIME)
    }
}

/// A sustain or a length (s).
pub fn length(x: f64) -> f64 {
    if x.is_finite() {
        x.clamp(0.0, MAX_SUSTAIN)
    } else {
        0.0
    }
}

fn within(x: f64, max: f64) -> f64 {
    if x.is_finite() { x.clamp(-max, max) } else { 0.0 }
}

fn or_none(x: i32, range: RangeInclusive<i32>) -> i32 {
    if range.contains(&x) { x } else { -1 }
}

fn note(n: &mut Note) -> bool {
    if !(time_ok(n.time) && (0..MAX_STRINGS).contains(&n.string) && FRETS.contains(&n.fret)) {
        return false;
    }
    n.sustain = length(n.sustain);
    n.slide_to = or_none(n.slide_to, FRETS);
    n.slide_unpitch_to = or_none(n.slide_unpitch_to, FRETS);
    n.bend = within(n.bend, MAX_STEPS);
    n.finger = or_none(n.finger, -1..=5);
    n.bend_curve.truncate(MAX_BEND_POINTS);
    n.bend_curve.retain(|p| time_ok(p.0));
    for p in &mut n.bend_curve {
        p.1 = within(p.1, MAX_STEPS);
    }
    true
}

/// A chord shape: a fret or finger per string.
fn shape(v: &mut Vec<i32>) {
    v.truncate(MAX_STRINGS as usize);
    for x in v {
        *x = or_none(*x, FRETS);
    }
}

fn chord(c: &mut Chord) -> bool {
    if !time_ok(c.time) {
        return false;
    }
    c.sustain = length(c.sustain);
    c.notes.truncate(2 * MAX_STRINGS as usize);
    c.notes.retain_mut(note);
    shape(&mut c.frets);
    shape(&mut c.fingers);
    true
}

/// (an end of infinity is a ladder's "to the next anchor", kept)
fn anchor(a: &mut Anchor) -> bool {
    if !time_ok(a.start) {
        return false;
    }
    if a.end != f64::INFINITY {
        a.end = time(a.end);
    }
    a.fret = a.fret.clamp(0, MAX_FRET);
    a.width = a.width.clamp(0, MAX_FRET);
    true
}

fn hand(h: &mut HandShape) -> bool {
    if !time_ok(h.start) {
        return false;
    }
    h.end = time(h.end);
    shape(&mut h.frets);
    shape(&mut h.fingers);
    true
}

fn tuning(v: &mut Vec<i32>) {
    v.truncate(MAX_STRINGS as usize);
    for x in v {
        *x = (*x).clamp(-(MAX_STEPS as i32), MAX_STEPS as i32);
    }
}

fn densities(v: &mut Vec<f32>) {
    v.truncate(crate::limits::MAX_LEVELS);
    for x in v {
        *x = x.clamp(0.05, 100.0);
    }
}

/// A parsed part.
pub fn arrangement(a: &mut Arrangement) {
    a.notes.retain_mut(note);
    a.chords.retain_mut(chord);
    a.anchors.retain_mut(anchor);
    a.handshapes.retain_mut(hand);
    a.beats.retain(|b| time_ok(b.time));
    for b in &mut a.beats {
        b.measure = b.measure.clamp(-1, MAX_NUMBER);
    }
    a.sections.retain(|s| time_ok(s.start));
    for s in &mut a.sections {
        s.end = time(s.end);
        s.number = s.number.clamp(-1, MAX_NUMBER);
    }
    a.tones.retain(|t| time_ok(t.time));
    a.dna.retain(|d| time_ok(d.0));
    a.events.retain(|e| time_ok(e.0));
    a.showlights.retain(|s| time_ok(s.time));
    a.phrases.retain(|&t| time_ok(t));
    tuning(&mut a.tuning);
    a.capo = a.capo.clamp(0, MAX_FRET);
    a.cent_offset = within(a.cent_offset, MAX_CENTS);
    a.song_length = time(a.song_length).max(0.0);
    densities(&mut a.visual_density);
}

/// A part's difficulty ladder. No phrase or level is left out (they're counted by position).
pub fn ladder(l: &mut Ladder) {
    for p in &mut l.phrases {
        p.start = time(p.start);
        p.end = time(p.end);
        for level in &mut p.levels {
            level.notes.retain_mut(note);
            level.chords.retain_mut(chord);
            level.anchors.retain_mut(anchor);
            level.handshapes.retain_mut(hand);
        }
    }
}

/// What a song's manifest says of a part.
pub fn info(a: &mut ArrangementInfo) {
    tuning(&mut a.tuning);
    a.capo = a.capo.clamp(0, MAX_FRET);
    a.song_length = time(a.song_length).max(0.0);
    a.cent_offset = within(a.cent_offset, MAX_CENTS);
    densities(&mut a.visual_density);
}
