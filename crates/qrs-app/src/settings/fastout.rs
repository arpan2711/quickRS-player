//! The REDUCE DELAY card (P41.4; the card is P35.4's, its highlight the owner's mockup C of 2026-10-29): Settings >
//! Timing. It was also first on the song's Controls > Practise tab (D174) until P54.5 (D208): one home now.
//!
//!     REDUCE DELAY                              [in 10.6 ms + out 10.6 ms  ·  WASAPI exclusive]
//!     ( Turbo                            (o ) )    Buffer
//!     ( shorter delay; other apps go silent   )    smaller is quicker; raise it if you hear crackles
//!                                                   [Auto | 64 | 128 | 256 | 512]
//!
//! The Turbo switch (Low-latency output until D1117: one name everywhere) sits on a quiet sunken plate (P54.13, D422;
//! it was a glowing emerald / orange plate). Too narrow for two columns (a small window), the buffer goes under the plate and the
//! latency chip under the heading if it doesn't fit beside it; nothing is cut short. Switching reopens the output
//! (WASAPI exclusive or shared; ASIO is exclusive anyway, so the chip reads ASIO and the switch only matters for a
//! WASAPI output); the engine keeps the song, its position and whether it's playing across the reopen
//! (`engine_null::reopening_keeps_the_song_and_position`), so a song plays on after a moment's gap.

use eframe::egui;
use egui::{Align2, Color32, Rect, Ui, pos2, vec2};
use qrs_audio::backend::StreamInfo;
use qrs_audio::devices::AudioPrefs;
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::tip::TipExt;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, Segmented, interact, switch_size};

use super::{centre_x, centre_y, line_h, snap};
use crate::state::{AppState, AudioMode};

/// The buffer's choices (frames; None: the driver's own).
pub const BUFFERS: [(&str, Option<u32>); 5] = [
    ("Auto", None),
    ("64", Some(64)),
    ("128", Some(128)),
    ("256", Some(256)),
    ("512", Some(512)),
];

/// The switch's words (the same in both places).
pub const LABEL: &str = "Turbo";
pub const HINT: &str = "shorter delay; other apps go silent";
/// The stamp's word (P54.23, D372).
pub const BADGE: &str = "TURBO";
pub const HEADING: &str = "REDUCE DELAY";
const BUFFER_HINT: &str = "smaller is quicker; raise it if you hear crackles";

/// A buffer choice's tip: "128 samples, about 2.7 ms at 48 kHz" (`rate` 0: the samples alone).
pub fn buffer_tip(size: Option<u32>, rate: u32) -> String {
    let Some(n) = size else {
        return "The device's own size".into();
    };
    if rate == 0 {
        return format!("{n} samples");
    }
    let (ms, k) = (n as f64 * 1000.0 / rate as f64, rate as f64 / 1000.0);
    let k = if k.fract() == 0.0 {
        format!("{k:.0}")
    } else {
        format!("{k:.1}")
    };
    format!("{n} samples, about {ms:.1} ms at {k} kHz")
}

/// What the card shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// The Turbo switch is shown (Windows: WASAPI's exclusive mode; macOS and Linux have no such mode,
    /// their output already skips a mixer of quickRS's, so the card shows the buffer alone).
    pub switch: bool,
    pub on: bool,
    pub buffer: Option<u32>,
    pub latency: String,
    /// The output's sample rate (Hz), for each size's length in ms (0: not known).
    pub rate: u32,
}

impl Shown {
    pub fn of(st: &AppState) -> Shown {
        let prefs = st.audio.as_ref().map(|a| a.prefs()).unwrap_or_default();
        Shown {
            switch: cfg!(windows),
            on: prefs.exclusive,
            buffer: prefs.buffer,
            latency: latency_text(st),
            rate: st
                .audio
                .as_ref()
                .and_then(|a| a.engine.status().output)
                .map_or(0, |o| o.rate),
        }
    }
}

/// What a click on the card asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Toggle,
    Buffer(Option<u32>),
}

impl Act {
    /// As an action string: Settings' own ("exclusive", "buffer:128", "buffer:auto"); the player prefixes "fastout:".
    pub fn action(self) -> String {
        match self {
            Act::Toggle => "exclusive".into(),
            Act::Buffer(None) => "buffer:auto".into(),
            Act::Buffer(Some(n)) => format!("buffer:{n}"),
        }
    }

    pub fn parse(s: &str) -> Option<Act> {
        match s.split_once(':') {
            None if s == "exclusive" => Some(Act::Toggle),
            Some(("buffer", "auto")) => Some(Act::Buffer(None)),
            Some(("buffer", n)) => n.parse().ok().map(|n| Act::Buffer(Some(n))),
            _ => None,
        }
    }
}

/// The preferences after `act`, and what to say about it.
pub fn set(prefs: &mut AudioPrefs, act: Act) -> String {
    match act {
        Act::Toggle => {
            prefs.exclusive = !prefs.exclusive;
            if prefs.exclusive {
                "Turbo on: a shorter delay, and other apps are silent".into()
            } else {
                "Turbo off: other apps have their sound back".into()
            }
        }
        Act::Buffer(b) => {
            prefs.buffer = b;
            match b {
                None => "Buffer: Auto (the device's own)".into(),
                Some(n) => format!("Buffer: {n} frames"),
            }
        }
    }
}

