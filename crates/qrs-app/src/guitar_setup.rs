//! The guided guitar setup (P23.8, owner request; its calibration reworked in P23.10; new code, no Python source): the steps Settings > Audio walks a
//! new user through (the wizard is drawn by `settings/guide.rs` on the Audio page's own pieces, and inside the
//! first-time setup's guitar page, P23.14), what the level check says about the signal and which open strings the
//! note check has heard.
//!
//! config.json `guitar_setup`: "done" once the setup was finished ("shown" / "dismissed" from the fading first-run
//! card it had before the first-time setup replaced it).

use crate::calibrate::db;
use std::collections::VecDeque;

use qrs_library::Config;
use serde_json::Value;

/// The config.json key recording the prompt and the setup.
pub const KEY: &str = "guitar_setup";

/// The steps, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Input,
    Output,
    /// What's plugged in, and whether it's a guitar or a bass (before Level: its advice depends on both, P36.6).
    Kind,
    Level,
    Calibrate,
    /// What calibration recommends, as sliders to adjust while you play (P23.10).
    Settings,
    Notes,
    // (the timing step, P36.2 / P38.4, went with the calibration plan of 2026-12-17: quickRS learns the guitar's
    // timing from the songs you play, `timing_cal::decide`)
    Done,
}

impl Step {
    pub const ALL: [Step; 8] = [
        Step::Input,
        Step::Output,
        Step::Kind,
        Step::Level,
        Step::Calibrate,
        Step::Settings,
        Step::Notes,
        Step::Done,
    ];

    pub fn index(self) -> usize {
        Step::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    pub fn key(self) -> &'static str {
        match self {
            Step::Input => "input",
            Step::Output => "output",
            Step::Level => "level",
            Step::Kind => "kind",
            Step::Calibrate => "calibrate",
            Step::Settings => "settings",
            Step::Notes => "notes",
            Step::Done => "done",
        }
    }

    pub fn parse(s: &str) -> Option<Step> {
        Step::ALL.into_iter().find(|st| st.key() == s)
    }

    /// The step's heading.
    pub fn title(self) -> &'static str {
        match self {
            Step::Input => "Pick your guitar's input",
            Step::Output => "Pick where you hear it",
            Step::Level => "Is it working?",
            Step::Kind => "What's plugged in?",
            Step::Calibrate => "Calibrate",
            Step::Settings => "Your input settings",
            Step::Notes => "Check the open strings",
            Step::Done => "All set",
        }
    }

    /// Its short name (the summary's rows, the dots' tooltips).
    pub fn short(self) -> &'static str {
        match self {
            Step::Input => "Input",
            Step::Output => "Output",
            Step::Level => "Level",
            Step::Kind => "Kind of input",
            Step::Calibrate => "Calibration",
            Step::Settings => "Settings",
            Step::Notes => "Notes",
            Step::Done => "Done",
        }
    }
}

/// How a step was left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mark {
    #[default]
    Todo,
    Done,
    Skipped,
}

/// Next pressed on a step that wasn't done (P54.39d, D610): Calibrate with no calibration for this input. It then
/// counts as skipped, so the last part says what's left, not "All set".
pub fn passed_by(step: Step, calibrated: bool) -> bool {
    step == Step::Calibrate && !calibrated
}

/// The last part's heading: "All set" with nothing left, else how many parts are left to do (P54.13; P54.39d).
pub fn done_title(left: usize) -> Option<String> {
    match left {
        0 => None,
        1 => Some("Done, with 1 part left to do".into()),
        k => Some(format!("Done, with {k} parts left to do")),
    }
}

/// A Real Tone Cable's steps (P54.8, D231): it is the input, its channel is known, it's an instrument straight in,
/// and the computer's own output is where it's heard, so there is nothing to pick in Input, Output or Kind.
pub const CABLE_STEPS: [Step; 5] = [
    Step::Level,
    Step::Calibrate,
    Step::Settings,
    Step::Notes,
    Step::Done,
];

