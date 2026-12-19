//! What the player's shortcuts are doing, shown (owner request, 2026-10-25; new in the Rust port): a state that
//! takes something away glows red (the guitar muted, a take recording), one changed from normal glows amber (speed,
//! difficulty, transpose, loop, tone, sync); a one-off key flashes its keycap with what it did; and the Shortcuts
//! sheet lists every key.

use eframe::egui;
use egui::{Align2, Color32, Key, Modifiers, Painter, Pos2, Rect, pos2, vec2};
use qrs_ui::keys::{CapOn, keycap, keycap_width};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;

/// How a state is lit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lit {
    /// Changed from normal.
    Amber,
    /// Something is missing (the guitar muted, recording).
    Red,
}

impl Lit {
    pub fn color(self) -> Color32 {
        let th = t();
        match self {
            Lit::Amber => th.accent_ink,
            Lit::Red => th.miss,
        }
    }
}

fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0).round() as u8)
}

/// A glow round a knob (`d` its diameter, points) and a thin ring at its edge.
pub(super) fn knob_glow(p: &Painter, center: Pos2, d: f32, lit: Lit) {
    let c = lit.color();
    let r = Rect::from_center_size(center, vec2(d, d));
    paint::glow(p, r, c, 16.0, Some(0.75), Some(d / 2.0));
    paint::ring(p, r, Some(d / 2.0), 2.0, c, true);
}

/// A faint frame round a control that is lit red or amber (the muted GUITAR knob with its name).
pub(super) fn frame(p: &Painter, rect: Rect, lit: Lit) {
    let c = lit.color();
    p.rect_filled(rect, px(12.0), alpha(c, 0.07));
    paint::ring(p, rect, Some(12.0), 1.5, alpha(c, 0.55), false);
}

/// The rec key's action: R's (record what you hear, pause, resume).
pub(super) const REC_ACT: &str = "rec:press";
/// The recording's red light in the rec key's lens (P54.26: a ruby's red, the colour recording has had since P23.11).
const REC_DOT: Color32 = Color32::from_rgb(232, 36, 64);

/// The width of a chip of `label`.
pub(super) fn chip_width(ctx: &egui::Context, label: &str) -> f32 {
    text::width(ctx, label, Style::chip(Lit::Amber.color())) + px(18.0)
}

/// A small pill of `label`, tinted and glowing in its colour, its left middle at `at`. Returns its rect.
pub(super) fn chip(p: &Painter, label: &str, at: Pos2, lit: Lit) -> Rect {
    let c = lit.color();
    let w = chip_width(p.ctx(), label);
    let h = px(20.0);
    let r = Rect::from_min_size(pos2(at.x, at.y - h / 2.0), vec2(w, h));
    paint::glow(p, r, c, 8.0, Some(0.3), Some(h / 2.0));
    p.rect_filled(r, h / 2.0, alpha(c, 0.16));
    paint::ring(p, r, Some(h / 2.0), 1.0, alpha(c, 0.65), false);
    text::draw(
        p,
        label,
        pos2(r.min.x + px(9.0), r.center().y),
        Align2::LEFT_CENTER,
        Style::chip(lit.color()),
        None,
    );
    r
}

/// A mode's chip on the lamps' row (P54.6): what it says and in what colour, its colour, the words its width is
/// made for, what a click sends, its tip and key.
struct Chip {
    name: String,
    /// Its short words and its tag (P54.39a, D561): "loop 28-38", "loop".
    short: String,
    tag: String,
    name_col: Color32,
    col: Color32,
    widths: Vec<String>,
    act: &'static str,
    tip: String,
    key: &'static str,
}

/// The keys of a press as keycap labels: modifiers first ("Ctrl", "Shift", "Alt"), then the key.
pub(super) fn key_labels(key: Key, m: Modifiers) -> Vec<String> {
    let mut out = Vec::new();
    if m.command {
        out.push("Ctrl".to_string());
    }
    if m.alt {
        out.push("Alt".to_string());
    }
    let name = key_name(key);
    // a shifted symbol names itself
    if m.shift && !matches!(key, Key::Questionmark | Key::Plus) {
        out.push("Shift".to_string());
    }
    out.push(name);
    out
}

