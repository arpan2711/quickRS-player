//! Whether quickRS heard the guitar (new in quickRS, P61.13, D941): a run it didn't hear isn't a 0% run, so it
//! isn't saved or judged, and the results card says so. The evidence is plucks that rise in level (`struck`), or a hit
//! once one has (mains buzz is hits on the notes it's in tune with, D1005):
//! the level alone isn't, as hum has a level too, and the engine's onset detector also finds "plucks" in loud
//! hiss and hum.

use eframe::egui;
use egui::{Align2, Rect, Sense, Ui, Vec2, pos2, vec2};
use qrs_analysis::Judgement;
use qrs_analysis::detect::{EARLY, LATE, NoteGroup, SampleSource};
use qrs_ui::icons::{self, Icon};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{ButtonStyle, button, interact};

use super::{PlayerView, draw_tip, ipos, snap};
use crate::library::{caps, txt};
use qrs_ui::tip::Tip;

/// Plucks in a run that count as the guitar heard when nothing was hit (a plug's pop or two don't).
pub const PLUCKS: usize = 4;
/// Seconds each side of a pluck its level is compared over (two periods of 50 Hz hum), the gap before it left out,
/// and how much louder the after side must be (3.5 dB).
const SIDE: f64 = 0.04;
const GAP: f64 = 0.005;
const RISE: f64 = 1.5;
/// Seconds of notes passing with no pluck before "No sound from your guitar" (once a song).
pub const QUIET_SECS: f64 = 15.0;
/// And of notes with no input at all before "No guitar input".
const NO_INPUT_SECS: f64 = 2.0;

/// What was heard of the guitar in this run and this song.
#[derive(Clone, Debug, Default)]
pub struct Heard {
    /// Plucks (capture index, chart time) whose audio after isn't all in yet.
    waiting: Vec<(u64, f64)>,
    /// Plucks since the run began, while the song played.
    plucks: usize,
    /// Their chart times (a seek forgets those from where it lands), for one pass or phrase (`within`, D990).
    log: Vec<f64>,
    /// Seconds of notes since the last pluck or hit.
    quiet: f64,
    /// The player's time last frame.
    at: Option<f64>,
    said: bool,
    /// Nothing at all has come from the guitar for `QUIET_SECS` of notes (D1076): said by the sign for as long as it
    /// lasts, and the notes aren't judged. Any pluck or hit ends it.
    pub lost: bool,
    /// The chart time the quiet notes began (None: from the next frame).
    pub lost_from: Option<f64>,
    /// Another input channel had a signal meanwhile.
    pub other: Option<usize>,
}

impl Heard {
    /// A new run.
    pub fn new_run(&mut self) {
        // (lost stays until something is heard)
        if !self.lost {
            self.quiet = 0.0;
        }
        self.lost_from = None;
        self.plucks = 0;
        self.waiting.clear();
        self.log.clear();
    }

    /// The playhead jumped to chart time `t`: what comes from there on is played again.
    pub fn rewound(&mut self, t: f64) {
        self.log.retain(|&p| p < t - EARLY);
        self.lost_from = self.lost_from.map(|f| f.min(t));
        for w in self.waiting.iter_mut().filter(|w| w.1 >= t - EARLY) {
            w.1 = f64::NAN; // (still the run's, but no longer this pass's)
        }
    }

    /// A pluck found while the song played, at chart time `t`.
    pub fn pluck_at(&mut self, t: f64) {
        self.log.push(t);
        self.plucks(1);
    }

    /// Heard in the notes of chart time [lo, hi), one loop pass or phrase (D990): one of them hit, or a pluck for each,
    /// 2 at the least and `PLUCKS` at the most. A pluck belongs where the note it could have played is, so a late one
    /// for the note before isn't the next phrase's.
    pub fn within(&self, groups: &[NoteGroup], lo: f64, hi: f64) -> bool {
        let a = groups.partition_point(|g| g.t < lo);
        let notes = &groups[a..groups.partition_point(|g| g.t < hi).max(a)];
        if notes.is_empty() {
            return false;
        }
        let at = |p: f64| {
            groups[groups.partition_point(|g| g.t < p - LATE)..]
                .iter()
                .take_while(|g| g.t <= p + EARLY)
                .map(|g| g.t)
                .min_by(|x, y| (x - p).abs().total_cmp(&(y - p).abs()))
                .unwrap_or(p)
        };
        let plucks = self.log.iter().filter(|&&p| (lo..hi).contains(&at(p)));
        self.any_hit(notes) || plucks.count() >= notes.len().clamp(2, PLUCKS)
    }

