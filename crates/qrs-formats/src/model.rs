//! Format-independent note chart model. Port of rsplay/model.py.
//!
//! Every reader (SNG, XML, feedpak) produces an `Arrangement` holding the chart at one difficulty.
//! Strings are numbered as in RS: 0 is the lowest-pitched string (low E on guitar). Times are seconds.

use serde_json::{Map, Value, json};

/// A set of playing techniques (bit flags). JSON lists them by name, sorted.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Techs(pub u32);

macro_rules! techniques {
    ($($konst:ident = $bit:expr, $name:literal;)*) => {
        impl Techs {
            $(pub const $konst: Techs = Techs(1 << $bit);)*
            /// (flag, JSON name) for every technique.
            pub const ALL: &'static [(Techs, &'static str)] = &[$((Techs::$konst, $name)),*];
        }
    };
}

techniques! {
    HAMMER_ON = 0, "hammer_on";
    PULL_OFF = 1, "pull_off";
    SLIDE = 2, "slide";
    UNPITCHED_SLIDE = 3, "unpitched_slide";
    BEND = 4, "bend";
    VIBRATO = 5, "vibrato";
    PALM_MUTE = 6, "palm_mute";
    FRET_HAND_MUTE = 7, "fret_hand_mute";
    HARMONIC = 8, "harmonic";
    PINCH_HARMONIC = 9, "pinch_harmonic";
    TAP = 10, "tap";
    TREMOLO = 11, "tremolo";
    SLAP = 12, "slap";
    POP = 13, "pop";
    ACCENT = 14, "accent";
    LINK_NEXT = 15, "link_next";
    IGNORE = 16, "ignore";
    SUSTAIN = 17, "sustain";
}

impl Techs {
    pub const NONE: Techs = Techs(0);

    pub fn has(self, t: Techs) -> bool {
        self.0 & t.0 != 0
    }
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub fn insert(&mut self, t: Techs) {
        self.0 |= t.0;
    }
    pub fn remove(&mut self, t: Techs) {
        self.0 &= !t.0;
    }
    pub fn with(mut self, t: Techs, on: bool) -> Techs {
        if on {
            self.insert(t)
        }
        self
    }
    pub fn from_name(name: &str) -> Option<Techs> {
        Techs::ALL.iter().find(|(_, n)| *n == name).map(|(t, _)| *t)
    }
    /// Names, sorted alphabetically (as Python's `sorted(techniques)`).
    pub fn names(self) -> Vec<&'static str> {
        let mut v: Vec<&str> = Techs::ALL
            .iter()
            .filter(|(t, _)| self.has(*t))
            .map(|(_, n)| *n)
            .collect();
        v.sort_unstable();
        v
    }
}

impl std::ops::BitOr for Techs {
    type Output = Techs;
    fn bitor(self, o: Techs) -> Techs {
        Techs(self.0 | o.0)
    }
}
impl std::ops::BitOrAssign for Techs {
    fn bitor_assign(&mut self, o: Techs) {
        self.0 |= o.0
    }
}
impl std::ops::BitAnd for Techs {
    type Output = Techs;
    fn bitand(self, o: Techs) -> Techs {
        Techs(self.0 & o.0)
    }
}
impl std::ops::Sub for Techs {
    type Output = Techs;
    fn sub(self, o: Techs) -> Techs {
        Techs(self.0 & !o.0)
    }
}
impl std::fmt::Debug for Techs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.names()).finish()
    }
}

pub const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
/// E2 A2 D3 G3 B3 E4
pub const GUITAR_OPEN_MIDI: [i32; 6] = [40, 45, 50, 55, 59, 64];
/// E1 A1 D2 G2 (+ B, E for the unused upper strings)
pub const BASS_OPEN_MIDI: [i32; 6] = [28, 33, 38, 43, 47, 52];
/// F#1 B1 E2 A2 D3 G3 B3 E4: an 8-string guitar in standard tuning (a 7-string is its top seven; P62.18).
pub const GUITAR8_OPEN_MIDI: [i32; 8] = [30, 35, 40, 45, 50, 55, 59, 64];

/// The open strings of a part with `n` strings in standard tuning, low to high (P62.18): a 7- or 8-string guitar has
/// its extra strings under the low E. (A bass, or a guitar with six or fewer, is the first `n` of its six.)
pub fn standard_opens(n: usize, is_bass: bool) -> &'static [i32] {
    if is_bass {
        &BASS_OPEN_MIDI[..n.min(6)]
    } else if n > 6 {
        &GUITAR8_OPEN_MIDI[8 - n.min(8)..]
    } else {
        &GUITAR_OPEN_MIDI[..n]
    }
}

