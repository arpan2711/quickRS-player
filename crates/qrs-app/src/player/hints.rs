//! RS's hints the chart carries (P54.10, D250-D253; new, no Python source): the fretting finger on single notes
//! (shown small and quiet on the tab and the highway; Settings › Display › "Fretting fingers" turns it off) and what
//! each section is by RS's DNA (riff, chords, solo), in plain words beside its name. The fret numbers RS prints are
//! the highway's floor numbers (`highway::Cache`, from the chart's "numbered" flag when it has one). The seek bar
//! shows the DNA too, as a thin quiet strip under the groove (P54.13, D444: `dna_spans`, `dna_colour`).

use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::Color32;
use qrs_formats::model::{Arrangement, Dna, Section};

static FINGERS: AtomicBool = AtomicBool::new(true);

/// The config key for the finger hints (default on).
pub const FINGERS_KEY: &str = "show_fingers";

/// Whether the fretting finger shows beside single notes.
pub fn fingers_on() -> bool {
    FINGERS.load(Ordering::Relaxed)
}

pub fn set_fingers(on: bool) {
    FINGERS.store(on, Ordering::Relaxed);
}

/// A finger as written beside a note: "1".."4", "T" for the thumb; None for none.
pub fn finger_text(finger: i32) -> Option<&'static str> {
    match finger {
        0 => Some("T"),
        1 => Some("1"),
        2 => Some("2"),
        3 => Some("3"),
        4 => Some("4"),
        _ => None,
    }
}

/// What a section is (RS's DNA), as a word to show beside its name ("Riff", "Chords", "Solo"); None when the chart
/// doesn't say, or the name already says it (a "Solo" section that is a solo).
pub fn section_tag(arr: &Arrangement, s: &Section) -> Option<&'static str> {
    let kind = arr.section_kind(s)?;
    let stem: String = s
        .name
        .trim()
        .to_lowercase()
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    let says = match kind {
        Dna::Solo => stem == "solo",
        Dna::Riff => stem == "riff",
        Dna::Chords => stem == "chords" || stem == "chord",
        Dna::None => true,
    };
    if says {
        return None;
    }
    // (a name that is itself a kind's word, "Riff 8", says what the part is, not "Riff 8 Chords", a contradiction:
    // the chart calls every section a riff; P54.13)
    if matches!(stem.as_str(), "riff" | "solo" | "chords" | "chord") {
        return Some(match kind {
            Dna::Chords => "chord part",
            Dna::Riff => "riff part",
            _ => "solo part",
        });
    }
    Some(kind.word())
}

/// RS's DNA over a song of `len` seconds as (start, end, kind) spans, each up to the next record (the last to the end);
/// stretches the chart calls nothing are left out.
pub fn dna_spans(arr: &Arrangement, len: f64) -> Vec<(f64, f64, Dna)> {
    let mut out = Vec::new();
    for (k, &(t, kind)) in arr.dna.iter().enumerate() {
        let end = arr.dna.get(k + 1).map_or(len, |d| d.0).min(len);
        if kind != Dna::None && end > t {
            out.push((t.max(0.0), end, kind));
        }
    }
    out
}

/// The seek bar's strip colour for a kind of stretch: solos warm, riffs teal, chords slate blue; quiet (drawn thin
/// and part-transparent), darker on Daylight. None for none.
pub fn dna_colour(kind: Dna, dark: bool) -> Option<Color32> {
    let (r, g, b) = match (kind, dark) {
        (Dna::None, _) => return None,
        (Dna::Solo, true) => (232, 176, 92),
        (Dna::Riff, true) => (96, 196, 182),
        (Dna::Chords, true) => (128, 156, 222),
        (Dna::Solo, false) => (176, 112, 24),
        (Dna::Riff, false) => (24, 128, 116),
        (Dna::Chords, false) => (64, 92, 170),
    };
    Some(Color32::from_rgba_unmultiplied(r, g, b, 150))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sec(name: &str, start: f64, end: f64) -> Section {
        Section {
            name: name.into(),
            number: 1,
            start,
            end,
        }
    }

    #[test]
    fn sections_are_named_by_their_dna() {
        let mut arr = Arrangement::new("Lead");
        arr.dna = vec![
            (0.0, Dna::Riff),
            (10.0, Dna::Chords),
            (20.0, Dna::Solo),
            (30.0, Dna::None),
        ];
        assert_eq!(section_tag(&arr, &sec("verse", 10.0, 20.0)), Some("Chords"));
        // mostly chords (8 of 10 s): chords
        assert_eq!(section_tag(&arr, &sec("chorus", 8.0, 18.0)), Some("Chords"));
        // the name says it already
        assert_eq!(section_tag(&arr, &sec("riff", 0.0, 10.0)), None);
        // a riff by name that's chords: "chord part", not "Riff 8 Chords" (P54.13)
        assert_eq!(section_tag(&arr, &sec("riff8", 10.0, 20.0)), Some("chord part"));
        assert_eq!(section_tag(&arr, &sec("solo2", 20.0, 30.0)), None);
        assert_eq!(section_tag(&arr, &sec("bridge", 20.0, 30.0)), Some("Solo"));
        // half riff, half nothing: no word under half
        assert_eq!(section_tag(&arr, &sec("outro", 30.0, 40.0)), None);
        // the seek bar's strip: a span per record up to the next, the nothing stretch left out
        assert_eq!(
            dna_spans(&arr, 35.0),
            vec![
                (0.0, 10.0, Dna::Riff),
                (10.0, 20.0, Dna::Chords),
                (20.0, 30.0, Dna::Solo)
            ]
        );
        // (the last record runs to the song's end, and nothing past it)
        assert_eq!(dna_spans(&arr, 25.0).last(), Some(&(20.0, 25.0, Dna::Solo)));
        assert!(dna_colour(Dna::None, true).is_none() && dna_colour(Dna::Solo, false).is_some());
        // no DNA, a solo by name: the name says it
        arr.dna.clear();
        assert!(dna_spans(&arr, 35.0).is_empty());
        assert_eq!(section_tag(&arr, &sec("intro", 0.0, 5.0)), None);
        assert_eq!(finger_text(0), Some("T"));
        assert_eq!(finger_text(-1), None);
    }
}