fn key_name(key: Key) -> String {
    match key {
        Key::ArrowLeft => "←".into(),
        Key::ArrowRight => "→".into(),
        Key::ArrowUp => "↑".into(),
        Key::ArrowDown => "↓".into(),
        Key::Minus => "−".into(),
        Key::Equals => "=".into(),
        Key::Plus => "+".into(),
        Key::PageUp => "PgUp".into(),
        Key::PageDown => "PgDn".into(),
        Key::OpenBracket => "[".into(),
        Key::CloseBracket => "]".into(),
        Key::Backslash => "\\".into(),
        Key::Comma => ",".into(),
        Key::Period => ".".into(),
        Key::Questionmark => "?".into(),
        Key::Slash => "/".into(),
        Key::Escape => "Esc".into(),
        Key::Backspace => "⌫".into(),
        k => k.name().to_string(),
    }
}

/// The keycap flash: the keys pressed, then what they did (`tail` in the accent), on a raised plate centred at
/// `center`. A tail that names a key (the action's own key, "Tab" + V) is left out: the cap pressed is already there,
/// before the words (P54.20, D343).
pub(super) fn flash(p: &Painter, keys: &[String], msg: &str, tail: &str, center: Pos2) {
    let th = t();
    let ctx = p.ctx().clone();
    let st = Style::new(15.0, 800, th.text);
    let cap = 12.0;
    let gap = px(qrs_ui::keys::WORD_CAP_GAP);
    let (msg, tail) = flash_words(msg, tail);
    // the press's keys on one cap (P54.19)
    let chord = keys.join(" ");
    let caps_w = if chord.is_empty() {
        0.0
    } else {
        keycap_width(&ctx, &chord, cap) + gap
    };
    let msg_w = text::width(&ctx, msg, st);
    let tail_w = if tail.is_empty() {
        0.0
    } else {
        text::width(&ctx, tail, st)
    };
    let w = (px(20.0) + caps_w + msg_w + tail_w + px(20.0)).round();
    let h = px(46.0);
    let r = Rect::from_center_size(center, vec2(w, h));
    paint::raised(p, r, Some(14.0), 4.0, Fill::Base, 0.0);
    let mut x = r.min.x + px(20.0);
    let cy = r.center().y;
    if !chord.is_empty() {
        let kr = keycap(p, &chord, pos2(x, cy), Align2::LEFT_CENTER, cap, CapOn::Material);
        x = kr.max.x + gap;
    }
    let mr = text::draw(p, msg, pos2(x, cy), Align2::LEFT_CENTER, st, None);
    if !tail.is_empty() {
        text::draw(
            p,
            tail,
            pos2(mr.max.x, cy),
            Align2::LEFT_CENTER,
            Style {
                color: th.accent_ink,
                ..st
            },
            None,
        );
    }
}

/// A flash's words and tail: a tail naming a key is dropped (the pressed key's cap leads the plate), and the words'
/// trailing spaces with it.
fn flash_words<'a>(msg: &'a str, tail: &'a str) -> (&'a str, &'a str) {
    if qrs_ui::keys::is_key_label(tail) {
        (msg.trim_end(), "")
    } else {
        (msg, tail)
    }
}