/// The open strings (MIDI, low to high) a chart's tuning offsets mean for a part with `n` strings.
///
/// feedpak counts the offsets from `E A D G B E` string by string, with no rule for a 7th and 8th string; the packs
/// there are carry on from the top E (public issue #31's: E1 B1 E2 A2 D3 G3 B3 E4 is -12 -10 -10 -10 -9 -9 -5 0). Read
/// that way, offsets counted from a real 7- or 8-string's own standard tuning (all 0 for F# B E A D G B E) would put
/// strings on one pitch or out of order, which no guitar has: those are read from that tuning instead (P62.18).
pub fn open_midis(tuning: &[i32], n: usize, is_bass: bool) -> Vec<i32> {
    let base: &[i32] = if is_bass {
        &BASS_OPEN_MIDI
    } else {
        &GUITAR_OPEN_MIDI
    };
    let off = |i: usize| tuning.get(i).copied().unwrap_or(0);
    let plain: Vec<i32> = (0..n).map(|i| base[i.min(5)] + off(i)).collect();
    // (six offsets for more strings are the usual six's: the extra strings go with the low E)
    let carries_on = tuning.len() >= n && plain.windows(2).all(|w| w[0] < w[1]);
    if is_bass || n <= 6 || carries_on {
        return plain;
    }
    let extra = n - tuning.len().clamp(1, n);
    standard_opens(n, false)
        .iter()
        .enumerate()
        .map(|(i, m)| m + off(i.saturating_sub(extra)))
        .collect()
}

/// The fret a chart note sounds at, counted from the nut (P54.14). RS charts number fretted notes from the nut and
/// write an open string under a capo as 0, so only an open string moves: it sounds the capo's fret. (Checked on the
/// owner's 129 capo parts: none has a note between the nut and the capo; Wonderwall's capo 2 rhythm uses 0, 4, 5.)
pub fn sounding_fret(capo: i32, fret: i32) -> i32 {
    if fret == 0 { capo.max(0) } else { fret }
}

/// The chart fret for a fret counted from the nut (P54.14, `sounding_fret` turned round): the capo's own fret is the
/// open string under it. Frets behind the capo stay as they are (they can't be played with it on).
pub fn chart_fret(capo: i32, from_nut: i32) -> i32 {
    if capo > 0 && from_nut == capo { 0 } else { from_nut }
}

pub fn note_name(midi: i32) -> &'static str {
    NOTE_NAMES[midi.rem_euclid(12) as usize]
}

const NOTE_NAMES_LOWER: [&str; 12] = ["c", "c#", "d", "eb", "e", "f", "f#", "g", "ab", "a", "bb", "b"];
const NOTE_NAMES_FLAT: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B"];
const NOTE_NAMES_SHARP: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const NOTE_NAMES_FLAT_LOWER: [&str; 12] = ["c", "db", "d", "eb", "e", "f", "gb", "g", "ab", "a", "bb", "b"];
const NOTE_NAMES_SHARP_LOWER: [&str; 12] = ["c", "c#", "d", "d#", "e", "f", "f#", "g", "g#", "a", "a#", "b"];

/// The open strings' names (MIDI notes, low to high) spelled as one tuning (P53.3): all flats when the low string
/// is a flat ("Eb Ab Db Gb Bb Eb", as the staff's tuning note writes it), all sharps when it is a sharp ("C# G# C#
/// F# A# D#"); with a natural low string, [`note_name`]'s usual names. (The chart JSON keeps `string_names`.)
pub fn open_names(midis: &[i32]) -> Vec<&'static str> {
    let low = midis.first().map(|&m| note_name(m)).unwrap_or("");
    let table = if low.ends_with('b') {
        &NOTE_NAMES_FLAT
    } else if low.ends_with('#') {
        &NOTE_NAMES_SHARP
    } else {
        &NOTE_NAMES
    };
    midis.iter().map(|&m| table[m.rem_euclid(12) as usize]).collect()
}

/// Whether a tuning is spelled in flats (P54.9): its low string is a flat ("Eb Standard", "Drop Db" is "C#" in
/// [`note_name`]'s names, so it stays sharp, as RS names it). Note and chord names shown with the song follow it.
pub fn prefers_flats(opens: &[i32]) -> bool {
    opens.first().is_some_and(|&m| note_name(m).ends_with('b'))
}

/// A note's name in a tuning's spelling: all flats with `flats` ("Db", "Gb"), else [`note_name`]'s.
pub fn note_name_in(midi: i32, flats: bool) -> &'static str {
    let table = if flats { &NOTE_NAMES_FLAT } else { &NOTE_NAMES };
    table[midi.rem_euclid(12) as usize]
}

