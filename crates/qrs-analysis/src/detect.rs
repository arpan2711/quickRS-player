//! Note detection and scoring against the chart. Port of rsplay/detect.py (same thresholds).
//!
//! Each note (or chord) in the chart becomes a NoteGroup. A pluck is found by the engine's onset detector; the
//! audio just after it is checked for the expected pitches (fundamental or 2nd harmonic of every expected note).
//! Hammer-ons, pull-offs and taps don't make a clear pluck, so for those the live signal is checked directly.
//! A chord (D46, new in quickRS) counts with half its notes, as RS's do: see `need` and `group_matches_in`.
//!
//! Judgement, relative to the chart time:
//!   |dt| <= PERFECT   hit   (green)
//!   dt  >  PERFECT    late  (yellow)
//!   dt  < -PERFECT    early (yellow)
//!   nothing by +LATE  miss  (red)
//! PERFECT is real (wall-clock) time at every playback speed, as a take's report counts it (D30): half speed doesn't
//! double it (`Scorer::set_speed`). EARLY and LATE, which decide whether a note counts at all, stay in chart time.
//!
//! A song tuned off A440 (its `cent_offset`) is heard at its own tuning and at concert pitch, whichever the player
//! tuned to; a whole octave in the offset (-1200) lets the note be played as written or an octave away.
//!
//! Note by note (P15.2, new in quickRS): the player holds the song at a note still to be played and `wait_on`
//! checks every pluck against that note alone, whenever it came, until one is right.
//!
//! Bass mode (P32.3, D89): `Scorer::set_instrument` with a bass reads every note over `window_for_inst`'s bass
//! window, judges a single note by the chord's tests (`explain_bass`), and on a guitar part also takes the note an
//! octave down (a bass's 2nd harmonic is the guitar's note).
//! A guitar on a bass part needs nothing new: its note an octave up is the bass note's 2nd harmonic, which
//! `notes_present` already takes. With a guitar (the default) nothing here differs from before.

use std::collections::{BTreeSet, HashMap, HashSet};

use qrs_formats::model::{Arrangement, Note, Techs, sounding_fret};

use crate::instrument::Instrument;
use crate::pitch::midi_to_hz;
use crate::spectrum::{Spectra, median};

pub const EARLY: f64 = 0.20;
pub const LATE: f64 = 0.35;
/// How long after its time (s, of the input as played) a hammer-on, pull-off, tap or slide's target is listened for
/// without a pluck. Looked for every 20 ms, a note a fret off was found more the longer it was looked for: on real
/// takes with the chart moved a fret, wrong single notes credited 412 -> 358 of 2114 against `LATE` (0.35), for 4 of
/// 1192 right ones, none held-out (before that tuning was learned, 0.25 blocked 18 for none, 0.15 102 for 13).
pub const LEGATO_LATE: f64 = 0.2;
pub const PERFECT: f64 = 0.10;
/// Seconds past `LATE` a note's miss waits for a pluck in its window whose audio hasn't arrived yet.
pub const IN_FLIGHT: f64 = 0.25;
/// Seconds after the pluck before analysing (skips the pick noise).
pub const ATTACK_SKIP: f64 = 0.015;