    /// The detector's plucks found while the song played: those that are a rise in level count, once their audio
    /// is in.
    pub fn listen(&mut self, src: &dyn SampleSource, found: impl IntoIterator<Item = (u64, f64)>) {
        self.waiting.extend(found);
        let mut rose = Vec::new();
        self.waiting.retain(|&(i, t)| match struck(src, i) {
            Some(s) => {
                if s {
                    rose.push(t);
                }
                false
            }
            // (gone from the ring, or not yet written)
            None => src.written() < i + (SIDE * src.rate() as f64) as u64,
        });
        for t in rose {
            if t.is_nan() {
                self.plucks(1);
            } else {
                self.pluck_at(t);
            }
        }
    }

    /// Plucks found while the song played.
    pub fn plucks(&mut self, n: usize) {
        self.plucks = self.plucks.saturating_add(n);
        if n > 0 {
            self.something();
        }
    }

    /// Something came from the guitar.
    fn something(&mut self) {
        self.quiet = 0.0;
        self.lost = false;
        self.lost_from = None;
        self.other = None;
    }

    /// Heard in this run: enough plucks, or a note hit.
    pub fn run(&self, groups: &[NoteGroup]) -> bool {
        self.plucks >= PLUCKS || self.any_hit(groups)
    }

    /// One of these notes hit, in a run with a pluck that rose: the detector finds "plucks" in mains buzz too, and the
    /// buzz sounds the notes at its pitch (D1005). Not a legato note: those are listened for without a pluck.
    fn any_hit(&self, notes: &[NoteGroup]) -> bool {
        self.plucks > 0 && notes.iter().any(|g| !g.legato && hit(g.state))
    }

    /// A frame of the song playing at `now` (chart seconds) at `speed`, `notes` passing and `struck` when a note was
    /// just hit. True the once it's time to say no sound comes from the guitar.
    pub fn frame(&mut self, now: f64, speed: f64, notes: bool, struck: bool, after: f64) -> bool {
        let d = self.at.replace(now).map_or(0.0, |at| (now - at) / speed.max(0.1));
        if struck {
            self.something();
        } else if notes && d > 0.0 && d < 1.0 {
            if self.quiet == 0.0 {
                self.lost_from = Some(now);
            }
            self.quiet += d;
        }
        let say = !self.said && self.quiet >= after;
        self.said |= say;
        say
    }
}

/// A channel's peak that counts as a guitar on it (-30 dBFS), and how far over the chosen channel's it must be.
const OTHER_PEAK: f32 = 0.03;
const OTHER_OVER: f32 = 8.0;

/// The input channel that has a signal while `chosen` (-1: all mixed) has next to none.
pub fn other_channel(chosen: i32, peaks: &[f32]) -> Option<usize> {
    let mine = *peaks.get(usize::try_from(chosen).ok()?)?;
    let (i, &pk) = peaks
        .iter()
        .enumerate()
        .filter(|(i, _)| *i as i32 != chosen)
        .max_by(|a, b| a.1.total_cmp(b.1))?;
    (pk > OTHER_PEAK && pk > mine * OTHER_OVER).then_some(i)
}

/// The song page's input, for F2: whether there is one, and whether "no sound" was said and nothing heard since.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hearing {
    pub input: bool,
    pub silent: bool,
}

/// F2 goes to Settings › Sound, whatever page it was left on, when the words on screen are about the input (D991): an
/// input quickRS can't tell (`unsure`), or on a song no input, or nothing heard from it.
pub(crate) fn f2_opens_sound(unsure: bool, song: Option<Hearing>) -> bool {
    unsure || song.is_some_and(|s| !s.input || s.silent)
}