/// A note's name with its octave ("Db3"), in the spelling of a name from [`open_names`].
pub fn spelled_label(name: &str, midi: i32) -> String {
    format!("{name}{}", midi.div_euclid(12) - 1)
}

/// The strings' names as shown, low to high: a guitar's top string in lower case ("E A D G B e"), as tab books
/// write it. Bass names stay as they are.
pub fn string_labels(names: &[&'static str], is_bass: bool) -> Vec<&'static str> {
    let mut out = names.to_vec();
    if !is_bass && out.len() >= 6 {
        let last = out.len() - 1;
        for (up, low) in [
            (&NOTE_NAMES, &NOTE_NAMES_LOWER),
            (&NOTE_NAMES_FLAT, &NOTE_NAMES_FLAT_LOWER),
            (&NOTE_NAMES_SHARP, &NOTE_NAMES_SHARP_LOWER),
        ] {
            if let Some(i) = up.iter().position(|n| *n == out[last]) {
                out[last] = low[i];
                break;
            }
        }
    }
    out
}

/// Python's `round(x, 3)` as a JSON number.
pub fn r3(x: f64) -> Value {
    let v: f64 = format!("{x:.3}").parse().unwrap_or(x);
    json!(v)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub time: f64,
    pub string: i32,
    pub fret: i32,
    pub sustain: f64,
    pub techniques: Techs,
    pub slide_to: i32,
    pub slide_unpitch_to: i32,
    /// Maximum bend, in half steps (RS's and feedpak's unit).
    pub bend: f64,
    /// Bend curve (time, step) when the source has one.
    pub bend_curve: Vec<(f64, f64)>,
    /// The fretting finger the chart gives a single note (SNG `leftHand`, XML `leftHand`, feedpak `fg`): 1 index ..
    /// 4 pinky, 0 thumb; -1 when it gives none (most charts: RS authored it on some lead parts only).
    pub finger: i32,
    /// RS prints this note's fret number on the highway (the SNG's "numbered" flag, feedpak `rs_num` from the
    /// converter). Sources without it leave every note false; the highway then numbers by its own rule.
    pub numbered: bool,
}

impl Note {
    pub fn new(time: f64, string: i32, fret: i32) -> Note {
        Note {
            time,
            string,
            fret,
            sustain: 0.0,
            techniques: Techs::NONE,
            slide_to: -1,
            slide_unpitch_to: -1,
            bend: 0.0,
            bend_curve: Vec::new(),
            finger: -1,
            numbered: false,
        }
    }

    pub fn has(&self, t: Techs) -> bool {
        self.techniques.has(t)
    }

    pub fn to_json(&self) -> Value {
        let mut d = Map::new();
        d.insert("time".into(), r3(self.time));
        d.insert("string".into(), json!(self.string));
        d.insert("fret".into(), json!(self.fret));
        if self.sustain > 0.0 {
            d.insert("sustain".into(), r3(self.sustain));
        }
        if !self.techniques.is_empty() {
            d.insert("techniques".into(), json!(self.techniques.names()));
        }
        if self.slide_to >= 0 {
            d.insert("slide_to".into(), json!(self.slide_to));
        }
        if self.slide_unpitch_to >= 0 {
            d.insert("slide_unpitch_to".into(), json!(self.slide_unpitch_to));
        }
        if self.bend > 0.0 {
            d.insert("bend".into(), r3(self.bend));
        }
        Value::Object(d)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chord {
    pub time: f64,
    pub chord_id: i32,
    pub name: String,
    pub notes: Vec<Note>,
    pub techniques: Techs,
    pub sustain: f64,
    /// The chord shape, low string first; -1 = not played.
    pub frets: Vec<i32>,
    /// 1-4 = index..pinky, 0 = thumb, -1 = none.
    pub fingers: Vec<i32>,
    /// A repeat of the chord before it (SNG high-density bit, feedpak `hd`, XML `highDensity`): RS draws it
    /// as an empty frame, the shape not shown again.
    pub high_density: bool,
}

impl Chord {
    pub fn to_json(&self) -> Value {
        let mut d = Map::new();
        d.insert("time".into(), r3(self.time));
        d.insert("chord_id".into(), json!(self.chord_id));
        d.insert("name".into(), json!(self.name));
        d.insert(
            "notes".into(),
            Value::Array(self.notes.iter().map(Note::to_json).collect()),
        );
        if !self.techniques.is_empty() {
            d.insert("techniques".into(), json!(self.techniques.names()));
        }
        if self.sustain > 0.0 {
            d.insert("sustain".into(), r3(self.sustain));
        }
        if self.high_density {
            d.insert("high_density".into(), json!(true));
        }
        Value::Object(d)
    }
}

/// The fret window the fretting hand sits in from start to end.
#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    pub start: f64,
    pub end: f64,
    pub fret: i32,
    pub width: i32,
}

/// A chord shape the fretting hand holds from start to end, e.g. while picking through an arpeggio.
#[derive(Clone, Debug, PartialEq)]
pub struct HandShape {
    pub start: f64,
    pub end: f64,
    pub name: String,
    pub frets: Vec<i32>,
    pub fingers: Vec<i32>,
    pub arpeggio: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Beat {
    pub time: f64,
    /// Measure number on a downbeat, -1 on other beats.
    pub measure: i32,
}

impl Beat {
    pub fn is_downbeat(&self) -> bool {
        self.measure >= 0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub name: String,
    pub number: i32,
    pub start: f64,
    pub end: f64,
}

/// What a stretch of a part is, as RS's DNA marks it (the SNG's DNA records, XML `dna_*` events, feedpak
/// `rocksmith.dna`): the section menu and the tab name it in plain words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dna {
    None,
    Solo,
    Riff,
    Chords,
}

impl Dna {
    /// From the SNG id (0 none, 1 solo, 2 riff, 3 chords).
    pub fn from_id(id: i32) -> Dna {
        match id {
            1 => Dna::Solo,
            2 => Dna::Riff,
            3 => Dna::Chords,
            _ => Dna::None,
        }
    }
    pub fn id(self) -> i32 {
        match self {
            Dna::None => 0,
            Dna::Solo => 1,
            Dna::Riff => 2,
            Dna::Chords => 3,
        }
    }
    /// From an XML event code (`dna_solo`, `dna_riff`, `dna_chord`, `dna_none`) or a feedpak name.
    pub fn from_code(code: &str) -> Option<Dna> {
        match code.trim().to_lowercase().trim_start_matches("dna_") {
            "none" => Some(Dna::None),
            "solo" => Some(Dna::Solo),
            "riff" => Some(Dna::Riff),
            "chord" | "chords" => Some(Dna::Chords),
            _ => None,
        }
    }
    /// The feedpak name ("none", "solo", "riff", "chords").
    pub fn code(self) -> &'static str {
        match self {
            Dna::None => "none",
            Dna::Solo => "solo",
            Dna::Riff => "riff",
            Dna::Chords => "chords",
        }
    }
    /// The plain word shown beside a section's name ("Solo", "Riff", "Chords").
    pub fn word(self) -> &'static str {
        match self {
            Dna::None => "",
            Dna::Solo => "Solo",
            Dna::Riff => "Riff",
            Dna::Chords => "Chords",
        }
    }
}

/// A tone change in the chart (RS's Tone_A..D, feedpak `tones.changes`).
#[derive(Clone, Debug, PartialEq)]
pub struct ToneChange {
    pub time: f64,
    pub name: String,
}

/// A note or chord, in time order.
#[derive(Clone, Copy, Debug)]
pub enum Event<'a> {
    Note(&'a Note),
    Chord(&'a Chord),
}

impl Event<'_> {
    pub fn time(&self) -> f64 {
        match self {
            Event::Note(n) => n.time,
            Event::Chord(c) => c.time,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arrangement {
    /// e.g. "Lead", "Rhythm", "Bass", "Combo".
    pub name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Semitone offsets per string.
    pub tuning: Vec<i32>,
    pub capo: i32,
    /// Cents off concert pitch (feedpak `centOffset`, RS's A440 offset).
    pub cent_offset: f64,
    pub song_length: f64,
    pub is_bass: bool,
    pub beats: Vec<Beat>,
    pub sections: Vec<Section>,
    pub notes: Vec<Note>,
    pub chords: Vec<Chord>,
    /// "sng", "xml" or "feedpak".
    pub source: String,
    /// Difficulty the notes were taken at (1.0 = full chart).
    pub mastery: f64,
    /// Whether the chart has a difficulty ladder (the Easier / Harder control is gated on this).
    pub has_levels: bool,
    pub handshapes: Vec<HandShape>,
    pub anchors: Vec<Anchor>,
    pub tones: Vec<ToneChange>,
    /// The tone the part starts on (RS's Tone_Base, feedpak `tones.base`).
    pub base_tone: String,
    /// Each tone's rig (amp, cab, pedals, racks), for the pedalboard.
    pub rig: Vec<crate::rig::RigTone>,
    /// RS's DynamicVisualDensity, one per difficulty level, easiest first: how far ahead the highway shows
    /// notes (lower = notes come faster). Empty when the song doesn't say (see `visual_density_at`).
    pub visual_density: Vec<f32>,
    /// Where each phrase iteration starts (SNG / XML phraseIterations, feedpak `phrases[].start_time`), sorted:
    /// RS's camera frames the hand positions from the current phrase's start.
    pub phrases: Vec<f64>,
    /// RS's DNA: from each time on, what the part plays (solo, riff, chords, none), sorted by time. Empty when the
    /// source doesn't say.
    pub dna: Vec<(f64, Dna)>,
    /// RS's events as charted (SNG / XML `events`, feedpak `rocksmith.events`): (time, code), e.g. the crowd's
    /// B0/B1, e0..e2, E3, E13, D3 (P54.29, `stage::crowd_events`). DNA and tone events are read into `dna` / `tones`
    /// and a feedpak doesn't carry them here.
    pub events: Vec<(f64, String)>,
    /// The song's light show (psarc `songs/arr/<key>_showlights.xml`, feedpak `showlights.json`; P54.29). Empty
    /// when the file has none.
    pub showlights: Vec<crate::stage::ShowLight>,
}

/// Anchors in time order, each ending where the next starts at the latest. A level's anchor runs to that level's next
/// anchor, so once phrases from different levels are stitched together (a mastery below 1, or a song whose phrases
/// top out at different levels) an end can outlive the anchors after it (Play With Me: fret 14 from 16.8 s "ending"
/// at 131.8 s).
pub(crate) fn anchors_end_at_next(anchors: &mut [Anchor]) {
    anchors.sort_by(|a, b| a.start.total_cmp(&b.start));
    for k in 0..anchors.len().saturating_sub(1) {
        let next = anchors[k + 1].start;
        if anchors[k].end > next {
            anchors[k].end = next;
        }
    }
}

/// Times sorted and without repeats (to the millisecond), for phrase starts.
pub(crate) fn sorted_times(times: impl IntoIterator<Item = f64>) -> Vec<f64> {
    let mut v: Vec<f64> = times.into_iter().filter(|t| t.is_finite()).collect();
    v.sort_by(f64::total_cmp);
    v.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    v
}

/// RS's highway density at the easiest level, and a song's own full-difficulty value when it gives none.
pub const VISUAL_DENSITY_EASIEST: f32 = 5.0;
pub const VISUAL_DENSITY_DEFAULT: f32 = 1.3;

impl Arrangement {
    /// The highway's density at a difficulty (0..1 of the ladder; 1 = the full chart): the song's own value for that
    /// level, else RS's ladder, 5.0 at the easiest falling geometrically to 1.3 at full difficulty
    /// (as the RS toolkit fills it: `5 * (end / 5) ^ (level / max)`).
    pub fn visual_density_at(&self, mastery: f64) -> f32 {
        let m = mastery.clamp(0.0, 1.0);
        if !self.visual_density.is_empty() {
            let i = ((self.visual_density.len() - 1) as f64 * m).round() as usize;
            return self.visual_density[i.min(self.visual_density.len() - 1)];
        }
        let (a, b) = (VISUAL_DENSITY_EASIEST as f64, VISUAL_DENSITY_DEFAULT as f64);
        let v = a * (b / a).powf(m);
        ((v * 10.0).round() / 10.0) as f32
    }

    /// What a section mostly is, by the DNA spans over it (the kind covering at least half of it); a section named
    /// "solo" is a solo whatever the DNA says. None when the chart has no DNA, or the section is mostly "none".
    pub fn section_kind(&self, s: &Section) -> Option<Dna> {
        if s.name.trim().to_lowercase().starts_with("solo") {
            return Some(Dna::Solo);
        }
        let (a, b) = (s.start, s.end.max(s.start));
        if self.dna.is_empty() || b - a <= 0.0 {
            return None;
        }
        let mut share = [0.0f64; 4];
        for (k, &(t, kind)) in self.dna.iter().enumerate() {
            let end = self.dna.get(k + 1).map_or(f64::INFINITY, |d| d.0);
            let over = end.min(b) - t.max(a);
            if over > 0.0 {
                share[kind.id() as usize] += over;
            }
        }
        let (best, len) = share
            .iter()
            .enumerate()
            .skip(1)
            .max_by(|x, y| x.1.total_cmp(y.1))
            .map(|(i, v)| (i, *v))?;
        (len >= 0.5 * (b - a)).then(|| Dna::from_id(best as i32))
    }

    pub fn new(name: &str) -> Arrangement {
        Arrangement {
            name: name.into(),
            tuning: vec![0; 6],
            mastery: 1.0,
            ..Default::default()
        }
    }

    /// How many strings the part is for: a guitar's six or a bass's four, or more when a note is on a higher one or
    /// the tuning gives more (P62.18: a 7- or 8-string guitar's, a 5-string bass's; RS writes a bass's as six).
    pub fn string_count(&self) -> usize {
        let base = match (self.is_bass, self.tuning.len()) {
            (true, 5) => 5,
            (true, _) => 4,
            (false, n) => n.clamp(6, crate::sane::MAX_STRINGS as usize),
        };
        let used = self
            .notes
            .iter()
            .map(|n| n.string)
            .chain(self.chords.iter().flat_map(|c| c.notes.iter().map(|n| n.string)))
            .map(|s| (s + 1).max(0) as usize)
            .max()
            .unwrap_or(0);
        base.max(used)
    }

    /// Notes and chords merged in time order (stable: notes before chords at equal times, as Python's sorted()).
    pub fn events(&self) -> Vec<Event<'_>> {
        let mut v: Vec<Event> = self
            .notes
            .iter()
            .map(Event::Note)
            .chain(self.chords.iter().map(Event::Chord))
            .collect();
        v.sort_by(|a, b| a.time().total_cmp(&b.time()));
        v
    }

    /// The fret a note of this part sounds at, from the nut (an open string under the capo: the capo's fret).
    pub fn sounding_fret(&self, fret: i32) -> i32 {
        sounding_fret(self.capo, fret)
    }

    /// Play the part without a capo (P54.14, D270): every open string under the capo becomes the capo's fret, in the
    /// notes, the chords' shapes and the hand shapes, and the capo goes. Fretted notes already count from the nut, so
    /// they stay; every note still sounds the same. Returns the capo taken off (0: there was none).
    pub fn drop_capo(&mut self) -> i32 {
        let capo = self.capo.max(0);
        if capo == 0 {
            return 0;
        }
        let up = |f: &mut i32| {
            if *f == 0 {
                *f = capo;
            }
        };
        for n in self
            .notes
            .iter_mut()
            .chain(self.chords.iter_mut().flat_map(|c| c.notes.iter_mut()))
        {
            up(&mut n.fret);
        }
        for c in &mut self.chords {
            c.frets.iter_mut().for_each(up);
        }
        for h in &mut self.handshapes {
            h.frets.iter_mut().for_each(up);
        }
        self.capo = 0;
        capo
    }

    pub fn open_string_midi(&self) -> Vec<i32> {
        open_midis(&self.tuning, self.string_count(), self.is_bass)
    }

    pub fn string_names(&self) -> Vec<&'static str> {
        self.open_string_midi().into_iter().map(note_name).collect()
    }

    /// [`string_labels`]: the names to show ("E A D G B e"), spelled as one tuning ([`open_names`]).
    pub fn string_labels(&self) -> Vec<&'static str> {
        string_labels(&open_names(&self.open_string_midi()), self.is_bass)
    }

    pub fn tuning_name(&self) -> String {
        tuning_name(&self.tuning, self.is_bass)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "title": self.title,
            "artist": self.artist,
            "album": self.album,
            "arrangement": self.name,
            "source": self.source,
            "is_bass": self.is_bass,
            "tuning": {"offsets": self.tuning, "name": self.tuning_name(), "strings": self.string_names()},
            "capo": self.capo,
            "song_length": r3(self.song_length),
            "beats": self.beats.iter().map(|b| json!({"time": r3(b.time), "measure": b.measure})).collect::<Vec<_>>(),
            "sections": self.sections.iter().map(|s| json!({
                "name": s.name, "number": s.number, "start": r3(s.start), "end": r3(s.end)
            })).collect::<Vec<_>>(),
            "notes": self.notes.iter().map(Note::to_json).collect::<Vec<_>>(),
            "chords": self.chords.iter().map(Chord::to_json).collect::<Vec<_>>(),
        })
    }
}

