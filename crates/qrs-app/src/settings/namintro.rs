//! The NAM intro (new in quickRS, P54.16, D312): one page's words and picture for the first run's "NAM captures" extra
//! and Settings › Tone › NAM captures' first step, and the TONE3000 key block both show where a pick needs a key. The
//! picture is drawn here, not baked: one of our amp faces, the NAM glyph between waves, the silver capture unit with
//! its badge, in a card with the intro's soft violet edge (`capmark::hero_edge`, used nowhere else), in every theme.

use eframe::egui;
use egui::{Align2, Painter, Pos2, Rect, Stroke, Ui, pos2, vec2};
use qrs_audio::board::Block;
use qrs_ui::capmark;
use qrs_ui::paint;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle};

use super::library::text_box;
use crate::captures::tone3000;

/// The page's title (the badge goes before it).
pub const TITLE: &str = "Play through real amps";

/// What a capture is, first.
pub const LEAD: &str = "A NAM capture is a recording of a real amp or pedal. Someone played test sounds through the \
     real thing, and a small neural network learnt how it answers: how it breaks up when you dig in and cleans up when \
     you back off. quickRS plays that file in place of its own model.";

/// Why it's worth it: a bold line and what it means.
pub const POINTS: [(&str, &str); 3] = [
    (
        "Your songs use them.",
        "When a song's tone names gear you have a capture of, it plays through the capture.",
    ),
    (
        "Thousands are free on TONE3000.",
        // (the account and key said up front, not a surprise on the next page, P54.13)
        if crate::captures::tone3000::BUILT_IN.is_some() {
            "You choose them there (a free account, the first time); quickRS downloads the ones you pick."
        } else {
            "You choose them there; the first time needs a free account and a key from it (about 2 minutes)."
        },
    ),
    (
        "Already have .nam files?",
        "Add a whole folder at once, or copy them into your captures folder.",
    ),
];

/// The cost, in one quiet line.
pub const QUIET: &str =
    "quickRS's models play every song without any. Each capture uses about a fifth of a CPU core.";

/// The badge and the title after it; returns the bottom.
pub fn title(p: &Painter, at: Pos2, size: f32, max_w: f32) -> f32 {
    let st = Style::new(size, 800, t().text);
    let lh = text::line_height(p.ctx(), st);
    let b = capmark::badge(
        p,
        pos2(at.x, at.y + lh / 2.0),
        Align2::LEFT_CENTER,
        (size * 0.72).max(18.0),
    );
    let r = text::draw(
        p,
        TITLE,
        pos2(b.max.x + px(14.0), at.y),
        Align2::LEFT_TOP,
        st,
        Some(max_w - (b.max.x + px(14.0) - at.x)),
    );
    r.max.y.max(b.max.y)
}

/// The words: what it is, the three points, the cost; `w` wide from `x`, from `y`. Returns the bottom.
pub fn words(p: &Painter, x: f32, y: f32, w: f32, size: f32) -> f32 {
    lay(p, x, y, w, size, true, true)
}

/// `words` kept above `max_y`, for a page whose keys come first (D1052): smaller, then without the cost's line.
pub fn words_above(p: &Painter, x: f32, y: f32, w: f32, size: f32, max_y: f32) -> f32 {
    let steps = [(0.0, true), (1.0, true), (2.0, true), (2.0, false)];
    let (less, quiet) = steps
        .into_iter()
        .find(|&(less, quiet)| lay(p, x, y, w, size - less, quiet, false) <= max_y)
        .unwrap_or((3.0, false));
    lay(p, x, y, w, size - less, quiet, true)
}