/// Does `act` (from either place): the device manager re-plans and reopens the output, config.json "audio" keeps
/// it. Ok: what to say; Err: why nothing changed.
pub fn apply(st: &mut AppState, act: Act) -> Result<String, String> {
    if st.audio_mode == AudioMode::Silent {
        return Err("Silent mode: quickRS isn't using any sound device".into());
    }
    let Some(audio) = &st.audio else {
        return Err("The audio engine isn't running".into());
    };
    let mut prefs = audio.prefs();
    let say = set(&mut prefs, act);
    audio.set_prefs(prefs.clone());
    st.config
        .set("audio", serde_json::to_value(&prefs).unwrap_or_default());
    st.save_config();
    Ok(say)
}

/// The in / out latency the engine reports, for the chip ("in 10.6 ms + out 10.6 ms · ASIO").
pub fn latency_text(st: &AppState) -> String {
    let Some(audio) = &st.audio else {
        return "no audio engine".into();
    };
    let status = audio.engine.status();
    let ms = |i: &StreamInfo| (i.block as f64 / i.rate.max(1) as f64 + i.latency) * 1000.0;
    match (&status.input, &status.output) {
        _ if st.audio_mode == AudioMode::Silent => "silent".to_string(),
        (Some(i), Some(o)) if status.duplex => {
            format!("in {:.1} ms + out {:.1} ms  \u{b7}  {}", ms(i), ms(o), o.mode)
        }
        (Some(i), Some(o)) => format!(
            "in {:.1} ms + out {:.1} ms  \u{b7}  {}",
            ms(i),
            ms(o),
            if i.mode == o.mode {
                o.mode.clone()
            } else {
                format!("{} / {}", i.mode, o.mode)
            }
        ),
        (None, Some(o)) => format!("out {:.1} ms  \u{b7}  {}", ms(o), o.mode),
        (Some(i), None) => format!("in {:.1} ms  \u{b7}  {}", ms(i), i.mode),
        (None, None) => "no devices".into(),
    }
}

// -- turbo: the guitar setup's offer and the EXTRAS row (P54.23, D371-D372) -------------------------------------

/// config.json: the guitar setup's turbo offer answered ("yes": tried it; "no": No thanks, never asked again).
pub const OFFER_KEY: &str = "turbo_offer";

/// What turbo trades, in plain words (the offer, the EXTRAS row's page).
pub const TRADE: &str = "Other apps go silent while it's on and quickRS is open, and on some computers it can crackle \
                         (turn it off, or raise the Buffer).";

/// One side of the sound's trip (the guitar coming in, the sound going out): its delay now, and whether it goes
/// through Windows' sound mixer (WASAPI shared), which is what turbo takes out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Side {
    pub ms: f64,
    pub shared: bool,
}

/// About what a side takes with the device to itself: two of a usual device's shortest periods (3 ms each). An
/// estimate for the offer only; once it's on, the engine's own figures are shown.
pub const TURBO_SIDE_MS: f64 = 6.0;

/// Less saved than this isn't worth what turbo costs: no offer.
pub const MIN_SAVING_MS: f64 = 4.0;

/// (the delay now, about what it would be with turbo), in ms.
pub fn estimate(sides: &[Side]) -> (f64, f64) {
    let now = sides.iter().map(|s| s.ms).sum();
    let turbo = sides
        .iter()
        .map(|s| if s.shared { s.ms.min(TURBO_SIDE_MS) } else { s.ms })
        .sum();
    (now, turbo)
}

/// What the guitar setup's summary offers about turbo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Offer {
    /// Nothing (not Windows, ASIO or nothing through the mixer, too little to gain, or No thanks said).
    Hidden,
    /// "Your delay is N ms. Turbo can bring it to about M ms …" with Try it / No thanks.
    Ask { now_ms: f64, turbo_ms: f64 },
    /// Tried here and running: the delay as it is now, with Turn it off.
    On { now_ms: f64 },
    /// Tried here, but the device wouldn't let go: quickRS stayed on the shared output.
    Refused,
}

/// The offer for: this computer (`windows`), turbo switched on (`on`), the sound's two sides now, and the answer
/// recorded (`answered`, `OFFER_KEY`).
pub fn offer(windows: bool, on: bool, sides: &[Side], answered: Option<bool>) -> Offer {
    if !windows || sides.is_empty() {
        return Offer::Hidden;
    }
    let (now, turbo) = estimate(sides);
    match (on, answered) {
        // (turned on here: what it is now, or that the device refused)
        (true, Some(true)) if sides.iter().any(|s| s.shared) => Offer::Refused,
        (true, Some(true)) => Offer::On { now_ms: now },
        // (on from before, or set in Settings: nothing to offer)
        (true, _) => Offer::Hidden,
        (false, Some(false)) => Offer::Hidden,
        (false, _) if now - turbo < MIN_SAVING_MS => Offer::Hidden,
        (false, _) => Offer::Ask {
            now_ms: now,
            turbo_ms: turbo,
        },
    }
}