/// The keys people use most, by group, for the Shortcuts sheet: (group, [(keys, what they do)]). The keys between
/// " / " are one cap (a chord, or a pair such as "← →"); "/" between alternatives stays text. The rest are in `MORE`
/// (P54.13, D442: the sheet had grown to 61 rows; the tab's marks left it, a note's own tip says how to play its mark,
/// and so did keys a menu shows beside its rows).
pub(super) const SHORTCUTS: &[(&str, &[(&str, &str)])] = &[
    (
        "Playback",
        &[
            ("Space", "Play, pause"),
            ("← →", "Back, forward (held: further)"),
            ("PgUp PgDn", "Previous, next section"),
            ("Home", "Restart"),
            ("Esc", "Back to the library"),
        ],
    ),
    (
        "Practice",
        &[
            ("= / Ctrl =", "Faster, slower"),
            ("Ctrl ↑ ↓", "Harder, easier"),
            ("L / Shift L", "Loop this section, this phrase"),
            ("[ ]", "Loop start, loop end"),
            ("\\", "Clear the loop"),
            ("E", "Review the run: spots to practise"),
            ("W", "Note by note"),
            ("H", "Ear mode (notes hidden)"),
            ("Ctrl R / B", "Loop take (scored), listen back"),
        ],
    ),
    (
        "Sound",
        &[
            ("M", "Hear your instrument, or mute it"),
            ("G", "Synth or real guitar in the song"),
            ("T", "Next tone"),
            ("7 8", "Your instrument quieter, louder"),
            ("9 0", "Song quieter, louder"),
            ("R", "Record, pause, resume"),
        ],
    ),
    (
        "Parts and view",
        &[
            ("A / Shift A", "Next, previous part"),
            ("1–6", "A part"),
            ("V", "Tab or highway"),
            ("S", "Written as: tab, both, notation"),
            ("F", "Full-screen tab"),
            ("N", "Rhythm notation"),
            ("↑ ↓", "Zoom"),
        ],
    ),
    (
        "A selection (drag across the tab)",
        &[
            ("Ctrl click", "Select a whole bar"),
            ("Right-click", "Everything it can do, with its keys"),
            ("Space", "Loop it with the song"),
            ("P", "Hear it alone"),
            ("Esc", "Clear it (and its loop)"),
        ],
    ),
];

/// The Shortcuts sheet's "More": every other key, smaller, in a band under the groups.
pub(super) const MORE: &[(&str, &str)] = &[
    ("Shift ← →", "Back, forward a second"),
    ("−", "Rewind 5 seconds"),
    ("Ctrl Shift ↑ ↓", "This phrase harder, easier"),
    ("Z", "Replay this bar"),
    ("Ctrl S", "Save the loop as a lick"),
    ("O", "Continuous: every pass scored"),
    ("Enter", "Skip the note it waits for"),
    ("Shift C", "Count-in (3, 2, 1) on or off"),
    ("Shift M", "Click on the song's beats"),
    ("Shift T", "Your sounds (on the Rig)"),
    ("Shift ↑ ↓", "Transpose the song"),
    (", .", "Chart sync: this song's notes earlier, later"),
    (
        "Ctrl , .",
        "Instrument latency: shorter, longer (turns Auto calibrate off)",
    ),
    ("Shift R", "Stop and save the recording"),
    ("C", "Compact rows"),
    ("K", "Chord names: charted or in key"),
    ("I", "Highway: low E at the bottom"),
    ("D", "Highway background: the next one"),
    ("Y", "Lyrics tile: fold or open"),
    ("Shift Y", "Lyrics over the highway"),
    ("Alt ← →", "Bar width"),
    ("Alt ↑ ↓", "String spacing"),
    ("Alt 0", "Tab shape back to normal"),
    ("S", "A selection: hear it slowly"),
];

/// "More"'s rows in each of its three columns.
fn more_rows() -> usize {
    MORE.len().div_ceil(3)
}

/// The Shortcuts sheet's size for `area`: three columns as tall as they need, then the "More" band.
fn sheet_rect(ctx: &egui::Context, area: Rect) -> (Rect, f32) {
    let row = text::line_height(ctx, Style::new(13.0, 600, Color32::WHITE)) + px(9.0);
    let col_h = |g: &[(&str, &[(&str, &str)])]| -> f32 {
        g.iter().map(|(_, rows)| px(34.0) + rows.len() as f32 * row).sum()
    };
    let cols = columns();
    let h = cols.iter().map(|c| col_h(c)).fold(0.0, f32::max) + more_h(row) + px(96.0);
    let w = (area.width() - px(80.0)).min(px(1080.0));
    (
        Rect::from_center_size(area.center(), vec2(w, h.min(area.height() - px(40.0)))),
        row,
    )
}

/// The "More" band's height: its caps line and its rows (a little closer than the groups').
fn more_h(row: f32) -> f32 {
    px(34.0) + more_rows() as f32 * more_row(row)
}

fn more_row(row: f32) -> f32 {
    row - px(3.0)
}

/// The groups in three columns.
fn columns() -> [&'static [(&'static str, &'static [(&'static str, &'static str)])]; 3] {
    [&SHORTCUTS[0..2], &SHORTCUTS[2..4], &SHORTCUTS[4..]]
}

