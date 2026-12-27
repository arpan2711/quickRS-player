//! What stands in the way of playing, said for as long as it does (P61 H3, M7; D1016): the guitar's input gone, the
//! sound device gone, or the song paused by the PC's sleep. A chip on the lamps' row (hud.rs), where it covers
//! nothing; in full screen, in the corner. And the watch for an input that's gone: from the last sample heard until
//! the guitar is back nothing is judged (`Scorer::deafen`).

use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Rect, Ui, pos2, vec2};
use qrs_audio::devices::Choice;
use qrs_ui::icons::Icon;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;

use super::footer_keys::{CHIP_H, Form, Mode, chip_width};
use super::hud::Chip;
use super::{PlayerView, take};
use crate::state::AppState;

/// No new sample for this long: the input is gone, whatever its status says (a device being opened again, a driver
/// that hangs). Longer than any hitch.
const SILENT_FOR: Duration = Duration::from_millis(500);
/// The sign comes up after this long (devices opening at the start, one swapped for another).
const SIGN_AFTER: Duration = Duration::from_millis(1200);

/// The chip's actions for switching to input 1..8.
const SWITCH: [&str; 8] = [
    "input:0", "input:1", "input:2", "input:3", "input:4", "input:5", "input:6", "input:7",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sign {
    Slept,
    NoInput,
    /// The input is there and nothing comes from the guitar (D1076).
    Unheard,
    NoSound,
}

/// Whether samples come in.
pub(super) struct Ears {
    written: Option<u64>,
    /// When the last came, and the chart time then.
    at: Instant,
    from: f64,
    pub deaf: bool,
    /// No input is wanted (Settings › Sound), so there's nothing to say about it.
    pub off: bool,
    no_sound: Option<Instant>,
    slept: bool,
    #[cfg(any(test, feature = "shots"))]
    pub staged: Option<Sign>,
}

impl Ears {
    pub fn new() -> Ears {
        Ears {
            written: None,
            at: Instant::now(),
            from: f64::NEG_INFINITY,
            deaf: false,
            off: false,
            no_sound: None,
            slept: false,
            #[cfg(any(test, feature = "shots"))]
            staged: None,
        }
    }

    /// A frame at chart time `now`, `written` samples in so far (None: no input). While the input is gone, the chart
    /// time it was last heard at.
    pub fn frame(&mut self, written: Option<u64>, now: f64, wall: Instant) -> Option<f64> {
        if written.is_some() && written != self.written {
            (self.written, self.at, self.from, self.deaf) = (written, wall, now, false);
            return None;
        }
        if written.is_some() && wall.saturating_duration_since(self.at) < SILENT_FOR {
            return None;
        }
        self.deaf = true;
        self.from = self.from.min(now); // (a loop going round, a seek back)
        Some(self.from)
    }

    /// The playhead jumped to chart time `t`.
    pub fn moved(&mut self, t: f64) {
        self.from = t;
    }
}

impl PlayerView {
    /// Every frame, before the scoring: with the input gone, nothing from when it was last heard counts, the tuner
    /// shows nothing, and a take ends (kept).
    pub(super) fn ears_step(&mut self, st: &AppState) {
        let status = self.engine().map(|e| (e.status(), e.capture().written()));
        self.ears.off = st
            .audio
            .as_ref()
            .is_some_and(|a| matches!(a.prefs().input, Choice::Off));
        let no_sound = status
            .as_ref()
            .is_some_and(|(s, _)| s.silent_output && s.output_error.is_some());
        self.ears.no_sound = no_sound.then(|| self.ears.no_sound.unwrap_or_else(Instant::now));
        let written = status.and_then(|(s, w)| s.input.is_some().then_some(w));
        let now = self.now();
        let playing = self.transport.playing();
        if playing {
            self.ears.slept = false;
        }
        let Some(from) = self.ears.frame(written, now, Instant::now()) else {
            return;
        };
        if playing {
            self.scorer.deafen(from, now);
        }
        self.tuner_midi = None;
        self.tuner_hist.clear();
        self.tuner_text.clear();
        if self.take.as_ref().is_some_and(take::Session::recording) {
            let why = self.instrument.say("Take stopped: the guitar's input is gone");
            self.take_abort(&why);
        }
    }

    /// The PC is going to sleep: a song it stops says so until it's played on.
    pub(crate) fn sleeping(&mut self) {
        self.ears.slept = self.transport.playing() || self.countdown_until.is_some();
        self.hold();
    }

    pub(super) fn sign(&self) -> Option<Sign> {
        #[cfg(any(test, feature = "shots"))]
        if self.ears.staged.is_some() {
            return self.ears.staged;
        }
        let long = |at: Instant| at.elapsed() > SIGN_AFTER;
        if self.ears.slept && self.countdown_until.is_none() {
            Some(Sign::Slept)
        } else if self.ears.deaf && !self.ears.off && self.engine().is_some() && long(self.ears.at) {
            Some(Sign::NoInput)
        } else if self.heard.lost && self.has_input() && !self.nbn && self.take.is_none() {
            Some(Sign::Unheard)
        } else if self.ears.no_sound.is_some_and(long) {
            Some(Sign::NoSound)
        } else {
            None
        }
    }

    pub(super) fn sign_chip(&self) -> Option<Chip> {
        let th = t();
        let i = self.instrument;
        let (name, short, tag, tip, act, key, icon) = match self.sign()? {
            Sign::Slept => (
                "paused: the PC slept".to_string(),
                "PC slept",
                "slept",
                "The PC went to sleep, so the song is paused  \u{b7}  click: play on".to_string(),
                "play",
                "Space",
                Icon::Play,
            ),
            Sign::NoInput => (
                i.say("no guitar input  \u{b7}  not judged"),
                "no input",
                // (never shorter: "input" says the opposite, D1050)
                "no input",
                i.say(
                    "Your guitar's input is gone: nothing counts until it's back  \u{b7}  check its cable  \u{b7}  \
                     click: Settings \u{203a} Sound",
                ),
                "settings",
                "F2",
                Icon::Gear,
            ),
            Sign::Unheard => match self.heard.other {
                Some(c) => {
                    let n = c + 1;
                    return Some(Chip {
                        widths: vec![format!("guitar on input {n}?  \u{b7}  switch")],
                        name: format!("guitar on input {n}?  \u{b7}  switch"),
                        short: format!("use input {n}"),
                        tag: format!("input {n}?"),
                        name_col: th.text,
                        col: th.warn,
                        act: SWITCH.get(c).copied().unwrap_or("settings"),
                        tip: i.say(&format!(
                            "Nothing from your guitar here, but input {n} has a signal  \u{b7}  click: listen on \
                             input {n}"
                        )),
                        key: "",
                        icon: Icon::Right,
                    });
                }
                None => (
                    i.say("guitar not heard  \u{b7}  not judged"),
                    "not heard",
                    "not heard",
                    i.say(
                        "Nothing has come from your guitar: notes aren't judged until it's heard  \u{b7}  check its \
                         volume knob and cable  \u{b7}  click: Settings \u{203a} Sound",
                    ),
                    "settings",
                    "F2",
                    Icon::Gear,
                ),
            },
            Sign::NoSound => (
                "no sound device".to_string(),
                "no sound",
                "no sound",
                i.say(
                    "The sound device is gone: the song keeps time and your guitar is still judged  \u{b7}  click: \
                     Settings \u{203a} Sound",
                ),
                "settings",
                "F2",
                Icon::Gear,
            ),
        };
        Some(Chip {
            widths: vec![name.clone()],
            name,
            short: short.into(),
            tag: tag.into(),
            name_col: th.text,
            col: if act == "play" { th.text_2 } else { th.warn },
            act,
            tip,
            key,
            icon,
        })
    }

    /// Full screen has no lamps' row: the sign in the bottom left corner (in the tab's margin, off its music; clear of the edge on the
    /// highway, which has room there).
    pub(super) fn draw_sign_full(&mut self, ui: &Ui, area: Rect) {
        let Some(chip) = self.sign_chip() else { return };
        let w = chip_width(text::width(ui.ctx(), &chip.name, Style::chip(chip.col)));
        let up = if self.hw_on { 14.0 } else { 1.0 };
        let at = pos2(area.min.x + px(18.0), area.max.y - px(CHIP_H) / 2.0 - px(up));
        let r = Rect::from_min_size(at, vec2(w, 0.0));
        #[cfg(test)]
        {
            self.sign_rect = Rect::from_center_size(pos2(at.x + w / 2.0, at.y), vec2(w, px(CHIP_H)));
        }
        self.draw_chip(ui, Mode::Sign, r.min.x, w, r.min.y, Form::Full);
    }
}