fn lay(p: &Painter, x: f32, y: f32, w: f32, size: f32, quiet: bool, draw: bool) -> f32 {
    let th = t();
    let ctx = p.ctx().clone();
    let body = Style::new(size, 500, th.text_2);
    let mut y = y;
    let line_of = |s: &str, at: Pos2, st: Style, max_w: Option<f32>| {
        if draw {
            text::draw(p, s, at, Align2::LEFT_TOP, st, max_w).max.y
        } else {
            at.y + text::line_height(&ctx, st)
        }
    };
    for line in text::wrap(&ctx, LEAD, body, w) {
        y = line_of(&line, pos2(x, y), body, None);
    }
    y += px(14.0);
    let bold = Style::new(size, 700, th.text);
    let rest = Style::new(size - 1.0, 500, th.text_2);
    let ind = px(20.0);
    for (b, r) in POINTS {
        let lh = text::line_height(&ctx, bold);
        if draw {
            paint::dot(p, pos2(x + px(5.0), y + lh / 2.0), px(3.0), th.text_3);
        }
        y = line_of(b, pos2(x + ind, y), bold, Some(w - ind)) + px(1.0);
        for line in text::wrap(&ctx, r, rest, w - ind) {
            y = line_of(&line, pos2(x + ind, y), rest, None);
        }
        y += px(9.0);
    }
    if quiet {
        y += px(4.0);
        let q = Style::new(size - 2.0, 500, th.caption);
        for line in text::wrap(&ctx, QUIET, q, w) {
            y = line_of(&line, pos2(x, y), q, None);
        }
    }
    y
}