/// Whether the sound rises at capture index `at`, as a string struck does and hum or hiss don't. None while the
/// audio either side isn't there.
pub fn struck(src: &dyn SampleSource, at: u64) -> Option<bool> {
    let rate = src.rate() as f64;
    let (side, gap) = ((SIDE * rate) as u64, (GAP * rate) as u64);
    let power = |start: u64| {
        let mut x = vec![0.0f32; side as usize];
        src.read(start, &mut x)
            .then(|| x.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / side as f64)
    };
    let before = power(at.checked_sub(side + gap)?)?;
    let after = power(at)?;
    Some(after > before * RISE * RISE)
}

/// Under one note in twenty right in any way (M4): fewer than a wrong part or tuning matches by chance on a long
/// song, where looping a part slower can't help; anyone on the right part in tune, however new, gets more.
pub fn next_to_nothing(right: usize, judged: usize) -> bool {
    judged > 0 && right * 20 < judged
}

pub fn hit(state: Option<Judgement>) -> bool {
    matches!(state, Some(Judgement::Hit | Judgement::Late | Judgement::Early))
}

impl PlayerView {
    /// The run so far was heard (see `Heard::run`).
    pub(super) fn run_heard(&self) -> bool {
        self.heard.run(&self.scorer.groups)
    }

    /// The run is one to say nothing about: the guitar wasn't heard (note by note is never a run).
    pub(super) fn unheard(&self) -> bool {
        !self.nbn && !self.run_heard()
    }

    /// The frame's watch for a guitar that makes no sound (in a song, the guitar expected).
    pub(super) fn watch_silence(&mut self, struck: bool) {
        if !self.transport.playing() || self.nbn || self.take.is_some() {
            self.heard.at = None;
            return;
        }
        let now = self.now();
        let groups = &self.scorer.groups;
        let notes = groups.partition_point(|g| g.t <= now) > groups.partition_point(|g| g.t < now - 2.0);
        // (an input that's gone has its sign, sign.rs; one switched off is said once, after a moment)
        let input = self.has_input();
        if !input && !self.ears.off {
            return;
        }
        let after = if input { QUIET_SECS } else { NO_INPUT_SECS };
        if self.heard.frame(now, self.speed(), notes, struck && input, after) {
            self.say_silent(input);
        }
        // (not a guitar that's resting or soft: one that has given nothing at all this run, D1076)
        if input && self.heard.quiet >= QUIET_SECS && !self.run_heard() {
            self.heard.lost = true;
        }
        if self.heard.lost {
            let from = *self.heard.lost_from.get_or_insert(now);
            self.scorer.deafen(from.min(now), now);
            self.look_elsewhere();
        }
    }

    /// Another input channel with a signal while the guitar's has none (the engine meters every channel anyway).
    pub(super) fn look_elsewhere(&mut self) {
        let Some(e) = self.engine() else { return };
        let Some(chosen) = e.status().route.input.as_ref().map(|i| i.channel) else {
            return;
        };
        let m = e.meters();
        let found = other_channel(chosen, &m.channels[..m.channel_count.min(m.channels.len())]);
        self.heard.other = found.or(self.heard.other);
    }

    /// The song's notes are passing with nothing from the guitar: say why, and F2.
    pub(super) fn say_silent(&mut self, input: bool) {
        if input {
            let words = self.instrument.say("No sound from your guitar");
            self.say_for(words, "  ·  check the volume knob and the cable  ·  F2", 6.0);
        } else {
            let words = self.instrument.say("No guitar input");
            self.say_for(words, "  ·  F2", 6.0);
        }
    }

    /// What F2 needs to know of the song's input (`f2_opens_sound`).
    pub(crate) fn hearing(&self) -> Hearing {
        Hearing {
            input: self.has_input(),
            silent: self.heard.said && !self.run_heard(),
        }
    }