/// The offer's words: its line, what it trades, and its buttons (label, action after "setup:", primary). None:
/// nothing shown.
pub fn offer_words(o: Offer) -> Option<(String, &'static str, Vec<(&'static str, &'static str, bool)>)> {
    match o {
        Offer::Hidden => None,
        Offer::Ask { now_ms, turbo_ms } => Some((
            format!(
                "Your sound comes back about {now_ms:.0} ms after you play. Turbo can bring it to about \
                 {turbo_ms:.0} ms."
            ),
            TRADE,
            vec![("Try it", "turbo_yes", false), ("No thanks", "turbo_no", false)],
        )),
        Offer::On { now_ms } => Some((
            format!("Turbo is on: your sound comes back about {now_ms:.0} ms after you play."),
            "Other apps are silent while quickRS is open. Crackles? Turn it off here or in Settings › Timing.",
            vec![("Turn it off", "turbo_off", false)],
        )),
        Offer::Refused => Some((
            "Your sound device wouldn't give itself to quickRS, so it stays as it was.".into(),
            "Nothing else changed. Settings › Timing has the switch if you want to try again later.",
            vec![("Put it back", "turbo_off", false)],
        )),
    }
}

/// The answer recorded (None: never asked, or asked and not answered).
pub fn answered(cfg: &qrs_library::Config) -> Option<bool> {
    match cfg.get(OFFER_KEY).and_then(|v| v.as_str()) {
        Some("yes") => Some(true),
        Some("no") => Some(false),
        _ => None,
    }
}

/// The engine's two sides now (none without an engine or in silent mode).
pub fn sides(st: &AppState) -> Vec<Side> {
    let Some(audio) = &st.audio else {
        return Vec::new();
    };
    if st.audio_mode == AudioMode::Silent {
        return Vec::new();
    }
    let status = audio.engine.status();
    let side = |i: &StreamInfo| Side {
        ms: (i.block as f64 / i.rate.max(1) as f64 + i.latency) * 1000.0,
        shared: i.mode == "WASAPI shared",
    };
    status
        .input
        .iter()
        .chain(status.output.iter())
        .map(side)
        .collect()
}

/// Screenshots' made-up sides: a USB interface and speakers through Windows' mixer.
pub const STAGED_SIDES: [Side; 2] = [
    Side {
        ms: 10.7,
        shared: true,
    },
    Side {
        ms: 21.3,
        shared: true,
    },
];

/// Turbo on or off (not a toggle: the offer's Try it and Turn it off), as `apply` does it.
pub fn apply_on(st: &mut AppState, on: bool) -> Result<String, String> {
    let now = st.audio.as_ref().map(|a| a.prefs().exclusive);
    match now {
        Some(n) if n == on => Ok(String::new()),
        _ => apply(st, Act::Toggle),
    }
}

/// The output now, for the song's Output card (D1102): its name ("Speakers"), and whether turbo is really running: the
/// stream's own mode, not the switch (a device can refuse, and the output is then Windows' shared one). Only Windows has
/// the mode, so the stamp is never lit elsewhere. None with no output (Silent, no device).
pub fn output_now(st: &AppState) -> Option<(String, bool)> {
    if st.audio_mode == AudioMode::Silent {
        return None;
    }
    st.audio
        .as_ref()?
        .engine
        .status()
        .output
        .as_ref()
        .map(output_words)
}

fn output_words(o: &StreamInfo) -> (String, bool) {
    let name = o.device_name.split('(').next().unwrap_or("").trim();
    let name = if name.is_empty() {
        o.device_name.trim()
    } else {
        name
    };
    (name.to_string(), o.mode == "WASAPI exclusive")
}

/// The lit TURBO stamp's height (points at 100%).
const STAMP_H: f32 = 19.0;

/// How wide the lit TURBO stamp is.
pub fn stamp_w(ctx: &egui::Context) -> f32 {
    snap(text::width(ctx, BADGE, stamp_style(true)) + px(8.0 + 7.0 + 5.0 + 9.0))
}

fn stamp_style(lit: bool) -> Style {
    let ink = if lit {
        qrs_ui::glass::primary_ink()
    } else {
        t().accent_ink
    };
    let mut st = Style::new(10.5, 800, ink);
    st.track = 0.05;
    st
}

/// The lit TURBO stamp (D1102, the owner's pick of three mock-ups): the main keys' amber glass with a bolt, its right
/// edge's middle at `at`. Drawn only while turbo is running. Returns its rect.
pub fn turbo_stamp(p: &egui::Painter, at: egui::Pos2) -> Rect {
    stamp(p, at, true)
}

/// The stamp lit (`turbo_stamp`), or not: its outline and its bolt alone, as the setup names the extra (D1117).
pub fn stamp(p: &egui::Painter, at: egui::Pos2, lit: bool) -> Rect {
    let size = vec2(stamp_w(p.ctx()), snap(px(STAMP_H)));
    let r = Rect::from_min_size(pos2(snap(at.x - size.x), snap(at.y - size.y / 2.0)), size);
    if lit {
        qrs_ui::glass::primary(p, r, qrs_ui::glass::State::of(false, false));
    } else {
        p.rect_filled(r, px(6.0), t().accent.gamma_multiply(0.10));
        p.rect_stroke(
            r,
            px(6.0),
            egui::Stroke::new(qrs_ui::units::px_line(1.0), t().accent.gamma_multiply(0.62)),
            egui::StrokeKind::Inside,
        );
    }
    let st = stamp_style(lit);
    // the bolt, in a 7 x 10 box: two convex halves meeting along its waist
    let o = pos2(r.min.x + px(8.0), r.center().y - px(5.0));
    let q = |x: f32, y: f32| o + vec2(px(x), px(y));
    for half in [
        vec![q(4.4, 0.0), q(0.3, 5.6), q(2.8, 5.6), q(3.9, 4.2)],
        vec![q(3.9, 4.2), q(2.8, 5.6), q(2.3, 10.0), q(6.7, 4.2)],
    ] {
        p.add(egui::Shape::convex_polygon(half, st.color, egui::Stroke::NONE));
    }
    text::draw(
        p,
        BADGE,
        pos2(o.x + px(7.0 + 5.0), r.center().y),
        Align2::LEFT_CENTER,
        st,
        None,
    );
    r
}