/// Each string's offset from its own string in standard tuning: a tuning's offsets as they are for up to six strings,
/// a 7- or 8-string guitar's counted from F# B E A D G B E (P62.18).
pub fn offsets_from_standard(tuning: &[i32], is_bass: bool) -> Vec<i32> {
    let n = tuning.len().min(crate::sane::MAX_STRINGS as usize);
    if is_bass || n <= 6 {
        return tuning.to_vec();
    }
    let opens = open_midis(tuning, n, false);
    opens
        .iter()
        .zip(standard_opens(n, false))
        .map(|(a, b)| a - b)
        .collect()
}

/// "E Standard", "Drop D", "Eb Standard" or "Custom"; a 7- or 8-string guitar's says so ("8-string Drop E", P62.18:
/// a six-string can be in F# Standard too).
pub fn tuning_name(tuning: &[i32], is_bass: bool) -> String {
    let n = tuning.len().min(crate::sane::MAX_STRINGS as usize);
    if !is_bass && n > 6 {
        let offs = offsets_from_standard(tuning, false);
        let low = note_name(standard_opens(n, false)[0] + offs[0]);
        return if offs.iter().all(|&o| o == offs[0]) {
            format!("{n}-string {low} Standard")
        } else if offs[1..].iter().all(|&o| o == offs[1]) && offs[0] == offs[1] - 2 {
            format!("{n}-string Drop {low}")
        } else {
            format!("{n}-string Custom")
        };
    }
    let n = if is_bass { 4 } else { 6 };
    let mut offs: Vec<i32> = tuning.to_vec();
    offs.resize(offs.len().max(6), 0);
    offs.truncate(n);
    let low = if is_bass {
        BASS_OPEN_MIDI[0]
    } else {
        GUITAR_OPEN_MIDI[0]
    };
    if offs.iter().all(|&o| o == offs[0]) {
        return format!("{} Standard", note_name(low + offs[0]));
    }
    if offs[1..].iter().all(|&o| o == offs[1]) && offs[0] == offs[1] - 2 {
        return format!("Drop {}", note_name(low + offs[0]));
    }
    "Custom".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P54.14: an open string under a capo sounds the capo's fret; fretted notes count from the nut.
    #[test]
    fn capo_frets() {
        assert_eq!(sounding_fret(2, 0), 2);
        assert_eq!(sounding_fret(2, 4), 4);
        assert_eq!(sounding_fret(0, 0), 0);
        assert_eq!(chart_fret(2, 2), 0);
        assert_eq!(chart_fret(2, 5), 5);
        assert_eq!(chart_fret(0, 0), 0);
        let mut a = Arrangement::new("Rhythm");
        a.capo = 2;
        a.notes = vec![Note::new(0.0, 0, 0), Note::new(1.0, 1, 4)];
        let mut ch = Chord {
            time: 2.0,
            chord_id: 0,
            name: "Em".into(),
            notes: vec![Note::new(2.0, 0, 0), Note::new(2.0, 1, 4)],
            techniques: Techs::NONE,
            sustain: 0.0,
            frets: vec![0, 4, 4, 0, 0, 0],
            fingers: vec![-1, 2, 3, -1, -1, -1],
            high_density: false,
        };
        ch.frets[5] = -1;
        a.chords = vec![ch];
        let before: Vec<i32> = a
            .notes
            .iter()
            .map(|n| a.open_string_midi()[n.string as usize] + a.sounding_fret(n.fret))
            .collect();
        assert_eq!(a.drop_capo(), 2);
        assert_eq!(a.capo, 0);
        let after: Vec<i32> = a
            .notes
            .iter()
            .map(|n| a.open_string_midi()[n.string as usize] + a.sounding_fret(n.fret))
            .collect();
        assert_eq!(before, after, "the notes sound the same without the capo");
        assert_eq!(a.notes[0].fret, 2);
        assert_eq!(a.notes[1].fret, 4);
        assert_eq!(a.chords[0].frets, vec![2, 4, 4, 2, 2, -1]);
        assert_eq!(a.chords[0].notes[0].fret, 2);
        assert_eq!(a.drop_capo(), 0, "once is enough");
    }

    #[test]
    fn stitched_anchors_end_at_the_next_start() {
        let a = |start: f64, end: f64, fret: i32| Anchor {
            start,
            end,
            fret,
            width: 4,
        };
        // (a phrase's level-2 anchor runs on to its level's next anchor, past the next phrase's own)
        let mut v = vec![a(30.0, 40.0, 5), a(16.8, 131.8, 14), a(20.0, 30.0, 7)];
        anchors_end_at_next(&mut v);
        let got: Vec<(f64, f64)> = v.iter().map(|x| (x.start, x.end)).collect();
        assert_eq!(got, vec![(16.8, 20.0), (20.0, 30.0), (30.0, 40.0)]);
    }

    #[test]
    fn a_guitars_top_string_is_lower_case() {
        assert_eq!(
            string_labels(&["E", "A", "D", "G", "B", "E"], false).concat(),
            "EADGBe"
        );
        assert_eq!(
            string_labels(&["D", "A", "D", "G", "B", "E"], false).concat(),
            "DADGBe"
        );
        assert_eq!(
            string_labels(&["Eb", "Ab", "Db", "Gb", "Bb", "Eb"], false).join(" "),
            "Eb Ab Db Gb Bb eb"
        );
        assert_eq!(string_labels(&["E", "A", "D", "G"], true).concat(), "EADG");
    }

    #[test]
    fn a_flat_tuning_is_spelled_in_flats() {
        let eb: Vec<i32> = GUITAR_OPEN_MIDI.iter().map(|m| m - 1).collect();
        assert_eq!(open_names(&eb).join(" "), "Eb Ab Db Gb Bb Eb");
        assert_eq!(
            string_labels(&open_names(&eb), false).join(" "),
            "Eb Ab Db Gb Bb eb"
        );
        let drop_cs = [37, 44, 49, 54, 58, 63];
        assert_eq!(open_names(&drop_cs).join(" "), "C# G# C# F# A# D#");
        assert_eq!(open_names(&GUITAR_OPEN_MIDI).join(" "), "E A D G B E");
        assert_eq!(spelled_label("Db", 49), "Db3");
    }

    /// The tuning of public issue #31's 8-string chart: E1 B1 E2 A2 D3 G3 B3 E4, counted as its pack writes it.
    const ISSUE_31: [i32; 8] = [-12, -10, -10, -10, -9, -9, -5, 0];

    /// P62.18: a 7- or 8-string part has all its strings, each on its own pitch, whichever way its offsets count.
    #[test]
    fn seven_and_eight_strings_have_their_pitches() {
        let part = |tuning: &[i32], top: i32| {
            let mut a = Arrangement::new("Lead");
            a.tuning = tuning.to_vec();
            a.notes = vec![Note::new(0.0, top, 0)];
            a
        };
        let a = part(&ISSUE_31, 7);
        assert_eq!(a.open_string_midi(), [28, 35, 40, 45, 50, 55, 59, 64]);
        assert_eq!(a.string_labels().join(" "), "E B E A D G B e");
        // (counted from the 8-string's own standard tuning, a pack's way or the six usual offsets: the same guitar)
        for t in [&[0; 8][..], &[-10, -10, -10, -10, -9, -9, -5, 0], &[0; 6]] {
            assert_eq!(part(t, 7).open_string_midi(), GUITAR8_OPEN_MIDI, "{t:?}");
        }
        // (a drop tuning in six offsets: the E string's drop, the ones under it with it)
        assert_eq!(part(&[-1; 6], 6).open_string_midi(), [34, 39, 44, 49, 54, 58, 63]);
        assert_eq!(part(&[0; 7], 0).open_string_midi(), GUITAR8_OPEN_MIDI[1..]);
        // the strings the tuning has are there though no note is on the top ones
        assert_eq!(part(&ISSUE_31, 5).string_count(), 8);
        // six strings and a bass as before
        assert_eq!(part(&[0; 6], 5).open_string_midi(), GUITAR_OPEN_MIDI);
        let mut b = part(&[0; 6], 3);
        b.is_bass = true;
        assert_eq!(b.open_string_midi(), BASS_OPEN_MIDI[..4]);
        b.tuning = vec![-5, -5, -5, -5, -4];
        assert_eq!(b.open_string_midi(), [23, 28, 33, 38, 43]);
    }

    #[test]
    fn tuning_names() {
        assert_eq!(tuning_name(&[0; 6], false), "E Standard");
        assert_eq!(tuning_name(&[-1; 6], false), "Eb Standard");
        assert_eq!(tuning_name(&[-2, 0, 0, 0, 0, 0], false), "Drop D");
        assert_eq!(tuning_name(&[-4, -2, -2, -2, -2, -2], false), "Drop C");
        assert_eq!(tuning_name(&[0, 0, 0, 0], true), "E Standard");
        assert_eq!(tuning_name(&[-2, 0, 0, 1, 0, 0], false), "Custom");
        // (P62.18: more strings than six)
        assert_eq!(tuning_name(&[0; 8], false), "8-string F# Standard");
        assert_eq!(tuning_name(&[0; 7], false), "7-string B Standard");
        assert_eq!(tuning_name(&ISSUE_31, false), "8-string Drop E");
        assert_eq!(
            tuning_name(&[-5, -5, -5, -5, -4, -5, 0], false),
            "7-string B Standard"
        );
        assert_eq!(
            tuning_name(&[-7, -5, -5, -5, -4, -5, 0], false),
            "7-string Drop A"
        );
        assert_eq!(tuning_name(&[0, 0, 0, 0, 0, 0, 1], false), "7-string Custom");
        assert_eq!(tuning_name(&[0; 5], true), "E Standard");
    }

    #[test]
    fn rounding_matches_python() {
        assert_eq!(r3(1.0).to_string(), "1.0");
        assert_eq!(r3(1.23456).to_string(), "1.235");
        assert_eq!(r3(26.825000762939453).to_string(), "26.825");
        assert_eq!(r3(-0.0001).to_string(), "-0.0"); // as Python
    }

    #[test]
    fn technique_names_sorted() {
        let t = Techs::VIBRATO | Techs::BEND | Techs::SUSTAIN;
        assert_eq!(t.names(), vec!["bend", "sustain", "vibrato"]);
    }
}