    /// The results card of a run that wasn't heard: no score, no counts, and the way to the input's meter.
    pub(super) fn draw_unheard(&mut self, ui: &Ui, area: Rect) {
        let p = ui.painter().clone();
        let th = t();
        let ctx = ui.ctx().clone();
        let modal = interact(ui, area, "summary-modal", Sense::click());
        let input = self.has_input();
        let words = self.instrument.say(if input && !self.heard.lost && self.scorer.unheard() > 0 {
            "Your guitar's input was gone during this run, so it isn't saved."
        } else if input {
            "quickRS didn't hear your guitar in this run, so it isn't saved. Check the volume knob and the cable."
        } else {
            "No guitar input is connected, so this run isn't saved."
        });
        let (w, h) = (snap(area.width()), snap(area.height()));
        let pw = snap(px(520.0).min(w - px(40.0)));
        let (pad_x, pad_y) = (px(34.0), px(30.0));
        let st = Style::new(16.0, 600, th.text);
        let lines = text::wrap(&ctx, &words, st, pw - 2.0 * pad_x);
        let step = text::line_height(&ctx, st) + px(2.0);
        let ph = snap(
            pad_y
                + px(44.0)
                + px(22.0)
                + lines.len() as f32 * step
                + px(26.0)
                + px(54.0) * 2.0
                + px(14.0)
                + pad_y,
        );
        let panel = Rect::from_min_size(
            pos2(
                snap(area.min.x + (w - pw) / 2.0),
                snap(area.min.y + px(20.0).max((h - ph) / 2.0)),
            ),
            vec2(pw, ph),
        );
        paint::floating(&p, panel, Some(32.0));
        if modal.clicked() && modal.interact_pointer_pos().is_some_and(|at| !panel.contains(at)) {
            self.acts.push("summary_close".into());
        }
        let (lx, rx) = (snap(panel.min.x + pad_x), snap(panel.max.x - pad_x));
        let mut y = snap(panel.min.y + pad_y);
        let close = Rect::from_min_size(ipos(rx - px(34.0), y + px(4.0)), Vec2::splat(px(34.0)));
        let resp = interact(ui, close, "sum-close", Sense::click());
        let depth = if resp.is_pointer_button_down_on() {
            4.5
        } else {
            3.0
        };
        paint::inset(&p, close, None, depth, Fill::Base);
        let col = if resp.hovered() { th.text } else { th.text_2 };
        icons::icon(&p, Icon::X, close.center(), 13.0, col);
        if resp.clicked() {
            self.acts.push("summary_close".into());
        }
        let title_w = snap(close.min.x - lx - px(16.0));
        caps(&p, "NOT SAVED", pos2(lx, y), 12.0, Align2::LEFT_TOP, None);
        txt(
            &p,
            &format!("{}  ·  {}", self.entry.display_title(), self.part_name),
            ipos(lx, y + px(18.0)),
            20.0,
            th.text,
            800,
            Align2::LEFT_TOP,
            Some(title_w),
        );
        y = snap(y + px(44.0) + px(22.0));
        for line in &lines {
            text::draw(&p, line, pos2(lx, y), Align2::LEFT_TOP, st, None);
            y = snap(y + step);
        }
        y = snap(y + px(26.0));
        let wide = Rect::from_min_size(pos2(lx, y), vec2(snap(rx - lx), px(54.0)));
        let style = |primary: bool, icon: Icon| ButtonStyle {
            primary,
            icon: Some(icon),
            size: if primary { 16.0 } else { 15.0 },
            r: Some(17.0),
            ..Default::default()
        };
        let check = style(true, Icon::Gear);
        if button(
            ui,
            wide,
            "sum-check",
            if input { "Check the input" } else { "Pick an input" },
            "Enter",
            check,
        )
        .clicked()
        {
            self.acts.push("settings".into());
        }
        y = snap(y + px(54.0) + px(14.0));
        let half = snap((rx - lx - px(14.0)) / 2.0);
        let again = Rect::from_min_size(pos2(lx, y), vec2(half, px(54.0)));
        let lib = Rect::from_min_max(pos2(again.max.x + px(14.0), y), pos2(rx, y + px(54.0)));
        if button(
            ui,
            again,
            "sum-again",
            "Play again",
            "Space",
            style(false, Icon::Restart),
        )
        .clicked()
        {
            self.acts.push("play".into());
        }
        let back = ButtonStyle {
            size: 15.0,
            r: Some(17.0),
            ..Default::default()
        };
        if button(ui, lib, "sum-lib", "Library", "⌫", back).clicked() {
            self.acts.push("library".into());
        }
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            draw_tip(
                &p,
                &Tip::new("Close: stay on the song").keys("Esc"),
                pos2(close.max.x, snap(close.max.y + px(8.0))),
                Align2::RIGHT_TOP,
                area,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::Key;
    use qrs_analysis::testsig;
    use qrs_audio::rt::onset::OnsetDetector;

    use super::super::scenarios::H;
    use super::super::{advice, progress};
    use super::*;

    const RATE: u32 = 48000;

    /// A recording held whole.
    struct Tape(Vec<f32>);

    impl SampleSource for Tape {
        fn rate(&self) -> u32 {
            RATE
        }
        fn written(&self) -> u64 {
            self.0.len() as u64
        }
        fn read(&self, start: u64, out: &mut [f32]) -> bool {
            let a = start as usize;
            let Some(x) = self.0.get(a..a + out.len()) else {
                return false;
            };
            out.copy_from_slice(x);
            true
        }
        fn latest(&self, out: &mut [f32]) -> bool {
            self.read(self.written().saturating_sub(out.len() as u64), out)
        }
    }

    /// (What the engine's detector finds in `x`, fed as the input callback does; and how many of those count.)
    fn found(x: Vec<f32>) -> (usize, usize) {
        let mut d = OnsetDetector::new(RATE);
        let mut at = Vec::new();
        for (k, block) in x.chunks(256).enumerate() {
            d.feed(block, (k * 256) as u64, |i, _| at.push(i));
        }
        let tape = Tape(x);
        let mut heard = Heard::default();
        heard.listen(&tape, at.iter().map(|&i| (i, 0.0)));
        (at.len(), heard.plucks)
    }

    /// Mains hum: 50 or 60 Hz and its harmonics, `amp` the loudest.
    fn hum(mains: f64, amp: f32) -> Vec<f32> {
        (0..RATE as usize * 20)
            .map(|i| {
                let w = std::f64::consts::TAU * mains * i as f64 / RATE as f64;
                amp * (w.sin() + 0.6 * (2.0 * w).sin() + 0.4 * (3.0 * w).sin() + 0.2 * (5.0 * w).sin()) as f32
            })
            .collect()
    }

    #[test]
    fn hum_and_hiss_are_not_heard_and_quiet_playing_is() {
        let noise = [
            ("quiet hiss", testsig::hiss(RATE as usize * 20, 0.0005, 1)),
            ("loud hiss", testsig::hiss(RATE as usize * 20, 0.01, 2)),
            ("quiet 50 Hz hum", hum(50.0, 0.004)),
            ("loud 50 Hz hum", hum(50.0, 0.05)),
            ("60 Hz hum", hum(60.0, 0.02)),
        ];
        for (what, x) in noise {
            let (detected, counted) = found(x);
            eprintln!("{what}: {detected} detected, {counted} counted");
            assert!(counted < PLUCKS, "{what}: {counted} plucks counted");
        }
        // a quiet player: eight plucks peaking near -40 dBFS, over hiss
        let mut x = testsig::hiss(RATE as usize * 9, 0.0002, 3);
        for k in 0..8 {
            let note = testsig::ks_pluck(52.0 + k as f64, RATE, 0.8, 0.01, 0.5, k + 1);
            testsig::mix_at(&mut x, RATE as usize * k as usize + 4800, &note);
        }
        let (detected, counted) = found(x);
        eprintln!("quiet playing: {detected} detected, {counted} counted");
        assert!(counted >= PLUCKS, "only {counted} of {detected} counted");
    }

    /// The song played to its end, as it is.
    fn to_the_end(h: &mut H) {
        h.settle();
        h.tick(h.p.transport.duration() - h.now() + 1.0);
        assert!(h.p.recorded, "the run ended at {}", h.now());
        assert!(progress::flush(std::time::Duration::from_secs(5)));
        h.tick(0.1);
    }

    fn kept(h: &H) -> (bool, bool, usize) {
        (
            h.p.practice.path.exists(),
            !super::super::history::load(&h.p.reviews_path, &h.p.history_key()).is_empty(),
            h.st.userdata.top(&h.p.ids, &h.p.part_name).len(),
        )
    }

    #[test]
    fn a_silent_run_is_not_saved() {
        let mut h = H::new();
        to_the_end(&mut h);
        // (and, never heard at all, not one of them marked wrong: D1076)
        assert!(h.p.scorer.unheard() > 0, "the notes passed");
        assert_eq!(h.p.scorer.counts().miss, 0);
        assert_eq!(kept(&h), (false, false, 0));
        assert!(h.p.summary_up() && h.p.unheard());
        h.key(Key::E);
        assert!(!h.p.review_open(), "nothing to review: {}", h.toast());
    }

    #[test]
    fn a_run_that_was_heard_is_saved_however_it_went() {
        // every note missed, but the guitar heard
        let mut h = H::new();
        h.settle();
        h.p.heard.plucks(PLUCKS);
        to_the_end(&mut h);
        assert_eq!(kept(&h), (true, true, 1));
        // one note hit and nothing else
        let mut h = H::new();
        h.settle();
        h.p.heard.plucks(1);
        h.p.scorer.groups[1].state = Some(Judgement::Late);
        to_the_end(&mut h);
        assert_eq!(kept(&h), (true, true, 1));
    }

    /// D1005: mains buzz scored hits on the open strings it's in tune with, so a run nobody played was saved.
    #[test]
    fn buzz_that_hits_a_note_is_not_a_guitar() {
        // a buzz's own spectrum, swelling and fading as a player moves near the amp
        let x: Vec<f32> = (0..RATE as usize * 20)
            .map(|i| {
                let s = i as f64 / RATE as f64;
                let w = std::f64::consts::TAU * 50.0 * s;
                let saw: f64 = (1..40).map(|k| (k as f64 * w).sin() / k as f64).sum();
                (0.02 * saw * (1.0 + 0.5 * (std::f64::consts::TAU * 0.4 * s).sin())) as f32
            })
            .collect();
        let (detected, counted) = found(x);
        assert!(
            detected > PLUCKS && counted == 0,
            "{detected} detected, {counted} counted"
        );
        // and with none counted, a hit isn't the guitar: not in the run, nor in a phrase
        let mut h = H::new();
        h.settle();
        h.p.scorer.groups[1].state = Some(Judgement::Hit);
        let g = &h.p.scorer.groups;
        assert!(!h.p.heard.run(g) && !h.p.heard.within(g, g[0].t, 8.0));
        to_the_end(&mut h);
        assert_eq!(kept(&h), (false, false, 0));
    }

    #[test]
    fn a_review_of_nothing_heard_points_to_the_input() {
        let mut h = H::new();
        h.settle();
        h.tick(10.0);
        h.key(Key::E);
        let words =
            h.p.review
                .as_ref()
                .map(|r| r.write_up.clone())
                .unwrap_or_default();
        assert!(words.contains("didn't hear your guitar"), "{words}");
    }

    #[test]
    fn a_pluck_belongs_to_the_note_it_could_have_played() {
        let h = H::new();
        let g = &h.p.scorer.groups;
        let mut heard = Heard::default();
        // late ones for the notes before 8 s aren't the next phrase's; its own are
        for k in 4..8 {
            heard.pluck_at(g[k].t + 0.3);
        }
        assert!(heard.within(g, g[0].t, 8.0) && !heard.within(g, 8.0, 10.0));
        heard.pluck_at(g[8].t - 0.15);
        heard.pluck_at(g[9].t + 0.1);
        assert!(heard.within(g, 8.0, 10.0));
        heard.rewound(8.0);
        assert!(!heard.within(g, 8.0, 10.0));
    }

    #[test]
    fn no_sound_is_said_once_after_a_while_of_notes() {
        let mut h = H::new();
        h.settle();
        h.tick(10.0);
        assert!(!h.toast().contains("No sound"), "not yet: {}", h.toast());
        h.tick(7.0);
        assert!(h.toast().contains("No sound from your guitar"), "{}", h.toast());
        h.p.toast = None;
        h.tick(30.0);
        assert!(!h.toast().contains("No sound"), "once a song");
    }

    #[test]
    fn f2_opens_sound_when_the_words_are_about_the_input() {
        let song = |input, silent| Some(Hearing { input, silent });
        // nothing wrong: the page it was left on, on a song or off one
        assert!(!f2_opens_sound(false, None));
        assert!(!f2_opens_sound(false, song(true, false)));
        // no input, nothing heard, an input it can't tell
        assert!(f2_opens_sound(false, song(false, false)));
        assert!(f2_opens_sound(false, song(true, true)));
        assert!(f2_opens_sound(true, None));
        assert!(f2_opens_sound(true, song(true, false)));
    }

    #[test]
    fn every_run_gets_a_next_step() {
        for acc in 0..=100 {
            for speed in (50..=100).step_by(5) {
                for part in [None, Some("Riff A (Verse)")] {
                    let (words, act) = advice(acc as f64 / 100.0, speed as f64 / 100.0, part);
                    assert!(!words.is_empty() && !act.is_empty(), "{acc} {speed}");
                }
            }
        }
        let says = |acc, speed| advice(acc, speed, Some("Riff A (Verse)")).0;
        assert_eq!(says(0.0, 1.0), "Loop Riff A (Verse) at 70%");
        assert_eq!(says(0.75, 1.0), "Loop Riff A (Verse) at 80%");
        assert_eq!(says(0.75, 0.8), "Loop Riff A (Verse) at 75%");
        assert_eq!(says(0.5, 0.5), "Loop Riff A (Verse) at 40%");
        assert_eq!(says(0.95, 0.8), "Play it at 90%");
        assert_eq!(says(0.95, 1.0), "Loop Riff A (Verse)");
        assert_eq!(advice(1.0, 1.0, None).1, "play");
    }

    /// A rough run played to the end, the results card up.
    fn rough_card() -> H {
        let mut h = H::new();
        h.settle();
        h.played_to(100.0, (20.0, 44.0));
        let d = h.p.transport.duration();
        h.p.transport.seek(d);
        h.p.transport.pause();
        h.p.countdown_until = None;
        h.tick(0.1);
        assert!(h.p.summary_up());
        h
    }

    #[test]
    fn the_cards_play_at_starts_the_song_from_the_top() {
        for act in ["sum_slower", "sum_faster"] {
            let mut h = rough_card();
            h.act(act);
            assert!(h.counting(), "{act}");
            assert!(h.now() < 0.5, "{act}: from the top, {}", h.now());
            h.settle();
            assert!(h.playing(), "{act}");
        }
    }

    /// P61.R3 M6: the results name the spot by section and bars, as the song screen does, and it's in the section the
    /// card lists as lowest.
    #[test]
    fn the_results_name_the_spot_by_section_and_bars_in_the_lowest_section() {
        let h = rough_card();
        let stats = h.p.run_stats();
        let low = stats
            .sections
            .iter()
            .min_by(|a, b| a.tally.acc().total_cmp(&b.tally.acc()))
            .expect("sections");
        let cost = stats.cost.clone().expect("a costliest part");
        let button = h.p.run_advice().0;
        let spot = cost.split(" cost you the most").next().unwrap_or_default();
        assert!(
            spot.starts_with(&format!("{}, bar", low.name)),
            "{spot} / lowest {}",
            low.name
        );
        assert!(button.starts_with(&format!("Loop {spot}")), "{button} / {spot}");
        // and Home's "last review" names it the same way
        let saved = super::super::history::load(&h.p.reviews_path, &h.p.history_key());
        let worst = &saved[0].gist.as_ref().expect("a gist").worst;
        assert!(worst.starts_with(spot), "{worst} / {spot}");
    }

    #[test]
    fn enter_presses_the_cards_gold_button() {
        let mut h = rough_card();
        h.key(Key::Enter);
        assert!(h.range().is_some() && h.counting(), "{}", h.toast());
    }

    #[test]
    fn the_card_and_the_review_open_the_same_loop() {
        let mut card = rough_card();
        card.act("sum_worst");
        card.settle();
        let mut page = rough_card();
        page.key(Key::E);
        page.key(Key::Enter);
        page.settle();
        assert_eq!(card.range(), page.range());
        assert_eq!(card.speed(), page.speed());
        assert!(page.speed() < 1.0 && page.p.ladder_runs(), "{}", page.speed());
        // the whole song again is at the speed it had
        page.key(Key::E);
        page.act("review:whole");
        page.settle();
        assert_eq!(page.speed(), 1.0);
    }

    #[test]
    fn the_cards_button_climbs_this_loop_only_and_leaves_auto_off() {
        let mut h = H::new();
        h.p.practice.ladder_on = false;
        h.st.config.set(super::super::dd::AUTO, false);
        h.settle();
        // (a rough run: half the verse and the chorus missed)
        h.played_to(100.0, (20.0, 44.0));
        let d = h.p.transport.duration();
        h.p.transport.seek(d);
        h.p.transport.pause();
        h.p.countdown_until = None;
        h.tick(0.1);
        h.act("sum_worst");
        assert!(
            h.toast().starts_with("80% now") || h.toast().starts_with("70% now"),
            "{}",
            h.toast()
        );
        let (a, b) = h.range().expect("a loop");
        assert!(h.counting(), "the button starts the music");
        h.settle();
        assert!(h.playing());
        let speed = h.speed();
        assert!(speed < 1.0, "{speed}");
        assert!(!h.p.practice.ladder_on && !super::super::dd::auto_on(&h.st.config));
        for _ in 0..2 {
            h.played_to(b, (0.0, 0.0));
            let passes = h.p.loop_passes;
            for _ in 0..600 {
                h.tick(0.1);
                if h.p.loop_passes > passes {
                    break;
                }
            }
        }
        h.settle();
        assert!(
            (h.speed() - speed - 0.05).abs() < 1e-9,
            "{} from {speed}",
            h.speed()
        );
        // another loop: the climb is over
        h.select(0.0, 4.0);
        h.tick(0.1);
        assert!(!h.p.ladder_runs(), "({a}, {b})");
    }
    /// A loop's next pass played through, `miss` of it missed.
    fn pass(h: &mut H, miss: (f64, f64)) {
        let (_, b) = h.range().expect("a loop");
        h.played_to(b, miss);
        let passes = h.p.loop_passes;
        for _ in 0..900 {
            h.tick(0.1);
            if h.p.loop_passes > passes {
                return;
            }
        }
        panic!("the loop didn't go round");
    }

    /// P61.R3 M4: a plain loop's last pass stays on the Live page until the next one ends.
    #[test]
    fn a_plain_loops_last_pass_stays_on_the_live_page() {
        let mut h = H::new();
        h.settle();
        h.select(20.0, 30.0);
        h.settle();
        if !h.playing() {
            h.key(Key::Space);
            h.settle();
        }
        assert!(h.playing() && !h.p.continuous);
        assert_eq!(h.p.loop_result_line(), None);
        pass(&mut h, (0.0, 0.0));
        assert_eq!(h.p.loop_result_line(), Some(("Last loop pass", 1.0)));
        h.tick(4.0); // (the message is long gone)
        assert_eq!(h.p.loop_result_line(), Some(("Last loop pass", 1.0)));
        pass(&mut h, (20.0, 25.0));
        let next = h.p.loop_result_line().expect("still said").1;
        assert!(next < 0.9, "the next pass's: {next}");
        h.act("clear_loop");
        assert_eq!(h.p.loop_result_line(), None);
    }

    /// P61.R3 M5: a right note fretted in the song is called right, not "tune down"; paused, the card tunes as before.
    #[test]
    fn the_tuner_card_in_a_song_goes_by_the_notes_due() {
        let mut h = H::new();
        h.settle();
        let t = h.p.scorer.groups[0].t;
        let midi = h.p.scorer.groups[0].midis[0] as f64 + 0.1;
        h.p.transport.seek(t);
        assert!(h.playing());
        let c = h.p.tuner_in_song(midi).expect("playing");
        assert!(c.right && !c.words.contains("tune"), "{c:?}");
        h.p.transport.pause();
        assert_eq!(h.p.tuner_in_song(midi), None);
    }
}