/// A small outlined TURBO pill (the EXTRAS row, the guitar setup's offer), `h` tall at `at`, in the Timing card's
/// tag style: a grey outline and grey ink (P54.39a, D569: one name and one look for low latency everywhere; the first
/// run's was orange, round 3 M4). Returns its rect.
pub fn turbo_pill(p: &egui::Painter, at: egui::Pos2, align: Align2, h: f32) -> Rect {
    let ctx = p.ctx().clone();
    let col = t().caption;
    let mut st = Style::new(h * 0.62, 800, col);
    st.track = 0.06;
    let tw = text::width(&ctx, BADGE, st);
    let size = vec2(tw + px(h * 0.9), px(h));
    let min = egui::pos2(
        match align.x() {
            egui::Align::Min => at.x,
            egui::Align::Center => at.x - size.x / 2.0,
            egui::Align::Max => at.x - size.x,
        },
        match align.y() {
            egui::Align::Min => at.y,
            egui::Align::Center => at.y - size.y / 2.0,
            egui::Align::Max => at.y - size.y,
        },
    );
    let r = Rect::from_min_size(min, size);
    p.rect_stroke(
        r,
        px(h / 2.0),
        egui::Stroke::new(px(1.0).max(1.0), t().line),
        egui::StrokeKind::Inside,
    );
    text::draw(p, BADGE, r.center(), Align2::CENTER_CENTER, st, None);
    r
}

/// Where everything goes (worked out once, for drawing and for the tests).
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub card: Rect,
    pub heading: egui::Pos2,
    pub chip: Rect,
    pub plate: Rect,
    /// The switch row on the plate (its label, its hint lines, the switch at its right).
    pub row: Rect,
    pub switch: Rect,
    pub hint_lines: Vec<String>,
    /// "Buffer" (its top left), its hint (top left, width), the choices.
    pub buffer_title: egui::Pos2,
    pub buffer_hint: (egui::Pos2, f32),
    pub seg: Rect,
    /// Buffer beside the plate (a wide page) or under it (a narrow one).
    pub columns: bool,
}

/// The row's height on the plate (Settings' `switch_row` "lg" with a hint).
fn h_switch() -> f32 {
    let sh = switch_size("lg").y;
    px(sh + 8.0).max(px(40.0))
}