/// One row of the sheet at (`x`, `cy`, its middle): the keys as caps (a cap for each chord between " / ", P54.19),
/// then what they do, kept to the column (`col_w`) however far long caps push the words (P53.3).
#[allow(clippy::too_many_arguments)]
fn sheet_row(p: &Painter, x: f32, cy: f32, col_w: f32, keys_w: f32, keys: &str, what: &str, words: Style) {
    let th = t();
    let mut kx = x;
    for part in keys.split(" / ").flat_map(|c| ["/", c]).skip(1) {
        if part == "/" {
            let r = text::draw(
                p,
                "/",
                pos2(kx, cy),
                Align2::LEFT_CENTER,
                Style::new(12.0, 600, th.caption),
                None,
            );
            kx = r.max.x + px(5.0);
        } else {
            let r = keycap(p, part, pos2(kx, cy), Align2::LEFT_CENTER, 11.0, CapOn::Material);
            kx = r.max.x + px(4.0);
        }
    }
    let wx = keys_w.max(kx - x + px(6.0));
    text::draw(
        p,
        what,
        pos2(x + wx, cy),
        Align2::LEFT_CENTER,
        words,
        Some(col_w - wx),
    );
}

/// The Shortcuts sheet over `area` (the page dimmed under it). Returns the card's rect (a click outside closes it).
pub(super) fn draw_shortcuts(p: &Painter, area: Rect) -> Rect {
    let th = t();
    let ctx = p.ctx().clone();
    paint::dim(p, area, None);
    let (card, row) = sheet_rect(&ctx, area);
    paint::card(p, card, 24.0, true);
    let pad = px(28.0);
    text::draw(
        p,
        "Keyboard shortcuts",
        pos2(card.min.x + pad, card.min.y + pad),
        Align2::LEFT_TOP,
        Style::new(22.0, 800, th.text),
        None,
    );
    text::draw(
        p,
        "F1 or ? shows and closes this · so does Esc or a click outside",
        pos2(card.max.x - pad, card.min.y + pad + px(6.0)),
        Align2::RIGHT_TOP,
        Style::new(12.0, 600, th.caption),
        None,
    );
    let gap = px(28.0);
    let col_w = (card.width() - 2.0 * pad - 2.0 * gap) / 3.0;
    let keys_w = px(104.0);
    let top = card.min.y + pad + px(48.0);
    let clip = p.with_clip_rect(card.shrink(px(4.0)));
    let words = Style::new(13.0, 600, th.text);
    let mut bottom = top;
    for (ci, groups) in columns().iter().enumerate() {
        let x = card.min.x + pad + ci as f32 * (col_w + gap);
        let mut y = top;
        for (name, rows) in groups.iter() {
            text::caps(
                &clip,
                name,
                pos2(x, y),
                11.0,
                th.caption,
                Align2::LEFT_TOP,
                Some(col_w),
            );
            y += px(22.0);
            for (keys, what) in rows.iter() {
                sheet_row(
                    &clip,
                    x,
                    y + row / 2.0 - px(4.0),
                    col_w,
                    keys_w,
                    keys,
                    what,
                    words,
                );
                y += row;
            }
            y += px(12.0);
        }
        bottom = bottom.max(y);
    }
    // "More": the other keys, quieter, across the three columns
    let y = bottom;
    text::caps(
        &clip,
        "More",
        pos2(card.min.x + pad, y),
        11.0,
        th.caption,
        Align2::LEFT_TOP,
        None,
    );
    let (mrow, per) = (more_row(row), more_rows());
    let quiet = Style::new(12.0, 600, th.text_2);
    for (k, (keys, what)) in MORE.iter().enumerate() {
        let x = card.min.x + pad + (k / per) as f32 * (col_w + gap);
        let cy = y + px(22.0) + (k % per) as f32 * mrow + mrow / 2.0 - px(4.0);
        sheet_row(&clip, x, cy, col_w, keys_w, keys, what, quiet);
    }
    card
}