/// The score multiplier for a streak: x2 at 10 notes, x3 at 20, x4 from 30 (the streak tiers' first steps, D113).
pub fn multiplier(streak: u32) -> u32 {
    (1 + streak / 10).min(4)
}
const LEGATO: Techs = Techs(Techs::HAMMER_ON.0 | Techs::PULL_OFF.0 | Techs::TAP.0);
/// Natural harmonic fret → semitones above the open string.
pub const HARMONIC_SEMITONES: [(i32, i32); 9] = [
    (12, 12),
    (7, 19),
    (19, 19),
    (5, 24),
    (24, 24),
    (4, 28),
    (9, 28),
    (16, 28),
    (3, 31),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Judgement {
    Hit,
    Late,
    Early,
    Miss,
}

impl Judgement {
    pub fn points(self) -> u32 {
        match self {
            Judgement::Hit => 100,
            Judgement::Late | Judgement::Early => 50,
            Judgement::Miss => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NoteGroup {
    pub t: f64,
    pub midis: Vec<i32>,
    pub strings: Vec<i32>,
    pub muted: bool,
    pub legato: bool,
    pub state: Option<Judgement>,
    pub dt: f64,
    /// Wall time (seconds, the app's clock) of the judgement, for hit/miss animations.
    pub judged_wall: f64,
    pub last_check: f64,
    /// Pitches one of the previous two groups also had.
    pub repeats: HashSet<i32>,
    /// Pitches of the previous two groups (may still be sounding).
    pub ringing: Vec<i32>,
    /// Each pitch's bend (semitones, rounded; 0 unbent), beside `midis`: the note may be heard anywhere on its way.
    pub bends: Vec<i32>,
    /// When its longest note stops sounding (chart time: its time plus its sustain).
    pub end: f64,
    /// Whether a note's pitch moves while it sounds: a bend, a slide or vibrato.
    pub moves: bool,
}

/// Seconds after a moving note's sustain that its pitch may still be off (a bend let down, a slide's ring).
pub const MOVING_TAIL: f64 = 0.3;

/// Seconds apart under which a legato note (no pluck of its own) yields a pluck to the picked note before it, and
/// how much further it's taken to be (`Scorer::candidates`).
const LEGATO_YIELD: f64 = 0.1;

/// Whether a note whose pitch moves (`NoteGroup::moves`) is sounding at chart time `now`, or ended under
/// `MOVING_TAIL` ago: the tuner's reading then isn't the guitar's tuning (the out-of-tune warning skips it).
pub fn pitch_moving(groups: &[NoteGroup], now: f64) -> bool {
    let b = groups.partition_point(|g| g.t <= now);
    groups[..b].iter().any(|g| g.moves && g.end + MOVING_TAIL >= now)
}

/// A note's bend in semitones (rounded), its pre-bend included.
fn bend_steps(n: &Note) -> i32 {
    let pre = n.bend_curve.iter().map(|&(_, s)| s).fold(0.0, f64::max);
    n.bend.max(pre).round().max(0.0) as i32
}

/// The pitch a chart note sounds (MIDI; a natural harmonic sounds above its fret). `capo`: the part's capo (P54.14:
/// an open string under it sounds the capo's fret, a natural harmonic its node above the capo; fretted notes are
/// charted from the nut).
pub fn note_midi(opens: &[i32], capo: i32, n: &Note) -> i32 {
    let base = opens
        .get(n.string.max(0) as usize)
        .or(opens.last())
        .copied()
        .unwrap_or(40);
    let capo = capo.max(0);
    if n.has(Techs::HARMONIC)
        && let Some(&(_, s)) = HARMONIC_SEMITONES.iter().find(|(f, _)| *f == n.fret - capo)
    {
        return base + capo + s;
    }
    base + sounding_fret(capo, n.fret)
}

pub fn build_groups(arr: &Arrangement) -> Vec<NoteGroup> {
    let opens = arr.open_string_midi();
    let midi = |n: &Note| note_midi(&opens, arr.capo, n);
    let mut events: Vec<(f64, Vec<&Note>, Techs)> = Vec::new();
    for n in &arr.notes {
        events.push((n.time, vec![n], n.techniques));
    }
    for c in &arr.chords {
        if !c.notes.is_empty() {
            events.push((c.time, c.notes.iter().collect(), c.techniques));
        }
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut groups: Vec<NoteGroup> = Vec::new();
    // each string's last note: its time, and whether it links on to the next (a slide's or a bend's held note: the
    // next one on the string isn't picked)
    let mut last: HashMap<i32, (f64, bool)> = HashMap::new();
    // each group's pitched notes with their strings, for what can still be ringing at the next ones
    let mut pitched: Vec<Vec<(i32, i32)>> = Vec::new();
    for (t, notes, techs) in events {
        let notes: Vec<&Note> = notes.into_iter().filter(|n| !n.has(Techs::IGNORE)).collect();
        if notes.is_empty() || techs.has(Techs::IGNORE) {
            continue;
        }
        let merge = groups
            .last()
            .is_some_and(|g| (g.t - t).abs() < 0.015 && g.state.is_none());
        if !merge {
            groups.push(NoteGroup {
                t,
                midis: vec![],
                strings: vec![],
                muted: true,
                legato: false,
                state: None,
                dt: 0.0,
                judged_wall: 0.0,
                last_check: -1.0,
                repeats: HashSet::new(),
                ringing: vec![],
                bends: vec![],
                end: t,
                moves: false,
            });
            pitched.push(vec![]);
        }
        let g = groups.last_mut().unwrap();
        let on = pitched.last_mut().unwrap();
        for n in notes {
            let tech = n.techniques | techs;
            g.end = g.end.max(n.time + n.sustain);
            if tech.has(Techs::BEND)
                || tech.has(Techs::SLIDE)
                || tech.has(Techs::UNPITCHED_SLIDE)
                || tech.has(Techs::VIBRATO)
                || n.bend > 0.0
            {
                g.moves = true;
            }
            if !tech.has(Techs::FRET_HAND_MUTE) {
                g.muted = false;
                g.midis.push(midi(n));
                on.push((midi(n), n.string));
                g.bends.push(if tech.has(Techs::BEND) || n.bend > 0.0 {
                    bend_steps(n)
                } else {
                    0
                });
            }
            let linked = last
                .get(&n.string)
                .is_some_and(|&(t0, link)| link && n.time - t0 < 2.0 && n.time > t0);
            last.insert(n.string, (n.time, tech.has(Techs::LINK_NEXT)));
            if !(tech & LEGATO).is_empty() || linked {
                g.legato = true;
            }
            g.strings.push(n.string);
        }
    }
    // ringing: the notes of the two groups before, but not on a string this group plays (picking or fretting it
    // stops the note it had), and on the other strings the lower notes each played in the last `DROP_BACK` s;
    // repeats: this group's pitches among the two groups', on any string
    for i in 0..groups.len() {
        let before = &pitched[i.saturating_sub(2)..i];
        let recent: BTreeSet<i32> = before.iter().flatten().map(|&(m, _)| m).collect();
        let own: HashSet<i32> = groups[i].midis.iter().copied().collect();
        let mine = groups[i].strings.clone();
        let mut ringing: BTreeSet<i32> = before
            .iter()
            .flatten()
            .filter(|(m, s)| !own.contains(m) && !mine.contains(s))
            .map(|&(m, _)| m)
            .collect();
        // each other string's notes in the window, newest first (None: a fret-hand mute, which stops the string)
        let mut by_string: HashMap<i32, Vec<Option<i32>>> = HashMap::new();
        let mut j = i;
        while j > 0 && groups[i].t - groups[j - 1].t <= DROP_BACK {
            j -= 1;
            for &st in groups[j].strings.iter().filter(|st| !mine.contains(st)) {
                let m = pitched[j].iter().find(|&&(_, s2)| s2 == st).map(|&(m, _)| m);
                by_string.entry(st).or_default().push(m);
            }
        }
        for notes in by_string.values() {
            let Some(&Some(last)) = notes.first() else {
                continue;
            };
            for m in notes[1..]
                .iter()
                .map_while(|&m| m)
                .filter(|&m| m < last && !own.contains(&m))
            {
                ringing.insert(m);
            }
        }
        groups[i].ringing = ringing.into_iter().collect();
        groups[i].repeats = if i == 0 {
            HashSet::new()
        } else {
            own.iter().filter(|m| recent.contains(m)).copied().collect()
        };
    }
    // a rake's notes after a note sound in its window too (see `RAKE`), and so do a quick hammer-on's or pull-off's:
    // they aren't foreign to it
    for i in 0..groups.len() {
        let mut j = i + 1;
        while j < groups.len()
            && (raked(&groups[j - 1], &groups[j]) || groups[j].legato)
            && groups[j].t - groups[i].t < 0.1
        {
            let next = groups[j].midis.clone();
            groups[i].ringing.extend(next);
            j += 1;
        }
    }
    groups
}

/// How far back (s) a string's lower notes may still sound at a note on another string: a finger left on a lower
/// fret drops the string back to that note, unpicked, when the higher finger lifts to move on (Rush's The Camera
/// Eye: the A string's F#3 fell to the F3 under it at each pick of the D string, and the F3 failed the D string's
/// note as a wrong one; 17 right notes of 211 there). Measured on real takes with the chart a fret off: wrong single
/// notes credited +7 of 2114, right ones +4 of 919 on four songs never tuned on (+4 wrong of 1691); 0.6 s caught
/// none of the 17, 1.5 s only more wrong ones. A string's own earlier notes higher than its last, or all of them
/// (+10 wrong), weren't worth it.
pub const DROP_BACK: f64 = 1.0;

/// Whether `b` follows `a` as the next note of a rake (see `RAKE`). A rake's strings may be muted (charted
/// fret-hand mutes raked into the note): those have a string but no pitch.
fn raked(a: &NoteGroup, b: &NoteGroup) -> bool {
    b.t - a.t < RAKE && one_string(a) && one_string(b) && !b.strings.iter().any(|s| a.strings.contains(s))
}

/// A single note, or a single muted string.
fn one_string(g: &NoteGroup) -> bool {
    g.strings.len() == 1 && g.midis.len() <= 1
}

/// The first bin of the band `f` ± `tol`: rounded up, so the band starts inside it. Rounded down, it reached a
/// whole bin under the band: 70-90 cents under a low string's note, onto the peak of the note a fret lower.
fn band_lo(binhz: f64, f: f64, tol: f64) -> usize {
    ((f * (1.0 - tol) / binhz).ceil() as usize).min((f / binhz).round() as usize)
}

fn peak(mag: &[f64], binhz: f64, f: f64, tol: f64) -> f64 {
    let lo = band_lo(binhz, f, tol);
    let hi = ((f * (1.0 + tol) / binhz) as usize).saturating_add(1);
    if hi >= mag.len() || lo < 1 {
        return 0.0;
    }
    mag[lo..hi].iter().copied().fold(0.0, f64::max)
}

/// As `peak`, but only a peak that is a local maximum (the band's loudest bin is higher than the bins either side of
/// it, even outside the band): a louder note a semitone away has a skirt reaching into the band (an 85 ms window's
/// main lobe is +-24 Hz, more than a semitone below 400 Hz), a skirt that `peak` alone takes for the note.
fn sharp_peak(mag: &[f64], binhz: f64, f: f64, tol: f64) -> f64 {
    let lo = band_lo(binhz, f, tol);
    let hi = ((f * (1.0 + tol) / binhz) as usize).saturating_add(1);
    if hi.saturating_add(1) >= mag.len() || lo < 2 {
        return 0.0;
    }
    let (i, &p) = mag[lo..hi]
        .iter()
        .enumerate()
        .fold((0, &0.0), |b, (i, v)| if *v > *b.1 { (i, v) } else { b });
    let i = lo + i;
    if mag[i - 1] <= p && mag[i + 1] <= p {
        p
    } else {
        0.0
    }
}

/// How many of the expected notes are audibly present in `x`. With `before` (the audio just before the pluck), a
/// note only counts if it got louder at the pluck, so a previous note still ringing doesn't count as the new one;
/// pitches in `repeats` (the chart plays the same pitch again) skip that test.
pub fn notes_present(
    sp: &mut Spectra,
    x: &[f32],
    rate: u32,
    midis: &[i32],
    before: Option<&[f32]>,
    repeats: &HashSet<i32>,
) -> usize {
    let (mag, binhz) = sp.spectrum(x, rate);
    let prev = before
        .filter(|b| b.len() == x.len())
        .map(|b| sp.spectrum(b, rate).0);
    notes_present_in(&mag, binhz, midis, prev.as_deref(), repeats)
}

/// `notes_present` on spectra already made (`Spectra::spectrum` of the window and of the one before it).
pub fn notes_present_in(
    mag: &[f64],
    binhz: f64,
    midis: &[i32],
    prev: Option<&[f64]>,
    repeats: &HashSet<i32>,
) -> usize {
    let Some(level) = Level::of(mag, binhz) else {
        return 0;
    };
    midis
        .iter()
        .filter(|&&m| level.present(mag, binhz, m, prev, repeats.contains(&m), true))
        .count()
}

/// Whether one expected pitch (fundamental or 2nd harmonic) stands out of `mag` (and, with `prev` and not a
/// `repeat`, got louder than it was).
pub fn note_present_in(mag: &[f64], binhz: f64, m: i32, prev: Option<&[f64]>, repeat: bool) -> bool {
    Level::of(mag, binhz).is_some_and(|l| l.present(mag, binhz, m, prev, repeat, true))
}

/// As `note_present_in`, by the fundamental alone (a chord's note an octave or a fifth above another has its 2nd
/// harmonic among the other's partials, so this is the test of whether that string sounded).
pub fn fundamental_present_in(mag: &[f64], binhz: f64, m: i32, prev: Option<&[f64]>, repeat: bool) -> bool {
    Level::of(mag, binhz).is_some_and(|l| l.present(mag, binhz, m, prev, repeat, false))
}

/// How much of the spectrum's strongest peak a struck-again chord tone's own peak may be down to (`RINGING_SHARE`).
pub const RINGING_SHARE: f64 = 0.04;

/// Whether a chord's note `m`, struck again while it was still ringing (a quick repeat of the same chord), has a
/// peak of its own at its fundamental (or, under 100 Hz, its 2nd harmonic): a local maximum, so not another note's
/// skirt, with `RINGING_SHARE` of the strongest peak instead of `present`'s 0.12. Its lowest string is the weakest
/// of a quick strum in a distorted tone (the take analysis found its D3 and A2 at 4-10% of the strongest partial in
/// the strikes right after the first, 18-30% in the first), and its note is a clean peak where nothing sounds
/// instead (no local maximum at all).
pub fn fundamental_ringing_in(mag: &[f64], binhz: f64, m: i32) -> bool {
    let Some(level) = Level::of(mag, binhz) else {
        return false;
    };
    let f = midi_to_hz(m as f64);
    let p = sharp_peak(mag, binhz, f, 0.03).max(if f < 100.0 {
        sharp_peak(mag, binhz, 2.0 * f, 0.03)
    } else {
        0.0
    });
    p >= RINGING_SHARE * level.reference && p >= 8.0 * level.floor
}

/// A spectrum's strongest peak and median (35 Hz to 5 kHz), for the presence test.
struct Level {
    reference: f64,
    floor: f64,
}

impl Level {
    fn of(mag: &[f64], binhz: f64) -> Option<Level> {
        let lo = (35.0 / binhz) as usize;
        let hi = ((5000.0 / binhz) as usize).min(mag.len());
        let band = &mag[lo.min(hi)..hi];
        let reference = band.iter().copied().fold(0.0, f64::max);
        (reference > 0.0).then(|| Level {
            reference,
            floor: median(band),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn present_as(
        &self,
        mag: &[f64],
        binhz: f64,
        m: i32,
        prev: Option<&[f64]>,
        repeat: bool,
        second: bool,
        sharp: bool,
        sharp_before: bool,
    ) -> bool {
        let f = midi_to_hz(m as f64);
        let at = |v: &[f64], f: f64| {
            if sharp {
                sharp_peak(v, binhz, f, 0.03)
            } else {
                peak(v, binhz, f, 0.03)
            }
        };
        let p = at(mag, f).max(if second { at(mag, 2.0 * f) } else { 0.0 });
        let h2 = |v: &[f64]| {
            if second {
                peak(v, binhz, 2.0 * f, 0.03)
            } else {
                0.0
            }
        };
        if p < 0.12 * self.reference || p < 4.0 * self.floor {
            return false;
        }
        if let Some(prev) = prev
            && !repeat
        {
            // (a bass, D176: the note before's skirt, a whole tone away and inside the window's main lobe, isn't this
            // note having rung already)
            let q = if sharp_before {
                sharp_peak(prev, binhz, f, 0.03).max(if second {
                    sharp_peak(prev, binhz, 2.0 * f, 0.03)
                } else {
                    0.0
                })
            } else {
                peak(prev, binhz, f, 0.03).max(h2(prev))
            };
            // the fundamental and the 2nd harmonic may each show the rise on its own: a note still ringing can fill
            // one band before the pluck (a C4's 3rd harmonic is a G4's 2nd), hiding a soft note's rise in the other
            let band = |v: &[f64], f: f64, sh: bool| {
                if sh {
                    sharp_peak(v, binhz, f, 0.03)
                } else {
                    peak(v, binhz, f, 0.03)
                }
            };
            let rose = |f: f64| {
                let (a, b) = (band(mag, f, sharp), band(prev, f, sharp_before));
                a >= 1.2 * b && a >= 0.5 * p
            };
            if p < 1.2 * q && !rose(f) && !(second && rose(2.0 * f)) {
                return false;
            }
        }
        true
    }

    fn present(
        &self,
        mag: &[f64],
        binhz: f64,
        m: i32,
        prev: Option<&[f64]>,
        repeat: bool,
        second: bool,
    ) -> bool {
        self.present_as(mag, binhz, m, prev, repeat, second, false, false)
    }
}

/// Share of the strong peaks the expected notes may fail to explain (a single note; a bass's chords; a guitar's chords
/// by `chord_beats_neighbours` since 2026-12-01). 0.25 (was 0.2): a player's song takes had right
/// chords at 0.2-0.25 (+6 of 326 live); "shape a string over" false accepts 11% -> 16% on the bench. 0.3 and up let
/// clearly different chords through.
pub const FOREIGN_MAX: f64 = 0.25;
const PEAK_FRAC: f64 = 0.15;
const HARMONIC_TOL: f64 = 0.025;
/// Hz; wrong notes show up clearly below this.
const FOREIGN_TOP: f64 = 1200.0;

/// Share (by magnitude) of the strong spectral peaks that are not a harmonic of any expected note (or a sum of
/// two expected fundamentals, which distortion makes). A wrong fret or chord shape puts strong peaks there.
pub fn foreign_share(sp: &mut Spectra, x: &[f32], rate: u32, midis: &[i32], ringing: &[i32]) -> f64 {
    let (mag, binhz) = sp.spectrum(x, rate);
    foreign_share_in(&mag, binhz, midis, ringing)
}

/// `foreign_share` on a spectrum already made.
pub fn foreign_share_in(mag: &[f64], binhz: f64, midis: &[i32], ringing: &[i32]) -> f64 {
    foreign_impl(mag, binhz, midis, ringing, None)
}

/// Bin `j`'s peak position in bins, refined by a parabola through the log magnitudes of it and its neighbours (a
/// Hann window's peak is close to a parabola in dB): the bin grid alone is up to 30 cents out on a low string.
fn refined_bin(mag: &[f64], j: usize) -> f64 {
    if j == 0 || j + 1 >= mag.len() {
        return j as f64;
    }
    let (a, b, c) = (
        mag[j - 1].max(1e-30).ln(),
        mag[j].max(1e-30).ln(),
        mag[j + 1].max(1e-30).ln(),
    );
    let den = a - 2.0 * b + c;
    if den < 0.0 {
        j as f64 + (0.5 * (a - c) / den).clamp(-0.5, 0.5)
    } else {
        j as f64
    }
}

/// Where note `f0`'s harmonic series really is: from the loudest true peak within 3% of its fundamental, or of its
/// 2nd harmonic (halved), whichever is louder; `f0` itself if neither has one. A guitar 30-40 cents out, or a note
/// struck hard and still sharp, has its upper harmonics outside `HARMONIC_TOL` of the in-tune ones.
fn tuned_f0(mag: &[f64], binhz: f64, f0: f64) -> f64 {
    let at = |f: f64| -> Option<(f64, f64)> {
        let lo = band_lo(binhz, f, 0.03).max(2);
        let hi = (f * 1.03 / binhz) as usize;
        if hi + 1 >= mag.len() || lo >= hi {
            return None;
        }
        let i = (lo..=hi).max_by(|&a, &b| mag[a].total_cmp(&mag[b]))?;
        if i == lo || i == hi || mag[i] <= mag[i - 1] || mag[i] < mag[i + 1] {
            return None; // the band's edge: the skirt of a note outside it
        }
        Some((refined_bin(mag, i) * binhz / f, mag[i]))
    };
    let r = match (at(f0), at(2.0 * f0)) {
        (Some(x), Some(y)) => {
            if x.1 >= y.1 {
                x.0
            } else {
                y.0
            }
        }
        (Some(x), None) | (None, Some(x)) => x.0,
        _ => 1.0,
    };
    f0 * r.clamp(0.97, 1.03)
}

/// The foreign share; with `prev` (the spectrum before the pluck), a peak that only a ringing note explains counts
/// as foreign if it got louder at the pluck (it was struck again: the previous chord played instead of this one).
/// Each note's harmonics are placed from where it really sounds (`tuned_f0`), and each peak at its refined frequency.
fn foreign_impl(mag: &[f64], binhz: f64, midis: &[i32], ringing: &[i32], prev: Option<&[f64]>) -> f64 {
    let lo = (60.0 / binhz) as usize;
    let hi = ((FOREIGN_TOP / binhz) as usize).min(mag.len());
    if hi <= lo + 2 {
        return 0.0;
    }
    let band = &mag[lo..hi];
    let bmax = band.iter().copied().fold(0.0, f64::max);
    if bmax <= 0.0 {
        return 0.0;
    }
    let floor = median(band);
    let thresh = (PEAK_FRAC * bmax).max(8.0 * floor);
    let mut idx: Vec<usize> = (1..band.len() - 1)
        .filter(|&i| band[i] > band[i - 1] && band[i] >= band[i + 1] && band[i] >= thresh)
        .collect();
    if idx.is_empty() {
        return 0.0;
    }
    // the 12 strongest (numpy argsort reversed: ties keep the later index first)
    idx.sort_by(|&a, &b| band[b].total_cmp(&band[a]).then(b.cmp(&a)));
    idx.truncate(12);
    let own = midis.len();
    let base: Vec<f64> = midis
        .iter()
        .chain(ringing)
        .map(|&m| tuned_f0(mag, binhz, midi_to_hz(m as f64)))
        .collect();
    // (centre, tolerance, made only by ringing notes)
    let mut centres: Vec<(f64, f64, bool)> = Vec::new();
    for (k, &f0) in base.iter().enumerate() {
        let hs = (FOREIGN_TOP * 1.05 / f0) as usize;
        for h in 1..=hs {
            let f = h as f64 * f0;
            centres.push((f, (f * HARMONIC_TOL).min(0.25 * f0), k >= own));
        }
    }
    for (ka, &a) in base.iter().enumerate() {
        for (kb, &b) in base.iter().enumerate() {
            centres.push((a + b, (a + b) * HARMONIC_TOL, ka >= own && kb >= own));
        }
    }
    let (mut total, mut foreign) = (0.0, 0.0);
    for &i in &idx {
        let f = refined_bin(mag, i + lo) * binhz;
        let w = band[i];
        total += w;
        let mut by_own = false;
        let mut by_ringing = false;
        for &(c, t, rung) in &centres {
            if (f - c).abs() < t {
                if rung {
                    by_ringing = true;
                } else {
                    by_own = true;
                }
            }
        }
        let explained = by_own
            || (by_ringing
                && prev.is_none_or(|prev| {
                    let j = i + lo;
                    let q = prev[j.saturating_sub(2)..(j + 3).min(prev.len())]
                        .iter()
                        .copied()
                        .fold(0.0, f64::max);
                    w < 1.5 * q
                }));
        if !explained {
            foreign += w;
        }
    }
    if total > 0.0 { foreign / total } else { 0.0 }
}

/// How many of a group's pitches must sound (D46). A single note: itself; two (a double stop, a power chord's root
/// and fifth): both; a chord of three or more: half of them, at least two. RS counts a chord whose strings
/// weren't all struck (its developers eased off requiring every note; players get chords with a few strings), and
/// a strum's upstroke often catches only the top two or three strings.
pub fn need(g: &NoteGroup) -> usize {
    let n = g.midis.len();
    if n <= 2 { n.max(1) } else { n.div_ceil(2).max(2) }
}

/// Whether a group sounds, on spectra already made. A single note (port of rsplay/detect.py): present (and got louder),
/// no more than `FOREIGN_MAX` of the strong peaks unexplained, and stronger than its neighbours (`beats_neighbours`).
/// A chord (D46): `need` of its pitches present (and got louder, unless the chord before had them), each a real peak
/// rather than the skirt of a note a semitone away, and its shape stronger than the same shape moved
/// (`chord_beats_neighbours`).
pub fn group_matches_in(mag: &[f64], binhz: f64, g: &NoteGroup, prev: Option<&[f64]>) -> bool {
    explain(mag, binhz, g, prev).ok
}

/// The live test of a guitar's group: `group_matches_in`, else a bent note anywhere on its way up (pre-bends too).
/// On a perfect synth take of a lead part with bends, rakes and let-ring (Boston's Feelin' Satisfied) single notes
/// went 283 -> 312 of 318 with these, the rakes (`RAKE`) and linked notes. A retest of single notes on what got
/// louder at the pluck (the take report's test) was dropped in the 2026-11-28 audit: on the players' takes it earned
/// 4 right notes for 39 wrong ones in the null tests (the chart a fret off), with `again` (see `enough`).
pub fn live_matches_in(mag: &[f64], binhz: f64, g: &NoteGroup, prev: Option<&[f64]>) -> bool {
    if group_matches_in(mag, binhz, g, prev) {
        return true;
    }
    let top = g.bends.iter().copied().max().unwrap_or(0);
    if top == 0 {
        return false;
    }
    (1..=top).any(|k| {
        let mut b = g.clone();
        for (i, &m) in g.midis.iter().enumerate() {
            let bend = g.bends.get(i).copied().unwrap_or(0);
            b.midis[i] = m + k.min(bend);
            // the bend's other steps are its own smear, not foreign
            b.ringing
                .extend((0..=bend).map(|j| m + j).filter(|&p| p != b.midis[i]));
        }
        group_matches_in(mag, binhz, &b, prev)
    })
}

/// What `group_matches_in` saw (and the chord bench prints: `quickrs-cli chords --why`).
#[derive(Clone, Debug, PartialEq)]
pub struct Verdict {
    pub expected: usize,
    pub need: usize,
    /// Expected pitches present (and got louder).
    pub present: usize,
    pub foreign: f64,
    /// A guitar's chord that passed the other tests: `second_string` (None: no test could tell).
    pub second: Option<f64>,
    pub ok: bool,
}

impl Verdict {
    pub fn describe(&self) -> String {
        format!(
            "{} {}/{} present, need {}, foreign {:.2}{}",
            if self.ok { "yes" } else { "no" },
            self.present,
            self.expected,
            self.need,
            self.foreign,
            match self.second {
                Some(w) if w < SECOND_STRING_MIN => format!(", one string alone ({w:.3})"),
                Some(w) => format!(", second string {w:.3}"),
                None => String::new(),
            }
        )
    }
}

/// The group's pitches that are present (and got louder, unless a repeat), as `group_matches_in` counts them, each a real
/// peak when `chord` (a chord's test; a bass's for every note).
fn group_present_as(
    mag: &[f64],
    binhz: f64,
    g: &NoteGroup,
    prev: Option<&[f64]>,
    chord: bool,
    sharp_before: bool,
) -> Vec<i32> {
    match Level::of(mag, binhz) {
        None => vec![],
        Some(level) => g
            .midis
            .iter()
            .copied()
            .filter(|&m| {
                level.present_as(
                    mag,
                    binhz,
                    m,
                    prev,
                    g.repeats.contains(&m),
                    true,
                    chord,
                    sharp_before,
                )
            })
            .collect(),
    }
}

/// Whether `present` (of `group_present_as`) is enough of the group: `need` of its pitches, and for a chord of
/// two or more pitch classes, two of them (a power chord's root and its octave alone are one note, not the chord).
/// The same chord struck again needs that too: letting its root and octave do (`again`, for repeats whose fifth
/// showed no peak of its own) was dropped in the 2026-11-28 audit, as on the players' takes it earned 2 right chords
/// for 16 wrong ones in the null tests (the chart a fret off).
pub fn enough(g: &NoteGroup, present: &[i32]) -> bool {
    let classes = |v: &[i32]| v.iter().map(|m| m.rem_euclid(12)).collect::<BTreeSet<_>>().len();
    present.len() >= need(g) && classes(present) >= classes(&g.midis).min(2)
}

pub fn explain(mag: &[f64], binhz: f64, g: &NoteGroup, prev: Option<&[f64]>) -> Verdict {
    explain_as(mag, binhz, g, prev, false)
}

/// `explain` as a bass's notes are judged. A single note by `harmonic_contest` (D177: on real bass from song stems the
/// foreign-peak test refused 13-40% of right notes for their own overtones, and the note tests before it passed 59-86%;
/// this passes 85-95%, 0-6% of notes a semitone or two off); a double stop by the chord's tests (P32.3, D89).
pub fn explain_bass(mag: &[f64], binhz: f64, g: &NoteGroup, prev: Option<&[f64]>) -> Verdict {
    if let [m] = g.midis[..] {
        let ok = harmonic_contest(mag, binhz, m) >= CONTEST_MIN && sounding(mag, binhz, m);
        return Verdict {
            expected: 1,
            need: 1,
            present: ok as usize,
            foreign: 0.0,
            second: None,
            ok,
        };
    }
    explain_as(mag, binhz, g, prev, true)
}

/// How much of the note's own series a single bass note must show against the best other note (D177).
pub const CONTEST_MIN: f64 = 0.9;

/// The loudest local maximum within `tol` of `f`.
fn local_peak(mag: &[f64], binhz: f64, f: f64, tol: f64) -> f64 {
    let lo = band_lo(binhz, f, tol).max(2);
    let hi = (f * (1.0 + tol) / binhz) as usize + 1;
    if hi + 1 >= mag.len() {
        return 0.0;
    }
    (lo..=hi)
        .filter(|&i| mag[i] >= mag[i - 1] && mag[i] >= mag[i + 1])
        .map(|i| mag[i])
        .fold(0.0, f64::max)
}

/// Note `m`'s harmonics up to 1.5 kHz, compressed (sqrt) and weighted down the series: a low note's own fundamental
/// sits in the window's main lobe, but its 8th harmonic is a semitone from the next note's by far more.
fn salience(mag: &[f64], binhz: f64, m: f64) -> f64 {
    salience_at(mag, binhz, midi_to_hz(m))
}

/// `salience` of the note whose fundamental is `f` Hz.
fn salience_at(mag: &[f64], binhz: f64, f: f64) -> f64 {
    let (mut s, mut w) = (0.0, 0.0);
    for h in 1..=24 {
        let fh = h as f64 * f;
        if fh > 1500.0 {
            break;
        }
        let k = 1.0 / (h as f64).sqrt();
        s += k * local_peak(mag, binhz, fh, 0.012).sqrt();
        w += k;
    }
    if w > 0.0 { s / w } else { 0.0 }
}

/// A note's salience against the best other note within an octave either way (D177; octaves aside, which share its
/// series). Over 1: the note's own is the strongest.
pub fn harmonic_contest(mag: &[f64], binhz: f64, m: i32) -> f64 {
    let mut best: f64 = 1e-12;
    for d in 1..12 {
        best = best
            .max(salience(mag, binhz, (m + d) as f64))
            .max(salience(mag, binhz, (m - d) as f64));
    }
    salience(mag, binhz, m as f64) / best
}

/// Something of the note really sounds: one of its first six harmonics stands over the spectrum (35 Hz up).
fn sounding(mag: &[f64], binhz: f64, m: i32) -> bool {
    let Some(level) = Level::of(mag, binhz) else {
        return false;
    };
    let f = midi_to_hz(m as f64);
    (1..=6).any(|h| {
        let p = local_peak(mag, binhz, h as f64 * f, 0.012);
        p >= 0.1 * level.reference && p >= 4.0 * level.floor
    })
}

fn explain_as(mag: &[f64], binhz: f64, g: &NoteGroup, prev: Option<&[f64]>, strict: bool) -> Verdict {
    let present = group_present_as(mag, binhz, g, prev, strict || g.midis.len() >= 2, true);
    let foreign = if strict || g.midis.len() >= 2 {
        foreign_impl(mag, binhz, &g.midis, &g.ringing, prev)
    } else {
        foreign_share_in(mag, binhz, &g.midis, &g.ringing)
    };
    let mut ok = enough(g, &present)
        && if strict {
            foreign <= FOREIGN_MAX
        } else if g.midis.len() >= 2 {
            chord_beats_neighbours(mag, binhz, g)
        } else {
            foreign <= FOREIGN_MAX && beats_neighbours(mag, binhz, g)
        };
    // a guitar's chord: more than one of its strings must have sounded (D960)
    let second = if ok && !strict && g.midis.len() >= 2 {
        second_string(mag, binhz, g)
    } else {
        None
    };
    if second.is_some_and(|w| w < SECOND_STRING_MIN) && !ONE_STRING_PASSES.get() {
        ok = false;
        LONE.set(true);
    }
    Verdict {
        expected: g.midis.len(),
        need: need(g),
        present: present.len(),
        foreign,
        second,
        ok,
    }
}

/// How strong (of the chord's strongest peak) the second string's own peak must be for a chord (`second_string`).
/// Measured on real strings (the study, ../quickRS-polish-2026-12/study-chord-hearing.md; `quickrs-cli chords --real`).
/// Above what the window leaks from a strong neighbour (2.7%). At 5% strings 22 dB under the root lost 6.5 points of
/// right chords, at 4% one (P61.33).
pub const SECOND_STRING_MIN: f64 = 0.04;
/// Hz either side of a string's partial that a peak is still that partial (a 110 ms window's main lobe is 18 Hz
/// either side; with the guard, a peak the lobe of a strong partial could hold up isn't taken for another string's).
/// At most a third of the string's fundamental, so a fifth (halfway between two partials) stays clear of both on a
/// string below D2 (heard through a 170 ms window, its lobe 12 Hz either side).
const SERIES_GUARD: f64 = 24.0;
/// The stiffest string allowed for: partial k of a string at f0 sounds between k f0 and k f0 sqrt(1 + STIFFEST k^2)
/// (a wound low E is 1.6e-4 open and doubles every six frets: Barbancho et al., IEEE TASLP 2012, table II).
const STIFFEST: f64 = 6e-4;
/// Hz up to which, and how many of a note's partials, are looked at for a second string.
const SECOND_TOP: f64 = 2000.0;
const SECOND_PARTIALS: usize = 4;
/// How far a partial may sit from its place: as far as the presence test takes a note (51 cents). At 2% (34 cents) a
/// guitar 40 cents out lost 14 points of right chords, its second string's peaks being looked for beside where they were.
const SECOND_TOL: f64 = 0.03;

thread_local! {
    /// Whether a chord failed only for one string sounding (`explain_as`) since the scorer last cleared it.
    static LONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The scorer's switch for the benches' "before" column (`Scorer::one_string_passes`).
    static ONE_STRING_PASSES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether `f` (Hz) can be a partial of a string whose fundamental is `f0`, however stiff the string.
fn on_series(f: f64, f0: f64) -> bool {
    within_series(f, f0, SERIES_GUARD.min(f0 / 3.0))
}

fn within_series(f: f64, f0: f64, guard: f64) -> bool {
    let k = (f / f0).round().max(1.0);
    [k - 1.0, k, k + 1.0]
        .into_iter()
        .filter(|&k| k >= 1.0)
        .any(|k| f >= k * f0 - guard && f <= k * f0 * (1.0 + STIFFEST * k * k).sqrt() + guard)
}

/// The loudest true peak (a local maximum) within `tol` of `f` that isn't on the series of a string at `off` (Hz),
/// if given: its magnitude.
fn true_peak(mag: &[f64], binhz: f64, f: f64, tol: f64, off: Option<f64>) -> Option<f64> {
    let lo = band_lo(binhz, f, tol).max(2);
    let hi = (f * (1.0 + tol) / binhz) as usize + 1;
    if hi + 1 >= mag.len() {
        return None;
    }
    (lo..=hi)
        .filter(|&i| mag[i] >= mag[i - 1] && mag[i] >= mag[i + 1])
        .filter(|&i| off.is_none_or(|f0| !on_series(refined_bin(mag, i) * binhz, f0)))
        .map(|i| mag[i])
        .max_by(f64::total_cmp)
}

/// How surely more than one of a chord's strings sounds (D960). One string alone passes the other tests of a chord:
/// a root's 3rd harmonic is its fifth's 2nd, its 2nd, 4th and 5th are its octaves and (nearly) its major third, so
/// "half the notes, two pitch classes" are all there in one string's series. What one string can't make is a peak
/// off its own series: its fifth's fundamental and 3rd harmonic are at 1.5 and 4.5 times its own, a third's
/// fundamental at 1.19 or 1.26. So for each note of the chord, taken as the only string sounding, this finds the
/// strongest true peak at a partial of any other of its notes (the first `SECOND_PARTIALS`, to `SECOND_TOP`) that
/// is not on that string's series, as a share of the strongest of all those peaks; and returns the least of them: the
/// evidence against the one-string reading that fits best. Under `SECOND_STRING_MIN` the chord is one string (or one
/// note with strings on its own series: an octave or a twelfth above a string has every partial on that string's
/// series, so they can't be told from the string alone in a window this short, and are judged as it). Only a note
/// whose own fundamental shows is taken as the one string. None when no reading could be tested (a chord of
/// octaves). A string still ringing from the chord before is a second string: what can't be told goes the
/// player's way.
pub fn second_string(mag: &[f64], binhz: f64, g: &NoteGroup) -> Option<f64> {
    let shift = LEARNED.get().map_or(1.0, |c| (c / 1200.0).exp2());
    let notes: BTreeSet<i32> = g.midis.iter().copied().collect();
    // the chord's own strongest peak, not the spectrum's: a louder string still ringing from the chord before
    // doesn't make a soft chord's strings small
    let reference = notes
        .iter()
        .flat_map(|&m| (1..=SECOND_PARTIALS).map(move |h| h as f64 * midi_to_hz(m as f64) * shift))
        .filter(|&f| f <= SECOND_TOP)
        .filter_map(|f| true_peak(mag, binhz, f, SECOND_TOL, None))
        .fold(0.0, f64::max);
    if reference <= 0.0 {
        return None;
    }
    let mut least: Option<f64> = None;
    for &r in &notes {
        let nominal = midi_to_hz(r as f64) * shift;
        // a string that is the only one sounding shows its fundamental: without it the peaks on its series are
        // higher strings' (the top B and E strings of an E chord are its low E's 3rd and 4th harmonics)
        if true_peak(mag, binhz, nominal, SECOND_TOL, None).is_none_or(|p| p < SECOND_STRING_MIN * reference)
        {
            continue;
        }
        let fr = tuned_f0(mag, binhz, nominal);
        let (mut best, mut testable) = (0.0f64, false);
        for &j in notes.iter().filter(|&&j| j != r) {
            let fj = midi_to_hz(j as f64) * shift;
            for h in 1..=SECOND_PARTIALS {
                let f = h as f64 * fj;
                if f > SECOND_TOP {
                    break;
                }
                // (well clear: two low strings a semitone apart are only 27 Hz apart at the 4th partial, and pull
                // each other's peaks in)
                testable |= !within_series(f, nominal, 1.25 * SERIES_GUARD.min(nominal / 3.0));
                if let Some(p) = true_peak(mag, binhz, f, SECOND_TOL, Some(fr)) {
                    best = best.max(p);
                }
            }
        }
        if testable {
            let w = best / reference;
            least = Some(least.map_or(w, |l| l.min(w)));
        }
    }
    least
}

/// How much of a single note's own series of true peaks (`salience`) it must show against the note a fret or two
/// either way. A neighbour's skirt passes the presence test on a low string (an 85 ms window's main lobe spans five
/// semitones at E2), and the wrong-peak test can't see a note a fret off once the notes still ringing explain every
/// peak; the bass's `harmonic_contest` (D177) compares the series' true peaks instead. Measured on real takes with the
/// chart moved a fret (`chords --take --transpose`): wrong single notes credited 239 -> 191 of 420 (Back in Black),
/// for 8 of 1070 right single notes. 0.6 lost 7 and caught 36; 0.8 lost 10 and caught 56.
pub const NEIGHBOUR_MIN: f64 = 0.7;

/// How far (cents) a note may sit from the guitar's learned tuning in `beats_neighbours`, the note and its
/// neighbours alike: an open string under fretted notes' sharpness (fretted notes read 10-16 cents over the open
/// strings), a hard attack. Measured on real takes with the chart moved a fret, each take's tuning as learned from
/// its own playing: wrong single notes credited 597 -> 412 of 2114, for 3 of 1192 right ones (15 cents: 393, for
/// 8); the synth with the whole guitar 35 flat to 35 sharp kept 299-315 of 318 single notes.
pub const TUNE_LEEWAY: f64 = 25.0;
/// Credited notes and chords the guitar's tuning is the median of (`Scorer::learned_tuning`), and how many it needs.
pub const TUNE_KEEP: usize = 21;
pub const TUNE_MIN: usize = 6;

thread_local! {
    /// The guitar's tuning (cents) the scorer has learned, while it judges a pluck (`Scorer::matches`).
    static LEARNED: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// Whether a single note's series beats its neighbours' a fret or two away (`NEIGHBOUR_MIN`), those still ringing or
/// struck again aside (they are sounding: a chromatic run, a bend's steps). Once the guitar's tuning is learned
/// (`LEARNED`), the note and each neighbour are taken at their best within `TUNE_LEEWAY` of it. Before that, the
/// neighbours are placed at the tuning the note's own series is strongest at: where `tuned_f0` finds the note, or up
/// to 45 cents either way when another note's peak hides it (`salience` looks 21 cents either side of each partial; a
/// fret is 100). That search let a wrong note take the tuning halfway to the right one a fret away, and on a
/// hammer-on, looked for many times over, it often did.
fn beats_neighbours(mag: &[f64], binhz: f64, g: &NoteGroup) -> bool {
    let m = g.midis[0];
    let others = [-2, -1, 1, 2]
        .iter()
        .map(|d| m + d)
        .filter(|n| !g.ringing.contains(n) && !g.repeats.contains(n));
    if let Some(c) = LEARNED.get() {
        let sal = |n: i32| salience_learned(mag, binhz, n, c);
        let best = others.map(sal).fold(0.0, f64::max);
        return sal(m) >= NEIGHBOUR_MIN * best;
    }
    let f = midi_to_hz(m as f64);
    let (r, own) = std::iter::once(tuned_f0(mag, binhz, f) / f)
        .chain([-45.0, -30.0, -15.0, 0.0, 15.0, 30.0, 45.0].map(|c: f64| (c / 1200.0).exp2()))
        .map(|r| (r, salience_at(mag, binhz, f * r)))
        .fold((1.0, -1.0), |b, x| if x.1 > b.1 { x } else { b });
    let best = others
        .map(|n| salience_at(mag, binhz, midi_to_hz(n as f64) * r))
        .fold(0.0, f64::max);
    own >= NEIGHBOUR_MIN * best
}

/// Note `n`'s salience at the learned tuning `c` (cents): at its own true peak if that is within `TUNE_LEEWAY` of
/// `c`, else at `c` or `TUNE_LEEWAY` either side, whichever is strongest.
fn salience_learned(mag: &[f64], binhz: f64, n: i32, c: f64) -> f64 {
    let f = midi_to_hz(n as f64);
    let own = tuned_f0(mag, binhz, f) / f;
    std::iter::once(own)
        .filter(|r| (1200.0 * r.log2() - c).abs() <= TUNE_LEEWAY)
        .chain([-TUNE_LEEWAY, 0.0, TUNE_LEEWAY].map(|d| ((c + d) / 1200.0).exp2()))
        .map(|r| salience_at(mag, binhz, f * r))
        .fold(0.0, f64::max)
}

/// The shapes a chord is played wrong as most often: a fret or two off, a string over (semitones).
const CHORD_NEIGHBOURS: [i32; 6] = [-2, -1, 1, 2, -5, 5];
/// How much of a string-over shape's salience a chord must beat. A power chord a string up shares its octave and
/// much of its series (B5 up a string is E3 B3), and the two can come out level: a played B5 on Rush's 2112 lost to
/// it by 3%. 0.9: right chords +2 of 678 (and +3 of 213 on four songs never tuned on), wrong ones +3 of 1252 with the
/// chart a fret off (+2 of 407); the bench's wrong strums 8.2% -> 9.7%. 0.85 and none gained one more right chord.
const STRING_OVER: f64 = 0.9;

/// Whether a chord's shape beats the same shape moved (`CHORD_NEIGHBOURS`): the mean salience of its notes against
/// each moved shape's, at the guitar's learned tuning (`LEARNED`), else at the tuning the shape is strongest at. It
/// replaced the wrong-peak limit (`FOREIGN_MAX`) for chords: measured on real takes, right chords 635 -> 638 of 678,
/// wrong ones credited with the chart moved a fret 74 -> 13 of 1252; on three songs never tuned on, right 91 -> 92 of
/// 107, wrong 50 -> 19 of 209; the bench's wrong strums 12.8% -> 8.2% (a string over 28% -> 12.5%, a muted strum
/// 32% -> 12.5%, another chord 13% -> 5.6%), its hits unchanged. A lenient margin (0.85 of the moved shape) caught
/// 39 for 3 more right chords. A shape is only as strong as its notes, so a root alone still needs `enough`.
fn chord_beats_neighbours(mag: &[f64], binhz: f64, g: &NoteGroup) -> bool {
    let learned = LEARNED.get();
    let shape = |d: i32, r: f64| -> f64 {
        g.midis
            .iter()
            .map(|&m| match learned {
                Some(c) => salience_learned(mag, binhz, m + d, c),
                None => salience_at(mag, binhz, midi_to_hz((m + d) as f64) * r),
            })
            .sum::<f64>()
            / g.midis.len() as f64
    };
    let r = match learned {
        Some(_) => 1.0,
        None => {
            [-45.0, -30.0, -15.0, 0.0, 15.0, 30.0, 45.0]
                .map(|c: f64| (c / 1200.0).exp2())
                .into_iter()
                .map(|r| (r, shape(0, r)))
                .fold((1.0, -1.0), |b, x| if x.1 > b.1 { x } else { b })
                .0
        }
    };
    let best = CHORD_NEIGHBOURS
        .map(|d| shape(d, r) * if d.abs() == 5 { STRING_OVER } else { 1.0 })
        .into_iter()
        .fold(0.0, f64::max);
    shape(0, r) >= best
}

/// Samples to analyse after a pluck (bass needs a longer window, a chord a little longer).
pub fn window_for(g: &NoteGroup, rate: u32) -> usize {
    let low = g.midis.iter().copied().min().unwrap_or(60);
    // a chord: longer, for a strum's spread (its last strings come up to 60 ms after the first) and for a finer
    // spectrum (D46: 110 ms measured best on the chord bench, and still ends before the next eighth note at 160 bpm)
    let w = if g.midis.len() >= 2 { 0.11 } else { 0.085 };
    (rate as f64 * if low < 40 { 0.17 } else { w }) as usize
}

/// `window_for` for an instrument: a guitar's is `window_for`'s. A bass's: 170 ms under E2 (as before), and 120 ms
/// above it (a bass note has fewer partials over its fundamental to tell a semitone by than a guitar's, and a
/// longer window parts them better; 120 ms still ends before the next sixteenth note at 120 bpm).
pub fn window_for_inst(g: &NoteGroup, rate: u32, inst: Instrument) -> usize {
    if !inst.is_bass() {
        return window_for(g, rate);
    }
    let low = g.midis.iter().copied().min().unwrap_or(60);
    (rate as f64 * if low < 40 { 0.17 } else { BASS_WINDOW }) as usize
}

/// A bass note's window over E2 (s).
pub const BASS_WINDOW: f64 = 0.12;
/// The shortest a bass note's window gets for a next note close behind it (s).
pub const BASS_WINDOW_MIN: f64 = 0.08;

/// The guitar recording, addressed by absolute sample index (the engine's capture ring implements this).
pub trait SampleSource {
    fn rate(&self) -> u32;
    fn written(&self) -> u64;
    /// Samples [start, start + out.len()); false if not recorded yet or already gone.
    fn read(&self, start: u64, out: &mut [f32]) -> bool;
    /// The latest out.len() samples.
    fn latest(&self, out: &mut [f32]) -> bool;
}

/// A pluck, as the scorer needs it: where it is in the recording and when it was heard in the song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pluck {
    pub index: u64,
    pub song_time: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Popup {
    pub text: &'static str,
    pub judgement: Judgement,
    pub string: i32,
    pub created: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub hit: u32,
    pub late: u32,
    pub early: u32,
    pub miss: u32,
}

impl Counts {
    pub fn judged(&self) -> u32 {
        self.hit + self.late + self.early + self.miss
    }
}

/// What the input looks like right now, for the legato check.
pub struct Live<'a> {
    pub source: &'a dyn SampleSource,
    /// The guitar's level (RMS), 0..1.
    pub level: f32,
    /// Seconds the latest input lags "now" in chart time, for legato notes: the input latency, less the player's
    /// input offset (plucks count at `st - av + io`, `timing_cal::chart_pluck`, and the app's "now" is already
    /// `position - av`).
    pub latency: f64,
}

pub struct Scorer {
    pub groups: Vec<NoteGroup>,
    times: Vec<f64>,
    ptr: usize,
    pub streak: u32,
    pub best_streak: u32,
    pub popups: Vec<Popup>,
    used: HashSet<u64>,
    pending: Vec<Pluck>,
    sp: Spectra,
    buf: Vec<f32>,
    before: Vec<f32>,
    /// Wall time the held note was last looked for in the live signal (note by note).
    held_check: f64,
    /// Semitones every expected pitch is moved by (the song's audio is pitch-shifted).
    shift: i32,
    /// Capture index up to which plucks belong to the strum that just played a chord (a slow strum's later strings
    /// can make a pluck of their own, which mustn't go on to the next chord).
    strum_end: u64,
    /// The instrument heard (P32.3), and whether a note an octave down also counts (a bass on a guitar part).
    inst: Instrument,
    part_is_bass: bool,
    octave_down: bool,
    /// Plucks made up for the notes of a rake (capture index -> the group it's for): see `RAKE`.
    raked: HashMap<u64, usize>,
    /// The pluck each group was heard at (group -> capture index), for `between_hits`.
    plucked: HashMap<usize, u64>,
    /// Groups a pluck was checked against and refused (a wrong or muted strike): `between_hits` mustn't credit them.
    refused: HashSet<usize>,
    /// The pluck (capture index) each refused group was refused at nearest its time (seconds off): where a take's
    /// card looks for what was played instead (`outcome`; a stray pluck refused before the note's own isn't it).
    refused_at: HashMap<usize, (u64, f64)>,
    /// A chord whose pluck was refused only for one string sounding, and that pluck: a roll's first string (`roll`).
    rolled: Option<(usize, Pluck)>,
    /// Note by note: when a chord's first string was heard alone (wall time), not called wrong yet (`wait_on`).
    held_lone: Option<f64>,
    /// Plucks that played no group (capture index, oldest first; at most `STRAYS_KEPT`): a take's extra notes.
    strays: std::collections::VecDeque<u64>,
    /// Groups `between_hits` heard no restrike at, once their audio was in: not measured again every frame (its
    /// string test runs ~40 FFTs).
    no_rise: HashSet<usize>,
    /// Where the latest credited notes and chords sounded (cents off their pitch): `learned_tuning`.
    readings: std::collections::VecDeque<f64>,
    /// Chords judged as before D960, one string passing for the chord (the benches' "before" column; the app never
    /// sets it).
    pub one_string_passes: bool,
    /// The song's playback speed (chart seconds a wall second): `set_speed`.
    speed: f64,
    /// The chart's `cent_offset`: whole octaves (in semitones), and the cents left over (`song_offset`).
    song_octave: i32,
    song_cents: f64,
    /// The input was gone up to here (chart time): what was played before it wasn't heard (`deafen`).
    deaf_until: f64,
    /// Notes that passed with no input to hear them: not judged, not missed.
    unheard: std::collections::BTreeSet<usize>,
    /// The latest misses (group, the streak each broke), so one that turns out unheard gives its streak back.
    broke: std::collections::VecDeque<(usize, u32)>,
}

/// Misses remembered with the streak they broke (more than pass before a lost input is noticed).
const BROKE_KEPT: usize = 64;

/// How sharp (cents) a struck string is taken to sound on a guitar in tune, over the scorer's window: 1 to 14 by
/// string on EGFxSet, about 0 on Guitar-TECHS. Notes are looked for here, not at 0 (D977): the tolerance is about 51
/// cents either way, so a guitar 40 sharp used to lose a quarter of its chords (one 40 flat none), and with the chart
/// a fret up it passed 81%. Of 0, 3, 5, 7, 8 and 10: at 3 a chart a fret up still passed more than before, at 8 a
/// guitar 40 flat lost 13% of Guitar-TECHS's right chords (at 5, 6%). A guitar 50 out either way can't be told from
/// one a fret off and 50 out the other way.
const STRUCK_SHARP: f64 = 5.0;
/// Once the guitar's tuning is learned and is this far (cents) from `STRUCK_SHARP`, notes are looked for at it...
const RETUNED: f64 = 10.0;
/// ...to at most this far from concert pitch: further is a fret off.
const RETUNED_MAX: f64 = 60.0;

/// A song offset under this (cents) needs no second reference: the presence test and `learned_tuning` cover it.
const SONG_CENTS_MIN: f64 = 15.0;
/// A song offset this far out can't share a tolerance with concert pitch: once the guitar's tuning is learned, only
/// the nearer of the two is tried (else a fret off would pass as the other).
const SONG_CENTS_APART: f64 = 35.0;

/// A chart's `cent_offset` as whole octaves (in semitones) and the cents left (dropped if over a semitone: no such
/// tuning). Nothing for a value no chart means (not a number, or more than two octaves off): it came from a damaged
/// file, and a pitch moved that far has harmonics without end.
fn song_offset(cents: f64) -> (i32, f64) {
    if !cents.is_finite() || cents.abs() > 2400.0 {
        return (0, 0.0);
    }
    let octaves = (cents / 1200.0).round();
    let rest = cents - 1200.0 * octaves;
    (12 * octaves as i32, if rest.abs() <= 100.0 { rest } else { 0.0 })
}

/// `g` with every pitch moved `d` semitones.
fn moved(g: &NoteGroup, d: i32) -> NoteGroup {
    let mut g = g.clone();
    for m in g.midis.iter_mut().chain(g.ringing.iter_mut()) {
        *m += d;
    }
    g.repeats = g.repeats.iter().map(|m| m + d).collect();
    g
}

/// Seconds after a chord's pluck that further plucks are taken as the same strum.
pub const STRUM: f64 = 0.07;

/// Seconds after a chord's first string that its next may still come (a slow roll, `Scorer::roll`).
const ROLL: f64 = 0.25;
/// The same while the song is held at the chord (note by note): it's worked out string by string, in no hurry.
const ROLL_HELD: f64 = 1.0;

/// Seconds between strikes of the same shape under which one between two heard strikes counts without a pluck of
/// its own (`Scorer::between_hits`).
pub const QUICK: f64 = 0.25;

/// dB the treble must rise by for a strike between two heard ones to count (`treble_rise`). A player's real
/// upstrokes (Back in Black, Boston) rose 0.9-9.5 dB, the corpus's hold-skip slots (the chord let ring, the hand
/// still moving) 1.3-2.6: at 2.7, +8 of 379 chords on a player's Back in Black takes and +1 of 89 on Boston, no
/// skipped slot credited; without the test +13 and +3, but 3 of hold-skip's 9 skipped slots credited.
pub const UPSTROKE_RISE: f64 = 2.7;

/// dB the chord's top strings must rise by over its lowest one for a strike between two heard ones to count, when
/// the treble didn't (`string_rise`). With it, 17 of a player's 18 real upstrokes count (the treble alone: 10);
/// the synthetic bench's left-out repeats (let ring, silent) count 16 of 88 times, against 88 with no test.
pub const RESTRUCK_RISE: f64 = 2.0;

/// The largest rise (dB) of the treble's energy within `span` samples either side of `at`: 10 ms after a point over
/// the 10 ms before it. The treble is the signal's second difference (pick noise and the thin strings' upper
/// partials; the low strings' fundamentals barely count), so an upstroke on a chord still ringing shows where the
/// level doesn't. None if those samples aren't recorded yet (or are gone).
/// The largest rise (dB) of the chord's top two notes over its lowest note's own partials within `span` samples
/// either side of `at`: 43 ms after a point over the 43 ms before it, each the energy at those notes' partials
/// (below 2.5 kHz; the lowest note's only where no top note's partial is). An upstroke strikes the top strings
/// first (often only those): their partials jump back up while the low string's keep fading; a chord let ring
/// fades all over. None for a single note or if those samples aren't recorded yet (or are gone).
/// Different pitches in `midis`.
fn distinct(midis: &[i32]) -> usize {
    midis.iter().collect::<BTreeSet<_>>().len()
}

fn string_rise(src: &dyn SampleSource, at: u64, span: u64, midis: &[i32]) -> Option<f64> {
    let rate = src.rate();
    let n = ((0.043 * rate as f64) as usize).next_power_of_two();
    let hop = ((0.005 * rate as f64) as usize).max(1);
    let start = at.checked_sub(span + n as u64)?;
    let mut x = vec![0.0f32; 2 * span as usize + 2 * n];
    if !src.read(start, &mut x) {
        return None;
    }
    let mut m: Vec<i32> = midis.to_vec();
    m.sort();
    m.dedup();
    if m.len() < 2 {
        return None;
    }
    let low = m[0];
    let top: Vec<f64> = m[m.len().saturating_sub(2).max(1)..]
        .iter()
        .map(|&v| midi_to_hz(v as f64))
        .collect();
    let mut tops = Vec::new();
    for &f in &top {
        let mut h = 1.0;
        while h * f < 2500.0 {
            tops.push(h * f);
            h += 1.0;
        }
    }
    let f0 = midi_to_hz(low as f64);
    let roots: Vec<f64> = (1..)
        .map(|h| h as f64 * f0)
        .take_while(|&f| f < 2500.0)
        .filter(|&f| !tops.iter().any(|&t| (t - f).abs() < 0.03 * f))
        .collect();
    let mut sp = Spectra::default();
    let mut frames = Vec::new();
    let mut i = 0;
    while i + n <= x.len() {
        let (mag, binhz) = sp.spectrum(&x[i..i + n], rate);
        let e = |fs: &[f64]| -> f64 {
            fs.iter()
                .map(|&f| {
                    let k = (f / binhz).round() as usize;
                    let lo = k.saturating_sub((0.02 * f / binhz).ceil() as usize + 1);
                    let hi = (k + (0.02 * f / binhz).ceil() as usize + 1).min(mag.len() - 1);
                    mag[lo..=hi].iter().copied().fold(0.0, f64::max).powi(2)
                })
                .sum::<f64>()
                + 1e-12
        };
        frames.push((e(&tops), e(&roots)));
        i += hop;
    }
    let d = n / hop;
    (d..frames.len())
        .map(|k| {
            let t = 10.0 * (frames[k].0 / frames[k - d].0).log10();
            let r = if roots.is_empty() {
                0.0
            } else {
                10.0 * (frames[k].1 / frames[k - d].1).log10()
            };
            t - r
        })
        .reduce(f64::max)
}

fn treble_rise(src: &dyn SampleSource, at: u64, span: u64) -> Option<f64> {
    let blk = ((0.005 * src.rate() as f64) as usize).max(8);
    let start = at.checked_sub(span + 2 * blk as u64)?;
    let mut x = vec![0.0f32; 2 * span as usize + 4 * blk];
    if !src.read(start, &mut x) {
        return None;
    }
    let e: Vec<f64> = x
        .chunks(blk)
        .map(|c| {
            c.windows(3)
                .map(|w| ((w[2] - 2.0 * w[1] + w[0]) as f64).powi(2))
                .sum::<f64>()
                + 1e-12
        })
        .collect();
    (2..e.len().saturating_sub(1))
        .map(|k| 10.0 * ((e[k] + e[k + 1]) / (e[k - 2] + e[k - 1])).log10())
        .reduce(f64::max)
}

/// Single notes on other strings that follow a played note closer than this (s) are a rake or a quick arpeggio:
/// the pluck detector makes one pluck at most every 50 ms, so each of them is tried with the played note's pluck
/// moved on to its own time.
pub const RAKE: f64 = 0.06;

/// What became of the note the song is held at (note by note).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// Nothing new heard (or its sound isn't in yet).
    Waiting,
    /// A pluck since the hold that wasn't the note.
    Wrong,
    /// Played: the note is judged a hit and the song can go on.
    Played,
}

/// Plucks that played nothing kept for `Scorer::outcome` (a few minutes of playing).
const STRAYS_KEPT: usize = 2048;

/// What the scorer judged over a stretch (`Scorer::outcome`): a take's result is this, so its card and the
/// highway agree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiveTake {
    pub groups: Vec<LiveGroup>,
    /// Plucks that played no chart note (samples of the take).
    pub strays: Vec<usize>,
}

/// One chart group in a take, as the scorer judged it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveGroup {
    /// Its index in the scorer's groups (the tab's marks).
    pub gi: usize,
    pub t: f64,
    /// Never `None`: a group the take ended before judging is a miss.
    pub state: Judgement,
    /// Seconds (chart) from its time to the pluck that played it (+ late).
    pub dt: f64,
    /// The take sample of the pluck that played it (None: heard without one, or missed).
    pub sample: Option<usize>,
    /// The take sample of the first pluck it was checked against and refused: a wrong note there.
    pub refused_at: Option<usize>,
}

/// Whether a pluck played a note group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Check {
    Yes,
    No,
    /// Its sound isn't recorded yet.
    Wait,
    /// Its sound is already gone from the recording.
    Gone,
}

impl Scorer {
    pub fn new(arr: &Arrangement) -> Scorer {
        let groups = build_groups(arr);
        let times = groups.iter().map(|g| g.t).collect();
        let (song_octave, song_cents) = song_offset(arr.cent_offset);
        Scorer {
            groups,
            times,
            ptr: 0,
            streak: 0,
            best_streak: 0,
            popups: Vec::new(),
            used: HashSet::new(),
            pending: Vec::new(),
            sp: Spectra::new(),
            buf: Vec::new(),
            before: Vec::new(),
            held_check: f64::NEG_INFINITY,
            shift: 0,
            strum_end: 0,
            inst: Instrument::Guitar,
            part_is_bass: arr.is_bass,
            octave_down: false,
            raked: HashMap::new(),
            plucked: HashMap::new(),
            refused: HashSet::new(),
            refused_at: HashMap::new(),
            rolled: None,
            held_lone: None,
            strays: std::collections::VecDeque::new(),
            no_rise: HashSet::new(),
            readings: std::collections::VecDeque::new(),
            one_string_passes: false,
            speed: 1.0,
            song_octave,
            song_cents,
            deaf_until: f64::NEG_INFINITY,
            unheard: Default::default(),
            broke: Default::default(),
        }
    }

    /// There was no input from chart time `from` to `now` (each frame while it's gone): a note whose window reaches
    /// into that is passed over, neither judged nor missed, and one already called missed in it is taken back with
    /// the streak it broke.
    pub fn deafen(&mut self, from: f64, now: f64) {
        self.deaf_until = self.deaf_until.max(now);
        let lo = self.times.partition_point(|&t| t + LATE <= from);
        let hi = self.times.partition_point(|&t| t - EARLY < now).max(lo);
        let wrong: Vec<usize> = (lo..hi)
            .filter(|&i| self.groups[i].state == Some(Judgement::Miss))
            .collect();
        for &i in &wrong {
            self.groups[i].state = None;
            self.unheard.insert(i);
        }
        if let Some(k) = self.broke.iter().position(|b| wrong.contains(&b.0)) {
            self.streak = self.streak.max(self.broke[k].1);
            self.best_streak = self.best_streak.max(self.streak);
            self.broke.truncate(k);
        }
    }

    /// How many notes passed unheard.
    pub fn unheard(&self) -> usize {
        self.unheard.len()
    }

    /// Whether a note in chart time [lo, hi) passed unheard.
    pub fn unheard_in(&self, lo: f64, hi: f64) -> bool {
        self.unheard
            .iter()
            .any(|&i| lo <= self.times[i] && self.times[i] < hi)
    }

    /// The guitar's tuning (cents) as heard so far: the median of where the latest `TUNE_KEEP` credited notes and
    /// chords sounded (not bent or slid), once there are `TUNE_MIN`. A wrong note or a slip doesn't move it.
    pub fn learned_tuning(&self) -> Option<f64> {
        if self.readings.len() < TUNE_MIN {
            return None;
        }
        let mut v: Vec<f64> = self.readings.iter().copied().collect();
        v.sort_by(f64::total_cmp);
        Some(v[v.len() / 2])
    }

    /// The instrument the input plays (P32.3, a guitar by default): a bass's notes are read over its own window,
    /// and on a guitar part a note an octave down counts too.
    pub fn set_instrument(&mut self, inst: Instrument) {
        self.inst = inst;
        self.octave_down = inst.is_bass() && !self.part_is_bass;
    }

    pub fn instrument(&self) -> Instrument {
        self.inst
    }

    /// The speed the song plays at (1.0 as recorded), so on time stays `PERFECT` wall seconds either way.
    pub fn set_speed(&mut self, speed: f64) {
        self.speed = if speed > 0.0 { speed } else { 1.0 };
    }

    /// `PERFECT` in chart seconds at the song's speed.
    fn perfect(&self) -> f64 {
        PERFECT * self.speed
    }

    /// The analysis window for group `gi`. On a bass it stops before the next note starts (D176: the next note in a
    /// long low window is a foreign note, and a fast riff's right notes failed on it), down to `BASS_WINDOW_MIN`.
    fn window(&self, gi: usize, rate: u32) -> usize {
        let n = window_for_inst(&self.groups[gi], rate, self.inst);
        if !self.inst.is_bass() {
            return n;
        }
        let Some(next) = self.groups.get(gi + 1) else {
            return n;
        };
        let room = ((next.t - self.groups[gi].t - ATTACK_SKIP).max(BASS_WINDOW_MIN) * rate as f64) as usize;
        n.min(room)
    }

    /// A group already called early that this pluck is closer to than the one that judged it (D176, first for a bass;
    /// a guitar too since a fast run of chugs or single notes does the same). A false pluck (or a pluck meant for the
    /// note before) took it, and the real pluck then took the next note early too, and so on down the riff: the
    /// closer pluck has it back. On real takes, notes called early 310 -> 90 (on the three newest 134 -> 40, where the
    /// recordings say 16 were), for 9 of about 1,600 right notes and no more wrong ones in the null tests.
    fn early_to_retake(&self, st: f64, nearest: Option<usize>) -> Option<usize> {
        let lo = self.times.partition_point(|&t| t < st - self.perfect());
        let hi = self.times.partition_point(|&t| t <= st + self.perfect());
        let gi = (lo..hi)
            .filter(|&i| self.groups[i].state == Some(Judgement::Early))
            .min_by(|&a, &b| {
                (self.groups[a].t - st)
                    .abs()
                    .total_cmp(&(self.groups[b].t - st).abs())
            })?;
        let d = (self.groups[gi].t - st).abs();
        nearest
            .is_none_or(|n| d <= (self.groups[n].t - st).abs())
            .then_some(gi)
    }

    /// The tunings (cents off A440) a note is looked for at: concert pitch as a struck string sounds, or the guitar's
    /// own once it's learned; for a song with its own tuning, concert pitch and the song's.
    fn references(&self) -> Vec<f64> {
        let song = self.song_cents;
        if song.abs() < SONG_CENTS_MIN {
            if self.inst.is_bass() {
                return vec![0.0];
            }
            return match self.learned_tuning() {
                Some(c) if (c - STRUCK_SHARP).abs() >= RETUNED => vec![c.clamp(-RETUNED_MAX, RETUNED_MAX)],
                _ => vec![STRUCK_SHARP],
            };
        }
        let Some(c) = self.learned_tuning() else {
            return vec![0.0, song];
        };
        let mut refs = vec![0.0, song];
        refs.sort_by(|a: &f64, b: &f64| (a - c).abs().total_cmp(&(b - c).abs()));
        if song.abs() >= SONG_CENTS_APART {
            refs.truncate(1);
        }
        refs
    }

    /// Whether `x` (with `before`) plays group `g`, at any of the song's `references` and octaves; a bass on a guitar
    /// part may play it an octave down.
    fn matches(&mut self, x: &[f32], rate: u32, g: &NoteGroup, before: Option<&[f32]>) -> bool {
        let (mag, binhz) = self.sp.spectrum(x, rate);
        let prev = before
            .filter(|b| b.len() == x.len())
            .map(|b| self.sp.spectrum(b, rate).0);
        let prev = prev.as_deref();
        let refs = self.references();
        let mut shifts = vec![0];
        if self.song_octave != 0 {
            shifts.push(self.song_octave);
        }
        for &r in &refs {
            // (a guitar `r` cents up, read with narrower bins, is one at concert pitch)
            let binhz = binhz / (r / 1200.0).exp2();
            for &d in &shifts {
                if self.matches_at(&mag, binhz, &moved(g, d), prev, r) {
                    return true;
                }
            }
        }
        false
    }

    /// `matches` at one reference: `binhz` already reads `r` cents as concert pitch.
    fn matches_at(&mut self, mag: &[f64], binhz: f64, g: &NoteGroup, prev: Option<&[f64]>, r: f64) -> bool {
        if !self.inst.is_bass() {
            LEARNED.set(self.learned_tuning().map(|c| c - r));
            ONE_STRING_PASSES.set(self.one_string_passes);
            let ok = live_matches_in(mag, binhz, g, prev);
            ONE_STRING_PASSES.set(false);
            LEARNED.set(None);
            // what's heard tells the guitar's tuning, unless its pitch moves (a bend, a slide, vibrato): a chord by the
            // middle of its strings, so a song of chords only is learned too (D977)
            if ok && !g.moves && g.bends.iter().all(|&b| b == 0) {
                let mut v: Vec<f64> = (g.midis.iter())
                    .map(|&m| midi_to_hz(m as f64))
                    .map(|f| tuned_f0(mag, binhz, f) / f)
                    .filter(|&t| t != 1.0)
                    .map(|t| 1200.0 * t.log2())
                    .collect();
                v.sort_by(f64::total_cmp);
                if let Some(&c) = v.get(v.len() / 2) {
                    if self.readings.len() == TUNE_KEEP {
                        self.readings.pop_front();
                    }
                    self.readings.push_back(r + c);
                }
            }
            return ok;
        }
        explain_bass(mag, binhz, g, prev).ok
            || (self.octave_down && explain_bass(mag, binhz, &moved(g, -12), prev).ok)
    }

    /// Expect every note `semitones` from where it's charted (the song plays pitch-shifted, and the player follows
    /// it with the tab as written on a capo'd or retuned guitar). Absolute: a later call replaces the earlier shift.
    pub fn transpose(&mut self, semitones: i32) {
        let d = semitones - self.shift;
        if d == 0 {
            return;
        }
        self.shift = semitones;
        for g in &mut self.groups {
            for m in &mut g.midis {
                *m += d;
            }
            for m in &mut g.ringing {
                *m += d;
            }
            g.repeats = g.repeats.iter().map(|m| m + d).collect();
        }
    }

    /// The song's own tuning (cents off A440), where it isn't the chart's `cent_offset`: a recording moved to A440 as
    /// it plays is at concert pitch.
    pub fn set_cent_offset(&mut self, cents: f64) {
        (self.song_octave, self.song_cents) = song_offset(cents);
    }

    pub fn shift(&self) -> i32 {
        self.shift
    }

    /// The chart changed from `from` on (dynamic difficulty, P54.28: the phrases ahead at other levels). The groups
    /// before `from` stay as they are, judgements and all; from there on they're `arr`'s, not yet judged, moved by
    /// the transposition in force. Returns how many judged groups were dropped (none when `from` is ahead of the
    /// now-line, as it is for a step made while playing).
    pub fn rechart(&mut self, arr: &Arrangement, from: f64) -> usize {
        let keep = self.groups.partition_point(|g| g.t < from);
        let dropped = self.groups[keep..].iter().filter(|g| g.state.is_some()).count();
        self.groups.truncate(keep);
        let shift = self.shift;
        self.groups.extend(
            build_groups(arr)
                .into_iter()
                .filter(|g| g.t >= from)
                .map(|mut g| {
                    for m in g.midis.iter_mut().chain(g.ringing.iter_mut()) {
                        *m += shift;
                    }
                    g.repeats = g.repeats.iter().map(|m| m + shift).collect();
                    g
                }),
        );
        self.times = self.groups.iter().map(|g| g.t).collect();
        self.ptr = self.ptr.min(keep);
        self.raked.retain(|_, gi| *gi < keep);
        self.plucked.retain(|gi, _| *gi < keep);
        self.refused.retain(|gi| *gi < keep);
        self.refused_at.retain(|gi, _| *gi < keep);
        self.rolled = self.rolled.filter(|r| r.0 < keep);
        self.no_rise.retain(|gi| *gi < keep);
        self.unheard.retain(|gi| *gi < keep);
        self.broke.retain(|b| b.0 < keep);
        dropped
    }

    pub fn counts(&self) -> Counts {
        let mut c = Counts::default();
        for g in &self.groups {
            match g.state {
                Some(Judgement::Hit) => c.hit += 1,
                Some(Judgement::Late) => c.late += 1,
                Some(Judgement::Early) => c.early += 1,
                Some(Judgement::Miss) => c.miss += 1,
                None => {}
            }
        }
        c
    }

    pub fn score(&self) -> u32 {
        self.groups
            .iter()
            .filter_map(|g| g.state)
            .map(Judgement::points)
            .sum()
    }

    pub fn accuracy(&self) -> f64 {
        let c = self.counts();
        let judged = c.judged();
        if judged == 0 {
            0.0
        } else {
            (c.hit as f64 + 0.5 * (c.late + c.early) as f64) / judged as f64
        }
    }

    /// The streak and best streak worked out again from the judgements as they stand, in time order (a hit adds one,
    /// a miss breaks it, late and early leave it, as `judge` / `miss` count them): for judgements set from outside
    /// (screenshot staging).
    pub fn recount_streak(&mut self) {
        let mut order: Vec<usize> = (0..self.groups.len())
            .filter(|&i| self.groups[i].state.is_some())
            .collect();
        order.sort_by(|&a, &b| self.groups[a].t.total_cmp(&self.groups[b].t));
        let (mut run, mut best) = (0u32, 0u32);
        for i in order {
            match self.groups[i].state {
                Some(Judgement::Hit) => {
                    run += 1;
                    best = best.max(run);
                }
                Some(Judgement::Miss) => run = 0,
                _ => {}
            }
        }
        self.streak = run;
        self.best_streak = best;
    }

    /// Plucks heard (song times already shifted by the guitar-timing offset). Kept until their audio is in.
    pub fn feed(&mut self, plucks: impl IntoIterator<Item = Pluck>) {
        self.pending.extend(plucks);
        self.pending.sort_by_key(|p| p.index);
    }

    /// Forget judgements from time t on (after a seek or a loop pass).
    pub fn reset_from(&mut self, t: f64) {
        for g in &mut self.groups {
            if g.t >= t - EARLY {
                g.state = None;
                g.last_check = -1.0;
                g.judged_wall = 0.0;
            }
        }
        self.ptr = 0;
        while self.ptr < self.groups.len() && self.groups[self.ptr].state.is_some() {
            self.ptr += 1;
        }
        while self.ptr < self.groups.len() && self.groups[self.ptr].t < t - LATE {
            self.ptr += 1;
        }
        self.streak = 0;
        self.used.clear();
        self.pending.clear();
        self.raked.clear();
        self.plucked.clear();
        self.refused.clear();
        self.refused_at.clear();
        self.rolled = None;
        self.held_lone = None;
        self.strays.clear();
        self.no_rise.clear();
        self.deaf_until = f64::NEG_INFINITY;
        let times = &self.times;
        self.unheard.retain(|&i| times[i] < t - EARLY);
        self.broke.clear();
    }

    fn judge(&mut self, gi: usize, dt: f64, now_wall: f64) {
        let state = if dt > self.perfect() {
            Judgement::Late
        } else if dt < -self.perfect() {
            Judgement::Early
        } else {
            Judgement::Hit
        };
        let g = &mut self.groups[gi];
        g.dt = dt;
        g.judged_wall = now_wall;
        g.state = Some(state);
        self.unheard.remove(&gi);
        let string = self.groups[gi].strings.iter().copied().min().unwrap_or(0);
        if state == Judgement::Hit {
            self.streak += 1;
            self.best_streak = self.best_streak.max(self.streak);
        }
        let label = match state {
            Judgement::Late => "Late",
            Judgement::Early => "Early",
            _ => "",
        };
        if !label.is_empty() {
            self.popup(label, Judgement::Late, string, now_wall);
        }
    }

    fn miss(&mut self, gi: usize, now_wall: f64) {
        let g = &mut self.groups[gi];
        g.state = Some(Judgement::Miss);
        g.judged_wall = now_wall;
        let string = g.strings.iter().copied().min().unwrap_or(0);
        if self.broke.len() == BROKE_KEPT {
            self.broke.pop_front();
        }
        self.broke.push_back((gi, self.streak));
        self.streak = 0;
        self.popup("Miss", Judgement::Miss, string, now_wall);
    }

    fn popup(&mut self, text: &'static str, judgement: Judgement, string: i32, now_wall: f64) {
        if self
            .popups
            .iter()
            .any(|p| p.string == string && now_wall - p.created < 0.15)
        {
            return; // one label at a time per string
        }
        self.popups.push(Popup {
            text,
            judgement,
            string,
            created: now_wall,
        });
    }

    /// Advance to chart time `now` (the now-line). `live` is None when there's no guitar input: notes passing are
    /// still marked missed, unless `deafen` said the input is gone.
    pub fn update(&mut self, now: f64, live: Option<&Live>, now_wall: f64) {
        if let Some(live) = live {
            let mut pending = std::mem::take(&mut self.pending);
            loop {
                let mut keep = Vec::new();
                let mut waiting = false;
                for p in pending {
                    if waiting || self.used.contains(&p.index) {
                        if waiting {
                            keep.push(p);
                        }
                        continue;
                    }
                    if self.place(p, live.source, now_wall) == Place::Wait {
                        waiting = true;
                        keep.push(p);
                    }
                }
                if self.pending.is_empty() {
                    self.pending = keep;
                    break;
                }
                // a rake's notes were given plucks meanwhile (`rake_on`): those too, in order (each pass needs a
                // new judgement to give more, so this ends)
                keep.append(&mut self.pending);
                keep.sort_by_key(|p| p.index);
                pending = keep;
            }
            self.legato(now, live, now_wall);
        }
        if let Some(live) = live {
            self.between_hits(now, live.source, now_wall);
        }
        let heard = live.map(|l| now - l.latency);
        let mut i = self.ptr;
        while i < self.groups.len() && self.groups[i].t + LATE < now {
            // not while a pluck in its window is still waiting for its audio (`Place::Wait`): a late strike would
            // be missed before it was heard, and its pluck then taken by the next strike of the same shape; nor a
            // legato note while it's still listened for (the input far enough behind: `Live::latency`)
            let g = &self.groups[i];
            let t = g.t;
            let waiting = (t + LATE + IN_FLIGHT >= now
                && self.pending.iter().any(|p| {
                    p.song_time >= t - EARLY && p.song_time <= t + LATE && !self.used.contains(&p.index)
                }))
                || (g.legato && !g.muted && heard.is_some_and(|h| h <= t + LEGATO_LATE));
            if self.groups[i].state.is_none() && !waiting {
                if t - EARLY < self.deaf_until {
                    self.unheard.insert(i);
                } else {
                    self.miss(i, now_wall);
                }
            }
            i += 1;
        }
        while self.ptr < self.groups.len()
            && (self.groups[self.ptr].state.is_some() || self.unheard.contains(&self.ptr))
        {
            self.ptr += 1;
        }
        self.popups.retain(|p| now_wall - p.created < 0.8);
        if self.used.len() > 4096 {
            self.used.clear();
        }
    }

    /// A quick repeat strike that no pluck was found for (one refused at a pluck is a wrong or muted strike, `refused`), between two strikes of the same shape that were heard at
    /// plucks (each within `QUICK`), is taken as played if the treble rises there (`UPSTROKE_RISE`). The middle of
    /// a down-up-down stab is an upstroke on a chord still ringing from the downstroke: it barely changes the sound
    /// (a player's Back in Black takes: a 4-7 dB rise above 4 kHz, no louder overall), and neither pluck detector
    /// finds it. The last strike of a run still needs a pluck of its own.
    fn between_hits(&mut self, now: f64, src: &dyn SampleSource, now_wall: f64) {
        let heard =
            |g: &NoteGroup| matches!(g.state, Some(Judgement::Hit | Judgement::Late | Judgement::Early));
        let shape = |g: &NoteGroup| g.midis.iter().copied().collect::<BTreeSet<i32>>();
        let mut i = self.ptr.max(1);
        while i + 1 < self.groups.len() && self.groups[i].t <= now {
            let (p, g, n) = (&self.groups[i - 1], &self.groups[i], &self.groups[i + 1]);
            let between = g.state.is_none()
                && !self.refused.contains(&i)
                && !self.no_rise.contains(&i)
                && !g.legato
                && heard(p)
                && heard(n)
                && g.t - p.t <= QUICK
                && n.t - g.t <= QUICK
                && shape(p) == shape(g)
                && shape(g) == shape(n);
            if between
                && let (Some(&a), Some(&b)) = (self.plucked.get(&(i - 1)), self.plucked.get(&(i + 1)))
                && b > a
            {
                let at = a + ((g.t - p.t) / (n.t - p.t) * (b - a) as f64) as u64;
                let span = ((0.4 * (b - a) as f64) as u64).min((0.06 * src.rate() as f64) as u64);
                let midis = g.midis.clone(); // (already shifted: `transpose`)
                let treble = treble_rise(src, at, span);
                let string = || string_rise(src, at, span, &midis);
                let struck = treble.is_some_and(|r| r >= UPSTROKE_RISE) || {
                    let r = string();
                    if treble.is_some()
                        && (r.is_some() || distinct(&midis) < 2)
                        && r.is_none_or(|r| r < RESTRUCK_RISE)
                    {
                        self.no_rise.insert(i); // (measured, and no restrike: settled)
                    }
                    r.is_some_and(|r| r >= RESTRUCK_RISE)
                };
                if struck {
                    self.judge(i, 0.0, now_wall);
                }
            }
            i += 1;
        }
    }

    /// Unjudged groups whose window contains st, nearest first (at most 2).
    fn candidates(&self, st: f64) -> Vec<usize> {
        let lo = self.times.partition_point(|&t| t < st - LATE);
        let hi = self.times.partition_point(|&t| t <= st + EARLY);
        let mut c: Vec<usize> = (lo..hi).filter(|&i| self.groups[i].state.is_none()).collect();
        // nearest first; a hammer-on, pull-off or tap (no pluck of its own) after a picked note not yet judged
        // yields to it: a pluck a little late for a grace note's picked note is that note's (it was taken by the
        // grace note, and the picked note, right, counted as missed)
        let picked: Vec<usize> = c.iter().copied().filter(|&j| !self.groups[j].legato).collect();
        let key = |i: usize| {
            let g = &self.groups[i];
            let mut d = (g.t - st).abs();
            if g.legato
                && picked
                    .iter()
                    .any(|&j| j < i && g.t - self.groups[j].t < LEGATO_YIELD)
            {
                d += LEGATO_YIELD;
            }
            d
        };
        c.sort_by(|&a, &b| key(a).total_cmp(&key(b)));
        c.truncate(2);
        c
    }

    /// Whether the pluck at capture index `index` played group `gi` (any pluck plays a muted one), from the sound
    /// just after it.
    fn check(&mut self, gi: usize, index: u64, src: &dyn SampleSource) -> Check {
        if self.groups[gi].muted {
            return Check::Yes;
        }
        let rate = src.rate();
        let n = self.window(gi, rate);
        let skip = (ATTACK_SKIP * rate as f64) as u64;
        self.buf.resize(n, 0.0);
        if !src.read(index + skip, &mut self.buf) {
            return if index + skip + n as u64 > src.written() {
                Check::Wait
            } else {
                Check::Gone
            };
        }
        self.before.resize(n, 0.0);
        let have_before = index >= n as u64 && src.read(index - n as u64, &mut self.before);
        let g = self.groups[gi].clone();
        LONE.set(false);
        let mut x = std::mem::take(&mut self.buf);
        let before = std::mem::take(&mut self.before);
        let mut out = if self.matches(&x, rate, &g, have_before.then_some(&before[..])) {
            Check::Yes
        } else {
            Check::No
        };
        // a slow strum: its last strings may come up to 60 ms after the pluck (the take report's test too)
        if out == Check::No && g.midis.len() >= 2 && !self.inst.is_bass() {
            for later in [0.03, 0.06] {
                let at = index + skip + (later * rate as f64) as u64;
                if !src.read(at, &mut x) {
                    if at + n as u64 > src.written() {
                        out = Check::Wait;
                    }
                    break;
                }
                if self.matches(&x, rate, &g, have_before.then_some(&before[..])) {
                    out = Check::Yes;
                    break;
                }
            }
        }
        self.buf = x;
        self.before = before;
        out
    }

    /// A chord rolled so slowly that its next string comes after the first one's window (over about 170 ms a string):
    /// the first pluck was refused as one string alone, and at the next one that string is no louder than it was, so
    /// it wouldn't count either. Called when `p` was refused too: heard against the sound before the first pluck,
    /// both strings are new. `within`: how long (s) after the first pluck this one may come. Returns that first pluck,
    /// the chord's own time. Two plucks of the root are still one string.
    fn roll(&mut self, gi: usize, p: Pluck, src: &dyn SampleSource, within: f64) -> Option<Pluck> {
        let lone = LONE.replace(false);
        let first = self
            .rolled
            .filter(|&(j, a)| {
                j == gi && a.index < p.index && p.index - a.index <= (within * src.rate() as f64) as u64
            })
            .map(|(_, a)| a);
        let Some(first) = first else {
            if lone {
                self.rolled = Some((gi, p));
            }
            return None;
        };
        let rate = src.rate();
        let n = self.window(gi, rate);
        let (mut x, mut before) = (vec![0.0; n], vec![0.0; n]);
        if first.index < n as u64 || !src.read(first.index - n as u64, &mut before) {
            return None;
        }
        let g = self.groups[gi].clone();
        let heard = [0.0, 0.03, 0.06].iter().any(|later| {
            src.read(p.index + ((ATTACK_SKIP + later) * rate as f64) as u64, &mut x)
                && self.matches(&x, rate, &g, Some(&before))
        });
        LONE.set(false);
        heard.then_some(first)
    }

    /// After group `gi` was played by pluck `p`: the single notes (or muted strings) that follow it on other strings
    /// closer than `RAKE` each get `p` moved on to its own time (they can't have a pluck of their own).
    fn rake_on(&mut self, gi: usize, p: Pluck, rate: u32) {
        if !one_string(&self.groups[gi]) {
            return;
        }
        let mut j = gi + 1;
        while j < self.groups.len() {
            let (a, b) = (&self.groups[j - 1], &self.groups[j]);
            if !raked(a, b) {
                break;
            }
            if b.state.is_none() {
                let d = b.t - self.groups[gi].t;
                let q = Pluck {
                    index: p.index + (d * rate as f64).round() as u64,
                    song_time: p.song_time + d,
                };
                self.raked.insert(q.index, j);
                self.pending.push(q);
            }
            j += 1;
        }
        self.pending.sort_by_key(|p| p.index);
    }

    /// After group `gi` was played: the muted strings raked into it just before (no pitch to hear, and any pluck
    /// plays a muted one) are played too, when the pluck went to the note they lead to.
    fn rake_back(&mut self, gi: usize, dt: f64, now_wall: f64) {
        let mut j = gi;
        while j > 0 && raked(&self.groups[j - 1], &self.groups[j]) && self.groups[j - 1].muted {
            j -= 1;
            if self.groups[j].state.is_none() {
                let dt = dt + self.groups[gi].t - self.groups[j].t; // the pluck against this string's own time
                self.judge(j, dt, now_wall);
            }
        }
    }

    fn place(&mut self, p: Pluck, src: &dyn SampleSource, now_wall: f64) -> Place {
        if let Some(&gi) = self.raked.get(&p.index) {
            // a rake's note: only its own
            if self.groups[gi].state.is_none() {
                match self.check(gi, p.index, src) {
                    Check::Wait => return Place::Wait,
                    Check::Yes => {
                        self.judge(gi, p.song_time - self.groups[gi].t, now_wall);
                        self.plucked.insert(gi, p.index);
                    }
                    _ => {}
                }
            }
            self.raked.remove(&p.index);
            self.used.insert(p.index);
            return Place::None;
        }
        if p.index < self.strum_end {
            self.used.insert(p.index); // the rest of a strum already judged
            return Place::None;
        }
        let cands = self.candidates(p.song_time);
        if let Some(gi) = self.early_to_retake(p.song_time, cands.first().copied()) {
            match self.check(gi, p.index, src) {
                Check::Yes => {
                    self.used.insert(p.index);
                    self.judge(gi, p.song_time - self.groups[gi].t, now_wall);
                    self.plucked.insert(gi, p.index);
                    return Place::Judged;
                }
                Check::Wait => return Place::Wait,
                _ => {}
            }
        }
        if cands.is_empty() {
            self.used.insert(p.index);
            self.stray(p.index);
            return Place::None;
        }
        for gi in cands {
            match self.check(gi, p.index, src) {
                Check::Yes => {
                    self.used.insert(p.index);
                    if self.groups[gi].midis.len() >= 2 {
                        self.strum_end = p.index + (STRUM * src.rate() as f64) as u64;
                    }
                    let dt = p.song_time - self.groups[gi].t;
                    self.judge(gi, dt, now_wall);
                    self.plucked.insert(gi, p.index);
                    self.rake_back(gi, dt, now_wall);
                    self.rake_on(gi, p, src.rate());
                    return Place::Judged;
                }
                Check::Wait => return Place::Wait, // not recorded yet; try again next frame
                Check::Gone => {
                    self.used.insert(p.index); // already overwritten: drop it
                    return Place::None;
                }
                Check::No => {
                    if let Some(first) = self.roll(gi, p, src, ROLL) {
                        self.used.insert(p.index);
                        self.strum_end = p.index + (STRUM * src.rate() as f64) as u64;
                        self.judge(gi, first.song_time - self.groups[gi].t, now_wall);
                        self.plucked.insert(gi, first.index);
                        return Place::Judged;
                    }
                    self.refused.insert(gi);
                    let off = (p.song_time - self.groups[gi].t).abs();
                    let e = self.refused_at.entry(gi).or_insert((p.index, off));
                    if off < e.1 {
                        *e = (p.index, off);
                    }
                }
            }
        }
        self.used.insert(p.index); // a pluck that matched nothing (wrong note)
        self.stray(p.index);
        Place::None
    }

    fn stray(&mut self, index: u64) {
        if self.strays.len() == STRAYS_KEPT {
            self.strays.pop_front();
        }
        self.strays.push_back(index);
    }

    /// What was judged in the chart stretch [`from`, `to`) (a take's), for its card: each group with its judgement
    /// and its pluck, and the plucks that played nothing, as samples of a recording that starts at capture index
    /// `start`. A group not judged yet counts as missed (the take is over).
    pub fn outcome(&self, from: f64, to: f64, start: u64) -> LiveTake {
        let sample = |i: u64| i.checked_sub(start).map(|d| d as usize);
        let lo = self.groups.partition_point(|g| g.t < from - 1e-3);
        let hi = self.groups.partition_point(|g| g.t < to);
        let groups = (lo..hi)
            .map(|gi| {
                let g = &self.groups[gi];
                LiveGroup {
                    gi,
                    t: g.t,
                    state: g.state.unwrap_or(Judgement::Miss),
                    dt: g.dt,
                    sample: g
                        .state
                        .filter(|&j| j != Judgement::Miss)
                        .and(self.plucked.get(&gi).copied())
                        .and_then(sample),
                    refused_at: self.refused_at.get(&gi).and_then(|&(i, _)| sample(i)),
                }
            })
            .collect();
        let strays = self.strays.iter().filter_map(|&i| sample(i)).collect();
        LiveTake { groups, strays }
    }

    /// A pluck heard at song time `from` or later whose sound isn't read yet (it may still play the next note).
    pub fn in_flight(&self, from: f64) -> bool {
        self.pending
            .iter()
            .any(|p| p.song_time >= from && !self.used.contains(&p.index))
    }

    /// Note by note: group `gi` passed over without being played (it counts as missed).
    pub fn pass(&mut self, gi: usize, now_wall: f64) {
        if self.groups.get(gi).is_some_and(|g| g.state.is_none()) {
            self.miss(gi, now_wall);
        }
    }

    /// Note by note: the song is held at group `gi` until it's played. Every pluck fed is checked against it alone,
    /// whenever it came (the song isn't moving, so its time doesn't count); a hammer-on, pull-off or tap is also
    /// looked for in the live signal (unless its pitch was just played, which would still be ringing). Played, it's
    /// judged a hit. Only plucks at capture index `since` or later count as wrong (one just before the hold was
    /// likely meant for the note before). Plucks after the one that played it stay for the scorer.
    pub fn wait_on(&mut self, gi: usize, since: u64, live: &Live, now_wall: f64) -> Held {
        let Some(g) = self.groups.get(gi) else {
            return Held::Waiting;
        };
        if g.state.is_some() {
            return Held::Played;
        }
        let (legato, live_ok) = (g.legato && !g.muted, g.repeats.is_empty());
        let mut out = Held::Waiting;
        let pending = std::mem::take(&mut self.pending);
        let mut rest = pending.into_iter();
        for p in rest.by_ref() {
            if self.used.contains(&p.index) {
                continue;
            }
            // a pluck made up for a rake's note is only for that note, and never a wrong one
            let raked = self.raked.get(&p.index).copied();
            if raked.is_some_and(|j| j != gi) {
                self.raked.remove(&p.index);
                self.used.insert(p.index);
                continue;
            }
            match self.check(gi, p.index, live.source) {
                Check::Yes => {
                    self.raked.remove(&p.index);
                    self.used.insert(p.index);
                    self.judge(gi, 0.0, now_wall);
                    out = Held::Played;
                    break;
                }
                Check::Wait => {
                    self.pending.push(p);
                    break;
                }
                Check::Gone => {
                    self.raked.remove(&p.index);
                    self.used.insert(p.index);
                }
                Check::No => {
                    self.raked.remove(&p.index);
                    self.used.insert(p.index);
                    let before = self.rolled.map(|r| r.1.index);
                    if self.roll(gi, p, live.source, ROLL_HELD).is_some() {
                        self.judge(gi, 0.0, now_wall);
                        out = Held::Played;
                        break;
                    }
                    if p.index >= since && raked.is_none() {
                        if self.rolled.map(|r| r.1.index) != before {
                            // one string of the chord, maybe the first of a roll: not wrong until no other comes
                            self.held_lone = Some(now_wall);
                        } else {
                            self.held_lone = None;
                            out = Held::Wrong;
                        }
                    }
                }
            }
        }
        self.pending.extend(rest);
        if out == Held::Played {
            self.held_lone = None;
        } else if self.held_lone.is_some_and(|t| now_wall - t >= ROLL) {
            self.held_lone = None;
            out = Held::Wrong;
        }
        if out == Held::Played || !legato || !live_ok {
            return out;
        }
        if now_wall - self.held_check >= 0.02 && live.level > 0.002 {
            self.held_check = now_wall;
            let n = self.window(gi, live.source.rate());
            self.buf.resize(n, 0.0);
            if live.source.latest(&mut self.buf) {
                let g = self.groups[gi].clone();
                let x = std::mem::take(&mut self.buf);
                let ok = self.matches(&x, live.source.rate(), &g, None);
                self.buf = x;
                if ok {
                    self.judge(gi, 0.0, now_wall);
                    return Held::Played;
                }
            }
        }
        out
    }

    fn legato(&mut self, now: f64, live: &Live, now_wall: f64) {
        let rate = live.source.rate();
        // the chart time the latest input was played at
        let heard = now - live.latency;
        let mut i = self.ptr;
        while i < self.groups.len() && self.groups[i].t - 0.05 <= heard {
            let gi = i;
            i += 1;
            let g = &self.groups[gi];
            if g.state.is_some()
                || !g.legato
                || g.muted
                || heard > g.t + LEGATO_LATE
                || now - g.last_check < 0.02 * self.speed
            {
                continue;
            }
            self.groups[gi].last_check = now;
            let n = self.window(gi, rate);
            self.buf.resize(n, 0.0);
            if live.level > 0.002 && live.source.latest(&mut self.buf) {
                let g = self.groups[gi].clone();
                let x = std::mem::take(&mut self.buf);
                let ok = self.matches(&x, rate, &g, None);
                self.buf = x;
                if ok {
                    // (half the window, real time, in chart seconds)
                    let heard_at = heard - n as f64 / rate as f64 / 2.0 * self.speed;
                    self.judge(gi, (heard_at - g.t).max(-self.perfect()), now_wall);
                }
            }
        }
    }
}

#[derive(PartialEq)]
enum Place {
    Judged,
    None,
    Wait,
}

#[cfg(test)]
mod tests {
    /// A spectrum (1 Hz bins to 6 kHz, a faint noise floor) with a peak of `h` at each (Hz, height).
    fn spectrum_of(peaks: &[(usize, f64)]) -> Vec<f64> {
        let mut mag = vec![0.01; 6000];
        for &(hz, h) in peaks {
            mag[hz] = h;
            mag[hz - 1] = h * 0.3;
            mag[hz + 1] = h * 0.3;
        }
        mag
    }

    #[test]
    fn an_out_of_tune_note_is_its_own_harmonics() {
        // A2 played 40 cents out (the whole guitar out, or a hard attack): its partials sit outside HARMONIC_TOL
        // of the in-tune A2's, but they are its own, not foreign
        let rate = 48000;
        let mut sp = Spectra::new();
        for cents in [-40.0, 40.0] {
            let x = testsig::additive_pluck(
                45.0 + cents / 100.0,
                rate,
                0.5,
                0.5,
                &[1.0, 0.8, 0.6, 0.5, 0.4, 0.3],
                0.005,
                1.0,
            );
            let w = &x[(0.02 * rate as f64) as usize..(0.105 * rate as f64) as usize];
            let share = foreign_share(&mut sp, w, rate, &[45], &[]);
            assert!(share < FOREIGN_MAX, "{cents:+} c: foreign share {share:.2}");
            // a semitone off is still another note
            assert!(foreign_share(&mut sp, w, rate, &[45 + cents.signum() as i32 * 2], &[]) > FOREIGN_MAX);
        }
    }

    #[test]
    fn a_bent_note_moves_the_pitch_while_it_sounds() {
        // a bend held 2 s from 1.0 s, a slide and a vibrato note later, a plain note between
        let mut a = arr(&[(1.0, 2, 7), (4.0, 2, 5), (6.0, 3, 5), (8.0, 1, 5)]);
        a.notes[0].techniques = Techs::BEND;
        a.notes[0].bend = 1.0;
        a.notes[0].sustain = 2.0;
        a.notes[1].sustain = 1.0;
        a.notes[2].techniques = Techs::SLIDE;
        a.notes[2].slide_to = 7;
        a.notes[2].sustain = 0.5;
        a.notes[3].techniques = Techs::VIBRATO;
        a.notes[3].sustain = 1.0;
        let g = build_groups(&a);
        assert_eq!(
            g.iter().map(|g| g.moves).collect::<Vec<_>>(),
            [true, false, true, true]
        );
        assert_eq!(g[0].end, 3.0);
        for (now, moving) in [
            (0.5, false),
            (2.5, true),
            (3.2, true),
            (3.4, false),
            (4.5, false),
            (6.6, true),
            (7.0, false),
            (8.5, true),
        ] {
            assert_eq!(pitch_moving(&g, now), moving, "at {now}");
        }
    }

    #[test]
    fn a_soft_note_under_a_ringing_harmonic_got_louder() {
        // C4 still ringing (its 3rd harmonic is G4's 2nd, 785 Hz), then G4 plucked softly: G4's own fundamental rose
        let rate = 48000;
        let mut sp = Spectra::new();
        let c4 = testsig::additive_pluck(60.0, rate, 1.0, 0.5, &[1.0, 0.6, 0.9, 0.3, 0.2], 0.005, 0.3);
        let mut y = c4.clone();
        let g4 = testsig::additive_pluck(67.0, rate, 0.5, 0.10, &[1.0, 0.4, 0.2], 0.005, 1.0);
        testsig::mix_at(&mut y, (0.5 * rate as f64) as usize, &g4);
        let at = |_: &[f32], t: f64| (t * rate as f64) as usize;
        let (before, _) = sp.spectrum(&y[at(&y, 0.40)..at(&y, 0.485)], rate);
        let (after, binhz) = sp.spectrum(&y[at(&y, 0.515)..at(&y, 0.60)], rate);
        assert!(note_present_in(&after, binhz, 67, Some(&before), false));
        // nothing plucked: the C4 alone, later, isn't a G4
        let (alone, _) = sp.spectrum(&c4[at(&c4, 0.515)..at(&c4, 0.60)], rate);
        assert!(!note_present_in(&alone, binhz, 67, Some(&before), false));
    }

    #[test]
    fn a_single_note_must_beat_its_neighbours() {
        // the low E string open: E2 beats F2 and Eb2 (a fret either way), F2 doesn't beat it; tuned 35 cents flat too
        let rate = 48000;
        let mut sp = Spectra::new();
        for cents in [0.0, -35.0] {
            let x = testsig::additive_pluck(
                40.0 + cents / 100.0,
                rate,
                0.5,
                0.5,
                &[1.0, 0.8, 0.6, 0.5, 0.4, 0.3],
                0.005,
                1.0,
            );
            let (mag, binhz) = sp.spectrum(
                &x[(0.015 * rate as f64) as usize..(0.1 * rate as f64) as usize],
                rate,
            );
            let group = |fret| build_groups(&arr(&[(1.0, 0, fret)])).remove(0);
            assert!(beats_neighbours(&mag, binhz, &group(0)), "E2, {cents} c");
            assert!(!beats_neighbours(&mag, binhz, &group(1)), "F2 for E2, {cents} c");
            // F2 played with E2 (the note before) still ringing louder: E2 is sounding, so it doesn't count against F2
            let mut y = testsig::additive_pluck(
                41.0 + cents / 100.0,
                rate,
                0.5,
                0.3,
                &[1.0, 0.8, 0.6, 0.5, 0.4, 0.3],
                0.005,
                1.0,
            );
            testsig::mix_at(&mut y, 0, &x);
            let (mag, binhz) = sp.spectrum(
                &y[(0.015 * rate as f64) as usize..(0.1 * rate as f64) as usize],
                rate,
            );
            let mut g = group(1);
            g.ringing = vec![40];
            assert!(beats_neighbours(&mag, binhz, &g), "F2 with E2 ringing, {cents} c");
        }
    }

    /// A power chord (A5 at the 5th fret: A2 E3 A3) beats its shape a fret up and a string over; in tune and 35
    /// cents flat.
    #[test]
    fn a_chord_must_beat_its_shape_moved() {
        let rate = 48000;
        let mut sp = Spectra::new();
        let shape = |s0: i32, f0: i32| {
            build_groups(&arr(&[
                (1.0, s0, f0),
                (1.0, s0 + 1, f0 + 2),
                (1.0, s0 + 2, f0 + 2),
            ]))
            .remove(0)
        };
        for cents in [0.0, -35.0] {
            let mut x = vec![0.0f32; rate as usize / 2];
            for m in [45.0, 52.0, 57.0] {
                let n = testsig::additive_pluck(
                    m + cents / 100.0,
                    rate,
                    0.5,
                    0.3,
                    &[1.0, 0.8, 0.6, 0.5, 0.4, 0.3],
                    0.005,
                    1.0,
                );
                testsig::mix_at(&mut x, 0, &n);
            }
            let (mag, binhz) = sp.spectrum(
                &x[(0.015 * rate as f64) as usize..(0.1 * rate as f64) as usize],
                rate,
            );
            assert!(chord_beats_neighbours(&mag, binhz, &shape(0, 5)), "A5, {cents} c");
            assert!(
                !chord_beats_neighbours(&mag, binhz, &shape(0, 6)),
                "A#5 for A5, {cents} c"
            );
            assert!(
                !chord_beats_neighbours(&mag, binhz, &shape(1, 5)),
                "D5 a string over for A5, {cents} c"
            );
        }
    }

    /// Once the guitar's tuning is learned, a note and its neighbours get the same leeway around it: a wrong note a
    /// fret off can't take a tuning halfway to the note really played (the search before learning let it), and a
    /// guitar 35 cents out still has its right notes.
    #[test]
    fn a_learned_tuning_judges_a_note_and_its_neighbours_alike() {
        let rate = 48000;
        let mut sp = Spectra::new();
        let group = |fret| build_groups(&arr(&[(1.0, 2, fret)])).remove(0);
        for cents in [0.0, -35.0, 35.0] {
            // D string, fret 2 (E3) played; E3 and F3 (fret 3, a fret off) expected
            let x = testsig::additive_pluck(
                52.0 + cents / 100.0,
                rate,
                0.5,
                0.5,
                &[1.0, 0.8, 0.6, 0.5, 0.4, 0.3],
                0.005,
                1.0,
            );
            let (mag, binhz) = sp.spectrum(
                &x[(0.015 * rate as f64) as usize..(0.1 * rate as f64) as usize],
                rate,
            );
            LEARNED.set(Some(cents));
            let right = beats_neighbours(&mag, binhz, &group(2));
            let wrong = beats_neighbours(&mag, binhz, &group(3));
            LEARNED.set(None);
            assert!(right, "E3 at {cents:+} c");
            assert!(!wrong, "F3 for E3 at {cents:+} c");
        }
    }

    /// The scorer learns the guitar's tuning from the single notes it credits: a guitar 30 cents sharp reads so.
    #[test]
    fn the_scorer_learns_the_guitars_tuning() {
        let rate = 48000;
        let frets = [2, 4, 5, 7, 5, 4, 2, 0];
        let notes: Vec<(f64, i32, i32)> = frets
            .iter()
            .enumerate()
            .map(|(i, &f)| (1.0 + 0.5 * i as f64, 2, f))
            .collect();
        let mut x = vec![0.0f32; rate as usize * 7];
        for &(t, _, f) in &notes {
            let y = testsig::additive_pluck(
                50.0 + f as f64 + 0.3,
                rate,
                0.45,
                0.4,
                &[1.0, 0.8, 0.6, 0.5, 0.4, 0.3],
                0.005,
                1.0,
            );
            testsig::mix_at(&mut x, (t * rate as f64) as usize, &y);
        }
        let mut s = Scorer::new(&arr(&notes));
        assert_eq!(s.learned_tuning(), None);
        s.feed(notes.iter().map(|&(t, _, _)| Pluck {
            index: (t * rate as f64) as u64,
            song_time: t,
        }));
        let src = Rec { rate, x };
        let live = Live {
            source: &src,
            level: 0.1,
            latency: 0.0,
        };
        s.update(6.0, Some(&live), 6.0);
        assert!(s.groups.iter().all(|g| g.state == Some(Judgement::Hit)));
        let c = s.learned_tuning().expect("learned");
        assert!((c - 30.0).abs() < 6.0, "learned {c:.1} c");
    }

    /// Power chords on a guitar whose strings sound `cents` off, the last three `last` off: how many of 12 are credited
    /// with the chart `up` frets from what's played, and the tuning learned.
    fn power_chords_heard(cents: f64, last: f64, up: i32) -> (usize, Option<f64>) {
        let rate = 48000;
        let frets = [3, 5, 7, 8, 5, 3, 10, 7, 5, 8, 3, 7];
        let shape = |f: i32| [(1, f), (2, f + 2), (3, f + 2)];
        let shapes: Vec<_> = frets.iter().map(|&f| shape(f + up)).collect();
        let list: Vec<(f64, &[(i32, i32)])> = (shapes.iter().enumerate())
            .map(|(i, s)| (1.0 + 0.6 * i as f64, &s[..]))
            .collect();
        let mut x = vec![0.0f32; rate as usize * 10];
        for (i, &f) in frets.iter().enumerate() {
            let cents = if i < 9 { cents } else { last };
            for (k, &(s, f)) in shape(f).iter().enumerate() {
                let m = ([40, 45, 50, 55][s as usize] + f) as f64 + cents / 100.0;
                let y =
                    testsig::additive_pluck(m, rate, 0.55, 0.2, &[1.0, 0.8, 0.6, 0.5, 0.4, 0.3], 0.005, 1.0);
                let at = 1.0 + 0.6 * i as f64 + 0.008 * k as f64;
                testsig::mix_at(&mut x, (at * rate as f64) as usize, &y);
            }
        }
        let mut s = Scorer::new(&chords(&list));
        s.feed(list.iter().map(|&(t, _)| Pluck {
            index: (t * rate as f64) as u64,
            song_time: t,
        }));
        let src = Rec { rate, x };
        let live = Live {
            source: &src,
            level: 0.1,
            latency: 0.0,
        };
        s.update(9.5, Some(&live), 9.5);
        let heard = s
            .groups
            .iter()
            .filter(|g| g.state == Some(Judgement::Hit))
            .count();
        (heard, s.learned_tuning())
    }

    /// Struck strings sound sharp, so the tolerance sits round where they sound (D977): chords sounding 54 cents
    /// up are heard, and those a fret under the chart and 48 sharp are not.
    #[test]
    fn a_sharp_guitar_is_heard_like_a_flat_one() {
        for cents in [-40.0, 0.0, 30.0, 54.0] {
            let (heard, _) = power_chords_heard(cents, cents, 0);
            assert_eq!(heard, 12, "{cents:+} c");
        }
        for (cents, up) in [(48.0, 1), (-35.0, -1)] {
            let (heard, _) = power_chords_heard(cents, cents, up);
            assert_eq!(heard, 0, "{cents:+} c, the chart {up:+} fret");
        }
    }

    /// A song of chords only tells the guitar's tuning too.
    #[test]
    fn chords_alone_tell_the_guitars_tuning() {
        for cents in [-30.0, 5.0, 35.0] {
            let c = power_chords_heard(cents, cents, 0).1.expect("learned");
            assert!((c - cents).abs() < 6.0, "learned {c:.1} c of {cents}");
        }
        // ...and the tolerance then sits round it: chords further out than a guitar in tune may be are still heard
        assert_eq!(power_chords_heard(-36.0, -52.0, 0).0, 12);
        assert!(power_chords_heard(-52.0, -52.0, 0).0 < 12);
    }

    #[test]
    fn a_note_a_fret_lower_is_outside_the_band() {
        // a single note's spectrum (16384 bins at 48 kHz): G2 sounding, peaking in bin 34 (99.6 Hz), nothing at G#2
        let binhz = 48000.0 / 16384.0;
        let mut mag = vec![0.01; 2000];
        for (k, v) in [(32, 20.0), (33, 80.0), (34, 100.0), (35, 30.0), (36, 5.0)] {
            mag[k] = v;
        }
        let gs2 = midi_to_hz(44.0);
        // G#2's band (-3%) starts at 100.7 Hz: bin 34 is outside it, so G2's peak isn't taken for G#2's
        assert_eq!(sharp_peak(&mag, binhz, gs2, 0.03), 0.0);
        assert!(peak(&mag, binhz, gs2, 0.03) < 50.0);
        assert_eq!(sharp_peak(&mag, binhz, midi_to_hz(43.0), 0.03), 100.0);
    }

    #[test]
    fn a_quiet_low_string_is_a_peak_of_its_own_only_if_it_is_one() {
        // D5: D3 (147 Hz) a twentieth of the chord's strongest partial, A3 and D4 the strong ones
        let quiet = spectrum_of(&[(147, 5.0), (220, 60.0), (294, 100.0)]);
        assert!(
            !fundamental_present_in(&quiet, 1.0, 50, None, true),
            "present's 12% gate says no"
        );
        assert!(fundamental_ringing_in(&quiet, 1.0, 50));
        // nothing at D3 at all
        let none = spectrum_of(&[(220, 60.0), (294, 100.0)]);
        assert!(!fundamental_ringing_in(&none, 1.0, 50));
        // only the skirt of a louder note a semitone up (156 Hz, D#3), no peak at D3's own frequency
        let mut skirt = spectrum_of(&[(156, 100.0), (220, 60.0)]);
        for (k, v) in [(150, 8.0), (151, 12.0), (152, 20.0), (153, 40.0), (154, 70.0)] {
            skirt[k] = v;
        }
        assert!(!fundamental_ringing_in(&skirt, 1.0, 50));
        // a peak under a fortieth of the strongest is noise
        let faint = spectrum_of(&[(147, 2.0), (220, 60.0), (294, 100.0)]);
        assert!(!fundamental_ringing_in(&faint, 1.0, 50));
    }

    use super::*;
    use qrs_formats::model::{Beat, Chord};

    struct Rec {
        rate: u32,
        x: Vec<f32>,
    }
    impl SampleSource for Rec {
        fn rate(&self) -> u32 {
            self.rate
        }
        fn written(&self) -> u64 {
            self.x.len() as u64
        }
        fn read(&self, start: u64, out: &mut [f32]) -> bool {
            let s = start as usize;
            if s + out.len() > self.x.len() {
                return false;
            }
            out.copy_from_slice(&self.x[s..s + out.len()]);
            true
        }
        fn latest(&self, out: &mut [f32]) -> bool {
            if out.len() > self.x.len() {
                return false;
            }
            let s = self.x.len() - out.len();
            out.copy_from_slice(&self.x[s..]);
            true
        }
    }

    /// A plucked guitar note (fundamental + harmonics, decaying).
    fn add_note(x: &mut [f32], rate: u32, at: f64, midi: i32, amp: f32) {
        let f = midi_to_hz(midi as f64);
        let start = (at * rate as f64) as usize;
        for i in 0..(rate as usize) {
            if start + i >= x.len() {
                break;
            }
            let t = i as f64 / rate as f64;
            let w = std::f64::consts::TAU * f * t;
            let v = (w.sin() + 0.5 * (2.0 * w).sin() + 0.25 * (3.0 * w).sin()) * (-t * 3.0).exp();
            x[start + i] += amp * v as f32;
        }
    }

    fn arr(notes: &[(f64, i32, i32)]) -> Arrangement {
        let mut a = Arrangement::new("Lead");
        a.notes = notes.iter().map(|&(t, s, f)| Note::new(t, s, f)).collect();
        a.beats = (0..20)
            .map(|i| Beat {
                time: i as f64 * 0.5,
                measure: if i % 4 == 0 { 1 } else { -1 },
            })
            .collect();
        a
    }

    /// On the other strings, a string's lower notes from the last second may still sound (a finger left on a lower
    /// fret): F3 under the A string's F#3 rings at the D string's Ab3 after it, a higher note before it doesn't.
    #[test]
    fn a_string_may_drop_back_to_a_lower_fret() {
        let g = build_groups(&arr(&[
            (0.9, 1, 10),
            (1.0, 1, 8),
            (1.2, 2, 6),
            (1.4, 3, 6),
            (1.6, 1, 9),
            (1.95, 2, 6),
        ]));
        assert_eq!(g[5].midis, vec![56]);
        assert!(g[5].ringing.contains(&53), "{:?}", g[5].ringing);
        assert!(!g[5].ringing.contains(&55), "{:?}", g[5].ringing);
        let late = build_groups(&arr(&[(1.0, 1, 8), (1.6, 1, 9), (1.8, 3, 6), (2.3, 2, 6)]));
        assert!(!late[3].ringing.contains(&53), "{:?}", late[3].ringing);
    }

    /// A note can't still ring on a string the next note plays: F3 (A string, 8th fret) isn't ringing at the F#3 on
    /// the same string after it, where the Ab3 on the D string still is (Rush's The Camera Eye: an F3 played for the
    /// F#3 passed as the note before ringing). A hammer-on right after a note sounds in its window.
    #[test]
    fn a_note_on_the_same_string_is_not_ringing() {
        let g = build_groups(&arr(&[
            (1.0, 1, 8),
            (1.2, 2, 6),
            (1.4, 1, 9),
            (2.0, 1, 7),
            (2.06, 1, 9),
        ]));
        assert_eq!(g[2].midis, vec![54]);
        assert_eq!(g[2].ringing, vec![56]);
        let mut a = arr(&[(2.0, 1, 7), (2.06, 1, 9)]);
        a.notes[1].techniques = Techs::HAMMER_ON;
        assert!(build_groups(&a)[0].ringing.contains(&54));
        assert!(!g[3].ringing.contains(&54), "{:?}", g[3].ringing);
    }

    /// Dynamic difficulty (P54.28): the phrases ahead change level; what was judged stays judged.
    #[test]
    fn recharting_keeps_what_was_judged_and_replaces_the_rest() {
        let easy = arr(&[(1.0, 0, 3), (2.0, 0, 5), (5.0, 0, 3)]);
        let full = arr(&[
            (1.0, 0, 3),
            (1.5, 0, 4),
            (2.0, 0, 5),
            (5.0, 0, 3),
            (5.5, 1, 5),
            (6.0, 0, 7),
        ]);
        let mut s = Scorer::new(&easy);
        s.transpose(2);
        s.update(3.0, None, 100.0); // the first two pass unplayed: missed
        assert_eq!(s.counts().miss, 2);
        s.groups[0].state = Some(Judgement::Hit);
        // the phrase from 4 s on at its full level
        assert_eq!(s.rechart(&full, 4.0), 0);
        let times: Vec<f64> = s.groups.iter().map(|g| g.t).collect();
        assert_eq!(
            times,
            [1.0, 2.0, 5.0, 5.5, 6.0],
            "1.5 is behind the seam: not added"
        );
        assert_eq!(s.groups[0].state, Some(Judgement::Hit));
        assert_eq!(s.groups[1].state, Some(Judgement::Miss));
        assert!(s.groups[2..].iter().all(|g| g.state.is_none()));
        // the new groups are transposed like the old ones (E2 + 5 + 2)
        assert_eq!(s.groups[3].midis, vec![45 + 5 + 2]);
        assert_eq!(s.groups[2].midis, s.groups[0].midis);
        // and the scorer carries on into them
        s.update(7.0, None, 101.0);
        assert_eq!(s.counts().miss, 4);
        assert_eq!(s.counts().hit, 1);
        // a seam behind judged notes drops them, and says how many
        assert_eq!(s.rechart(&easy, 1.5), 4);
        assert_eq!(s.groups.len(), 3);
        s.update(7.0, None, 102.0);
        assert_eq!(s.counts().judged(), 3);
    }

    /// P61 H3: with the input gone notes pass unheard: no miss, the streak stands; what was called missed before the
    /// loss was noticed is taken back; from its return on, and played again after a seek, they're judged.
    #[test]
    fn a_note_the_input_wasnt_there_for_isnt_missed() {
        let times: Vec<(f64, i32, i32)> = (1..=8).map(|k| (k as f64, 0, 3)).collect();
        let mut s = Scorer::new(&arr(&times));
        s.streak = 5;
        s.groups[0].state = Some(Judgement::Hit);
        s.update(1.5, None, 1.0);
        // (gone from 1.6 s on, noticed at 3.9: the note at 2 and 3 were called missed)
        s.update(3.9, None, 3.4);
        assert_eq!((s.counts().miss, s.streak), (2, 0));
        s.deafen(1.6, 3.9);
        assert_eq!((s.counts().miss, s.unheard(), s.streak), (0, 2, 5));
        s.deafen(1.6, 5.0);
        s.update(5.0, None, 4.5);
        // (back at 5: the note there may have been struck before it was)
        s.update(6.5, None, 6.0);
        assert_eq!(
            (s.counts().miss, s.unheard()),
            (1, 4),
            "2, 3, 4 and 5 unheard, 6 missed"
        );
        assert_eq!(s.counts().hit, 1);
        assert!(s.unheard_in(2.0, 3.0) && !s.unheard_in(6.0, 9.0));
        s.reset_from(2.5);
        assert_eq!(s.unheard(), 1, "played again");
        s.update(4.5, None, 9.0);
        assert_eq!(s.counts().miss, 2);
    }

    #[test]
    fn groups_merge_double_stops_and_track_ringing() {
        let mut a = arr(&[(1.0, 0, 3), (1.005, 1, 5), (2.0, 0, 3)]);
        a.chords.push(Chord {
            time: 3.0,
            chord_id: 0,
            name: "x".into(),
            notes: vec![Note {
                techniques: Techs::FRET_HAND_MUTE,
                ..Note::new(3.0, 0, 0)
            }],
            techniques: Techs::NONE,
            sustain: 0.0,
            frets: vec![],
            fingers: vec![],
            high_density: false,
        });
        let g = build_groups(&a);
        assert_eq!(g.len(), 3);
        assert_eq!(g[0].midis, vec![43, 50]); // E2+3 = G2, A2+5 = D3
        assert!(g[1].repeats.contains(&43));
        assert!(g[2].muted);
    }

    #[test]
    fn right_note_on_time_is_a_hit_wrong_note_is_not() {
        let rate = 48000;
        let mut x = vec![0.0f32; rate as usize * 6];
        add_note(&mut x, rate, 1.0, 43, 0.3); // G2: right
        add_note(&mut x, rate, 2.05, 46, 0.3); // chart wants A2 (45) at 2.0: wrong note (A#2)
        add_note(&mut x, rate, 3.25, 47, 0.3); // B2 at 3.25 for 3.0: late
        let a = arr(&[(1.0, 0, 3), (2.0, 0, 5), (3.0, 0, 7)]);
        let mut s = Scorer::new(&a);
        let src = Rec { rate, x };
        s.feed([
            Pluck {
                index: rate as u64,
                song_time: 1.0,
            },
            Pluck {
                index: (2.05 * rate as f64) as u64,
                song_time: 2.05,
            },
            Pluck {
                index: (3.25 * rate as f64) as u64,
                song_time: 3.25,
            },
        ]);
        let live = Live {
            source: &src,
            level: 0.1,
            latency: 0.0,
        };
        s.update(5.0, Some(&live), 5.0);
        let states: Vec<_> = s.groups.iter().map(|g| g.state).collect();
        assert_eq!(
            states,
            vec![Some(Judgement::Hit), Some(Judgement::Miss), Some(Judgement::Late)]
        );
        assert_eq!(s.score(), 150);
        assert!((s.accuracy() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn a_transposed_scorer_wants_the_shifted_pitch() {
        let rate = 48000;
        let mut x = vec![0.0f32; rate as usize * 4];
        add_note(&mut x, rate, 1.0, 45, 0.3); // the chart's G2 (43) two semitones up
        add_note(&mut x, rate, 2.05, 48, 0.3); // the chart's C3 (48) as written: wrong once shifted (D3)
        let a = arr(&[(1.0, 0, 3), (2.0, 0, 8)]);
        let mut s = Scorer::new(&a);
        s.transpose(5);
        s.transpose(2); // absolute, not cumulative
        assert_eq!(s.shift(), 2);
        assert_eq!(s.groups[0].midis, vec![45]);
        let src = Rec { rate, x };
        let plucks = [
            Pluck {
                index: rate as u64,
                song_time: 1.0,
            },
            Pluck {
                index: (2.05 * rate as f64) as u64,
                song_time: 2.05,
            },
        ];
        let live = Live {
            source: &src,
            level: 0.1,
            latency: 0.0,
        };
        s.feed(plucks);
        s.update(4.0, Some(&live), 4.0);
        let states: Vec<_> = s.groups.iter().map(|g| g.state).collect();
        assert_eq!(states, vec![Some(Judgement::Hit), Some(Judgement::Miss)]);
        // back to the chart's own pitch: the first note is now the wrong one, the second right
        let mut s = Scorer::new(&a);
        s.transpose(2);
        s.transpose(0);
        s.feed(plucks);
        s.update(4.0, Some(&live), 4.0);
        let states: Vec<_> = s.groups.iter().map(|g| g.state).collect();
        assert_eq!(states, vec![Some(Judgement::Miss), Some(Judgement::Hit)]);
    }

    /// P54.14: under a capo on fret 2, the chart's open low E sounds F#2 (the capo's fret) and its fret 5 is A2 as
    /// charted (frets count from the nut); the open E itself (no capo on) is a wrong note, so is a fret 5 moved up
    /// by the capo. Without the capo (`drop_capo`) the same notes sound the same, so the judgements don't change.
    #[test]
    fn a_capo_moves_the_open_strings_only() {
        let rate = 48000;
        let mut x = vec![0.0f32; rate as usize * 6];
        add_note(&mut x, rate, 1.0, 42, 0.3); // F#2: the open E under the capo, right
        add_note(&mut x, rate, 2.0, 45, 0.3); // A2: fret 5 as charted, right
        add_note(&mut x, rate, 3.0, 40, 0.3); // E2: the open string without the capo, wrong
        add_note(&mut x, rate, 4.0, 47, 0.3); // B2: fret 5 counted from the capo, wrong
        let mut a = arr(&[(1.0, 0, 0), (2.0, 0, 5), (3.0, 0, 0), (4.0, 0, 5)]);
        a.capo = 2;
        let want = vec![
            Some(Judgement::Hit),
            Some(Judgement::Hit),
            Some(Judgement::Miss),
            Some(Judgement::Miss),
        ];
        let src = Rec { rate, x };
        let plucks: Vec<Pluck> = [1.0, 2.0, 3.0, 4.0]
            .iter()
            .map(|&t| Pluck {
                index: (t * rate as f64) as u64,
                song_time: t,
            })
            .collect();
        let live = Live {
            source: &src,
            level: 0.1,
            latency: 0.0,
        };
        for drop in [false, true] {
            let mut a = a.clone();
            if drop {
                assert_eq!(a.drop_capo(), 2);
                assert_eq!(a.notes[0].fret, 2);
            }
            let mut s = Scorer::new(&a);
            assert_eq!(s.groups[0].midis, vec![42]);
            assert_eq!(s.groups[1].midis, vec![45]);
            s.feed(plucks.clone());
            s.update(5.5, Some(&live), 5.5);
            let states: Vec<_> = s.groups.iter().map(|g| g.state).collect();
            assert_eq!(states, want, "without the capo: {drop}");
        }
        // a natural harmonic charted at fret 14 over a capo on 2 is the 12th-fret harmonic above the capo
        let mut h = Note::new(0.0, 0, 14);
        h.techniques = Techs::HARMONIC;
        assert_eq!(note_midi(&[40], 2, &h), 40 + 2 + 12);
        assert_eq!(note_midi(&[40], 0, &h), 40 + 14);
    }

    #[test]
    fn plucks_wait_for_their_audio() {
        let rate = 48000;
        let a = arr(&[(1.0, 0, 3)]);
        let mut s = Scorer::new(&a);
        let src = Rec {
            rate,
            x: vec![0.0; rate as usize + 100],
        }; // the window after the pluck isn't recorded yet
        s.feed([Pluck {
            index: rate as u64,
            song_time: 1.0,
        }]);
        let live = Live {
            source: &src,
            level: 0.1,
            latency: 0.0,
        };
        s.update(1.1, Some(&live), 1.1);
        assert_eq!(s.pending.len(), 1);
        assert!(s.groups[0].state.is_none());
    }

    /// Note by note: held at a note, a wrong pluck says so, the right one (whenever it comes) plays it; a pluck
    /// whose sound isn't in yet waits; a chord needs its shape; plucks after the one that played it are kept.
    #[test]
    fn a_held_note_waits_for_the_right_pluck() {
        let rate = 48000;
        let at = |t: f64| (t * rate as f64) as u64;
        let mut x = vec![0.0f32; rate as usize * 8];
        add_note(&mut x, rate, 2.0, 46, 0.3); // A#2: wrong (the chart wants G2 at 1.0)
        add_note(&mut x, rate, 3.0, 43, 0.3); // G2: right
        add_note(&mut x, rate, 4.0, 45, 0.3); // the next note, played straight after
        let a = arr(&[(1.0, 0, 3), (1.5, 0, 5)]);
        let mut s = Scorer::new(&a);
        let src = Rec { rate, x };
        let live = Live {
            source: &src,
            level: 0.1,
            latency: 0.0,
        };
        assert_eq!(s.wait_on(0, at(1.5), &live, 1.0), Held::Waiting);
        let pluck = |t: f64| Pluck {
            index: at(t),
            song_time: 1.0,
        };
        s.feed([pluck(2.0)]);
        assert_eq!(s.wait_on(0, at(1.5), &live, 2.2), Held::Wrong);
        assert!(s.groups[0].state.is_none());
        s.feed([pluck(3.0), pluck(4.0)]);
        assert_eq!(s.wait_on(0, at(1.5), &live, 3.2), Held::Played);
        assert_eq!(s.groups[0].state, Some(Judgement::Hit));
        assert_eq!(s.pending.len(), 1, "the next note's pluck is kept");
        assert_eq!(s.wait_on(0, at(1.5), &live, 3.3), Held::Played);

        // a wrong pluck from before the hold isn't called wrong
        let mut s = Scorer::new(&a);
        s.feed([pluck(2.0)]);
        assert_eq!(s.wait_on(0, at(2.5), &live, 2.6), Held::Waiting);

        // the right pluck, its sound not in yet
        let short = Rec {
            rate,
            x: src.x[..at(3.05) as usize].to_vec(),
        };
        let live_short = Live {
            source: &short,
            level: 0.1,
            latency: 0.0,
        };
        let mut s = Scorer::new(&a);
        s.feed([pluck(3.0)]);
        assert_eq!(s.wait_on(0, 0, &live_short, 3.05), Held::Waiting);
        assert_eq!(s.pending.len(), 1);
        assert_eq!(s.wait_on(0, 0, &live, 3.2), Held::Played);

        // a chord: G5 (G2 D3 G3) strummed right, then a wrong shape (A5) isn't it
        let mut x = vec![0.0f32; rate as usize * 4];
        for m in [45, 52, 57] {
            add_note(&mut x, rate, 1.0, m, 0.2);
        }
        for m in [43, 50, 55] {
            add_note(&mut x, rate, 2.5, m, 0.2);
        }
        let src = Rec { rate, x };
        let live = Live {
            source: &src,
            level: 0.1,
            latency: 0.0,
        };
        let a = arr(&[(1.0, 0, 3), (1.0, 1, 5), (1.0, 2, 5)]);
        let mut s = Scorer::new(&a);
        assert_eq!(s.groups.len(), 1);
        s.feed([pluck(1.0)]);
        assert_eq!(s.wait_on(0, 0, &live, 1.2), Held::Wrong);
        s.feed([pluck(2.5)]);
        assert_eq!(s.wait_on(0, 0, &live, 2.7), Held::Played);
    }

    /// A held chord rolled slowly, 200 and 600 ms a string: played at its second string, and not called wrong for its
    /// first if the next comes in time. Its root alone is wrong a moment later, and again when picked again.
    #[test]
    fn a_held_chord_may_be_rolled() {
        let rate = 48000;
        let a = chords(&[(1.0, &A5)]);
        // (what wait_on said, called every 10 ms with the sound so far)
        let said = |second: (i32, i32), gap: f64| {
            let mut x = vec![0.0f32; rate as usize * 4];
            add_strum(&mut x, rate, 1.0, &A5[..1], 0.0);
            add_strum(&mut x, rate, 1.0 + gap, &[second], 0.0);
            let mut s = Scorer::new(&a);
            let (mut out, mut fed) = (vec![], 0);
            for k in 90..350 {
                let now = k as f64 / 100.0;
                for at in [1.0, 1.0 + gap].into_iter().skip(fed) {
                    if at + 0.01 <= now {
                        s.feed([Pluck {
                            index: (at * rate as f64) as u64,
                            song_time: 1.0,
                        }]);
                        fed += 1;
                    }
                }
                let src = Rec {
                    rate,
                    x: x[..(now * rate as f64) as usize].to_vec(),
                };
                let live = Live {
                    source: &src,
                    level: 0.1,
                    latency: 0.0,
                };
                match s.wait_on(0, 0, &live, now) {
                    Held::Waiting => {}
                    h => out.push(h),
                }
                if out.last() == Some(&Held::Played) {
                    break;
                }
            }
            out
        };
        assert_eq!(said(A5[1], 0.2), [Held::Played]);
        assert_eq!(said(A5[1], 0.6), [Held::Wrong, Held::Played]);
        assert_eq!(said(A5[0], 0.6), [Held::Wrong, Held::Wrong]);
    }

    /// A held hammer-on is heard from the live signal without a pluck; a picked note isn't (a pluck is needed).
    #[test]
    fn a_held_hammer_on_is_heard_without_a_pluck() {
        let rate = 48000;
        let mut x = vec![0.0f32; rate as usize * 2];
        add_note(&mut x, rate, 1.2, 45, 0.3); // A2 sounding now
        let src = Rec { rate, x };
        let live = Live {
            source: &src,
            level: 0.1,
            latency: 0.0,
        };
        let mut a = arr(&[(1.0, 0, 3), (1.5, 0, 5)]);
        a.notes[1].techniques = Techs::HAMMER_ON;
        let mut s = Scorer::new(&a);
        assert_eq!(s.wait_on(1, 0, &live, 1.4), Held::Played);
        assert_eq!(s.groups[1].state, Some(Judgement::Hit));
        let a = arr(&[(1.0, 0, 3), (1.5, 0, 5)]);
        let mut s = Scorer::new(&a);
        assert_eq!(s.wait_on(1, 0, &live, 1.4), Held::Waiting);
    }

    /// The live legato window is the input's time, not the song clock's: with the input arriving 0.1 s behind (its
    /// latency, or the player's timing calibration), a hammer-on played 0.1 s after its time is still heard, and one
    /// played after `LEGATO_LATE` isn't; 0.25 s behind, it isn't missed before it's heard.
    #[test]
    fn a_hammer_on_is_listened_for_in_the_inputs_time() {
        let rate = 48000;
        let mut a = arr(&[(0.5, 0, 3), (1.0, 0, 5)]);
        a.notes[1].techniques = Techs::HAMMER_ON;
        for (latency, played, heard, ok) in [
            (0.1, 1.1, 1.18, true),
            (0.1, 1.25, 1.33, false),
            (0.25, 1.1, 1.18, true),
        ] {
            let mut x = vec![0.0f32; (heard * rate as f64) as usize];
            add_note(&mut x, rate, played, 45, 0.3);
            let src = Rec { rate, x };
            let live = Live {
                source: &src,
                level: 0.1,
                latency,
            };
            let mut s = Scorer::new(&a);
            // (with the input 0.25 s behind, past `LATE` on the song clock: not missed before it's heard)
            s.update(heard + latency, Some(&live), heard + latency);
            let st = s.groups[1].state;
            let credited = matches!(st, Some(Judgement::Hit | Judgement::Late));
            assert!(
                credited == ok && st.is_some(),
                "{latency} s behind, played at {played}: {st:?}"
            );
        }
    }

    /// A bent note is heard anywhere on its way up (here held at the top, a pre-bend); unbent, that pitch is wrong.
    #[test]
    fn a_bent_note_is_heard_on_its_way_up() {
        let rate = 48000;
        let mut x = vec![0.0f32; rate as usize * 3];
        add_note(&mut x, rate, 1.0, 52, 0.2); // A string fret 5 (D3) bent a tone
        let mut a = arr(&[(1.0, 1, 5)]);
        a.notes[0].techniques = Techs::BEND;
        a.notes[0].bend = 2.0;
        assert_eq!(score_strums(&a, x.clone(), &[1.0]), vec![Some(Judgement::Hit)]);
        let a = arr(&[(1.0, 1, 5)]);
        assert_eq!(score_strums(&a, x, &[1.0]), vec![Some(Judgement::Miss)]);
    }

    /// A rake: notes on the next strings 30 ms apart get one pluck from the detector, and each is heard by it; one
    /// that wasn't played still misses.
    #[test]
    fn a_rake_is_heard_from_one_pluck() {
        let rate = 48000;
        let a = arr(&[(1.0, 2, 2), (1.03, 3, 2), (1.06, 4, 2)]);
        let mut x = vec![0.0f32; rate as usize * 3];
        for (t, m) in [(1.0, 52), (1.03, 57), (1.06, 61)] {
            add_note(&mut x, rate, t, m, 0.15);
        }
        let hit = Some(Judgement::Hit);
        assert_eq!(score_strums(&a, x, &[1.0]), vec![hit; 3]);
        let mut x = vec![0.0f32; rate as usize * 3];
        for (t, m) in [(1.0, 52), (1.03, 57)] {
            add_note(&mut x, rate, t, m, 0.15);
        }
        assert_eq!(score_strums(&a, x, &[1.0]), vec![hit, hit, Some(Judgement::Miss)]);
    }

    /// A rake of muted strings into a note: one pluck, at the first muted string or at the note, plays all three;
    /// the note must still be the right one.
    #[test]
    fn muted_strings_raked_into_a_note_share_its_pluck() {
        let rate = 48000;
        let mut a = arr(&[(1.0, 0, 0), (1.047, 1, 0), (1.094, 2, 7)]);
        a.notes[0].techniques = Techs::FRET_HAND_MUTE;
        a.notes[1].techniques = Techs::FRET_HAND_MUTE;
        let hit = Some(Judgement::Hit);
        for m in [57, 58] {
            let mut x = vec![0.0f32; rate as usize * 3];
            add_note(&mut x, rate, 1.094, m, 0.15);
            for at in [1.0, 1.094] {
                let got = score_strums(&a, x.clone(), &[at]);
                if m == 57 {
                    assert_eq!(got, vec![hit; 3], "pluck at {at}");
                } else {
                    assert_eq!(got[2], Some(Judgement::Miss), "a wrong note, pluck at {at}");
                }
            }
        }
    }

    /// A down-up-down stab: the upstroke between two heard downstrokes counts though no pluck was found for it; a
    /// stab whose last strike has no pluck still misses it.
    #[test]
    fn an_upstroke_between_two_heard_strikes_counts() {
        let rate = 48000;
        let a = chords(&[(1.0, &A5), (1.16, &A5), (1.32, &A5)]);
        let mut x = vec![0.0f32; rate as usize * 3];
        for t in [1.0, 1.16, 1.32] {
            add_strum(&mut x, rate, t, &A5, 0.01);
        }
        let hit = Some(Judgement::Hit);
        assert_eq!(score_strums(&a, x.clone(), &[1.0, 1.32]), vec![hit; 3]);
        let miss = Some(Judgement::Miss);
        assert_eq!(score_strums(&a, x, &[1.0, 1.16]), vec![hit, hit, miss]);
        // the chord let ring where the middle strike is: nothing there rises
        let mut x = vec![0.0f32; rate as usize * 3];
        for t in [1.0, 1.32] {
            add_strum(&mut x, rate, t, &A5, 0.01);
        }
        assert_eq!(score_strums(&a, x, &[1.0, 1.32]), vec![hit, miss, hit]);
    }

    /// A note a slide (or a held bend) links on to isn't picked: it's heard from the live signal like a hammer-on.
    #[test]
    fn a_linked_note_needs_no_pluck() {
        let mut a = arr(&[(1.0, 4, 7), (1.2, 4, 9), (1.4, 4, 7)]);
        a.notes[0].techniques = Techs::SLIDE | Techs::LINK_NEXT;
        a.notes[0].slide_to = 9;
        let g = build_groups(&a);
        assert_eq!(
            g.iter().map(|g| g.legato).collect::<Vec<_>>(),
            [false, true, false]
        );
    }

    /// A chord chart: each (time, [(string, fret)]).
    fn chords(list: &[(f64, &[(i32, i32)])]) -> Arrangement {
        let mut a = arr(&[]);
        for &(t, shape) in list {
            a.chords.push(Chord {
                time: t,
                chord_id: 0,
                name: String::new(),
                notes: shape.iter().map(|&(s, f)| Note::new(t, s, f)).collect(),
                techniques: Techs::NONE,
                sustain: 0.0,
                frets: vec![],
                fingers: vec![],
                high_density: false,
            });
        }
        a
    }

    /// A strum: the strings one after another over `spread` seconds (in the order given), uneven levels.
    fn add_strum(x: &mut [f32], rate: u32, at: f64, shape: &[(i32, i32)], spread: f64) {
        let opens = [40, 45, 50, 55, 59, 64];
        let k = shape.len().max(2) - 1;
        for (j, &(s, f)) in shape.iter().enumerate() {
            let amp = [0.2, 0.12, 0.17, 0.1, 0.15, 0.13][j % 6];
            add_note(
                x,
                rate,
                at + spread * j as f64 / k as f64,
                opens[s as usize] + f,
                amp,
            );
        }
    }

    /// Score strums (pluck at each strum's start) against a chart: the groups' judgements.
    fn score_strums(a: &Arrangement, x: Vec<f32>, plucks: &[f64]) -> Vec<Option<Judgement>> {
        let rate = 48000;
        let mut s = Scorer::new(a);
        let src = Rec { rate, x };
        s.feed(plucks.iter().map(|&t| Pluck {
            index: (t * rate as f64) as u64,
            song_time: t,
        }));
        let live = Live {
            source: &src,
            level: 0.1,
            latency: 0.0,
        };
        s.update(30.0, Some(&live), 30.0);
        s.groups.iter().map(|g| g.state).collect()
    }

    const BM: [(i32, i32); 6] = [(0, 7), (1, 9), (2, 9), (3, 7), (4, 7), (5, 7)];
    const E_OPEN: [(i32, i32); 6] = [(0, 0), (1, 2), (2, 2), (3, 1), (4, 0), (5, 0)];
    const A5: [(i32, i32); 3] = [(0, 5), (1, 7), (2, 7)];

    /// D46: a chord counts with half its strings (at least two): a downstrum missing the top two strings, an
    /// upstrum catching only the top three of a chord repeated, a slow (50 ms) strum.
    #[test]
    fn partial_and_slow_strums_count() {
        let rate = 48000;
        let mut x = vec![0.0f32; rate as usize * 6];
        add_strum(&mut x, rate, 1.0, &BM[..4], 0.03); // 4 of 6
        let top: Vec<_> = BM[3..].iter().rev().copied().collect();
        add_strum(&mut x, rate, 2.0, &top, 0.015); // upstrum, 3 of 6 (the same chord again)
        add_strum(&mut x, rate, 3.0, &E_OPEN, 0.05); // a slow full strum
        let a = chords(&[(1.0, &BM), (2.0, &BM), (3.0, &E_OPEN)]);
        assert_eq!(
            score_strums(&a, x, &[1.0, 2.0, 3.0]),
            vec![Some(Judgement::Hit); 3]
        );
        // (before D46 a chord of six needed four: the upstrum's three weren't enough)
        let g = &build_groups(&a)[1];
        assert_eq!(need(g), 3);
        assert_eq!(need(&build_groups(&chords(&[(1.0, &A5[..2])]))[0]), 2);
    }

    /// The other side: a shape a fret off, another chord, the previous chord strummed again when the next is due,
    /// and a power chord's root with its octave alone (one note, not the chord) aren't the chord.
    #[test]
    fn wrong_shapes_still_miss() {
        let rate = 48000;
        let mut x = vec![0.0f32; rate as usize * 8];
        let up: Vec<_> = BM.iter().map(|&(s, f)| (s, f + 1)).collect();
        add_strum(&mut x, rate, 1.0, &up, 0.02); // Cm for Bm
        add_strum(&mut x, rate, 2.0, &E_OPEN, 0.02); // E for Bm
        add_strum(&mut x, rate, 3.0, &BM, 0.02); // Bm (right)
        add_strum(&mut x, rate, 3.5, &BM, 0.02); // Bm again where E is due
        let a = chords(&[(1.0, &BM), (2.0, &BM), (3.0, &BM), (3.5, &E_OPEN)]);
        let s = score_strums(&a, x, &[1.0, 2.0, 3.0, 3.5]);
        let miss = Some(Judgement::Miss);
        assert_eq!(s, vec![miss, miss, Some(Judgement::Hit), miss]);
        // (a root's 3rd harmonic is its fifth, so this is decided on what's heard, not shown by a strum here)
        let g = &build_groups(&chords(&[(1.0, &A5)]))[0];
        assert!(!enough(g, &[45, 57]));
        assert!(enough(g, &[45, 52]));
    }

    /// A power chord's root and octave alone are one note, not the chord, on the first strike and on a quick repeat.
    #[test]
    fn a_repeated_power_chord_needs_two_pitch_classes() {
        let gs = build_groups(&chords(&[(1.0, &A5), (1.157, &A5)]));
        assert!(!enough(&gs[0], &[45, 57]));
        assert!(!enough(&gs[1], &[45, 57]));
        assert!(enough(&gs[1], &[45, 52]));
        // another chord after it isn't a repeat: it needs two of its own pitch classes
        let e5: [(i32, i32); 3] = [(0, 0), (1, 2), (2, 2)];
        let gs = build_groups(&chords(&[(1.0, &A5), (1.157, &e5)]));
        assert!(!enough(&gs[1], &[40, 52]));
        // the same chord again after a rest isn't a quick repeat: its fifth must sound again (review of PR #16)
        let gs = build_groups(&chords(&[(1.0, &A5), (3.0, &A5)]));
        assert!(!enough(&gs[1], &[45, 57]));
    }

    // -- one string is not the chord (D960) -------------------------------------------------------------------

    /// `played` struck once where `shape` is charted; `before`: judged as before D960.
    fn strike(shape: &[(i32, i32)], played: &[(i32, i32)], before: bool) -> Option<Judgement> {
        let rate = 48000;
        let mut x = vec![0.0f32; rate as usize * 3];
        add_strum(&mut x, rate, 1.0, played, 0.02);
        let a = chords(&[(1.0, shape)]);
        let mut s = Scorer::new(&a);
        s.one_string_passes = before;
        let src = Rec { rate, x };
        s.feed([Pluck {
            index: rate as u64,
            song_time: 1.0,
        }]);
        let live = Live {
            source: &src,
            level: 0.1,
            latency: 0.0,
        };
        s.update(30.0, Some(&live), 30.0);
        s.groups[0].state
    }

    /// The root string alone has its fifth's 2nd harmonic (its own 3rd) and its octaves (its 2nd and 4th), so it
    /// passed for a power chord, a barre and an open chord (the 2026-12-22 review: 144 of 144 each). It is one
    /// string: a miss. Any two strings that aren't octaves of each other are still the chord (D46).
    #[test]
    fn one_string_is_not_the_chord() {
        let (hit, miss) = (Some(Judgement::Hit), Some(Judgement::Miss));
        let e5 = [(0, 0), (1, 2), (2, 2)];
        let g_barre = [(0, 3), (1, 5), (2, 5), (3, 4), (4, 3), (5, 3)];
        for shape in [&A5[..], &e5, &A5[..2], &E_OPEN, &g_barre, &BM] {
            assert_eq!(strike(shape, shape, false), hit, "{shape:?} whole");
            assert_eq!(
                strike(shape, &shape[..1], true),
                hit,
                "{shape:?}: its root passed before"
            );
            assert_eq!(
                strike(shape, &shape[..1], false),
                miss,
                "{shape:?}: its root alone"
            );
            assert_eq!(
                strike(shape, &shape[..2], false),
                hit,
                "{shape:?}: root and fifth"
            );
        }
        // a power chord's root and octave, the fifth left out: one note twice, not the chord
        assert_eq!(strike(&A5, &[A5[0], A5[2]], false), miss);
        assert_eq!(strike(&e5, &[e5[0], e5[2]], false), miss);
        // the fifth and the octave without the root: two notes of the chord
        assert_eq!(strike(&A5, &A5[1..], false), hit);
    }

    /// A guitar 40 cents out, its tuning not learned yet (only single notes teach it): its chords are heard, so their
    /// second string must be too, and the root alone is still one string.
    #[test]
    fn a_guitar_40_cents_out_still_has_a_second_string() {
        let rate = 48000;
        let mut wrong = Vec::new();
        for cents in [-40.0f64, 40.0] {
            for f in 0..10 {
                let shape = [(1, f), (2, f + 2), (3, f + 2)];
                for (played, want) in [(&shape[..], true), (&shape[..1], false)] {
                    let mut x = vec![0.0f32; rate as usize / 2];
                    add_strum(&mut x, rate, 0.2, played, 0.02);
                    let r = (cents / 1200.0).exp2();
                    let at = |i: usize| {
                        let p = i as f64 * r;
                        let k = p as usize;
                        let b = x.get(k + 1).copied().unwrap_or(0.0);
                        x[k] + (b - x[k]) * (p - k as f64) as f32
                    };
                    let g = build_groups(&chords(&[(1.0, &shape)]))[0].clone();
                    let from = ((0.2 / r + ATTACK_SKIP) * rate as f64) as usize;
                    let w: Vec<f32> = (from..from + window_for(&g, rate)).map(at).collect();
                    let (mag, binhz) = Spectra::new().spectrum(&w, rate);
                    let second = second_string(&mag, binhz, &g);
                    if second.is_none_or(|w| w >= SECOND_STRING_MIN) != want {
                        wrong.push(format!("{cents:+} c, {played:?} of {shape:?}: {second:?}"));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// A chord rolled 200 ms a string: its first string's window has only itself, its second's has a root that got
    /// no louder. Heard from before the roll, both are new. The root picked twice is still one string.
    #[test]
    fn a_slow_roll_is_heard_from_its_first_string() {
        let rate = 48000;
        let a = chords(&[(1.0, &A5)]);
        let judged = |second: (i32, i32)| {
            let mut x = vec![0.0f32; rate as usize * 3];
            add_strum(&mut x, rate, 1.0, &A5[..1], 0.0);
            add_strum(&mut x, rate, 1.2, &[second], 0.0);
            score_strums(&a, x, &[1.0, 1.2])[0]
        };
        // (on time: the chord is where its first string is)
        assert_eq!(judged(A5[1]), Some(Judgement::Hit));
        assert_eq!(judged(A5[0]), Some(Judgement::Miss));
    }

    /// What can't be told goes the player's way: a string an octave above another has every partial on the lower
    /// one's series, so the lower string alone still passes for the two; the upper one alone doesn't (the lower
    /// string's fundamental is missing).
    #[test]
    fn an_octave_above_a_string_cannot_be_told_from_it() {
        let octave = [(1, 0), (3, 2)]; // A2 A3
        assert_eq!(strike(&octave, &octave, false), Some(Judgement::Hit));
        assert_eq!(strike(&octave, &octave[..1], false), Some(Judgement::Hit));
        assert_eq!(strike(&octave, &octave[1..], false), Some(Judgement::Miss));
        // nothing to test in a group of one pitch twice
        let g = NoteGroup {
            midis: vec![45, 45],
            ..build_groups(&chords(&[(1.0, &octave)]))[0].clone()
        };
        assert_eq!(
            second_string(&spectrum_of(&[(110, 1.0), (220, 0.5)]), 1.0, &g),
            None
        );
    }

    /// A stiff string's upper partials are sharp of whole multiples (a low E's 12th by 11 Hz, more up the neck):
    /// still its own. Its fifth's fundamental, halfway between two of its partials, never is, down to a seven-string's low A.
    #[test]
    fn a_stiff_strings_sharp_partials_are_its_own() {
        for (f0, b) in [
            (82.4, 1.6e-4),
            (110.0, 9.0e-5),
            (164.8, 5.0e-4),
            (65.4, 2.0e-4),
            (55.0, 2.0e-4),
        ] {
            for k in 1..=(SECOND_TOP / f0) as usize {
                let f = k as f64 * f0 * (1.0 + b * (k * k) as f64).sqrt();
                assert!(on_series(f, f0), "partial {k} of {f0} Hz at {f:.1} Hz");
            }
            assert!(!on_series(1.5 * f0, f0), "the fifth over {f0} Hz");
            assert!(!on_series(4.5 * f0, f0), "the fifth's 3rd harmonic over {f0} Hz");
        }
    }

    /// A slow strum can make a second pluck 50 ms in (its later strings); it is the same strum, not an early
    /// strum of the chord after.
    #[test]
    fn a_strums_second_pluck_is_the_same_strum() {
        let rate = 48000;
        let mut x = vec![0.0f32; rate as usize * 4];
        add_strum(&mut x, rate, 1.0, &E_OPEN, 0.06);
        add_strum(&mut x, rate, 1.25, &E_OPEN, 0.02);
        let a = chords(&[(1.0, &E_OPEN), (1.25, &E_OPEN)]);
        let s = score_strums(&a, x, &[1.0, 1.055, 1.25]);
        assert_eq!(s, vec![Some(Judgement::Hit), Some(Judgement::Hit)]);
    }

    // -- bass mode (P32.3, D89) ------------------------------------------------------------------------------

    use crate::instrument::Instrument;
    use crate::testsig;

    /// A bass part: (time, string, fret), its strings tuned by `tuning` (semitones from E standard).
    fn bass_part(notes: &[(f64, i32, i32)], tuning: i32) -> Arrangement {
        let mut a = arr(notes);
        a.is_bass = true;
        a.tuning = vec![tuning; 4];
        a
    }

    /// Score plucked notes (midi, at) against `a` with `inst`: the judgements. `ks`: a Karplus-Strong string with a
    /// finger's attack, else soft additive notes whose 2nd harmonic is louder than the fundamental. Each note stops
    /// the one before (a 5 ms fade), in hiss at -74 dBFS.
    fn score_played(
        a: &Arrangement,
        inst: Instrument,
        played: &[(f64, f64)],
        amp: f32,
        ks: bool,
    ) -> Vec<Option<Judgement>> {
        let rate = 48000;
        let end = played.iter().map(|p| p.1).fold(0.0, f64::max) + 2.0;
        let mut x = vec![0.0f32; (end * rate as f64) as usize];
        for (k, &(m, at)) in played.iter().enumerate() {
            let note = if ks {
                testsig::ks_pluck(m, rate, 1.0, amp, 0.75, k as u32)
            } else {
                testsig::additive_pluck(m, rate, 1.0, amp, &[0.4, 1.0, 0.5, 0.3, 0.1], 0.01, 1.5)
            };
            let a0 = (at * rate as f64) as usize;
            for (i, v) in x.iter_mut().skip(a0).enumerate() {
                *v *= 1.0 - (i as f32 / 240.0).min(1.0);
            }
            testsig::mix_at(&mut x, a0, &note);
        }
        let hiss = testsig::hiss(x.len(), 0.0002, 4);
        testsig::mix_at(&mut x, 0, &hiss);
        let mut s = Scorer::new(a);
        s.set_instrument(inst);
        let src = Rec { rate, x };
        s.feed(played.iter().map(|&(_, t)| Pluck {
            index: (t * rate as f64) as u64,
            song_time: t,
        }));
        let live = Live {
            source: &src,
            level: 0.1,
            latency: 0.0,
        };
        s.update(end + 5.0, Some(&live), end + 5.0);
        s.groups.iter().map(|g| g.state).collect()
    }

    /// A bass part on a bass, every string and down to a low B (B standard), soft to loud, two timbres: the right
    /// notes are hits, a note a semitone off (either way) is a miss.
    #[test]
    fn bass_notes_are_scored_on_a_bass() {
        let hit = Some(Judgement::Hit);
        let miss = Some(Judgement::Miss);
        for tuning in [0, -5] {
            // open, 3rd, 5th, 7th fret on each string, a note every 0.4 s
            let chart: Vec<(f64, i32, i32)> = (0..16)
                .map(|k| (1.0 + 0.4 * k as f64, (k / 4) as i32, [0, 3, 5, 7][k % 4]))
                .collect();
            let a = bass_part(&chart, tuning);
            let opens = a.open_string_midi();
            let right: Vec<(f64, f64)> = chart
                .iter()
                .map(|&(t, st, f)| ((opens[st as usize] + f) as f64, t))
                .collect();
            for ks in [true, false] {
                for amp in [0.01f32, 0.1, 0.5] {
                    let got = score_played(&a, Instrument::Bass, &right, amp, ks);
                    assert_eq!(got, vec![hit; 16], "tuning {tuning} ks {ks} amp {amp}");
                    // every note a semitone off: up on even notes, down on odd
                    let wrong: Vec<(f64, f64)> = right
                        .iter()
                        .enumerate()
                        .map(|(k, &(m, t))| (m + if k % 2 == 0 { 1.0 } else { -1.0 }, t))
                        .collect();
                    let got = score_played(&a, Instrument::Bass, &wrong, amp, ks);
                    let misses = got.iter().filter(|g| **g == miss).count();
                    assert_eq!(misses, 16, "tuning {tuning} ks {ks} amp {amp}: {got:?}");
                }
            }
        }
    }

    /// P62.18: an 8-string guitar's part in Drop E (public issue #31's tuning), open to the 7th fret on every string:
    /// the right notes are hits down to E1, a semitone off on the low strings is a miss.
    #[test]
    fn eight_strings_are_scored_on_a_guitar() {
        let chart: Vec<(f64, i32, i32)> = (0..32)
            .map(|k| (1.0 + 0.4 * k as f64, (k / 4) as i32, [0, 3, 5, 7][k % 4]))
            .collect();
        let mut a = arr(&chart);
        a.tuning = vec![-12, -10, -10, -10, -9, -9, -5, 0];
        let opens = a.open_string_midi();
        assert_eq!(opens, [28, 35, 40, 45, 50, 55, 59, 64]);
        let right: Vec<(f64, f64)> = chart
            .iter()
            .map(|&(t, st, f)| ((opens[st as usize] + f) as f64, t))
            .collect();
        for ks in [true, false] {
            for amp in [0.05f32, 0.3] {
                let got = score_played(&a, Instrument::Guitar, &right, amp, ks);
                assert_eq!(got, vec![Some(Judgement::Hit); 32], "ks {ks} amp {amp}");
                let wrong: Vec<(f64, f64)> = right.iter().map(|&(m, t)| (m + 1.0, t)).collect();
                let got = score_played(&a, Instrument::Guitar, &wrong, amp, ks);
                // (the low strings: higher up, a wrong note can be the right one still ringing from before)
                assert_eq!(got[..12], [Some(Judgement::Miss); 12], "ks {ks} amp {amp}");
            }
        }
    }

    /// D176: a fast riff (a note every 150 ms, E1 under a 5th and a 7th fret): each note's window stops before the
    /// next, so the right notes are hits; before, the next note in the window failed them.
    #[test]
    fn a_fast_bass_riff_is_scored() {
        let frets = [0, 0, 5, 7, 0, 0, 0, 0];
        let chart: Vec<(f64, i32, i32)> = (0..24)
            .map(|k| (1.0 + 0.15 * k as f64, 0, frets[k % 8]))
            .collect();
        let a = bass_part(&chart, 0);
        let opens = a.open_string_midi();
        let right: Vec<(f64, f64)> = chart
            .iter()
            .map(|&(t, st, f)| ((opens[st as usize] + f) as f64, t))
            .collect();
        for ks in [true, false] {
            let got = score_played(&a, Instrument::Bass, &right, 0.1, ks);
            let hits = got.iter().filter(|g| **g == Some(Judgement::Hit)).count();
            assert!(hits >= 22, "ks {ks}: {got:?}");
        }
    }

    /// D177: a real bass's sound, stiff-string overtones running sharp and plenty of them, over a low thump: the right
    /// note passes, a semitone off doesn't.
    #[test]
    fn a_note_with_real_overtones_is_heard() {
        let rate = 48000;
        let mut sp = crate::spectrum::Spectra::new();
        for m in [28, 33, 35, 40, 45, 50, 55] {
            let f = midi_to_hz(m as f64);
            let x: Vec<f32> = (0..(0.12 * rate as f64) as usize)
                .map(|i| {
                    let t = i as f64 / rate as f64;
                    let tone: f64 = (1..=30)
                        .map(|h| {
                            let h = h as f64;
                            let stiff = (1.0 + 0.00008 * h * h).sqrt();
                            (std::f64::consts::TAU * h * f * stiff * t).sin() / h.powf(0.7)
                        })
                        .sum();
                    let thump = 2.0 * (std::f64::consts::TAU * 58.0 * t).sin() * (-t * 30.0).exp();
                    (0.05 * (tone + thump)) as f32
                })
                .collect();
            let (mag, binhz) = sp.spectrum(&x, rate);
            let g = |n: i32| NoteGroup {
                t: 0.0,
                midis: vec![n],
                strings: vec![0],
                muted: false,
                legato: false,
                state: None,
                dt: 0.0,
                judged_wall: 0.0,
                last_check: -1.0,
                repeats: HashSet::new(),
                ringing: vec![],
                bends: vec![0],
                end: 0.0,
                moves: false,
            };
            assert!(explain_bass(&mag, binhz, &g(m), None).ok, "{m}");
            assert!(!explain_bass(&mag, binhz, &g(m + 1), None).ok, "{m} + 1");
            assert!(!explain_bass(&mag, binhz, &g(m - 1), None).ok, "{m} - 1");
        }
    }

    /// D176: a false pluck before a repeated note calls it early; the real pluck has it back, not the next note
    /// early and so on down the riff. On a bass (E1) and on a guitar (A2, the low string's 5th fret).
    #[test]
    fn a_false_pluck_does_not_push_a_riff_early() {
        for (a, inst, midi, fret) in [
            (bass_part(&[], 0), Instrument::Bass, 28.0, 0),
            (arr(&[]), Instrument::Guitar, 45.0, 5),
        ] {
            let c = false_pluck_riff(a, inst, midi, fret);
            assert_eq!((c.hit, c.early, c.miss), (8, 0, 0), "{inst:?} {c:?}");
        }
    }

    /// Eight repeated notes 0.3 s apart on the lowest string with a false pluck 0.15 s before the third: the counts.
    fn false_pluck_riff(mut a: Arrangement, inst: Instrument, midi: f64, fret: i32) -> Counts {
        let rate = 48000;
        let chart: Vec<(f64, i32, i32)> = (0..8).map(|k| (1.0 + 0.3 * k as f64, 0, fret)).collect();
        a.notes = arr(&chart).notes;
        let mut x = testsig::hiss(rate as usize * 6, 0.0002, 4);
        for k in 0..8 {
            let at = ((1.0 + 0.3 * k as f64) * rate as f64) as usize;
            testsig::mix_at(&mut x, at, &testsig::ks_pluck(midi, rate, 1.0, 0.1, 0.75, k));
        }
        let mut plucks: Vec<f64> = chart.iter().map(|c| c.0).collect();
        plucks.push(1.0 + 0.3 * 2.0 - 0.15);
        plucks.sort_by(f64::total_cmp);
        let src = Rec { rate, x };
        let play = |inst: Instrument| {
            let mut s = Scorer::new(&a);
            s.set_instrument(inst);
            for &t in &plucks {
                s.feed([Pluck {
                    index: (t * rate as f64) as u64,
                    song_time: t,
                }]);
                let live = Live {
                    source: &src,
                    level: 0.1,
                    latency: 0.0,
                };
                s.update(t, Some(&live), t);
            }
            let live = Live {
                source: &src,
                level: 0.1,
                latency: 0.0,
            };
            s.update(6.0, Some(&live), 6.0);
            s.counts()
        };
        play(inst)
    }

    /// On time is 100 ms of the player's time at any speed (P61.30): at half speed a strike 80 ms off (40 ms of the
    /// song) is a hit and one 140 ms off (70 ms of the song) is late, not a hit; at 150% the same.
    #[test]
    fn on_time_is_real_time_at_any_speed() {
        for speed in [0.25, 0.5, 1.0, 1.5] {
            for (real, want) in [
                (0.08, Judgement::Hit),
                (-0.08, Judgement::Hit),
                (0.13, Judgement::Late),
                (-0.13, Judgement::Early),
            ] {
                let mut s = Scorer::new(&arr(&[(2.0, 2, 5)]));
                s.set_speed(speed);
                s.judge(0, real * speed, 0.0);
                assert_eq!(s.groups[0].state, Some(want), "speed {speed}, {real} s");
            }
        }
    }

    /// A song tuned off A440: the right note is heard whether the guitar is tuned to the record or to concert pitch,
    /// and a fret off is still a miss. An octave in the offset takes the note as written or an octave down.
    #[test]
    fn the_songs_own_tuning_reaches_the_scorer() {
        let chart: Vec<(f64, i32, i32)> = (0..24)
            .map(|k| {
                (
                    1.0 + 0.4 * k as f64,
                    1 + (k % 4) as i32,
                    [0, 3, 5, 7, 8, 10][k % 6],
                )
            })
            .collect();
        let count = |offset: f64, cents: f64, semis: f64| {
            let mut a = arr(&chart);
            a.cent_offset = offset;
            let opens = a.open_string_midi();
            let played: Vec<(f64, f64)> = chart
                .iter()
                .map(|&(t, st, f)| ((opens[st as usize] + f) as f64 + semis + cents / 100.0, t))
                .collect();
            score_played(&a, Instrument::Guitar, &played, 0.1, true)
                .iter()
                .filter(|&&j| j == Some(Judgement::Hit))
                .count()
        };
        for offset in [-50.0, -35.0, 35.0, 50.0] {
            assert!(count(offset, offset, 0.0) >= 23, "{offset}: tuned to the record");
            assert!(count(offset, 0.0, 0.0) >= 23, "{offset}: tuned to concert pitch");
            for semis in [-1.0, 1.0] {
                let wrong = count(offset, offset, semis);
                assert!(wrong <= 4, "{offset}: {wrong} notes a fret {semis:+} off counted");
            }
        }
        assert!(count(-1200.0, 0.0, 0.0) >= 23, "as written");
        assert!(count(-1200.0, 0.0, -12.0) >= 23, "an octave down");
        assert!(count(-1235.0, -35.0, -12.0) >= 23, "an octave and 35 cents down");
        assert_eq!(song_offset(-1210.0), (-12, -10.0));
        assert_eq!(song_offset(1200.0), (12, 0.0));
        assert_eq!(song_offset(300.0), (0, 0.0));
    }

    /// P61 H2: a chart's tuning offset comes from the song file; a damaged one must not crash at a pluck.
    #[test]
    fn a_broken_tuning_offset_is_no_offset() {
        let broken = [
            1e12,
            -36000.0,
            100000.0,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
        ];
        // (checked first: without the limit the plucks below ask for more memory than the PC has)
        for c in broken {
            assert_eq!(song_offset(c), (0, 0.0), "{c}");
        }
        assert_eq!(song_offset(-2400.0), (-24, 0.0));
        let chart = [(1.0, 1, 3), (2.0, 1, 3), (2.0, 2, 5)];
        for c in broken {
            let mut a = arr(&chart);
            a.cent_offset = c;
            let opens = a.open_string_midi();
            let played: Vec<(f64, f64)> = chart
                .iter()
                .map(|&(t, st, f)| ((opens[st as usize] + f) as f64, t))
                .collect();
            score_played(&a, Instrument::Guitar, &played, 0.1, true);
        }
    }

    #[test]
    fn a_band_far_above_the_spectrum_is_empty() {
        let mag = spectrum_of(&[(100, 1.0)]);
        for f in [1e30, f64::MAX, f64::INFINITY] {
            assert_eq!(peak(&mag, 1.0, f, 0.03), 0.0);
            assert_eq!(sharp_peak(&mag, 1.0, f, 0.03), 0.0);
        }
    }

    /// A guitar can play a bass part (an octave up, on its low strings): hits, as before. A bass on a guitar part
    /// (the user's choice): the note an octave down counts in bass mode, not with a guitar set.
    #[test]
    fn a_guitar_on_a_bass_part_and_a_bass_on_a_guitar_part() {
        let hit = Some(Judgement::Hit);
        let chart: Vec<(f64, i32, i32)> = (0..8i32)
            .map(|k| (1.0 + 0.4 * k as f64, k / 2, 2 * (k % 2) + 3))
            .collect();
        let a = bass_part(&chart, 0);
        let opens = a.open_string_midi();
        let up: Vec<(f64, f64)> = chart
            .iter()
            .map(|&(t, st, f)| ((opens[st as usize] + f + 12) as f64, t))
            .collect();
        assert_eq!(score_played(&a, Instrument::Guitar, &up, 0.2, true), vec![hit; 8]);
        // the guitar part, played an octave down on a bass
        let g = arr(&chart);
        let gopens = g.open_string_midi();
        let down: Vec<(f64, f64)> = chart
            .iter()
            .map(|&(t, st, f)| ((gopens[st as usize] + f - 12) as f64, t))
            .collect();
        assert_eq!(score_played(&g, Instrument::Bass, &down, 0.2, true), vec![hit; 8]);
        let on_guitar = score_played(&g, Instrument::Guitar, &down, 0.2, true);
        assert!(
            on_guitar.iter().filter(|j| **j == hit).count() <= 2,
            "{on_guitar:?}"
        );
        // and at pitch on a bass, too
        let same: Vec<(f64, f64)> = chart
            .iter()
            .map(|&(t, st, f)| ((gopens[st as usize] + f) as f64, t))
            .collect();
        assert_eq!(score_played(&g, Instrument::Bass, &same, 0.2, true), vec![hit; 8]);
    }

    /// With a guitar (the default), the scorer is what it was: the same windows, the same verdicts and timings on
    /// guitar notes, chords and strums, set or not.
    #[test]
    fn guitar_scoring_is_unchanged() {
        let shapes = chords(&[(1.0, &BM), (2.0, &E_OPEN), (3.0, &A5)]);
        let single = arr(&[(1.0, 0, 0), (2.0, 5, 12)]);
        for g in build_groups(&shapes).iter().chain(build_groups(&single).iter()) {
            assert_eq!(
                window_for_inst(g, 48000, Instrument::Guitar),
                window_for(g, 48000)
            );
        }
        let rate = 48000;
        let mut x = vec![0.0f32; rate as usize * 6];
        add_strum(&mut x, rate, 1.0, &BM[..4], 0.03);
        add_strum(&mut x, rate, 2.0, &E_OPEN, 0.02);
        add_strum(&mut x, rate, 3.0, &A5, 0.02);
        add_note(&mut x, rate, 4.0, 43, 0.3);
        let a = chords(&[(1.0, &BM), (2.0, &BM), (3.0, &A5), (4.0, &[(0, 3)])]);
        let plucks = [1.0, 2.0, 3.0, 4.0];
        let run = |set: bool| {
            let mut s = Scorer::new(&a);
            if set {
                s.set_instrument(Instrument::Guitar);
            }
            let src = Rec { rate, x: x.clone() };
            s.feed(plucks.iter().map(|&t| Pluck {
                index: (t * rate as f64) as u64,
                song_time: t,
            }));
            let live = Live {
                source: &src,
                level: 0.1,
                latency: 0.0,
            };
            s.update(30.0, Some(&live), 30.0);
            s.groups
                .iter()
                .map(|g| (g.state, g.dt.to_bits()))
                .collect::<Vec<_>>()
        };
        let before = run(false);
        assert_eq!(before, run(true));
        let states: Vec<_> = before.iter().map(|b| b.0).collect();
        let (hit, miss) = (Some(Judgement::Hit), Some(Judgement::Miss));
        assert_eq!(states, vec![hit, miss, hit, hit]);
    }

    #[test]
    fn reset_from_clears_later_judgements() {
        let a = arr(&[(1.0, 0, 3), (2.0, 0, 5)]);
        let mut s = Scorer::new(&a);
        s.update(5.0, None, 5.0);
        assert_eq!(s.counts().miss, 2);
        s.reset_from(1.8);
        assert_eq!(s.counts().miss, 1);
        assert_eq!(s.streak, 0);
    }

    #[test]
    fn the_multiplier_steps_every_ten_to_four() {
        assert_eq!(
            [0, 9, 10, 19, 20, 29, 30, 500].map(multiplier),
            [1, 1, 2, 2, 3, 3, 4, 4]
        );
    }

    #[test]
    fn the_streak_recounts_from_judgements_set_outside() {
        let a = arr(&[(1.0, 0, 3), (2.0, 0, 5), (3.0, 0, 7), (4.0, 0, 3), (5.0, 0, 5)]);
        let mut s = Scorer::new(&a);
        let [h, l, m] = [Judgement::Hit, Judgement::Late, Judgement::Miss];
        for (g, j) in s.groups.iter_mut().zip([h, h, l, m, h]) {
            g.state = Some(j);
        }
        s.recount_streak();
        // late keeps the streak going without adding (as judging does), the miss breaks it
        assert_eq!((s.streak, s.best_streak), (1, 2));
    }
}
