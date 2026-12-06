//! A part's tags for the library's technique filters (P54.10, D252; new, no Python source): RS's own
//! ArrangementProperties when the song has them (a psarc's manifest, a converted feedpak's `rocksmith.properties`),
//! else the techniques found in the chart; a custom song (CDLC) gets both, since the toolkit's properties miss
//! techniques in about two parts out of three (P54.13, D440); plus bonus and alternate parts. Kept in the index (`PartEntry::tags`).

use qrs_formats::model::{Arrangement, Techs};

/// Every tag the library filters by, in the sidebar's order: (id, the sidebar's words).
pub const TAGS: &[(&str, &str)] = &[
    ("bends", "Bends"),
    ("slides", "Slides"),
    ("hopo", "Hammer-ons & pull-offs"),
    ("palm_mutes", "Palm mutes"),
    ("fret_hand_mutes", "Fret-hand mutes"),
    ("vibrato", "Vibrato"),
    ("harmonics", "Harmonics"),
    ("pinch_harmonics", "Pinch harmonics"),
    ("tapping", "Tapping"),
    ("tremolo", "Tremolo picking"),
    ("slap_pop", "Slap & pop"),
    ("double_stops", "Double stops"),
    ("power_chords", "Power chords"),
    ("barre_chords", "Barre chords"),
    ("open_chords", "Open chords"),
    ("syncopation", "Syncopation"),
    ("finger_picking", "Fingerpicking"),
    ("pick_bass", "Bass with a pick"),
    ("two_finger", "Two-finger bass"),
    ("bonus", "Bonus parts"),
    ("alternate", "Alternate parts"),
];

/// RS's property name -> the tag.
const FROM_PROPS: &[(&str, &str)] = &[
    ("bends", "bends"),
    ("slides", "slides"),
    ("unpitchedSlides", "slides"),
    ("hopo", "hopo"),
    ("palmMutes", "palm_mutes"),
    ("fretHandMutes", "fret_hand_mutes"),
    ("vibrato", "vibrato"),
    ("harmonics", "harmonics"),
    ("pinchHarmonics", "pinch_harmonics"),
    ("tapping", "tapping"),
    ("tremolo", "tremolo"),
    ("slapPop", "slap_pop"),
    ("doubleStops", "double_stops"),
    ("powerChords", "power_chords"),
    ("dropDPower", "power_chords"),
    ("barreChords", "barre_chords"),
    ("openChords", "open_chords"),
    ("syncopation", "syncopation"),
    ("fingerPicking", "finger_picking"),
    ("bassPick", "pick_bass"),
    ("twoFingerPicking", "two_finger"),
    ("bonusArr", "bonus"),
    (qrs_formats::package::ALTERNATE, "alternate"),
];

/// The chart's techniques -> the tag (for songs without RS's properties).
const FROM_CHART: &[(Techs, &str)] = &[
    (Techs::BEND, "bends"),
    (Techs::SLIDE, "slides"),
    (Techs::UNPITCHED_SLIDE, "slides"),
    (Techs::HAMMER_ON, "hopo"),
    (Techs::PULL_OFF, "hopo"),
    (Techs::PALM_MUTE, "palm_mutes"),
    (Techs::FRET_HAND_MUTE, "fret_hand_mutes"),
    (Techs::VIBRATO, "vibrato"),
    (Techs::HARMONIC, "harmonics"),
    (Techs::PINCH_HARMONIC, "pinch_harmonics"),
    (Techs::TAP, "tapping"),
    (Techs::TREMOLO, "tremolo"),
    (Techs::SLAP, "slap_pop"),
    (Techs::POP, "slap_pop"),
];

/// The sidebar's words for a tag ("Bends"); the id itself for one it doesn't know.
pub fn label(id: &str) -> &str {
    TAGS.iter().find(|t| t.0 == id).map_or(id, |t| t.1)
}

/// A part's tags, in `TAGS` order: from RS's properties (`props`, its manifest names) when there are any, else from
/// the chart's notes and chords (`arr`, the full chart); a custom song (`custom`) takes both; `bonus` adds "bonus".
pub fn part_tags(props: &[String], arr: Option<&Arrangement>, bonus: bool, custom: bool) -> Vec<String> {
    let mut on: Vec<&str> = Vec::new();
    for p in props {
        if let Some((_, tag)) = FROM_PROPS.iter().find(|(name, _)| name == p) {
            on.push(tag);
        }
    }
    if (props.is_empty() || custom)
        && let Some(arr) = arr
    {
        let mut techs = Techs::NONE;
        for n in &arr.notes {
            techs |= n.techniques;
        }
        for c in &arr.chords {
            techs |= c.techniques;
            for n in &c.notes {
                techs |= n.techniques;
            }
        }
        for (t, tag) in FROM_CHART {
            if techs.has(*t) {
                on.push(tag);
            }
        }
    }
    if bonus {
        on.push("bonus");
    }
    TAGS.iter()
        .filter(|(id, _)| on.contains(id))
        .map(|(id, _)| id.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::model::Note;

    #[test]
    fn rs_properties_win_over_the_chart() {
        let props: Vec<String> = ["bends", "unpitchedSlides", "bassPick", "represent", "pathBass"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut arr = Arrangement::new("Bass");
        arr.notes.push(Note {
            techniques: Techs::TAP,
            ..Note::new(1.0, 0, 3)
        });
        assert_eq!(
            part_tags(&props, Some(&arr), false, false),
            vec!["bends", "slides", "pick_bass"]
        );
        // a custom song: the properties and the chart's techniques (the toolkit's flags miss some, D440)
        assert_eq!(
            part_tags(&props, Some(&arr), false, true),
            vec!["bends", "slides", "tapping", "pick_bass"]
        );
        // no properties: the chart's techniques
        assert_eq!(part_tags(&[], Some(&arr), true, false), vec!["tapping", "bonus"]);
        assert_eq!(
            part_tags(&["alternate".into()], None, false, false),
            vec!["alternate"]
        );
        assert!(part_tags(&[], None, false, true).is_empty());
        assert_eq!(label("hopo"), "Hammer-ons & pull-offs");
    }
}