impl super::PlayerView {
    /// The lamps' row over the transport (P37.11, owner request; chips since P54.6, D220): a chip for each practice
    /// mode that's on (loop, ear, take, synth guitar), then the note-by-note, rec and review keys (P54.26: one family
    /// of lenses, note by note's words in its name while it waits) and the recording's badge while R records, centred under the tab and kept between the footer's left and the tab's right; names
    /// dropped (the chips' × and the keys alone, their tips saying what they are) when the window is too narrow for
    /// them. Since P54.37 (D549) it sits in the footer's label line (`band` the footer, `y` the line's middle, laid
    /// out in `span`: lo, hi, centre). Returns where the row ends.
    pub(super) fn draw_lamps_row(
        &mut self,
        ui: &egui::Ui,
        band: Rect,
        y: f32,
        span: (f32, f32, f32),
        rec: Option<crate::recording::Status>,
    ) -> f32 {
        use super::footer_keys::{Item, row_layout};
        let ctx = ui.ctx().clone();
        // (its lights' halos clipped to its band: they bled into the tab's last line, P54.34, D521)
        let band = band.intersect(ui.clip_rect());
        let mut row = egui::Ui::new(
            ctx.clone(),
            egui::Id::new("player-keys-row"),
            egui::UiBuilder::new().layer_id(ui.layer_id()).max_rect(band),
        );
        row.set_clip_rect(band);
        let ui = &row;
        let items = self.lamps_items(ui, rec);
        let (lo, hi, centre) = span;
        let (slots, fit) = row_layout(&ctx, &items, centre, lo, hi);
        let compact = !fit.named;
        self.keys_row = slots
            .iter()
            .map(|&(x, w)| Rect::from_min_max(pos2(x, y - px(9.0)), pos2(x + w, y + px(9.0))))
            .collect();
        let mut end = lo;
        for (item, (x, w)) in items.iter().zip(slots) {
            match item {
                // (a chip's words in the form its slot holds, never the × alone: P54.39a, D561)
                Item::Chip(m, ws) => self.draw_chip(ui, *m, x, w, y, ws.form_for(w)),
                Item::Nbn(_) => self.draw_nbn_key(ui, x, w, y, compact),
                Item::Rec => self.draw_rec_key(ui, x, w, y, compact, rec),
                Item::Review => self.draw_review_key(ui, x, w, y, compact),
                Item::Badge(whole, _) => {
                    if let Some(s) = rec
                        && crate::recording::badge_sized(ui, pos2(x, y), s, w < *whole - 0.5).clicked()
                    {
                        self.acts.push("rec:stop".into());
                    }
                }
            }
            end = x + w;
        }
        end
    }

    /// The keys' row's items, left to right (P54.37: draw_footer measures them before laying out the label line).
    pub(super) fn lamps_items(
        &mut self,
        ui: &egui::Ui,
        rec: Option<crate::recording::Status>,
    ) -> Vec<super::footer_keys::Item> {
        use super::footer_keys::{
            ChipW, Item, Mode, NBN_NAME, NBN_WAITS, NBN_WRONG, chip_width, key_name_style,
        };
        let ctx = ui.ctx().clone();
        let mut items = Vec::new();
        for m in Mode::ALL {
            let Some(chip) = self.chip_of(m) else { continue };
            let w = |s: &str| chip_width(text::width(&ctx, s, Style::chip(chip.col)));
            let full = chip.widths.iter().map(|s| w(s)).fold(0.0f32, f32::max);
            let (short, tag) = (w(&chip.short), w(&chip.tag));
            items.push(Item::Chip(
                m,
                ChipW {
                    full: full.max(short),
                    short: short.max(tag),
                    tag,
                },
            ));
        }
        // (note by note's name as wide as its widest words while it's on, so the row doesn't jump while it waits)
        let names: &[&str] = if self.nbn {
            &[NBN_NAME, NBN_WAITS, NBN_WRONG]
        } else {
            &[NBN_NAME]
        };
        let nbn_w = names
            .iter()
            .map(|s| text::width(&ctx, s, key_name_style(t().caption)))
            .fold(0.0f32, f32::max);
        items.extend([Item::Nbn(nbn_w), Item::Rec, Item::Review]);
        if let Some(s) = rec {
            let (short, whole) = crate::recording::badge_widths(ui, s);
            items.push(Item::Badge(whole, short));
        }
        items
    }

