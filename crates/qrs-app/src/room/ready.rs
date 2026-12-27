//! What the amp room says about its ready-made rigs and about each kind of gear (P63): a line that makes you want to
//! hear it, something to play, and one thing to try. Plain words, no gear talk: what you'll hear or do with your hands.

use qrs_audio::board::{Kind, ModelDef};

/// A ready-made rig's line, and something to play through it.
pub fn words(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "Clean" => (
            "Bright and glassy. Every chord rings to the end.",
            "strum an open G and let it ring",
        ),
        "Edge" => (
            "Clean when you pick softly. Growls when you dig in.",
            "pick one string softly, then hit a full chord hard",
        ),
        "Crunch" => (
            "The rock rhythm sound. Open chords with teeth.",
            "open A, then D, and stop the strings dead between them",
        ),
        "Lead" => (
            "Notes that sing and hold. Made for bends.",
            "bend one high note and hold it",
        ),
        "Metal" => (
            "Tight and heavy. Palm-mute the low string.",
            "chug the low string with your palm near the bridge",
        ),
        "Blues" => (
            "Warm and a little hairy. It answers how hard you play.",
            "a slow bend, softly, then again as hard as you like",
        ),
        "Jangle" => (
            "Chiming open chords: the sixties in one strum.",
            "open D, and lift your little finger on and off",
        ),
        "Garage" => (
            "Thick, furry chords. Indie and Britpop rhythm.",
            "big barre chords, all downstrokes",
        ),
        "Grunge" => (
            "A loud pedal into a clean amp. Quiet verse, then stamp on it.",
            "play it with the pedal off, then double-click it on",
        ),
        "Fuzz" => (
            "A wall of wool. One note fills the room.",
            "one low note, held for as long as it lasts",
        ),
        "Thrash" => (
            "Fast, dry, exact. Down-picking at speed.",
            "fast downstrokes on the low string, palm down",
        ),
        "Solo" => (
            "Smooth and thick, with an echo behind every note.",
            "a slow line high up, and leave gaps for the echo",
        ),
        "Chorus clean" => (
            "Wide, watery eighties clean. Picked chords shimmer.",
            "pick a chord one string at a time, and let it all ring",
        ),
        "Funk" => (
            "Short, bright and snappy. Quick little chops.",
            "tiny chords high up, letting go after every strum",
        ),
        "Surf" => (
            "Splashy springs and a wobble. Pick fast near the bridge.",
            "slide down the low string, picking fast all the way",
        ),
        "Slapback" => (
            "One quick echo, like a fifties record.",
            "bass note, strum, bass note, strum",
        ),
        "Dotted 8th" => (
            "Play straight and steady; the echo fills the gaps.",
            "one note over and over, evenly, and listen to the echo dance",
        ),
        "Ambient" => ("Play one note. Wait.", "one note. Then wait"),
        "Shoegaze" => (
            "Fuzz under a cloud. Strum and let it blur.",
            "slow full strums, never stopping the strings",
        ),
        "Vibe" => (
            "Thick, throbbing, late sixties. Slow bends.",
            "a chord with your thumb on the low string, let it throb",
        ),
        "Acoustic" => (
            "Your electric as a strummed acoustic.",
            "strum open chords, lightly, near the neck",
        ),
        "Old radio" => (
            "Your guitar from a kitchen radio in 1950.",
            "any tune you know, slowly",
        ),
        "Bass" => (
            "Warm and round, under the band.",
            "long low notes, with your fingers",
        ),
        "Bass Rock pick" => (
            "Punchy and growling, for picked rock lines.",
            "steady notes with a pick, all down",
        ),
        "Bass Motown" => (
            "Warm and thumpy, for walking lines.",
            "walk up and down one chord with one finger",
        ),
        "Bass Funk" => ("It quacks when you dig in.", "short notes, some soft, some hard"),
        "Bass Slap" => (
            "Bright and snappy, for slap and pop.",
            "thumb the low string, snap the high one",
        ),
        "Bass Metal grind" => (
            "Gritty and tight, for heavy riffs.",
            "fast low notes, right with the kick drum",
        ),
        "Bass Dub" => ("Deep and dark, with echoes.", "three slow notes, then a long gap"),
        "Bass Octave fuzz" => (
            "An octave down, into fuzz. Huge.",
            "one note at a time, high up the neck",
        ),
        _ => return None,
    })
}

/// Other words somebody might look for a ready-made rig by: how it sounds, its music, its years (P63.11: "dreamy" found
/// nothing, and "echo" missed Ambient).
pub fn also(name: &str) -> &'static str {
    match name {
        "Clean" => "pop country ballad jazz pretty",
        "Edge" => "breakup break up indie blues crunchy",
        "Crunch" => "classic hard rock dirty distorted distortion overdrive",
        "Lead" => "solo sustain distortion high gain echo delay",
        "Metal" => "distortion distorted high gain hard chug",
        "Blues" => "smooth overdrive breakup soft",
        "Jangle" => "60s bright clean pop indie",
        "Garage" => "fuzz dirty distortion rock punk",
        "Grunge" => "90s nineties distortion heavy dirty punk",
        "Fuzz" => "stoner doom heavy distortion thick",
        "Thrash" => "metal heavy distortion high gain",
        "Solo" => "lead sustain delay sing",
        "Chorus clean" => "80s dreamy wobble pretty",
        "Funk" => "clean disco pop",
        "Surf" => "60s reverb tremolo clean",
        "Slapback" => "50s rockabilly country delay",
        "Dotted 8th" => "delay dreamy rhythm repeat",
        "Ambient" => "dreamy echo echoey delay reverb space spacey soft slow quiet pretty wash",
        "Shoegaze" => "dreamy echo echoey reverb delay space spacey noise wall wash",
        "Vibe" => "60s 70s psychedelic swirl wobble dreamy",
        "Acoustic" => "unplugged folk soft clean",
        "Old radio" => "lofi lo-fi thin small vintage phone",
        _ => "",
    }
}