/// The picture: a real amp, the glyph (test sounds, learnt), the capture unit; under them how to compare. In a card
/// with the intro's violet edge. Fits `r` (any size from about 360 x 220).
pub fn art(p: &Painter, r: Rect) {
    let th = t();
    paint::card(p, r, 22.0, false);
    capmark::hero_edge(p, r, px(22.0), px(1.5));
    let pad = px(22.0);
    let inner = r.shrink(pad);
    // the strip at the foot: MODELLED | NAM, and what it's for
    let strip_h = px(34.0);
    let strip = Rect::from_min_size(
        pos2(inner.min.x, inner.max.y - strip_h),
        vec2(inner.width(), strip_h),
    );
    let stage = Rect::from_min_max(inner.min, pos2(inner.max.x, strip.min.y - px(14.0)));
    let cap_h = px(40.0);
    // (the faces' row as tall as the faces need, the row and its words centred in the stage)
    let gw = (stage.width() * 0.26).min(px(150.0));
    let side = (stage.width() - gw) / 2.0;
    let row_h = (side * 0.62).min(stage.height() - cap_h).max(px(40.0));
    let top = stage.min.y + ((stage.height() - row_h - cap_h) / 2.0).max(0.0);
    let faces = Rect::from_min_size(pos2(stage.min.x, top), vec2(stage.width(), row_h));
    // three slots: amp, glyph, capture
    let slot = |i: usize| -> Rect {
        let x = match i {
            0 => faces.min.x,
            1 => faces.min.x + side,
            _ => faces.min.x + side + gw,
        };
        Rect::from_min_size(
            pos2(x, faces.min.y),
            vec2(if i == 1 { gw } else { side }, faces.height()),
        )
    };
    let face_in = |s: Rect, b: &Block| -> Rect {
        let fs = crate::pedalfaces::board_size(b);
        // (room at the sides for the arrows)
        let k = ((s.width() - px(44.0)) / fs.x).min((s.height() - px(10.0)) / fs.y);
        Rect::from_center_size(s.center(), fs * k)
    };
    let amp = Block::of("amp_chime").or_else(|| Block::of("amp_tweed"));
    let mut cap = Block::of("amp_nam");
    if let Some(c) = cap.as_mut() {
        c.on = false;
    }
    let mut ends = [slot(0).center(), slot(2).center()];
    if let Some(b) = amp {
        let fr = face_in(slot(0), &b);
        crate::pedalfaces::miniature(p, fr, &b, f32::MAX);
        ends[0] = pos2(fr.max.x, fr.center().y);
    }
    if let Some(b) = cap {
        let fr = face_in(slot(2), &b);
        crate::pedalfaces::miniature(p, fr, &b, f32::MAX);
        let h = (fr.height() * 0.2).clamp(px(16.0), px(26.0));
        capmark::on_face(
            p,
            pos2(fr.max.x - fr.width() * 0.06, fr.min.y + fr.height() * 0.14),
            Align2::RIGHT_TOP,
            h,
            false,
        );
        ends[1] = pos2(fr.min.x, fr.center().y);
    }
    // the glyph, big, between two arrows
    let g = slot(1);
    let gc = g.center();
    let gs = (g.width() * 0.34).min(g.height() * 0.42);
    p.circle_filled(gc, gs * 1.05, capmark::tint());
    p.circle_stroke(gc, gs * 1.05, Stroke::new(px(1.0).max(1.0), capmark::edge()));
    capmark::glyph(p, gc, gs * 0.9, capmark::ink());
    let line = Stroke::new(px(1.5).max(1.0), th.text_3);
    let arrow = |a: Pos2, b: Pos2| {
        if b.x - a.x < px(12.0) {
            return;
        }
        p.line_segment([a, b], line);
        let h = px(6.0);
        p.line_segment([b, b + vec2(-h, -h * 0.7)], line);
        p.line_segment([b, b + vec2(-h, h * 0.7)], line);
    };
    arrow(
        pos2(ends[0].x + px(8.0), gc.y),
        pos2(gc.x - gs * 1.05 - px(8.0), gc.y),
    );
    arrow(
        pos2(gc.x + gs * 1.05 + px(8.0), gc.y),
        pos2(ends[1].x - px(8.0), gc.y),
    );
    // what each is
    let cy = faces.max.y + px(6.0);
    for (i, (top, sub)) in [
        ("A real amp", "played, recorded"),
        ("Learnt", "neural net"),
        ("Plays like it", "in quickRS"),
    ]
    .into_iter()
    .enumerate()
    {
        let s = slot(i);
        let tr = text::draw(
            p,
            top,
            pos2(s.center().x, cy),
            Align2::CENTER_TOP,
            Style::new(13.0, 700, if i == 1 { capmark::ink() } else { th.text }),
            Some(s.width()),
        );
        text::draw(
            p,
            sub,
            pos2(s.center().x, tr.max.y + px(1.0)),
            Align2::CENTER_TOP,
            Style::new(11.5, 500, th.caption),
            Some(s.width()),
        );
    }
    // quickRS's gear and theirs, both in the amp room
    p.hline(
        strip.min.x..=strip.max.x,
        strip.min.y - px(7.0),
        (1.0, th.divider),
    );
    let pill_h = px(24.0);
    let cy = strip.center().y + px(3.0);
    let st = Style::caps(10.5, th.caption);
    let mw = text::width(p.ctx(), "QUICKRS", st) + px(20.0);
    let m = Rect::from_min_size(pos2(strip.min.x, cy - pill_h / 2.0), vec2(mw, pill_h));
    paint::inset(p, m, Some(pill_h / 2.0), 1.5, paint::Fill::Base);
    text::caps(
        p,
        "QUICKRS",
        m.center(),
        10.5,
        th.caption,
        Align2::CENTER_CENTER,
        None,
    );
    let nb = capmark::badge_lit(p, pos2(m.max.x + px(6.0), cy), Align2::LEFT_CENTER, 22.0);
    text::draw(
        p,
        "side by side in the amp room",
        pos2(nb.max.x + px(14.0), cy),
        Align2::LEFT_CENTER,
        Style::new(12.0, 500, th.caption),
        Some((strip.max.x - nb.max.x - px(14.0)).max(px(20.0))),
    );
}

/// The heading of a list or card about captures: the badge, then the words in small caps. Returns the y under it.
pub fn heading(p: &Painter, title: &str, x: f32, y: f32) -> f32 {
    let th = t();
    let r = text::caps(
        p,
        title,
        pos2(x + capmark::badge_width(p.ctx(), 18.0) + px(10.0), y),
        12.0,
        th.caption,
        Align2::LEFT_TOP,
        None,
    );
    capmark::badge(p, pos2(x, r.center().y), Align2::LEFT_CENTER, 18.0);
    r.max.y + px(12.0)
}

/// What the key block asks the page to do.
pub enum KeyAct {
    /// Open TONE3000's settings page (where keys are made).
    Site,
    /// Save this key (already cleaned: `tone3000::clean_key`).
    Save(String),
}