    /// A mode's chip while it's on (None while it's off): what it says, its colour, what a click sends, its tip and
    /// key.
    fn chip_of(&mut self, m: super::footer_keys::Mode) -> Option<Chip> {
        use super::footer_keys::Mode;
        use super::songsynth::{How, Status};
        Some(match m {
            Mode::Loop => {
                let (a, b) = self.range()?;
                let bars = match &self.loop_label {
                    Some((span, s)) if *span == (a, b) => s.clone(),
                    _ => {
                        let s = super::take::bars_label(&self.chart.arr, a, b).to_lowercase();
                        self.loop_label = Some(((a, b), s.clone()));
                        s
                    }
                };
                let mut name = if bars == "the loop" {
                    "loop".to_string()
                } else {
                    format!("loop  \u{b7}  {bars}")
                };
                // the ladder's rung on it (P54.13, the teacher's review): "loop · bars 21-25 · 1 of 2 clean"
                let plain = name.clone();
                let rung = self
                    .loop_a
                    .zip(self.loop_b)
                    .filter(|_| self.practice.ladder_on)
                    .and_then(|(a, b)| self.practice.ladders.get(&super::continuous::loop_key(a, b)))
                    .map(|l| l.state())
                    .unwrap_or_default();
                if !rung.is_empty() {
                    name = format!("{name}  \u{b7}  {rung}");
                }
                // (layout A: the footer's LOOP chip went with the keys' row into its label line, so its passes and
                // accuracy are on this chip and its times in the tip, P54.37, D549)
                let mut tip = "Loop: click to clear it".to_string();
                if self.loop_passes > 0 {
                    name += &format!("  \u{b7}  pass {}", self.loop_passes);
                }
                if let Some(acc) = self.loop_acc {
                    name += &format!("  \u{b7}  {}%", (acc * 100.0).round() as i64);
                }
                if let (Some(la), Some(lb)) = (self.loop_a, self.loop_b) {
                    tip = format!(
                        "Loop {}\u{2013}{}: click to clear it",
                        qrs_ui::theme::fmt_time(la),
                        qrs_ui::theme::fmt_time(lb)
                    );
                }
                // (short: "loop 28-38" / "loop 12"; tag: "loop", D561)
                let short = match bars.strip_prefix("bars ").or(bars.strip_prefix("bar ")) {
                    Some(n) => format!("loop {n}"),
                    None => "loop".into(),
                };
                Chip {
                    widths: vec![name.clone(), plain],
                    name,
                    short,
                    tag: "loop".into(),
                    name_col: Lit::Amber.color(),
                    col: Lit::Amber.color(),
                    act: "clear_loop",
                    tip,
                    key: "\\",
                }
            }
            Mode::Ear => {
                if !self.ear {
                    return None;
                }
                Chip {
                    name: m.name().into(),
                    short: "ear".into(),
                    tag: "ear".into(),
                    name_col: Lit::Amber.color(),
                    col: Lit::Amber.color(),
                    widths: vec![m.name().into()],
                    act: "ear",
                    tip: "Ear mode: notes hidden until you play them  \u{b7}  click: off".into(),
                    key: "H",
                }
            }
            Mode::Take => {
                if !self.take.as_ref().is_some_and(super::take::Session::going) {
                    return None;
                }
                let name = "take  \u{b7}  recording".to_string();
                Chip {
                    widths: vec![name.clone()],
                    name,
                    short: "take".into(),
                    tag: "take".into(),
                    name_col: Lit::Red.color(),
                    col: Lit::Red.color(),
                    act: "take:record",
                    tip: "Recording a take of the loop, scored  \u{b7}  click: stop it".into(),
                    key: "Ctrl R",
                }
            }
            Mode::Synth => {
                let status = self.song_synth_status();
                let part = self.part_name.clone();
                let (name, tip) = match status {
                    Status::Off => return None,
                    Status::Preparing(f) => (
                        format!("synth guitar  {}%", (f * 100.0).round() as i64),
                        format!(
                            "Preparing the synth guitar for the {part}\u{2026}  \u{b7}  click: the real one"
                        ),
                    ),
                    Status::On => (
                        m.name().to_string(),
                        match self.synth_how() {
                            (How::Stem, stems) => format!(
                                "Synth guitar: the {part} on the synth in place of the {} stem  \u{b7}  click: the \
                                 real one",
                                stems.join(" and ")
                            ),
                            (How::Over, _) => format!(
                                "Synth guitar: the {part} on the synth over the song, turned down (its guitar can't \
                                 be taken out)  \u{b7}  click: the real one"
                            ),
                        },
                    ),
                };
                let short = match status {
                    Status::Preparing(f) => format!("synth {}%", (f * 100.0).round() as i64),
                    _ => "synth".into(),
                };
                Chip {
                    name,
                    short,
                    tag: "synth".into(),
                    name_col: Lit::Amber.color(),
                    col: Lit::Amber.color(),
                    widths: vec![m.name().into(), "synth guitar  100%".into()],
                    act: "song_synth",
                    tip,
                    key: "G",
                }
            }
        })
    }