/// Where the setup is, how each step was left, and the steps this run walks through (every one, or fewer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flow {
    pub step: Step,
    pub marks: [Mark; 8],
    pub steps: &'static [Step],
}

impl Default for Flow {
    fn default() -> Self {
        Flow {
            step: Step::Input,
            marks: [Mark::Todo; 8],
            steps: &Step::ALL,
        }
    }
}

impl Flow {
    pub fn at(step: Step) -> Flow {
        Flow {
            step,
            ..Flow::default()
        }
    }

    pub fn mark(&self, s: Step) -> Mark {
        self.marks[s.index()]
    }

    /// Next: this step is done, on to the next one (it stays on the last).
    pub fn next(&mut self) {
        self.leave(Mark::Done);
    }

    /// Next where it wasn't really done (`passed_by`) counts as a skip; otherwise as `next`.
    pub fn next_or_skip(&mut self, passed: bool) {
        if passed { self.skip() } else { self.next() }
    }

    /// Skip: on to the next step, this one marked skipped (unless it was done before).
    pub fn skip(&mut self) {
        self.leave(Mark::Skipped);
    }

    /// Walk only these steps from now on (a Real Tone Cable's, Calibrate's own); a step not among them moves to
    /// their first.
    pub fn only(&mut self, steps: &'static [Step]) {
        self.steps = steps;
        if !steps.contains(&self.step) {
            self.step = steps[0];
        }
    }

    fn at_step(&self) -> Option<usize> {
        self.steps.iter().position(|s| *s == self.step)
    }

    fn leave(&mut self, how: Mark) {
        let Some(k) = self.at_step() else { return };
        if k + 1 >= self.steps.len() {
            return;
        }
        let i = self.step.index();
        if !(how == Mark::Skipped && self.marks[i] == Mark::Done) {
            self.marks[i] = how;
        }
        self.step = self.steps[k + 1];
    }

    /// Back a step (none before the first).
    pub fn back(&mut self) -> bool {
        match self.at_step() {
            Some(k) if k > 0 => {
                self.step = self.steps[k - 1];
                true
            }
            _ => false,
        }
    }
}

// -- the level check ---------------------------------------------------------------------------------------------

/// Above this peak (dBFS) something is coming in.
pub const HEARD_DB: f32 = -50.0;
/// Below this peak a hard strum is too quiet for the trim to bring up to the boards' level (-12 dBFS, +24 dB at most).
pub const QUIET_DB: f32 = -36.0;
/// Over this peak the interface is near full scale.
pub const HOT_DB: f32 = -4.0;
/// Over this, clipping.
pub const CLIP_DB: f32 = -1.0;
/// How long the check looks back (s), and how long it waits for a first note before it says nothing's coming in.
const WINDOW_S: f64 = 4.0;
const WAIT_S: f64 = 5.0;

/// What the level check says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// No input is listening.
    NoInput,
    /// Listening, nothing played yet.
    Waiting,
    /// Nothing coming in for a while.
    Silent,
    Quiet,
    Good,
    Hot,
    Clipping,
}

