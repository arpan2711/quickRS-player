//! What the player's shortcuts are doing, shown (owner request, 2026-10-25; new in the Rust port): a state that
//! takes something away glows red (the guitar muted, a take recording), one changed from normal glows amber (speed,
//! difficulty, transpose, loop, tone, sync); a one-off key flashes its keycap with what it did; and the Shortcuts
//! sheet lists every key.

use eframe::egui;
use egui::{Align2, Color32, Key, Modifiers, Painter, Pos2, Rect, pos2, vec2};
use qrs_ui::icons::Icon;
use qrs_ui::keys::{CapOn, keycap, keycap_width};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::tip::Tip;
use qrs_ui::units::{px, snap};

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

/// What an alert chip's words sit on: a ground (the screen's dark, or a paler card in Daylight) and how much of the
/// red is washed over it.
fn red_chip_fill(th: &qrs_ui::theme::Theme) -> (Color32, f32) {
    if th.dark {
        (qrs_ui::raster::mix(th.screen, Color32::BLACK, 0.25), 0.08)
    } else {
        (qrs_ui::raster::mix(th.base, Color32::WHITE, 0.55), 0.06)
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
    // (as tall as its words need: larger text spilled a 20 px chip)
    let h = px(20.0).max(text::line_height(p.ctx(), Style::chip(lit.color())));
    let r = Rect::from_min_size(pos2(at.x, at.y - h / 2.0), vec2(w, h));
    if lit == Lit::Red {
        // (the alert's words at 4.5:1 or more: its own red glow and tint behind them left 2.6:1, D1053)
        let (under, wash) = red_chip_fill(t());
        p.rect_filled(r, h / 2.0, under);
        p.rect_filled(r, h / 2.0, alpha(c, wash));
    } else {
        paint::glow(p, r, c, 8.0, Some(0.3), Some(h / 2.0));
        p.rect_filled(r, h / 2.0, alpha(c, 0.16));
    }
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
pub(super) struct Chip {
    pub name: String,
    /// Its short words and its tag (P54.39a, D561): "loop 28-38", "loop".
    pub short: String,
    pub tag: String,
    pub name_col: Color32,
    pub col: Color32,
    pub widths: Vec<String>,
    pub act: &'static str,
    pub tip: String,
    pub key: &'static str,
    /// At its end: × turns a mode off.
    pub icon: Icon,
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

/// The one message pill (P61 H5): the keys pressed (a flash, P54.20), the words (`tail` in the accent, or the cap of
/// the key it names) and a bar while something is being made. It goes in its page's reserved spot, `spot`: as wide as
/// its words up to the spot's width (two smaller lines past that), at the spot's middle height, centred on `cx` as
/// far as the spot lets it. Returns the pill. A tail that names a key is left out of a flash: the cap pressed is
/// already there, before the words (D343).
pub(crate) fn message(
    p: &Painter,
    spot: Rect,
    cx: f32,
    keys: &[String],
    msg: &str,
    tail: &str,
    progress: Option<f32>,
) -> Rect {
    message_in(p, spot, cx, keys, msg, tail, progress, t().text)
}

/// The gold a new best is in, deeper on a light theme.
pub(super) fn gold() -> egui::Color32 {
    if t().dark {
        egui::Color32::from_rgb(0xFF, 0xD1, 0x66)
    } else {
        egui::Color32::from_rgb(150, 88, 10)
    }
}

/// `message` with its words in gold (a loop mastered).
pub(crate) fn message_gold(
    p: &Painter,
    spot: Rect,
    cx: f32,
    keys: &[String],
    msg: &str,
    tail: &str,
    progress: Option<f32>,
) -> Rect {
    message_in(p, spot, cx, keys, msg, tail, progress, gold())
}

#[allow(clippy::too_many_arguments)]
fn message_in(
    p: &Painter,
    spot: Rect,
    cx: f32,
    keys: &[String],
    msg: &str,
    tail: &str,
    progress: Option<f32>,
    ink: egui::Color32,
) -> Rect {
    let th = t();
    let ctx = p.ctx().clone();
    let cap = 12.0;
    let gap = px(qrs_ui::keys::WORD_CAP_GAP);
    let (msg, tail) = if keys.is_empty() {
        (msg, tail)
    } else {
        flash_words(msg, tail)
    };
    // the press's keys on one cap (P54.19)
    let chord = keys.join(" ");
    let caps_w = if chord.is_empty() {
        0.0
    } else {
        keycap_width(&ctx, &chord, cap) + gap
    };
    let key_tail = chord.is_empty() && qrs_ui::keys::is_key_label(tail);
    let (msg, tail) = if key_tail {
        (msg.trim_end(), tail)
    } else {
        (msg, tail)
    };
    let st = Style::new(15.0, 800, ink);
    let tail_w = if key_tail {
        gap + keycap_width(&ctx, tail, cap)
    } else if tail.is_empty() {
        0.0
    } else {
        text::width(&ctx, tail, st)
    };
    let pad = px(16.0);
    let one = caps_w + text::width(&ctx, msg, st) + tail_w;
    let room = spot.width() - 2.0 * pad;
    let small = Style::new(12.0, 800, ink);
    let lines = (one > room).then(|| {
        let words = if key_tail {
            msg.to_string()
        } else {
            format!("{msg}{tail}")
        };
        let cap_room = if key_tail { tail_w } else { 0.0 };
        let mut l = text::wrap(&ctx, words.trim(), small, room - caps_w - cap_room);
        if l.len() > 2 {
            l[1] = format!("{} {}", l[1], l[2..].join(" "));
            l.truncate(2);
        }
        l
    });
    let words_w = match &lines {
        Some(l) => l.iter().map(|s| text::width(&ctx, s, small)).fold(0.0, f32::max),
        None => one - caps_w - tail_w,
    };
    let after = if lines.is_some() && !key_tail { 0.0 } else { tail_w };
    let w = (caps_w + words_w + after + 2.0 * pad).min(spot.width()).round();
    let step = text::line_step(&ctx, small, px(15.0));
    let h = match &lines {
        Some(l) => px(38.0).max(step * l.len() as f32 + px(12.0)),
        None => px(38.0),
    };
    let x0 = (cx - w / 2.0).min(spot.max.x - w).max(spot.min.x).round();
    let r = Rect::from_min_size(pos2(x0, (spot.center().y - h / 2.0).round()), vec2(w, h));
    paint::raised(p, r, Some(14.0), 4.0, Fill::Base, 0.0);
    crate::layoutcheck::floating(&ctx, p.layer_id(), r, "message", false);
    let mut x = r.min.x + pad;
    let cy = r.center().y - if progress.is_some() { px(3.0) } else { 0.0 };
    if !chord.is_empty() {
        let kr = keycap(p, &chord, pos2(x, cy), Align2::LEFT_CENTER, cap, CapOn::Material);
        x = kr.max.x + gap;
    }
    let end = match &lines {
        Some(l) => {
            let top = cy - step * (l.len() as f32 - 1.0) / 2.0;
            for (i, line) in l.iter().enumerate() {
                let at = pos2(x, top + i as f32 * step);
                text::draw(p, line, at, Align2::LEFT_CENTER, small, Some(r.max.x - pad - x));
            }
            x + words_w
        }
        None => {
            let mr = text::draw(p, msg, pos2(x, cy), Align2::LEFT_CENTER, st, None);
            if !tail.is_empty() && !key_tail {
                let accent = Style {
                    color: th.accent_ink,
                    ..st
                };
                text::draw(p, tail, pos2(mr.max.x, cy), Align2::LEFT_CENTER, accent, None);
            }
            mr.max.x
        }
    };
    if key_tail {
        keycap(
            p,
            tail,
            pos2(end + gap, cy),
            Align2::LEFT_CENTER,
            cap,
            CapOn::Material,
        );
    }
    if let Some(u) = progress {
        let bar = Rect::from_min_size(
            pos2(r.min.x + pad, r.max.y - px(8.0)),
            vec2(w - 2.0 * pad, px(3.0)),
        );
        p.rect_filled(bar, px(1.5), th.unlit);
        let mut done = bar;
        done.set_width(bar.width() * u.clamp(0.0, 1.0));
        p.rect_filled(done, px(1.5), th.accent);
    }
    r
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
            ("= / −", "Faster, slower"),
            ("Ctrl ↑ ↓", "Harder, easier"),
            ("L / Shift L", "Loop this section, this phrase"),
            ("[ ]", "Loop start, loop end"),
            ("\\", "Clear the loop"),
            ("E", "Review: spots to practise"),
            ("W", "Note by note"),
            ("H", "Ear mode (notes hidden)"),
            ("Ctrl R / B", "Loop take (scored), listen back"),
        ],
    ),
    (
        "Sound",
        &[
            ("M", "Hear or mute your instrument"),
            ("G", "Synth or real guitar in the song"),
            ("T / Shift T", "Next tone, your sounds"),
            ("U", "Tuner, input, rig, output"),
            ("7 8", "Your instrument quieter, louder"),
            ("9 0 / Shift 9 0", "Song, master volume"),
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
            ("F", "Full view: fills the window"),
            ("N", "Rhythm notation"),
            ("↑ ↓", "Zoom (highway: note size)"),
        ],
    ),
    (
        "A selection (drag across the tab)",
        &[
            ("Ctrl click", "Select a whole bar"),
            ("Right-click", "Its menu, with the keys"),
            ("Space", "Loop it with the song"),
            ("P", "Hear it alone"),
            ("Esc", "Clear it (and its loop)"),
        ],
    ),
];

/// The Shortcuts sheet's "More": every other key, smaller, in a band under the groups.
pub(super) const MORE: &[(&str, &str)] = &[
    ("F2", "Settings"),
    ("F3", "The amp room"),
    ("F11", "Full screen"),
    ("Shift ← →", "Back, forward a second"),
    ("Shift −", "Back 5 seconds"),
    ("Ctrl Shift ↑ ↓", "Phrase harder, easier"),
    ("Z", "Replay this bar"),
    ("Ctrl S", "Save the loop as a lick"),
    ("O", "Continuous: every pass scored"),
    ("Enter", "Skip the note it waits for"),
    ("Shift C", "Count-in (3, 2, 1) on or off"),
    ("Shift M", "Click on the song's beats"),
    ("Shift ↑ ↓", "Transpose the song"),
    (", .", "Chart sync: earlier, later"),
    ("Ctrl , .", "Guitar latency (Auto off)"),
    ("Shift R", "Stop and save the recording"),
    ("C", "Compact rows"),
    ("K", "Chord names: charted or in key"),
    ("I", "Highway: low E at the bottom"),
    ("D", "Next highway background"),
    ("Y", "Lyrics with the tab or highway"),
    ("Alt ← →", "Bar width"),
    ("Alt ↑ ↓", "String spacing"),
    ("Alt 0", "Tab shape back to normal"),
    ("S", "A selection: hear it slowly"),
];

/// The keys that move the difficulty levels: not on the sheet while those are off (Settings › Experimental, D1097).
const LEVEL_KEYS: [&str; 2] = ["Ctrl ↑ ↓", "Ctrl Shift ↑ ↓"];

/// "More"'s rows in each of its three columns.
fn more_rows() -> usize {
    MORE.len().div_ceil(3)
}

/// The Shortcuts sheet laid out in an area (R1 H4: at 980 x 574 with larger text the last rows ran off its foot).
/// It's as tall as its rows where there's room; else the rows close up, and if that isn't enough they scroll under
/// the title.
struct Sheet {
    card: Rect,
    /// the rows' pitch, in the groups and in "More"
    row: f32,
    mrow: f32,
    /// where the rows start, unscrolled, and how far they scroll (0: they all fit)
    top: f32,
    most: f32,
}

/// The rows' lowest stays this far (points) inside the sheet's foot.
const SHEET_FOOT: f32 = 12.0;

/// The tallest column of the groups, in rows and in what its headings and gaps add.
fn tallest() -> (f32, f32) {
    columns()
        .iter()
        .map(|c| {
            let rows: usize = c.iter().map(|g| g.1.len()).sum();
            (rows as f32, c.len() as f32 * px(34.0))
        })
        .fold((0.0, 0.0), |a, b| if b.0 >= a.0 { b } else { a })
}

/// `words` and `small`: the line heights of the groups' and of "More"'s words.
fn sheet_layout(area: Rect, words: f32, small: f32) -> Sheet {
    let (mut row, rows_h) = (words + px(9.0), tallest());
    let mut mrow = row - px(3.0);
    let mr = more_rows() as f32;
    // (title and head above the rows; "More"'s own head; the foot)
    let head = px(28.0) + px(48.0);
    let need = |row: f32, mrow: f32| rows_h.1 + rows_h.0 * row + px(34.0) + mr * mrow;
    let room = area.height() - px(40.0) - head;
    let foot = px(20.0).max(SHEET_FOOT);
    // "More" closes up first, then the groups
    let over = need(row, mrow) + foot - room;
    if over > 0.0 {
        mrow = (mrow - over / mr).max((small + px(1.0)).min(mrow));
    }
    let over = need(row, mrow) + foot - room;
    if over > 0.0 {
        row = (row - over / rows_h.0).max((words + px(2.0)).min(row));
    }
    let body = need(row, mrow);
    // (wider with larger text, where the window has it: thirteen rows ended in "…" at 980, R3)
    let k = text::text_size() as f32 / 100.0;
    let margin = if k > 1.0 { px(24.0) } else { px(80.0) };
    let w = (area.width() - margin).min(px(1080.0) * k);
    let h = (head + body + foot).min(area.height() - px(40.0));
    let card = Rect::from_center_size(area.center(), vec2(w, h));
    let top = card.min.y + head;
    let most = (body + SHEET_FOOT - (card.max.y - top)).max(0.0);
    // (a hair over isn't a scroll: the rows fit)
    let most = if most < 0.5 { 0.0 } else { most };
    Sheet {
        card,
        row,
        mrow,
        top,
        most,
    }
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
    // (clear of long caps by more than a hairline: "⇧0" touched "Song, master volume"; words a size or so smaller
    // before they're cut: at 980 wide four rows ended in "…", QA P57.28)
    let wx = keys_w.max(kx - x + px(10.0));
    let room = col_w - wx;
    let mut words = words;
    let floor = words.size - 2.0;
    while words.size > floor && text::width(p.ctx(), what, words) > room {
        words.size -= 0.5;
    }
    text::draw(p, what, pos2(x + wx, cy), Align2::LEFT_CENTER, words, Some(room));
}

/// The Shortcuts sheet over `area` (the page dimmed under it by the caller), its rows `scroll` points up where they don't all fit
/// (kept in range here). Returns the card's rect (a click outside closes it).
pub(super) fn draw_shortcuts(p: &Painter, area: Rect, scroll: &mut f32, levels: bool) -> Rect {
    let known = |r: &&(&str, &str)| levels || !LEVEL_KEYS.contains(&r.0);
    let th = t();
    let ctx = p.ctx().clone();
    let lh = |size: f32| text::line_height(&ctx, Style::new(size, 600, Color32::WHITE));
    let Sheet {
        card,
        row,
        mrow,
        top,
        most,
    } = sheet_layout(area, lh(13.0), lh(12.0));
    *scroll = scroll.clamp(0.0, most);
    paint::dialog(p, card, Some(24.0));
    // (none of its words may be cut: each says what a key does)
    crate::layoutcheck::whole_words(&ctx, card);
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
    let page = Rect::from_min_max(
        pos2(card.min.x + px(8.0), top - px(6.0)),
        pos2(card.max.x - px(8.0), card.max.y - px(4.0)),
    );
    let clip = p.with_clip_rect(page);
    let top = top - snap(*scroll);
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
            for (keys, what) in rows.iter().filter(known) {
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
    let per = more_rows();
    let quiet = Style::new(12.0, 600, th.text_2);
    for (k, (keys, what)) in MORE.iter().filter(known).enumerate() {
        let x = card.min.x + pad + (k / per) as f32 * (col_w + gap);
        let cy = y + px(22.0) + (k % per) as f32 * mrow + mrow / 2.0 - px(4.0);
        sheet_row(&clip, x, cy, col_w, keys_w, keys, what, quiet);
    }
    if most > 0.0 {
        paint::fade_edges(
            p,
            page,
            *scroll > 0.5,
            *scroll < most - 0.5,
            24.0,
            paint::FaceKind::Glass,
        );
        // the house scrollbar: where you are in the rows
        let track = Rect::from_min_size(
            pos2(card.max.x - px(14.0), page.min.y + px(8.0)),
            vec2(px(4.0), snap(page.height() - px(20.0))),
        );
        let thumb = px(30.0).max(snap(track.height() * page.height() / (page.height() + most)));
        let at = track.min.y + (track.height() - thumb) * *scroll / most;
        paint::inset(p, track, None, 2.0, Fill::Base);
        paint::pill(
            p,
            Rect::from_min_size(pos2(track.min.x, snap(at)), vec2(track.width(), thumb)),
            th.tick,
        );
    }
    card
}

impl super::PlayerView {
    /// The lamps' row over the transport (P37.11, owner request; chips since P54.6, D220): a chip for each practice
    /// mode that's on (loop, ear, take, synth guitar), then the note-by-note, rec and review keys (P54.26: one family
    /// of lenses, note by note's words in its name while it waits) and the recording's badge while R records. Each
    /// item goes in its slot (`footer_keys::plan`): on the footer's label line (`y`, P54.37), or under the seek bar
    /// (`below`) where the line has no room for it beside the keys' names (D1051). `band` is the footer.
    pub(super) fn draw_lamps_row(
        &mut self,
        ui: &egui::Ui,
        band: Rect,
        (y, below): (f32, f32),
        items: &[super::footer_keys::Item],
        slots: &[super::footer_keys::Slot],
        rec: Option<crate::recording::Status>,
    ) {
        use super::footer_keys::Item;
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
        self.keys_row = slots
            .iter()
            .map(|s| {
                let y = if s.below { below } else { y };
                Rect::from_min_max(pos2(s.x, y - px(9.0)), pos2(s.x + s.w, y + px(9.0)))
            })
            .collect();
        for (item, slot) in items.iter().zip(slots) {
            let (x, w, y) = (slot.x, slot.w, if slot.below { below } else { y });
            match item {
                // (a chip's words in the form its slot holds, never the × alone: P54.39a, D561)
                Item::Chip(m, ws) => self.draw_chip(ui, *m, x, w, y, ws.form_for(w)),
                Item::Nbn(ws) => self.draw_nbn_key(ui, x, w, y, w < ws[0]),
                Item::Rec => self.draw_rec_key(ui, x, w, y, rec),
                Item::Review => self.draw_review_key(ui, x, w, y),
                Item::Badge(ws) => {
                    // (the widest form the slot holds)
                    let form = if w >= ws[0] - 0.5 {
                        crate::recording::Badge::Whole
                    } else if w >= ws[1] - 0.5 {
                        crate::recording::Badge::Short
                    } else {
                        crate::recording::Badge::Tiny
                    };
                    if let Some(s) = rec
                        && crate::recording::badge_sized(ui, pos2(x, y), s, form).clicked()
                    {
                        self.acts.push("rec:stop".into());
                    }
                }
            }
        }
    }

    /// The keys' row's items, left to right (P54.37: draw_footer measures them before laying out the label line).
    pub(super) fn lamps_items(
        &mut self,
        ui: &egui::Ui,
        rec: Option<crate::recording::Status>,
    ) -> Vec<super::footer_keys::Item> {
        use super::footer_keys::{
            ChipW, Item, Mode, NBN_NAME, NBN_NAME_SHORT, NBN_WAITS, NBN_WAITS_SHORT, NBN_WRONG,
            NBN_WRONG_SHORT, chip_width, key_name_style,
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
        let names: [&[&str]; 2] = if self.nbn {
            [
                &[NBN_NAME, NBN_WAITS, NBN_WRONG],
                &[NBN_NAME_SHORT, NBN_WAITS_SHORT, NBN_WRONG_SHORT],
            ]
        } else {
            [&[NBN_NAME], &[NBN_NAME_SHORT]]
        };
        let nbn_w = names.map(|n| {
            n.iter()
                .map(|s| text::width(&ctx, s, key_name_style(t().caption)))
                .fold(0.0f32, f32::max)
        });
        items.extend([Item::Nbn(nbn_w), Item::Rec, Item::Review]);
        if let Some(s) = rec {
            items.push(Item::Badge(crate::recording::badge_widths(ui, s)));
        }
        items
    }

    /// A mode's chip while it's on (None while it's off): what it says, its colour, what a click sends, its tip and
    /// key.
    fn chip_of(&mut self, m: super::footer_keys::Mode) -> Option<Chip> {
        use super::footer_keys::Mode;
        use super::songsynth::{How, Status};
        Some(match m {
            Mode::Sign => return self.sign_chip(),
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
                    .filter(|_| self.ladder_runs())
                    .and_then(|(a, b)| self.practice.ladders.get(&super::continuous::loop_key(a, b)))
                    .map(|l| l.state())
                    .unwrap_or_default();
                if !rung.is_empty() {
                    name = format!("{name}  \u{b7}  {rung}");
                }
                // (layout A: the footer's LOOP chip went with the keys' row into its label line, so its passes and
                // accuracy are on this chip and its times in the tip, P54.37, D549)
                let mut tip = "Loop  \u{b7}  click: clear it".to_string();
                if self.loop_passes > 0 {
                    name += &format!("  \u{b7}  pass {}", self.loop_passes);
                }
                if let Some(acc) = self.loop_acc {
                    name += &format!("  \u{b7}  {}%", (acc * 100.0).round() as i64);
                }
                if let (Some(la), Some(lb)) = (self.loop_a, self.loop_b) {
                    tip = format!(
                        "Loop {}\u{2013}{}  \u{b7}  click: clear it",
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
                    icon: Icon::X,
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
                    icon: Icon::X,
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
                    icon: Icon::X,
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
                    icon: Icon::X,
                }
            }
        })
    }

    /// A mode's chip in its slot (`x`, `w` wide, at `y`); a click turns the mode off.
    pub(super) fn draw_chip(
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
        // (as tall as its words need with larger text)
        let h = px(CHIP_H).max(qrs_ui::text::line_height(
            ui.ctx(),
            qrs_ui::text::Style::chip(chip.name_col),
        ));
        let r = Rect::from_min_size(pos2(x, y - h / 2.0), vec2(w, h));
        let name = match form {
            Form::Full => &chip.name,
            Form::Short => &chip.short,
            Form::Tag => &chip.tag,
        };
        crate::layoutcheck::shortened(ui.ctx(), r, name, &chip.name);
        let resp = mode_chip(ui, r, m.key(), name, (chip.name_col, chip.col), chip.icon);
        if resp.hovered() {
            self.tip = Some((
                Tip::parse(&chip.tip).keys(chip.key),
                pos2(x, r.min.y - px(4.0)),
                Align2::LEFT_BOTTOM,
            ));
        }
        if resp.clicked() {
            if chip.act == "clear_loop" {
                self.chip_closed = Some(std::time::Instant::now());
            }
            self.acts.push(chip.act.into());
        }
    }

    /// A key has just slid under the pointer where the loop chip's x was.
    pub(super) fn chip_just_closed(&self) -> bool {
        self.chip_closed
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(1))
    }

    /// The note-by-note key (P54.26, D450) in its slot: "note by note" and its lens, a note cut in it; on, lit,
    /// its name lit too, and while the song waits its name says what for ("your note · Enter skips" / "not that
    /// one", as its chip did). A click does what W does.
    fn draw_nbn_key(&mut self, ui: &egui::Ui, x: f32, w: f32, y: f32, short: bool) {
        use super::footer_keys::{
            Glyph, Item, NBN_NAME, NBN_NAME_SHORT, NBN_WAITS, NBN_WAITS_SHORT, NBN_WRONG, NBN_WRONG_SHORT,
            RowKey, row_key,
        };
        let th = t();
        let (name, name_col) = match self.waiting {
            Some(wt) if self.nbn && wt.wrong() > 0.0 => {
                (if short { NBN_WRONG_SHORT } else { NBN_WRONG }, th.miss)
            }
            Some(_) if self.nbn => (if short { NBN_WAITS_SHORT } else { NBN_WAITS }, th.accent_ink),
            _ => (if short { NBN_NAME_SHORT } else { NBN_NAME }, th.accent_ink),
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
        let resp = row_key(ui, x, w, y, &key);
        self.nbn_rect = resp.rect;
        if resp.hovered() {
            let (tip, cap) = if self.nbn {
                (
                    "Note by note is on: the song waits for each note you play  \u{b7}  Enter skips one  \u{b7}  click: off",
                    "W",
                )
            } else {
                ("Note by note: the song waits for each note you play", "W")
            };
            self.tip = Some((
                Tip::parse(tip).keys(cap),
                pos2(x, resp.rect.min.y - px(4.0)),
                Align2::LEFT_BOTTOM,
            ));
        }
        if resp.clicked()
            && !self.chip_just_closed()
            && let Some(act) = Item::Nbn([0.0; 2]).act()
        {
            self.acts.push(act.into());
        }
    }

    /// The rec key (P23.11) in its slot: "rec" and its lens (P54.26: the row's family, a dot cut in it) that does what
    /// R does (record what you hear, pause, resume); recording, lit with the dot a red light in it; paused, lit with
    /// two bars.
    fn draw_rec_key(&mut self, ui: &egui::Ui, x: f32, w: f32, y: f32, rec: Option<crate::recording::Status>) {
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
        let resp = row_key(ui, x, w, y, &key);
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
                Tip::new(tip).keys("R"),
                pos2(x, resp.rect.min.y - px(4.0)),
                Align2::LEFT_BOTTOM,
            ));
        }
        if resp.clicked()
            && !self.chip_just_closed()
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

    /// R1 H4: at every window and text size the sheet shows every row, or scrolls to it: the last one ends at
    /// least 12 points inside its foot.
    #[test]
    fn the_shortcuts_sheet_fits_or_scrolls_at_every_size() {
        for (w, h) in [
            (980.0f32, 574.0f32),
            (1366.0, 768.0),
            (1920.0, 1080.0),
            (3840.0, 2160.0),
        ] {
            let scale = (w / 1400.0).min(h / 820.0).clamp(0.7, 2.2) as f64;
            qrs_ui::units::with_scale(scale, || {
                let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
                // (13 pt words' line heights at the three text sizes, and a size past them)
                for text_k in [1.0f32, 1.12, 1.25, 1.5] {
                    let words = (13.0 * scale as f32 * text_k).floor().max(10.0) * 1.4;
                    let small = (12.0 * scale as f32 * text_k).floor().max(10.0) * 1.4;
                    let s = sheet_layout(area, words, small);
                    let (rows, heads) = tallest();
                    let end = s.top + heads + rows * s.row + px(34.0) + more_rows() as f32 * s.mrow;
                    assert!(
                        end - s.most <= s.card.max.y - SHEET_FOOT + 0.5,
                        "{w} x {h}, text {text_k}: the last row ends {} inside",
                        s.card.max.y - (end - s.most)
                    );
                    assert!(area.contains_rect(s.card));
                    assert!(s.row >= words && s.mrow >= small, "rows run into each other");
                }
            });
        }
    }

    #[test]
    fn every_group_has_a_column() {
        let n: usize = columns().iter().map(|c| c.len()).sum();
        assert_eq!(n, SHORTCUTS.len());
        // (P54.13, D442: the sheet about 50 rows, the main groups about 30; no key listed twice. P54.28, D472:
        // the Teacher's two keys in More, which is then three columns of eight and no taller; R2 low 13: F2 and F11,
        // a ninth row, which the sheet's own layout test keeps inside its card; P63.7: F3 is in it too)
        let main: usize = SHORTCUTS.iter().map(|g| g.1.len()).sum();
        assert!(main <= 34 && main + MORE.len() <= 58, "{main} + {}", MORE.len());
        let mut all: Vec<(&str, &str)> = SHORTCUTS.iter().flat_map(|g| g.1.iter().copied()).collect();
        all.extend(MORE.iter().copied());
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), n);
    }
}

#[cfg(test)]
mod chip_tests {
    use super::*;

    /// D1053 (R3 M10): the red alert chip's words are at least 4.5:1 on it in every theme.
    #[test]
    fn the_red_chip_reads_in_every_theme() {
        let lum = |c: Color32| {
            let l = |v: u8| {
                let v = f64::from(v) / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
        };
        for name in qrs_ui::theme::ThemeName::ALL {
            let th = name.palette();
            let (under, wash) = red_chip_fill(th);
            let ground = qrs_ui::raster::mix(under, th.miss, wash);
            let (a, b) = (lum(th.miss), lum(ground));
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(ratio >= 4.5, "{name:?}: {ratio:.2}");
        }
    }
}