    /// A mode's chip in its slot (`x`, `w` wide, at `y`); a click turns the mode off.
    fn draw_chip(
        &mut self,
        ui: &egui::Ui,
        m: super::footer_keys::Mode,
        x: f32,
        w: f32,
        y: f32,
        form: super::footer_keys::Form,
    ) {
        use super::footer_keys::{CHIP_H, Form, mode_chip};
        let Some(chip) = self.chip_of(m) else { return };
        let h = px(CHIP_H);
        let r = Rect::from_min_size(pos2(x, y - h / 2.0), vec2(w, h));
        let name = match form {
            Form::Full => &chip.name,
            Form::Short => &chip.short,
            Form::Tag => &chip.tag,
        };
        let resp = mode_chip(ui, r, m.key(), name, chip.name_col, chip.col);
        if resp.hovered() {
            self.tip = Some((
                chip.tip,
                chip.key.into(),
                pos2(x, r.min.y - px(4.0)),
                Align2::LEFT_BOTTOM,
            ));
        }
        if resp.clicked() {
            self.acts.push(chip.act.into());
        }
    }

    /// The note-by-note key (P54.26, D450) in its slot: "note by note" and its lens, a note cut in it; on, lit,
    /// its name lit too, and while the song waits its name says what for ("your note · Enter skips" / "not that
    /// one", as its chip did). A click does what W does (in a lesson, Practise has it).
    fn draw_nbn_key(&mut self, ui: &egui::Ui, x: f32, w: f32, y: f32, compact: bool) {
        use super::footer_keys::{Glyph, Item, NBN_NAME, NBN_WAITS, NBN_WRONG, RowKey, row_key};
        let th = t();
        let (name, name_col) = match self.waiting {
            Some(wt) if self.nbn && wt.wrong() > 0.0 => (NBN_WRONG, th.miss),
            Some(_) if self.nbn => (NBN_WAITS, th.accent_ink),
            _ => (NBN_NAME, th.accent_ink),
        };
        let key = RowKey {
            id: "nbn-key",
            name,
            name_col,
            glyph: Glyph::Note,
            ink: None,
            ring: Lit::Amber.color(),
            ready: true,
            on: self.nbn,
        };
        let resp = row_key(ui, x, w, y, compact, &key);
        self.nbn_rect = resp.rect;
        #[cfg(feature = "lessons")]
        let locked = self
            .coach
            .as_ref()
            .is_some_and(|c| c.step != super::coach::Step::Practise);
        #[cfg(not(feature = "lessons"))]
        let locked = false;
        if resp.hovered() {
            let (tip, cap) = if locked {
                ("Note by note: in a lesson, Practise has it", "")
            } else if self.nbn {
                (
                    "Note by note is on: the song waits for each note you play  \u{b7}  Enter skips one  \u{b7}  click: off",
                    "W",
                )
            } else {
                ("Note by note: the song waits for each note you play", "W")
            };
            self.tip = Some((
                tip.into(),
                cap.into(),
                pos2(x, resp.rect.min.y - px(4.0)),
                Align2::LEFT_BOTTOM,
            ));
        }
        if resp.clicked()
            && !locked
            && let Some(act) = Item::Nbn(0.0).act()
        {
            self.acts.push(act.into());
        }
    }