impl Level {
    /// (the headline, what to do) in plain words.
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Level::NoInput => (
                "No input is listening",
                "Go back a step and pick the input your guitar is plugged into.",
            ),
            Level::Waiting => (
                "Play your guitar",
                "Strum a few chords, as hard as you normally play.",
            ),
            Level::Silent => (
                "Nothing is coming in",
                "Check the guitar's volume knob is up, the input channel (step 1), and on an interface: the \
                 instrument (INST or Hi-Z) switch on for that input, and its gain knob turned up.",
            ),
            Level::Quiet => (
                "Very quiet",
                "Turn the gain knob on your interface up (or the guitar's volume). Calibrate can add 24 dB, no more.",
            ),
            Level::Good => (
                "Good level",
                "A healthy signal. Calibrate fine-tunes it in a moment.",
            ),
            Level::Hot => (
                "A little hot",
                "Close to the top: a touch less gain on your interface is safer.",
            ),
            Level::Clipping => (
                "Too loud: it's clipping",
                "Turn the gain knob on your interface down until its light stays off on your hardest strum.",
            ),
        }
    }

    pub fn ok(self) -> bool {
        matches!(self, Level::Good | Level::Hot)
    }

    /// `words`, for the kind of input (P36.6): an amp modeller has a USB level, not a gain knob; a microphone has
    /// a distance and its own gain.
    pub fn words_for(self, kind: crate::calibrate::Kind) -> (&'static str, &'static str) {
        use crate::calibrate::Kind;
        match (self, kind) {
            (Level::Silent, Kind::Modeller) => (
                "Nothing is coming in",
                "Check the modeller is on and its USB audio is the input picked in step 1 (and its channel: often \
                 2 on a modeller), and that its master volume and USB level aren't at zero.",
            ),
            (Level::Quiet, Kind::Modeller) => (
                "Very quiet",
                "Raise the modeller's USB (record) level in its app or menu, or its patch's level. Calibrate can add \
                 24 dB, no more.",
            ),
            (Level::Hot | Level::Clipping, Kind::Modeller) => (
                if self == Level::Hot {
                    "A little hot"
                } else {
                    "Very hot: at the top of the scale"
                },
                "A modeller often sends at full scale: Calibrate turns it down to fit. Lower its USB (record) level \
                 if it has one.",
            ),
            (Level::Quiet, Kind::Mic) => (
                "Very quiet",
                "Move the microphone closer (20-30 cm from the 12th fret) or turn its gain up.",
            ),
            (Level::Hot | Level::Clipping, Kind::Mic) => (
                if self == Level::Hot {
                    "A little hot"
                } else {
                    "Too loud: it's clipping"
                },
                "Move the microphone a little further away, or turn its gain down.",
            ),
            _ => self.words(),
        }
    }
}

/// The level check's memory: the peaks of the last few seconds (fed once a frame), when sound was first heard and
/// when the interface last clipped.
#[derive(Clone, Debug, Default)]
pub struct LevelWatch {
    start: Option<f64>,
    recent: VecDeque<(f64, f32)>,
    heard: bool,
    clips: Option<u32>,
    clip_at: Option<f64>,
}

impl LevelWatch {
    /// One frame: the time (s, any clock), the input's peak (0..1, before the trim) and its clip count.
    pub fn feed(&mut self, t: f64, peak: f32, clips: u32) {
        self.start.get_or_insert(t);
        self.recent.push_back((t, db(peak)));
        while self.recent.front().is_some_and(|(t0, _)| t - t0 > WINDOW_S) {
            self.recent.pop_front();
        }
        if db(peak) > HEARD_DB {
            self.heard = true;
        }
        if self.clips.is_some_and(|c| clips > c) {
            self.clip_at = Some(t);
        }
        self.clips = Some(clips);
    }

    /// The highest peak of the last few seconds (dBFS).
    pub fn peak_db(&self) -> f32 {
        self.recent.iter().map(|r| r.1).fold(-140.0, f32::max)
    }

    /// What it says at time `t` (`listening`: an input is open).
    pub fn verdict(&self, t: f64, listening: bool) -> Level {
        if !listening {
            return Level::NoInput;
        }
        let pk = self.peak_db();
        if pk > CLIP_DB || self.clip_at.is_some_and(|c| t - c < WINDOW_S) {
            Level::Clipping
        } else if pk <= HEARD_DB {
            let waited = self.start.map(|s| t - s).unwrap_or(0.0);
            if !self.heard && waited > WAIT_S {
                Level::Silent
            } else {
                Level::Waiting
            }
        } else if pk < QUIET_DB {
            Level::Quiet
        } else if pk > HOT_DB {
            Level::Hot
        } else {
            Level::Good
        }
    }
}