pub fn layout(ctx: &egui::Context, x0: f32, y0: f32, w: f32, shown: &Shown) -> Layout {
    let (pad, gap) = (px(22.0), px(28.0));
    let hs = h_switch();
    let (x, wd) = (x0 + pad, w - 2.0 * pad);
    let colw2 = snap((wd - gap) / 2.0);
    // two columns while each has room for the plate's words (Settings at any usual size)
    let columns = colw2 >= px(300.0);
    let heading = pos2(x, y0 + pad);
    let hst_caps = Style::caps(12.0, t().caption);
    // (as Settings' `heading`: 12 under the caps line, then 8)
    let mut yy = heading.y + text::line_height(ctx, hst_caps) + px(12.0) + px(8.0);
    let tw = text::width(ctx, &shown.latency, Style::chip(t().text_2)) + px(20.0);
    let head_w = text::width(ctx, HEADING, hst_caps);
    let chip = if columns {
        let lw = tw.min(snap(w / 2.0));
        Rect::from_min_size(pos2(x0 + w - pad - lw, y0 + pad - px(6.0)), vec2(lw, px(28.0)))
    } else if x + head_w + px(16.0) + tw <= x + wd {
        Rect::from_min_size(pos2(x + wd - tw, y0 + pad - px(6.0)), vec2(tw, px(28.0)))
    } else {
        // its own line under the heading, as wide as it needs
        let r = Rect::from_min_size(pos2(x, yy - px(4.0)), vec2(tw.min(wd), px(28.0)));
        yy = r.max.y + px(10.0);
        r
    };
    let colw = if columns { colw2 } else { wd };
    // the plate: the switch row (label, hint, the switch at the right)
    let lx = x + px(12.0);
    let lwd = colw - px(24.0);
    let sw = switch_size("lg");
    let hint_max = lwd - px(sw.x) - px(20.0);
    let hst = Style::new(12.0, 500, Color32::WHITE);
    let hint_lines = if text::width(ctx, HINT, hst) <= hint_max {
        vec![HINT.to_string()]
    } else {
        text::wrap(ctx, HINT, hst, hint_max)
    };
    let extra = (hint_lines.len().max(1) - 1) as f32 * line_h(ctx, 12.0);
    let plate = if shown.switch {
        Rect::from_min_size(pos2(x, yy), vec2(colw, hs + px(14.0) + extra))
    } else {
        Rect::from_min_size(pos2(x, yy - px(14.0)), vec2(colw, 0.0)) // (the buffer goes where it was)
    };
    let columns = columns && shown.switch;
    let ly = yy + px(7.0);
    let row = Rect::from_min_size(pos2(lx, ly), vec2(lwd, hs + extra));
    let swr = Rect::from_min_size(
        pos2(row.max.x - px(sw.x), centre_y(row) - snap(px(sw.y) / 2.0)),
        vec2(px(sw.x), px(sw.y)),
    );
    // the buffer: beside the plate, or under it with the choices beside its name
    let seg_h = px(40.0);
    let (buffer_title, buffer_hint, seg, bottom) = if columns {
        let bx = x + colw + gap;
        let t_h = line_h(ctx, 15.0);
        let hint_y = yy + t_h + px(4.0);
        let seg = Rect::from_min_size(pos2(bx, hint_y + line_h(ctx, 12.0) + px(12.0)), vec2(colw, seg_h));
        let right_h = t_h + px(4.0) + line_h(ctx, 12.0) + px(12.0) + seg_h;
        let bottom = yy + (hs + px(14.0) + extra).max(right_h) + pad;
        (pos2(bx, yy), (pos2(bx, hint_y), colw), seg, bottom)
    } else {
        let by = plate.max.y + px(14.0);
        let tw_b = text::width(ctx, "Buffer", Style::new(15.0, 700, Color32::WHITE));
        let seg_h = px(34.0);
        // (as wide as it needs on a wide page: the buffer alone, no switch beside it)
        let seg_w = (wd - tw_b - px(16.0)).min(px(440.0));
        let seg = Rect::from_min_size(pos2(x + tw_b + px(16.0), by), vec2(seg_w, seg_h));
        let title = pos2(x, by + snap(seg_h / 2.0) - snap(line_h(ctx, 15.0) / 2.0));
        let hint_y = seg.max.y + px(6.0);
        let bottom = hint_y + line_h(ctx, 12.0) * text::wrap(ctx, BUFFER_HINT, hst, wd).len() as f32 + pad;
        (title, (pos2(x, hint_y), wd), seg, bottom)
    };
    let card = Rect::from_min_max(pos2(x0, y0), pos2(x0 + w, bottom.max(plate.max.y + pad)));
    Layout {
        card,
        heading,
        chip,
        plate,
        row,
        switch: swr,
        hint_lines,
        buffer_title,
        buffer_hint,
        seg,
        columns,
    }
}

/// Draws the card with its top left at (`x`, `y`), `w` wide. `salt` keeps its ids apart. Returns the card's rect and
/// what was clicked.
pub fn draw(ui: &Ui, x: f32, y: f32, w: f32, shown: &Shown, salt: &'static str) -> (Rect, Option<Act>) {
    let th = t();
    let p = ui.painter().clone();
    let ctx = ui.ctx().clone();
    let l = layout(&ctx, x, y, w, shown);
    let mut act = None;
    paint::card(&p, l.card, 24.0, false);
    text::caps(&p, HEADING, l.heading, 12.0, th.caption, Align2::LEFT_TOP, None);
    // the latency chip
    paint::display(&p, l.chip, Some(9.0), 3.0);
    text::draw(
        &p,
        &shown.latency,
        pos2(centre_x(l.chip), centre_y(l.chip)),
        Align2::CENTER_CENTER,
        Style::chip(t().text_2),
        Some(l.chip.width() - px(6.0)),
    );
    // Turbo on a quiet plate like the rest of the page (P54.13, D422: the glowing green plate shouted over the page's
    // own main key)
    if shown.switch {
        draw_switch_plate(ui, &l, shown, salt, &mut act);
    }
    draw_buffer(ui, &l, shown, salt, &mut act);
    (l.card, act)
}

/// The Turbo switch on its plate (Windows).
fn draw_switch_plate(ui: &Ui, l: &Layout, shown: &Shown, salt: &'static str, act: &mut Option<Act>) {
    let th = t();
    let p = ui.painter().clone();
    let ctx = ui.ctx().clone();
    paint::inset(&p, l.plate, Some(14.0), 2.0, paint::Fill::Base);
    widgets::draw_switch(&p, l.switch, egui::Id::new((salt, "fastout-sw")), shown.on);
    let row = l.row;
    let top_cy = row.min.y + snap(h_switch() / 2.0);
    let lst = Style::new(15.0, 700, th.text);
    // (room up to the switch: the label is never cut short, Settings had 70 spare)
    let label_max = row.width() - l.switch.width() - px(12.0);
    text::draw(
        &p,
        LABEL,
        pos2(row.min.x, top_cy - px(9.0)),
        Align2::LEFT_CENTER,
        lst,
        Some(label_max),
    );
    let hint_max = row.width() - l.switch.width() - px(20.0);
    for (i, line) in l.hint_lines.iter().enumerate() {
        text::draw(
            &p,
            line,
            pos2(row.min.x, top_cy + px(11.0) + i as f32 * line_h(&ctx, 12.0)),
            Align2::LEFT_CENTER,
            Style::new(12.0, 500, th.caption),
            Some(hint_max),
        );
    }
    if shown.on {
        paint::dot(
            &p,
            pos2(l.plate.max.x - px(8.0), l.plate.min.y + px(8.0)),
            3.5,
            th.accent,
        );
    }
    let resp = interact(ui, row, (salt, "fastout-hit"), egui::Sense::click());
    if resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        *act = Some(Act::Toggle);
    }
}