/// The TONE3000 key, asked for where a pick needs it (D313): three short steps, the page's button, a box to paste it
/// in and Save. `id` keeps two blocks' boxes apart. Returns the bottom, what was pressed, and where the page key,
/// the box and Save are (the last only while it can be pressed), for Settings' cursor.
pub fn key_block(
    ui: &mut Ui,
    id: &str,
    x: f32,
    y: f32,
    w: f32,
    key_in: &mut String,
) -> (f32, Option<KeyAct>, [Option<Rect>; 3]) {
    let th = t();
    let ctx = ui.ctx().clone();
    let p = ui.painter().clone();
    let mut act = None;
    let mut y = y;
    let head = Style::new(14.0, 700, th.text);
    y = text::draw(
        &p,
        "First, a free key from your TONE3000 account (once)",
        pos2(x, y),
        Align2::LEFT_TOP,
        head,
        Some(w),
    )
    .max
    .y + px(8.0);
    let step = Style::new(13.0, 500, th.text_2);
    for (n, s) in [
        "Open TONE3000 and sign in (a free account).",
        "In Settings › API Keys, press Create and copy the publishable key (t3k_pub_…).",
        "Paste it here. It's a public id, not a password.",
    ]
    .into_iter()
    .enumerate()
    {
        text::draw(
            &p,
            &format!("{}", n + 1),
            pos2(x + px(2.0), y),
            Align2::LEFT_TOP,
            Style::new(13.0, 800, th.accent_ink),
            None,
        );
        for line in text::wrap(&ctx, s, step, w - px(22.0)) {
            y = text::draw(&p, &line, pos2(x + px(22.0), y), Align2::LEFT_TOP, step, None)
                .max
                .y;
        }
        y += px(4.0);
    }
    y += px(6.0);
    let bh = px(40.0);
    let style = ButtonStyle {
        size: 13.0,
        r: Some(12.0),
        ..Default::default()
    };
    let ow = widgets::button_width(&ctx, "Open TONE3000", "", 13.0, false);
    let sw = widgets::button_width(&ctx, "Save key", "", 13.0, false);
    let fw = (w - ow - sw - px(24.0)).clamp(px(160.0), px(380.0));
    let o = Rect::from_min_size(pos2(x, y), vec2(ow, bh));
    if widgets::button(ui, o, ("t3k-site", id), "Open TONE3000", "", style).clicked() {
        act = Some(KeyAct::Site);
    }
    let fr = Rect::from_min_size(pos2(o.max.x + px(12.0), y), vec2(fw, bh));
    let resp = text_box(ui, fr, &format!("t3k-{id}"), key_in, "t3k_pub_\u{2026}");
    let clean = tone3000::clean_key(key_in);
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let sr = Rect::from_min_size(pos2(fr.max.x + px(12.0), y), vec2(sw, bh));
    let save = widgets::button(
        ui,
        sr,
        ("t3k-save", id),
        "Save key",
        "",
        ButtonStyle {
            enabled: clean.is_some(),
            primary: clean.is_some(),
            ..style
        },
    )
    .clicked();
    let save_at = clean.is_some().then_some(sr);
    if (save || enter)
        && let Some(k) = clean
    {
        act = Some(KeyAct::Save(k));
    }
    y += bh + px(6.0);
    if !key_in.trim().is_empty() && tone3000::clean_key(key_in).is_none() {
        y = text::draw(
            &p,
            "That isn't the publishable key: it starts t3k_pub_ (not the secret t3k_cs_ one)",
            pos2(x, y),
            Align2::LEFT_TOP,
            Style::new(12.0, 600, th.warn),
            Some(w),
        )
        .max
        .y;
    }
    (y, act, [Some(o), Some(fr), save_at])
}

/// The key block's act, done: the page opened, or the key saved to config.json (`tone3000_client_id`). Returns what
/// to say.
pub fn do_key_act(st: &mut crate::state::AppState, act: KeyAct) -> Option<String> {
    match act {
        KeyAct::Site => {
            crate::update::open_url(tone3000::KEYS_PAGE);
            None
        }
        KeyAct::Save(k) => {
            st.config.set(super::nam::KEY_T3K, k);
            st.save_config();
            Some("Key saved: TONE3000 is ready".into())
        }
    }
}