/// A peak (dBFS) in a word, by the level check's marks (D1089: Home's amp button and the amp room say the same).
pub fn level_word(peak_db: f32) -> &'static str {
    if peak_db < QUIET_DB {
        "very quiet"
    } else if peak_db > HOT_DB {
        "a little hot"
    } else {
        "a good level"
    }
}

// -- the note check ----------------------------------------------------------------------------------------------

/// The open strings in E standard (MIDI), low to high.
#[cfg(test)]
const OPEN: [i32; 6] = qrs_formats::model::GUITAR_OPEN_MIDI;

/// A bass's four open strings (P36.6): E1 A1 D2 G2 (`Instrument::strings_for` adds a 5-string's low B).
const OPEN_BASS: [i32; 4] = qrs_analysis::instrument::BASS4;

/// The tunings the note check offers when no song is open (P54.39d, D611): (name, offsets per string, low to high).
pub const TUNINGS: [(&str, [i32; 6]); 4] = [
    ("E standard", [0; 6]),
    ("Eb", [-1; 6]),
    ("D", [-2; 6]),
    ("Drop D", [-2, 0, 0, 0, 0, 0]),
];

/// The open strings the note check listens for (P54.39d, D611): MIDI low to high, their names, and the card's
/// heading ("OPEN STRINGS, EB STANDARD, CAPO 2").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckStrings {
    pub midi: Vec<i32>,
    pub names: Vec<String>,
    pub label: String,
    /// They follow the open song's part (not one of `TUNINGS`).
    pub from_song: bool,
}

/// The open strings to check: the open song's part's tuning with its capo (an open string under a capo sounds the
/// capo's fret) when it's for what's played (a bass part on a bass, a guitar part on a guitar), else `TUNINGS[pick]`.
pub fn check_strings(
    inst: qrs_analysis::instrument::Instrument,
    song: Option<(&[i32], i32, bool)>,
    pick: usize,
) -> CheckStrings {
    use qrs_formats::model::{note_name, tuning_name};
    let bass = inst.is_bass();
    let (offs, capo, name, from_song) = match song {
        Some((t, capo, is_bass)) if is_bass == bass => {
            let mut name = tuning_name(t, bass);
            if capo > 0 {
                name = format!("{name}, capo {capo}");
            }
            (t.to_vec(), capo.max(0), name, true)
        }
        _ => {
            let (n, o) = TUNINGS[pick.min(TUNINGS.len() - 1)];
            let name = if n == "Eb" || n == "D" {
                format!("{n} standard")
            } else {
                n.to_string()
            };
            (o.to_vec(), 0, name, false)
        }
    };
    // (a guitar's six, or a 7- or 8-string part's own, P62.18)
    let n = if bass {
        OPEN_BASS.len()
    } else {
        offs.len().clamp(6, 8)
    };
    let part: Vec<i32> = qrs_formats::model::open_midis(&offs, n, bass)
        .iter()
        .map(|m| m + capo)
        .collect();
    let midi = inst.strings_for(&part);
    let mut names: Vec<String> = midi.iter().map(|&m| note_name(m).to_string()).collect();
    // (a guitar's top string in small letters when it's the low one's note: "E A D G B e")
    if !bass && names.len() >= 6 && names[..names.len() - 1].contains(&names[names.len() - 1]) {
        let top = names.len() - 1;
        names[top] = names[top].to_lowercase();
    }
    let what = match inst {
        qrs_analysis::instrument::Instrument::Bass5 => "5-string bass in ",
        qrs_analysis::instrument::Instrument::Bass => "bass in ",
        qrs_analysis::instrument::Instrument::Guitar => "",
    };
    CheckStrings {
        midi,
        names,
        label: format!("OPEN STRINGS, {what}{name}").to_uppercase(),
        from_song,
    }
}