    /// The rec key (P23.11) in its slot: "rec" and its lens (P54.26: the row's family, a dot cut in it) that does what
    /// R does (record what you hear, pause, resume); recording, lit with the dot a red light in it; paused, lit with
    /// two bars.
    fn draw_rec_key(
        &mut self,
        ui: &egui::Ui,
        x: f32,
        w: f32,
        y: f32,
        compact: bool,
        rec: Option<crate::recording::Status>,
    ) {
        use super::footer_keys::{Glyph, Item, RowKey, row_key};
        let recording = rec.is_some_and(|s| !s.paused);
        let paused = rec.is_some_and(|s| s.paused);
        let (glyph, ink, col) = if recording {
            (Glyph::Dot, Some(REC_DOT), Lit::Red.color())
        } else if paused {
            (Glyph::Pause, None, Lit::Amber.color())
        } else {
            (Glyph::Dot, None, Lit::Amber.color())
        };
        let key = RowKey {
            id: "rec-key",
            name: Item::Rec.name(),
            name_col: col,
            glyph,
            ink,
            ring: col,
            ready: true,
            on: recording || paused,
        };
        let resp = row_key(ui, x, w, y, compact, &key);
        self.rec_rect = resp.rect;
        if resp.hovered() {
            let tip = if recording {
                "Pause the recording  \u{b7}  Shift R stops and saves it"
            } else if paused {
                "Resume the recording  \u{b7}  Shift R stops and saves it"
            } else {
                "Record what you hear (the song and you) to a WAV"
            };
            self.tip = Some((
                tip.into(),
                "R".into(),
                pos2(x, resp.rect.min.y - px(4.0)),
                Align2::LEFT_BOTTOM,
            ));
        }
        if resp.clicked()
            && let Some(act) = Item::Rec.act()
        {
            self.acts.push(act.into());
        }
    }

    /// A keycap flash for a key whose action said nothing itself (the rest make their own toast, which flashes).
    pub(super) fn flash_for(&mut self, name: &str) {
        let (msg, tail) = match name {
            "back1" => ("Back ", "1 s".to_string()),
            "fwd1" => ("Forward ", "1 s".to_string()),
            "start" | "prev_section" => ("Restart", String::new()),
            "zoom_in" | "zoom_out" => ("Zoom ", format!("{}%", (self.tab.zoom * 100.0).round() as i64)),
            _ => return,
        };
        self.say(msg, tail);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P54.20 (D343): the key's flash doesn't name its key twice ("[V] Tab V"); other tails stay.
    #[test]
    fn a_flash_names_its_key_once() {
        assert_eq!(flash_words("Tab", "V"), ("Tab", ""));
        assert_eq!(flash_words("Compact rows: on ", "C"), ("Compact rows: on", ""));
        assert_eq!(flash_words("Back ", "1 s"), ("Back ", "1 s"));
        assert_eq!(flash_words("Zoom ", "120%"), ("Zoom ", "120%"));
    }

    #[test]
    fn keys_read_as_caps() {
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        let ctrl = Modifiers {
            command: true,
            ..Default::default()
        };
        assert_eq!(key_labels(Key::ArrowUp, shift), ["Shift", "↑"]);
        assert_eq!(key_labels(Key::Equals, ctrl), ["Ctrl", "="]);
        assert_eq!(key_labels(Key::M, Modifiers::default()), ["M"]);
        assert_eq!(key_labels(Key::PageDown, Modifiers::default()), ["PgDn"]);
    }

    #[test]
    fn every_group_has_a_column() {
        let n: usize = columns().iter().map(|c| c.len()).sum();
        assert_eq!(n, SHORTCUTS.len());
        // (P54.13, D442: the sheet about 50 rows, the main groups about 30; no key listed twice. P54.28, D472:
        // the Teacher's two keys in More, which is then three columns of eight and no taller)
        let main: usize = SHORTCUTS.iter().map(|g| g.1.len()).sum();
        assert!(main <= 34 && main + MORE.len() <= 56, "{main} + {}", MORE.len());
        let mut all: Vec<(&str, &str)> = SHORTCUTS.iter().flat_map(|g| g.1.iter().copied()).collect();
        all.extend(MORE.iter().copied());
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), n);
    }
}