/// What a kind of gear does to the sound, and one thing to try with it: on the piece's own page and in the catalogue.
pub fn gear_words(d: &ModelDef) -> (&'static str, &'static str) {
    if d.file {
        return match d.kind {
            Kind::Cab => (
                "A recording of one real cab and one place for the mic.",
                "Flip between two of the same cab: the mic matters as much as the amp.",
            ),
            _ => (
                "A copy of how one real piece of gear behaves, at one setting.",
                "Turn Gain, if it has more than one setting. If not, turn Input from \u{2212}6 to +6 dB.",
            ),
        };
    }
    match (d.id, d.kind) {
        ("gate", _) => (
            "Shuts the hiss off when you stop playing.",
            "Stop playing, and turn Threshold up until the hiss just goes. No further.",
        ),
        ("boost", _) => (
            "Makes the guitar louder into the amp, so the amp gets dirtier.",
            "Turn Gain right up in front of an amp that's nearly dirty: it's the amp that changes.",
        ),
        ("acoustic", _) => (
            "Gives an electric guitar an acoustic's body.",
            "Strum lightly near the neck, and turn Body up.",
        ),
        ("lofi", _) => (
            "Squeezes the sound into something small and broken.",
            "Switch Type from Radio to Phone to Crush on the same chord.",
        ),
        ("octaver", _) => (
            "Adds a note an octave below yours.",
            "Play one note at a time on the low strings, with Sub at 7.",
        ),
        (_, Kind::Dynamics) => (
            "Evens out soft and loud, and makes notes last longer.",
            "Turn it up high, play one note and listen to how long it holds.",
        ),
        (_, Kind::Drive) => (
            "Dirt from a pedal: a little grit, or the whole dirty sound.",
            "With its drive nearly off and its level up, the amp gets tighter, not fuzzier.",
        ),
        (_, Kind::Fuzz) => (
            "Thick and broken, like a torn speaker. Notes hold for ever.",
            "Turn your guitar's own volume down a little and hear it clean up.",
        ),
        (_, Kind::Amp) => (
            "The heart of the rig: how clean or dirty, and the basic colour.",
            "Turn the gain from 3 to 8, playing the same chord each time.",
        ),
        (_, Kind::Cab) => (
            "The speaker, and the mic in front of it. It changes more than you'd expect.",
            "Turn Mic from 0 to 10: from the edge of the speaker, dark, to its middle, bright.",
        ),
        (_, Kind::Eq) => (
            "Shapes the tone after everything else.",
            "Pull the middle right down for a scooped, heavy sound. Then put it back.",
        ),
        (_, Kind::Filter) => (
            "A moving mouth on the sound: it opens and closes.",
            "Pick softly, then hard, and hear it open.",
        ),
        (_, Kind::Modulation) => (
            "Movement: shimmer, swirl, wobble or throb.",
            "Hold a clean chord and turn its depth from 2 to 9.",
        ),
        (_, Kind::Delay) => (
            "Echoes.",
            "Turn Repeats from 2 to 8, play one note and count them.",
        ),
        (_, Kind::Reverb) => (
            "The room around the amp.",
            "Turn Mix from 10 to 50, play one note and stop.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_audio::board::{MODELS, presets};

    #[test]
    fn every_ready_made_rig_has_a_line_and_something_to_play() {
        let mut lines = std::collections::HashSet::new();
        for (n, _) in presets() {
            let (line, hint) = words(n).unwrap_or_else(|| panic!("{n} says nothing"));
            assert!(line.chars().count() <= 62, "{n}: too long for its row");
            assert!(line.ends_with('.') && !hint.ends_with('.'), "{n}");
            assert!(lines.insert(line), "{n}: said twice");
        }
    }

    /// The words for a rig that isn't there would find nothing and nobody would know.
    #[test]
    fn a_dreamy_or_an_echoey_sound_can_be_found() {
        let finds = |w: &str| {
            let has = |n: &str| words(n).is_some_and(|x| x.0.contains(w)) || also(n).contains(w);
            presets().iter().any(|(n, _)| *n == "Ambient" && has(n))
        };
        assert!(finds("dreamy") && finds("echo") && finds("space"));
        let named = presets().iter().filter(|(n, _)| !also(n).is_empty()).count();
        assert_eq!(named, 22, "every guitar rig, by its own name");
    }

    #[test]
    fn a_thing_to_try_only_names_knobs_the_gear_has() {
        for d in MODELS.iter() {
            let (does, hint) = gear_words(d);
            assert!(!does.is_empty() && !hint.is_empty());
            for k in ["Threshold", "Mic", "Repeats", "Mix", "Type", "Sub", "Body"] {
                if hint.contains(k) {
                    assert!(
                        d.knobs.iter().any(|x| x.label.contains(k)),
                        "{}: \"{hint}\" but no {k}",
                        d.name
                    );
                }
            }
        }
    }
}