/// The open string a note (MIDI, fractional) is, within a quarter tone.
#[cfg(test)]
pub fn open_string(midi: f64) -> Option<usize> {
    open_string_of(&OPEN, midi)
}

/// The same among `strings`.
pub fn open_string_of(strings: &[i32], midi: f64) -> Option<usize> {
    strings.iter().position(|&m| (midi - m as f64).abs() < 0.5)
}

/// What the note check says, from how many strings it has heard.
#[cfg(test)]
pub fn notes_words(heard: usize, any_note: bool) -> &'static str {
    notes_words_of(heard, 6, any_note)
}

/// The same with `of` strings.
pub fn notes_words_of(heard: usize, of: usize, any_note: bool) -> &'static str {
    match heard {
        n if n >= of && of > 0 => "Every string heard: notes are detected.",
        n if n >= 3 => "Notes are detected. Play the rest if you like.",
        1 | 2 => "Heard you. Play the other open strings.",
        _ if any_note => "Notes are coming through. Play each open string.",
        _ => "Play each open string, one at a time, and let it ring.",
    }
}

// -- recording it -------------------------------------------------------------------------------------------------

/// Record how the setup went ("done" when finished); "done" isn't undone by a later "shown" or "dismissed" (the
/// fading first-run card of 0.3.0's candidates wrote those; the first-time setup replaced it, P23.14).
pub fn record(cfg: &mut Config, what: &str) {
    if cfg.get(KEY).and_then(Value::as_str) == Some("done") && what != "done" {
        return;
    }
    cfg.set(KEY, what);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// D1089: the word for a level is the level check's own, at its own marks.
    #[test]
    fn a_levels_word_agrees_with_the_level_check() {
        for (db, word, says) in [
            (-40.0f32, "very quiet", Level::Quiet),
            (-15.0, "a good level", Level::Good),
            (-7.0, "a good level", Level::Good),
            (-3.0, "a little hot", Level::Hot),
        ] {
            assert_eq!(level_word(db), word);
            let mut w = LevelWatch::default();
            w.feed(0.0, 10f32.powf(db / 20.0), 0);
            assert_eq!(w.verdict(0.0, true), says);
        }
    }

    fn lin(db: f32) -> f32 {
        10f32.powf(db / 20.0)
    }

    /// P54.39d (D610): Next past an unrun Calibrate leaves it to do, so the end isn't "All set".
    #[test]
    fn next_past_an_unrun_calibration_counts_as_skipped() {
        let mut f = Flow::at(Step::Calibrate);
        f.only(&CABLE_STEPS);
        f.next_or_skip(passed_by(Step::Calibrate, false));
        assert_eq!(f.mark(Step::Calibrate), Mark::Skipped);
        f.next_or_skip(passed_by(Step::Settings, false));
        assert_eq!(f.mark(Step::Settings), Mark::Done);
        f.next_or_skip(passed_by(Step::Notes, false));
        assert_eq!((f.mark(Step::Notes), f.step), (Mark::Done, Step::Done));
        let left = CABLE_STEPS
            .iter()
            .filter(|s| f.mark(**s) == Mark::Skipped)
            .count();
        assert_eq!(done_title(left).as_deref(), Some("Done, with 1 part left to do"));
        assert_eq!(done_title(0), None);
        // calibrated before (a saved calibration for this input): Next is done
        assert!(!passed_by(Step::Calibrate, true));
        assert!(!passed_by(Step::Notes, false));
        assert_eq!(Step::parse("timing"), None); // (a step saved by an older quickRS)
    }

    /// P54.39d (D611): the open strings follow the open song's tuning and capo, else the tuning picked.
    #[test]
    fn open_strings_follow_the_songs_tuning_and_capo() {
        use qrs_analysis::instrument::Instrument;
        let e = check_strings(Instrument::Guitar, None, 0);
        assert_eq!(e.midi, OPEN.to_vec());
        assert_eq!(e.names, ["E", "A", "D", "G", "B", "e"]);
        assert_eq!(e.label, "OPEN STRINGS, E STANDARD");
        // Eb standard picked: every string a semitone down, and an Eb heard lights the low string
        let eb = check_strings(Instrument::Guitar, None, 1);
        assert_eq!(eb.midi, vec![39, 44, 49, 54, 58, 63]);
        assert_eq!(open_string_of(&eb.midi, 39.1), Some(0));
        assert_eq!(open_string_of(&e.midi, 39.1), None);
        assert_eq!(eb.names[0], "Eb");
        assert_eq!(eb.names[5], "eb");
        // the song open: drop D with a capo on 2 (the open strings sound the capo's fret)
        let dd = [-2, 0, 0, 0, 0, 0];
        let s = check_strings(Instrument::Guitar, Some((&dd, 2, false)), 1);
        assert!(s.from_song);
        assert_eq!(s.midi, vec![40, 47, 52, 57, 61, 66]);
        assert_eq!(s.label, "OPEN STRINGS, DROP D, CAPO 2");
        // a bass part on a guitar is passed over (the pick stands)
        // an 8-string part: all eight (P62.18)
        let e8 = check_strings(
            Instrument::Guitar,
            Some((&[-12, -10, -10, -10, -9, -9, -5, 0], 0, false)),
            0,
        );
        assert_eq!(e8.midi, [28, 35, 40, 45, 50, 55, 59, 64]);
        assert_eq!(e8.names.join(" "), "E B E A D G B e");
        assert_eq!(e8.label, "OPEN STRINGS, 8-STRING DROP E");
        let b = check_strings(Instrument::Guitar, Some((&[-1; 4], 0, true)), 0);
        assert!(!b.from_song && b.midi == OPEN.to_vec());
        // a 5-string with a 4-string part in Eb: the low B a semitone down too
        let b5 = check_strings(Instrument::Bass5, Some((&[-1; 4], 0, true)), 0);
        assert_eq!(b5.midi, vec![22, 27, 32, 37, 42]);
        assert_eq!(b5.label, "OPEN STRINGS, 5-STRING BASS IN EB STANDARD");
    }

    #[test]
    fn the_steps_go_forward_back_and_remember_skips() {
        let mut f = Flow::default();
        assert_eq!(f.step, Step::Input);
        assert!(!f.back()); // nothing before the first
        f.next();
        assert_eq!((f.step, f.mark(Step::Input)), (Step::Output, Mark::Done));
        f.skip();
        assert_eq!((f.step, f.mark(Step::Output)), (Step::Kind, Mark::Skipped));
        assert!(f.back());
        f.next(); // done after all
        assert_eq!(f.mark(Step::Output), Mark::Done);
        assert!(f.back());
        f.skip(); // a skip doesn't undo a step that was done
        assert_eq!(f.mark(Step::Output), Mark::Done);
        for _ in 0..10 {
            f.next();
        }
        assert_eq!(f.step, Step::Done); // it stays on the last
        assert_eq!(f.mark(Step::Done), Mark::Todo);
        for s in Step::ALL {
            assert_eq!(Step::parse(s.key()), Some(s));
            assert_eq!(Step::ALL[s.index()], s);
        }
        assert_eq!(Flow::at(Step::Notes).step, Step::Notes);
        // a Real Tone Cable's run (D231): from the level check, no input, output or kind to pick
        let mut c = Flow::default();
        c.only(&CABLE_STEPS);
        assert_eq!(c.step, Step::Level);
        assert!(!c.back());
        c.next();
        assert_eq!(c.step, Step::Calibrate);
        for _ in 0..10 {
            c.next();
        }
        assert_eq!(c.step, Step::Done);
        assert!(c.back());
        assert_eq!(c.step, Step::Notes);
        assert!(
            [Step::Input, Step::Output, Step::Kind]
                .iter()
                .all(|s| !CABLE_STEPS.contains(s) && c.mark(*s) == Mark::Todo)
        );
    }

    #[test]
    fn the_level_check_names_silence_quiet_clipping_and_good() {
        // no input
        let w = LevelWatch::default();
        assert_eq!(w.verdict(0.0, false), Level::NoInput);
        // listening, nothing played: wait, then say nothing's coming in
        let mut w = LevelWatch::default();
        for i in 0..400 {
            w.feed(i as f64 / 60.0, lin(-80.0), 0);
        }
        assert_eq!(w.verdict(1.0, true), Level::Waiting);
        assert_eq!(w.verdict(400.0 / 60.0, true), Level::Silent);
        // a quiet guitar, then a good one, then a hot one
        let mut w = LevelWatch::default();
        w.feed(0.0, lin(-42.0), 0);
        assert_eq!(w.verdict(0.0, true), Level::Quiet);
        w.feed(0.1, lin(-14.0), 0);
        assert_eq!(w.verdict(0.1, true), Level::Good);
        w.feed(0.2, lin(-2.5), 0);
        assert_eq!(w.verdict(0.2, true), Level::Hot);
        assert!(Level::Hot.ok() && !Level::Quiet.ok());
        // the window forgets: after a few seconds of good playing the hot peak is gone
        for i in 0..300 {
            w.feed(0.3 + i as f64 / 60.0, lin(-15.0), 0);
        }
        assert_eq!(w.verdict(5.3, true), Level::Good);
        // clipping: a peak at full scale, or the interface's clip count going up
        w.feed(6.0, lin(-0.2), 0);
        assert_eq!(w.verdict(6.0, true), Level::Clipping);
        let mut w = LevelWatch::default();
        w.feed(0.0, lin(-20.0), 3);
        w.feed(0.1, lin(-20.0), 4);
        assert_eq!(w.verdict(0.1, true), Level::Clipping);
        // once heard, a pause isn't "nothing coming in"
        for i in 0..600 {
            w.feed(0.2 + i as f64 / 60.0, lin(-90.0), 4);
        }
        assert_eq!(w.verdict(10.2, true), Level::Waiting);
        for l in [Level::Silent, Level::Quiet, Level::Clipping] {
            assert!(!l.words().1.is_empty());
        }
        // never a gain knob for a modeller (P36.6)
        use crate::calibrate::Kind;
        for l in [Level::Silent, Level::Quiet, Level::Hot, Level::Clipping] {
            assert!(!l.words_for(Kind::Modeller).1.contains("gain knob"), "{l:?}");
        }
        assert!(Level::Quiet.words_for(Kind::Mic).1.contains("closer"));
        assert_eq!(Level::Good.words_for(Kind::Modeller), Level::Good.words());
    }

    #[test]
    fn open_strings_are_told_apart() {
        assert_eq!(open_string(40.1), Some(0));
        assert_eq!(open_string(63.7), Some(5));
        assert_eq!(open_string(52.0), None); // a fretted note
        assert_eq!(open_string(45.6), None); // too far off
        assert!(notes_words(6, true).starts_with("Every string"));
        // a bass: E1 A1 D2 G2, a 5-string's low B0 too
        use qrs_analysis::instrument::Instrument;
        let b = Instrument::Bass.open_strings();
        assert_eq!(b, OPEN_BASS);
        assert_eq!(open_string_of(&b, 28.2), Some(0));
        assert_eq!(open_string_of(&Instrument::Bass5.open_strings(), 23.1), Some(0));
        assert_eq!(notes_words_of(4, 4, true), notes_words(6, true));
        assert!(notes_words(0, false).starts_with("Play each"));
    }

    #[test]
    fn done_stays_done() {
        let mut cfg = Config::default();
        record(&mut cfg, "done");
        record(&mut cfg, "shown");
        assert_eq!(cfg.get(KEY).and_then(Value::as_str), Some("done"));
    }
}