/// The buffer: smaller is quicker, bigger rides out a busy computer.
fn draw_buffer(ui: &Ui, l: &Layout, shown: &Shown, salt: &'static str, act: &mut Option<Act>) {
    let th = t();
    let p = ui.painter().clone();
    let ctx = ui.ctx().clone();
    let tr = text::draw(
        &p,
        "Buffer",
        l.buffer_title,
        Align2::LEFT_TOP,
        Style::new(15.0, 700, th.text),
        None,
    );
    if shown.buffer.is_some() {
        paint::dot(&p, pos2(tr.max.x + px(10.0), centre_y(tr)), 3.5, th.accent);
    }
    let (hp, hw) = l.buffer_hint;
    let hst = Style::new(12.0, 500, th.caption);
    let mut hy = hp.y;
    for line in text::wrap(&ctx, BUFFER_HINT, hst, hw) {
        text::draw(&p, &line, pos2(hp.x, hy), Align2::LEFT_TOP, hst, Some(hw));
        hy += line_h(&ctx, 12.0);
    }
    let labels: Vec<&str> = BUFFERS.iter().map(|b| b.0).collect();
    let sel = BUFFERS.iter().position(|b| b.1 == shown.buffer);
    let mut so = Segmented::new(&labels, sel);
    so.size = 13.0;
    so.pad = 4.0;
    so.r = 14.0;
    so.inner_r = 10.0;
    let (rects, clicked) = widgets::segmented(ui, l.seg, (salt, "fastout-buffer"), &so);
    for (i, (r, b)) in rects.iter().zip(BUFFERS).enumerate() {
        ui.interact(*r, ui.id().with((salt, "fastout-tip", i)), egui::Sense::hover())
            .tip(qrs_ui::tip::Tip::new(buffer_tip(b.1, shown.rate)));
    }
    if let Some(i) = clicked
        && Some(i) != sel
    {
        *act = Some(Act::Buffer(BUFFERS[i].1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, Pos2, RawInput, Shape};

    /// D1102: the Output card's stamp goes by the stream that opened, not the switch.
    #[test]
    fn the_stamp_is_lit_only_while_the_output_is_exclusive() {
        let o = |name: &str, mode: &str| StreamInfo {
            device: qrs_audio::backend::DeviceId {
                backend: qrs_audio::backend::Backend::Null,
                id: String::new(),
            },
            device_name: name.into(),
            rate: 48000,
            channels: 2,
            block: 128,
            max_block: 128,
            latency: 0.0,
            mode: mode.into(),
        };
        let on = ("Speakers".to_string(), true);
        assert_eq!(
            output_words(&o("Speakers (Realtek(R) Audio)", "WASAPI exclusive")),
            on
        );
        for mode in ["WASAPI shared", "ASIO", "System", "None"] {
            assert!(!output_words(&o("Speakers", mode)).1, "{mode}");
        }
        assert_eq!(output_words(&o("(odd)", "System")).0, "(odd)");
    }

    /// P54.23 (D371): the guitar setup offers turbo only where it helps, says what it would save, and never asks
    /// again after No thanks.
    #[test]
    fn turbo_is_offered_where_it_helps_and_only_until_answered() {
        let shared = |ms| Side { ms, shared: true };
        let asio = |ms| Side { ms, shared: false };
        // a USB interface and speakers through Windows' mixer: 32 ms now, about 12 with turbo
        let s = [shared(10.7), shared(21.3)];
        let (now, turbo) = estimate(&s);
        assert!((now - 32.0).abs() < 1e-9 && (turbo - 12.0).abs() < 1e-9);
        assert_eq!(
            offer(true, false, &s, None),
            Offer::Ask {
                now_ms: now,
                turbo_ms: turbo
            }
        );
        // not on a Mac, not with no engine, not through ASIO, not when little is saved, not after No thanks
        assert_eq!(offer(false, false, &s, None), Offer::Hidden);
        assert_eq!(offer(true, false, &[], None), Offer::Hidden);
        assert_eq!(offer(true, false, &[asio(5.3), asio(5.3)], None), Offer::Hidden);
        assert_eq!(
            offer(true, false, &[shared(7.0), shared(7.0)], None),
            Offer::Hidden
        );
        assert_eq!(offer(true, false, &s, Some(false)), Offer::Hidden);
        // tried here: what it is now (the engine's own figures), or the device refused; on from before: nothing
        let excl = [asio(5.8), asio(5.8)];
        assert_eq!(offer(true, true, &excl, Some(true)), Offer::On { now_ms: 11.6 });
        assert_eq!(offer(true, true, &s, Some(true)), Offer::Refused);
        assert_eq!(offer(true, true, &excl, None), Offer::Hidden);
        // turned off again after trying: offered again, as it was
        assert!(matches!(offer(true, false, &s, Some(true)), Offer::Ask { .. }));
        // one side through ASIO: only the shared side counts
        let (n2, t2) = estimate(&[asio(5.0), shared(20.0)]);
        assert!((n2 - 25.0).abs() < 1e-9 && (t2 - 11.0).abs() < 1e-9);
        // the screenshots' figures make an offer
        assert!(matches!(
            offer(true, false, &STAGED_SIDES, None),
            Offer::Ask { .. }
        ));
    }

    #[test]
    fn the_offer_says_what_it_saves_and_what_it_costs() {
        let (line, trade, buttons) = offer_words(Offer::Ask {
            now_ms: 32.0,
            turbo_ms: 12.0,
        })
        .unwrap();
        assert!(line.contains("32 ms") && line.contains("about 12 ms") && line.contains("Turbo"));
        assert!(trade.contains("ther apps go silent") && trade.contains("crackle"));
        let acts: Vec<&str> = buttons.iter().map(|b| b.1).collect();
        assert_eq!(acts, ["turbo_yes", "turbo_no"]);
        assert!(buttons.iter().all(|b| !b.2), "no amber key: it's optional");
        let (on, _, b) = offer_words(Offer::On { now_ms: 11.6 }).unwrap();
        assert!(on.contains("12 ms") && b[0].1 == "turbo_off");
        assert_eq!(offer_words(Offer::Refused).unwrap().2[0].1, "turbo_off");
        assert!(offer_words(Offer::Hidden).is_none());
        let mut c = qrs_library::Config::default();
        assert_eq!(answered(&c), None);
        c.set(OFFER_KEY, "no");
        assert_eq!(answered(&c), Some(false));
        c.set(OFFER_KEY, "yes");
        assert_eq!(answered(&c), Some(true));
        assert_eq!(BADGE, "TURBO");
    }

    #[test]
    fn a_buffer_size_s_tip_says_its_length_at_the_device_s_rate() {
        assert_eq!(
            buffer_tip(Some(128), 48000),
            "128 samples, about 2.7 ms at 48 kHz"
        );
        assert_eq!(
            buffer_tip(Some(256), 44100),
            "256 samples, about 5.8 ms at 44.1 kHz"
        );
        assert_eq!(buffer_tip(Some(64), 0), "64 samples");
        assert_eq!(buffer_tip(None, 48000), "The device's own size");
    }

    fn shown(on: bool) -> Shown {
        Shown {
            switch: true,
            on,
            buffer: Some(128),
            latency: "in 10.6 ms + out 10.6 ms  \u{b7}  WASAPI exclusive".into(),
            rate: 48000,
        }
    }

    fn texts(shape: &Shape, out: &mut Vec<String>) {
        match shape {
            Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
            Shape::Text(t) if !t.galley.job.text.trim().is_empty() => out.push(t.galley.job.text.clone()),
            _ => {}
        }
    }

    fn fills(shape: &Shape, out: &mut Vec<Color32>) {
        match shape {
            Shape::Vec(v) => v.iter().for_each(|s| fills(s, out)),
            Shape::Rect(r) => out.push(r.fill),
            _ => {}
        }
    }

    type Drawn = (Layout, Vec<String>, Vec<Color32>, Option<Act>);

    /// The card drawn headless at (40, 30), frame after frame.
    struct Card {
        ctx: egui::Context,
        time: f64,
    }

    impl Card {
        fn new() -> Card {
            let ctx = egui::Context::default();
            text::install(&ctx);
            Card { ctx, time: 0.0 }
        }

        /// One frame: the layout, the texts and fills drawn, what was clicked.
        fn frame(&mut self, w: f32, s: &Shown, events: Vec<Event>) -> Drawn {
            self.time += 1.0 / 60.0;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 1000.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut act = None;
            let mut out = self.ctx.run_ui(input, |ui| {
                act = draw(ui, 40.0, 30.0, w, s, "test").1;
            });
            out.textures_delta.clear();
            let (mut ts, mut fs) = (Vec::new(), Vec::new());
            for cs in &out.shapes {
                texts(&cs.shape, &mut ts);
                fills(&cs.shape, &mut fs);
            }
            (layout(&self.ctx, 40.0, 30.0, w, s), ts, fs, act)
        }

        /// Press and let go at `at`: what the card asked for.
        fn click(&mut self, w: f32, s: &Shown, at: Pos2) -> Option<Act> {
            let b = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(w, s, vec![Event::PointerMoved(at)]);
            self.frame(w, s, vec![b(true)]);
            self.frame(w, s, vec![b(false)]).3
        }
    }

    /// The hint drawn whole, on one line or wrapped over several.
    fn hint_whole(ts: &[String]) -> bool {
        let parts: Vec<&str> = ts
            .iter()
            .filter(|x| HINT.contains(x.as_str()) && x.len() > 4)
            .map(|x| x.as_str())
            .collect();
        parts.join(" ") == HINT
    }

    /// P41.4: wide and narrow, the card draws the same thing: the same words, whole (nothing cut short with an
    /// ellipsis), the switch's state; a narrow one stacks to fit.
    #[test]
    fn wide_and_narrow_draw_the_same_card() {
        let mut c = Card::new();
        for on in [false, true] {
            let s = shown(on);
            let (ls, ts, fs, _) = c.frame(1000.0, &s, vec![]);
            let (lp, tp, fp, _) = c.frame(420.0, &s, vec![]);
            assert!(ls.columns && !lp.columns);
            for t_ in [&ts, &tp] {
                assert!(
                    !t_.iter().any(|x| x.contains('\u{2026}')),
                    "nothing cut short: {t_:?}"
                );
                for want in [LABEL, "Buffer", "Auto", "128", "512", s.latency.as_str()] {
                    assert!(t_.iter().any(|x| x == want), "{want} drawn: {t_:?}");
                }
                assert!(t_.iter().any(|x| x.contains("REDUCE")), "{t_:?}");
                assert!(hint_whole(t_), "the hint whole: {t_:?}");
            }
            let _ = (&fs, &fp);
            for l in [&ls, &lp] {
                assert!(
                    l.card.contains_rect(l.plate)
                        && l.card.contains_rect(l.seg)
                        && l.card.contains_rect(l.chip)
                );
                assert!(l.plate.contains_rect(l.switch));
                assert!(!l.plate.intersects(l.seg));
            }
        }
        // narrower: the chip under the heading, the hint wrapped; all whole
        for w in [364.0, 324.0] {
            let (l, t_, _, _) = c.frame(w, &shown(true), vec![]);
            assert!(l.chip.min.y > l.heading.y + 4.0, "the chip under the heading");
            assert!(
                !t_.iter().any(|x| x.contains('\u{2026}')) && hint_whole(&t_),
                "{w}: {t_:?}"
            );
            assert!(l.card.contains_rect(l.plate) && l.card.contains_rect(l.chip));
            assert!(l.plate.contains_rect(l.row) && l.row.contains_rect(l.switch));
        }
    }

    /// P41.4: a click on the switch or a buffer asks for the same thing wide and narrow, and the action string
    /// comes back to it (Settings then calls `apply`).
    /// macOS and Linux have no low-latency mode to switch: the card shows the buffer alone, wide or narrow.
    #[test]
    fn without_the_switch_the_card_is_the_buffer() {
        let s = Shown {
            switch: false,
            ..shown(true)
        };
        let mut c = Card::new();
        for w in [1000.0, 420.0] {
            let (l, ts, _, _) = c.frame(w, &s, vec![]);
            assert!(!l.columns);
            assert!(!ts.iter().any(|x| x == LABEL), "{ts:?}");
            for want in ["Buffer", "Auto", "512", s.latency.as_str()] {
                assert!(ts.iter().any(|x| x == want), "{want} drawn: {ts:?}");
            }
            assert!(l.seg.min.y > l.heading.y && l.card.max.y > l.seg.max.y);
            let at = pos2(l.seg.min.x + l.seg.width() * 0.7, l.seg.center().y);
            assert_eq!(c.click(w, &s, at), Some(Act::Buffer(Some(256))), "{w}");
            // (where the switch's row would be, no switch: the buffer has moved up there)
            let full = layout(&c.ctx, 40.0, 30.0, w, &shown(true));
            for at in [full.row.center(), full.switch.center(), full.row.left_center()] {
                assert_ne!(c.click(w, &s, at), Some(Act::Toggle), "{w}");
            }
        }
    }

    #[test]
    fn a_click_asks_the_same_wide_and_narrow() {
        let s = shown(false);
        let mut c = Card::new();
        for w in [1000.0, 420.0] {
            let l = layout(&c.ctx, 40.0, 30.0, w, &s);
            assert_eq!(c.click(w, &s, l.row.center()), Some(Act::Toggle), "{w}");
            // the segmented's fourth option is 256
            let at = pos2(l.seg.min.x + l.seg.width() * 0.7, l.seg.center().y);
            assert_eq!(c.click(w, &s, at), Some(Act::Buffer(Some(256))), "{w}");
        }
        for a in [Act::Toggle, Act::Buffer(None), Act::Buffer(Some(64))] {
            assert_eq!(Act::parse(&a.action()), Some(a));
        }
        assert_eq!(Act::parse("buffer:auto"), Some(Act::Buffer(None)));
    }

    #[test]
    fn set_switches_and_says_so() {
        let mut p = AudioPrefs::default();
        assert!(!p.exclusive, "Turbo is off for new settings (D1116)");
        assert!(set(&mut p, Act::Toggle).starts_with("Turbo on"));
        assert!(p.exclusive);
        assert!(set(&mut p, Act::Toggle).starts_with("Turbo off"));
        assert!(!p.exclusive);
        set(&mut p, Act::Buffer(Some(128)));
        assert_eq!(p.buffer, Some(128));
        set(&mut p, Act::Buffer(None));
        assert_eq!(p.buffer, None);
    }

    /// Without a sound engine (or in silent mode) nothing changes, and it says why.
    #[test]
    fn apply_without_an_engine_changes_nothing() {
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("qrs-fastout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut st = AppState::for_test(&ctx, dir.clone(), Default::default());
        let before = st.config.get("audio").cloned();
        assert_eq!(
            apply(&mut st, Act::Toggle),
            Err("The audio engine isn't running".to_string())
        );
        st.audio_mode = AudioMode::Silent;
        assert!(
            apply(&mut st, Act::Buffer(Some(64)))
                .unwrap_err()
                .starts_with("Silent mode")
        );
        assert_eq!(st.config.get("audio").cloned(), before);
        let _ = std::fs::remove_dir_all(dir);
    }
}
