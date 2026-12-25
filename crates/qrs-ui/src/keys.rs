//! Solid keys: a key's face (the quiet well, or the glass plate for the main action), keys cut from a material, key
//! caps engraved into a key, graphite thumbs, cut-gem round keys, the jewel lamp (new in quickRS: note by note's
//! switch). Port of rsplay/neu.py (`_make_mat_key`, `_make_engraved`, `keycap`, `thumb`,
//! `_make_gem`, `gem_key`, `_label`). The numpy recipes are run the same way (f32 masks); what the Python app
//! draws with pygame (the gems' facets, shadows and glow, the thumbs' smoothscale) goes through
//! crate::raster::pg, pygame's own routines.

use egui::{Align, Align2, Color32, Painter, Pos2, Rect};

use crate::material::{Mat, sheet64};
use crate::paint::{PxRect, Store, blit, inset_px, ipx, key_of, pt, pxr, radius_px, sc, texture};
use crate::raster::pg::{self, Surf};
use crate::raster::{Image, Layers, Mask, rgbf};
use crate::text::{self, Style};
use crate::theme::{self, IVORY_KBD, t};

/// The key's two shadows (or the one of a pressed key).
fn key_shadows(l: &mut Layers, shape: &Mask, pressed: bool, s: f64) {
    let th = t();
    let a = th.keysh_a;
    if pressed {
        l.over_c(
            th.key_sh,
            &shape
                .blur((pxr(1.0, s) as f32).max(0.6))
                .shift(0, pxr(1.0, s).max(1))
                .scale(a),
        );
    } else {
        l.over_c(
            th.key_sh,
            &shape
                .blur((pxr(4.0, s) as f32).max(0.8))
                .shift(0, pxr(4.0, s))
                .scale(a * 0.75),
        );
        l.over_c(
            th.key_sh,
            &shape
                .blur((pxr(0.6, s) as f32).max(0.5))
                .shift(0, pxr(1.0, s).max(1))
                .scale(a),
        );
    }
}

/// The margin round a key's surface: `px(10)`.
fn key_margin(s: f64) -> i32 {
    pxr(10.0, s)
}

/// A key's body (no label) at rect: ivory, or the accent when it's the main action.
pub fn key_face(p: &Painter, rect: Rect, r: Option<f32>, accent: bool, pressed: bool) {
    key_face_px(
        p,
        PxRect::of(rect, p.pixels_per_point()),
        r.map(f64::from),
        accent,
        pressed,
    );
}

/// `key_face` on a rect in whole pixels.
pub(crate) fn key_face_px(p: &Painter, pr: PxRect, r: Option<f64>, accent: bool, pressed: bool) {
    let ppp = p.pixels_per_point();
    if pr.w < 2 || pr.h < 2 {
        return;
    }
    // the main action (accent) a glass plate with the room in it (P34.5; a square key is a disc), any other key the
    // quiet well (P37.3, D110)
    if accent {
        crate::glass::primary(p, pr.to_rect(ppp), crate::glass::State::of(false, pressed));
    } else {
        crate::quiet::key_px(p, pr, r, crate::quiet::State::of(pressed, pressed));
    }
}

fn make_mat_key(w: usize, h: usize, rr: i32, mat: Mat, pressed: bool, seed: u32, s: f64) -> Image {
    let mt = mat.get();
    let m = key_margin(s);
    let (cw, ch) = (w + 2 * m as usize, h + 2 * m as usize);
    let shape = Mask::rrect(w as f32, h as f32, rr as f32, m as f32, m as f32, cw, ch);
    let mut l = Layers::new(cw, ch);
    key_shadows(&mut l, &shape, pressed, s);
    let sh = sheet64(mat, s);
    // each key cut from its own part of the sheet
    let ox = (((seed * 97) % 220) as f64 * s) as i64;
    let oy = (((seed * 53) % 90) as f64 * s) as i64;
    let mut face = Vec::with_capacity(cw * ch);
    let over = |img: [f32; 3], color: [f32; 3], alpha: f32| -> [f32; 3] {
        let a = alpha.clamp(0.0, 1.0);
        std::array::from_fn(|i| img[i] * (1.0 - a) + color[i] * a)
    };
    let f3 = |c: [u8; 3]| [c[0] as f32, c[1] as f32, c[2] as f32];
    for y in 0..ch {
        let ys = (y as f32 - m as f32) / h.max(1) as f32;
        let yc = ys.clamp(0.0, 1.0);
        for x in 0..cw {
            let xs = (x as f32 - m as f32) / w.max(1) as f32;
            let mut c = sh.at(x as i64 - m as i64 + ox, y as i64 - m as i64 + oy);
            if let Some((c0, c1, ta)) = mt.tint {
                // aluminium: a little lighter at the top, cooler at the bottom
                let (c0, c1) = (f3(c0), f3(c1));
                c = std::array::from_fn(|i| c[i] * (1.0 - ta) + (c0[i] + (c1[i] - c0[i]) * yc) * ta);
            }
            if let Some((vc, v0, v1)) = mt.veil {
                c = over(c, f3(vc), v0 + (v1 - v0) * yc); // darker toward the bottom, so the labels read
            }
            if let Some((x0, xp, x1, sa)) = mt.sheen {
                let v = if xs < xp {
                    (xs - x0) / (xp - x0)
                } else {
                    (x1 - xs) / (x1 - xp)
                };
                c = over(c, [255.0; 3], v.clamp(0.0, 1.0) * sa);
            }
            let (gc, ga, (gw, gh), gend) = mt.gloss;
            c = over(
                c,
                f3(gc),
                (1.0 - ((xs - 0.5) / gw).hypot(ys / gh) / gend).clamp(0.0, 1.0) * ga,
            );
            face.push(c);
        }
    }
    l.over_img(&face, &shape);
    let (ic, ia) = mt.inner;
    let rising = shape
        .shift(0, -pxr(5.0, s))
        .map(|v| 1.0 - v)
        .blur((pxr(3.5, s) as f32).max(0.6));
    l.over(f3(ic), &rising.map(|v| v.clamp(0.0, 1.0)).times(&shape).scale(ia));
    let ed = pxr(if pressed { 1.0 } else { 3.0 }, s).max(1);
    l.over(f3(mt.edge), &shape.minus(&shape.shift(0, -ed)));
    let (rc, ra) = mt.rim;
    l.over(f3(rc), &shape.minus(&shape.shift(0, 1)).scale(ra));
    l.image(None)
}

/// `mat_key` on a rect in whole pixels.
pub(crate) fn mat_key_px(p: &Painter, pr: PxRect, mat: Mat, r: Option<f64>, pressed: bool, seed: u32) {
    let ppp = p.pixels_per_point();
    let s = sc(ppp);
    if pr.w < 2 || pr.h < 2 {
        return;
    }
    let rr = radius_px(pr.w, pr.h, r, ppp);
    let key = key_of((
        "mat",
        mat,
        pr.w,
        pr.h,
        rr,
        pressed,
        seed,
        theme::generation(),
        s.to_bits(),
    ));
    let m = key_margin(s);
    let (tex, size) = texture(p.ctx(), Store::Small, key, || {
        make_mat_key(pr.w as usize, pr.h as usize, rr, mat, pressed, seed, s)
    });
    blit(p, tex, size, (pr.x - m) as f32, (pr.y - m) as f32, Color32::WHITE);
}

/// How a key cap sits: sunk into the material, or engraved into a key's face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CapOn {
    Material,
    Ivory,
    Accent,
    /// engraved as on the accent, into a fill that isn't a key (stays so on the glass look: the RS Highway pill)
    Fill,
    /// tortoiseshell or abalone
    Dark,
    /// aluminium
    Metal,
}

impl CapOn {
    pub fn for_mat(mat: Mat) -> CapOn {
        if mat.get().light {
            CapOn::Metal
        } else {
            CapOn::Dark
        }
    }

    fn engrave(self) -> Option<([f32; 3], f32, f32, f32)> {
        match self {
            CapOn::Material => None,
            CapOn::Ivory => Some(([80.0, 60.0, 30.0], 0.07, 0.3, 0.7)),
            CapOn::Accent | CapOn::Fill => Some(([90.0, 50.0, 0.0], 0.1, 0.38, 0.4)),
            CapOn::Dark => Some(([0.0, 0.0, 0.0], 0.28, 0.4, 0.12)),
            CapOn::Metal => Some(([40.0, 40.0, 60.0], 0.07, 0.28, 0.7)),
        }
    }

    fn ink(self) -> Color32 {
        match self {
            CapOn::Material => t().text_2,
            CapOn::Ivory => IVORY_KBD,
            CapOn::Accent | CapOn::Fill => Color32::from_rgb(90, 52, 0),
            CapOn::Dark => Color32::from_rgb(236, 228, 218),
            CapOn::Metal => Color32::from_rgb(61, 70, 82),
        }
    }
}

fn make_engraved(w: usize, h: usize, rr: i32, kind: CapOn) -> Image {
    let m = Mask::rrect_full(w, h, rr as f32);
    let (tint, a_fill, a_dark, a_light) = kind.engrave().unwrap_or(([0.0; 3], 0.0, 0.0, 0.0));
    let mut l = Layers::new(w, h);
    l.over(tint, &m.scale(a_fill));
    l.over(tint, &m.minus(&m.shift(1, 1)).scale(a_dark));
    l.over([255.0; 3], &m.minus(&m.shift(-1, -1)).scale(a_light));
    l.image(None)
}

/// A rect `w` x `h` (pixels) placed by pygame's `setattr(rect, anchor, (x, y))` (x, y whole pixels).
pub(crate) fn anchored(anchor: Align2, x: i32, y: i32, w: i32, h: i32) -> PxRect {
    let rx = match anchor.x() {
        Align::Min => x,
        Align::Center => x - w / 2,
        Align::Max => x - w,
    };
    let ry = match anchor.y() {
        Align::Min => y,
        Align::Center => y - h / 2,
        Align::Max => y - h,
    };
    PxRect { x: rx, y: ry, w, h }
}

/// A key's name as its cap shows it (P54.19, D320): Shift, Enter and Backspace as their keyboard glyphs (⇧ ↵ ⌫), Tab
/// the word (⇥ on a Mac), long names short (Del, Esc, PgUp, PgDn), on a Mac ⌘ and ⌥ for Ctrl and Alt; a glyph the
/// fonts lack (`has`) stays a word. Everything else as written.
pub fn cap_name(key: &str, mac: bool, has: impl Fn(char) -> bool) -> String {
    let glyph = |c: char, word: &str| if has(c) { c.to_string() } else { word.to_string() };
    match key {
        "Shift" | "SHIFT" | "\u{21e7}" => glyph('\u{21e7}', "Shift"),
        "Enter" | "Return" | "ENTER" | "\u{21b5}" => glyph('\u{21b5}', "Enter"),
        "Backspace" | "\u{232b}" => glyph('\u{232b}', "Bksp"),
        "Tab" | "TAB" if mac => glyph('\u{21e5}', "Tab"),
        "TAB" => "Tab".into(),
        "Delete" => "Del".into(),
        "Escape" => "Esc".into(),
        "PageUp" => "PgUp".into(),
        "PageDown" => "PgDn".into(),
        "Left" | "ArrowLeft" => "\u{2190}".into(),
        "Right" | "ArrowRight" => "\u{2192}".into(),
        "Up" | "ArrowUp" => "\u{2191}".into(),
        "Down" | "ArrowDown" => "\u{2193}".into(),
        "Ctrl" | "CTRL" | "Cmd" if mac => glyph('\u{2318}', "Cmd"),
        "Alt" | "ALT" | "Option" if mac => glyph('\u{2325}', "Opt"),
        k => k.into(),
    }
}

/// A modifier key's name (as written, before [`cap_name`]).
fn is_modifier(k: &str) -> bool {
    matches!(
        k,
        "Ctrl"
            | "CTRL"
            | "Cmd"
            | "Shift"
            | "SHIFT"
            | "\u{21e7}"
            | "Alt"
            | "ALT"
            | "Option"
            | "\u{2318}"
            | "\u{2325}"
    )
}

/// The room between a word and the key cap after it in a toast or a key's flash (P54.20, D343: the cap sat on the
/// word's last letter).
pub const WORD_CAP_GAP: f32 = 8.0;

/// Whether a toast's tail names a key ("V", "Ctrl S", "F2", "Shift ↑"): such a tail is drawn as a key cap after the
/// words, a gap between (P54.20, D343), not as accent text run on from them. Lower-case words, numbers and sentences
/// ("1 s", "off", "  ·  in Presets") are text.
pub fn is_key_label(tail: &str) -> bool {
    let toks: Vec<&str> = tail.split_whitespace().collect();
    let Some((last, mods)) = toks.split_last() else {
        return false;
    };
    let key = |k: &str| {
        let mut cs = k.chars();
        match (cs.next(), cs.next()) {
            (Some(c), None) => {
                c.is_ascii_uppercase() || matches!(c, '=' | '[' | ']' | '\\' | '←' | '→' | '↑' | '↓' | '−')
            }
            _ => {
                matches!(
                    k,
                    "Space"
                        | "Esc"
                        | "Tab"
                        | "Enter"
                        | "Home"
                        | "End"
                        | "PgUp"
                        | "PgDn"
                        | "Del"
                        | "Backspace"
                ) || k
                    .strip_prefix('F')
                    .and_then(|n| n.parse::<u8>().ok())
                    .is_some_and(|n| (1..=12).contains(&n))
            }
        }
    };
    mods.iter().all(|m| is_modifier(m)) && (key(last) || (mods.is_empty() && is_modifier(last)))
}

/// Whether every word of `s` is a key's name: a shortcut to draw as caps, alternatives and ranges among them ("Ctrl S",
/// "PgUp PgDn", "Shift ← →", "7 8", "1-4"), not words.
pub fn is_shortcut(s: &str) -> bool {
    let part = |k: &str| {
        let mut cs = k.chars();
        match (cs.next(), cs.next()) {
            (Some(c), None) => !c.is_lowercase() && c != '\u{b7}',
            _ => is_modifier(k) || is_key_label(k),
        }
    };
    let token = |k: &str| {
        part(k)
            || k.split_once('-')
                .is_some_and(|(a, b)| [a, b].iter().all(|n| n.parse::<u8>().is_ok()))
            || (k.contains('+') && k.split('+').all(|x| x.is_empty() || part(x)))
    };
    let mut toks = s.split_whitespace().peekable();
    toks.peek().is_some() && toks.all(token)
}

/// A tooltip's second part as (its shortcut, its words): "Ctrl S" is all shortcut, "double-click: off" all words,
/// "1-4 · double-click to name" some of each.
pub fn shortcut_and_words(s: &str) -> (&str, &str) {
    if is_shortcut(s) {
        return (s, "");
    }
    match s.split_once(" \u{b7} ") {
        Some((k, rest)) if is_shortcut(k) => (k.trim(), rest.trim()),
        _ => ("", s.trim()),
    }
}

/// A shortcut's caps: each a chord's keys, as its cap shows them (P54.19, D320). One cap is keys pressed together;
/// keys written side by side are alternatives, a cap each ("7 8", "PgUp PgDn", "← →"), and the modifiers written
/// before them go with each ("Shift ← →" is ⇧← or ⇧→; "Ctrl , ." is Ctrl+, or Ctrl+.). A token with pluses
/// ("Ctrl+S", "Shift+Enter", "Ctrl++" the plus key) is one chord. Modifiers alone ("Shift") are one cap.
pub fn cap_chords(label: &str, mac: bool, has: impl Fn(char) -> bool) -> Vec<Vec<String>> {
    let name = |k: &str| cap_name(k, mac, &has);
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut mods: Vec<&str> = Vec::new();
    let mut keyed = false;
    for tok in label.split_whitespace() {
        if tok.chars().count() > 1 && tok.contains('+') {
            let (head, plus) = match tok.strip_suffix("++") {
                Some(h) => (h, true),
                None => (tok, false),
            };
            let mut chord: Vec<String> = mods.iter().map(|m| name(m)).collect();
            chord.extend(head.split('+').filter(|k| !k.is_empty()).map(name));
            if plus {
                chord.push("+".into());
            }
            out.push(chord);
            keyed = true;
        } else if is_modifier(tok) && !keyed {
            mods.push(tok);
        } else {
            let mut chord: Vec<String> = mods.iter().map(|m| name(m)).collect();
            chord.push(name(tok));
            out.push(chord);
            keyed = true;
        }
    }
    if !keyed && !mods.is_empty() {
        out.push(mods.iter().map(|m| name(m)).collect());
    }
    out
}

/// Every key name a shortcut's caps show, in order (see [`cap_chords`]).
pub fn cap_keys(label: &str, mac: bool, has: impl Fn(char) -> bool) -> Vec<String> {
    cap_chords(label, mac, has).into_iter().flatten().collect()
}

/// The text size of a cap's lettering for a cap of `size`.
fn cap_text(size: f32) -> f32 {
    size
}

/// A key name's style on a cap: a glyph from the symbol font (⌫ ⇥ ⌘ ⌥, thin and small beside Manrope) a third
/// larger, Manrope's arrows and ↵ (small beside its capitals) a fifth larger.
fn part_style(st: Style, k: &str) -> Style {
    let grow = if k.chars().any(|c| !text::manrope_has(c)) {
        1.35
    } else if matches!(k, "\u{2190}" | "\u{2192}" | "\u{2191}" | "\u{2193}" | "\u{21b5}") {
        1.2
    } else {
        1.0
    };
    Style {
        size: st.size * grow,
        ..st
    }
}

const SHIFT: char = '\u{21e7}';
const SHIFT_STR: &str = "\u{21e7}";

/// The drawn ⇧ for lettering in `st`: (width, height, stroke) in pixels. The symbol fonts' ⇧ is thin and small beside
/// Manrope at 10-12 px, so the cap draws its own: a hollow arrow as tall as a capital, the stroke a ninth of the em.
fn shift_glyph(ctx: &egui::Context, st: Style) -> (i32, i32, f32) {
    let em = (text::quantize(st.size, ctx.pixels_per_point()) * ctx.pixels_per_point()).round();
    let h = (em * 0.74).round() as i32;
    let w = (em * 0.74).round() as i32 | 1;
    (w, h, (em / 9.0).max(1.0))
}

/// Draw the ⇧ with its left at `x` px and its foot on the baseline `base` (points).
fn draw_shift(p: &Painter, x: i32, base: f32, st: Style) {
    let ppp = p.pixels_per_point();
    let (w, h, sw) = shift_glyph(p.ctx(), st);
    let (w, h) = (w as f32, h as f32);
    let x0 = x as f32 + 0.5;
    let foot = (base * ppp).round() - 0.5;
    let top = foot - h + 0.5;
    let mid = top + h * 0.5;
    let stem = w * 0.22;
    let cx = x0 + (w - 1.0) / 2.0;
    let pts: Vec<Pos2> = [
        (cx, top),
        (x0 + w - 1.0, mid),
        (cx + stem, mid),
        (cx + stem, foot),
        (cx - stem, foot),
        (cx - stem, mid),
        (x0, mid),
    ]
    .iter()
    .map(|&(a, b)| Pos2::new(a / ppp, b / ppp))
    .collect();
    p.add(egui::Shape::closed_line(
        pts,
        egui::Stroke::new(sw / ppp, st.color),
    ));
}

/// A cap's layout in whole pixels: each key's name and width, the cap's width; `h` is every cap's height.
struct Cap {
    keys: Vec<(String, i32)>,
    w: i32,
}

/// A shortcut's caps in whole pixels, their height, the gap between keys on a cap and between caps.
struct CapLayout {
    caps: Vec<Cap>,
    h: i32,
    gap: i32,
}

impl CapLayout {
    fn w(&self) -> i32 {
        self.caps.iter().map(|c| c.w).sum::<i32>() + self.gap * (self.caps.len() as i32 - 1).max(0)
    }
}

fn cap_layout(ctx: &egui::Context, label: &str, size: f32) -> CapLayout {
    let ppp = ctx.pixels_per_point();
    let s = sc(ppp);
    let st = Style::new(cap_text(size), 700, Color32::WHITE);
    // (keys on a cap at least 3 px apart: at 2 the "Alt" and "0" of "Alt 0" ran together at 980 wide, D573)
    let (pad, gap) = (pxr(4.0, s), pxr(3.0, s).max(3));
    let h = (text::line_height(ctx, st) * ppp).round() as i32;
    // (⇧ is drawn, not set: always there)
    let caps = cap_chords(label, text::mac_keys_shown(), |c| c == SHIFT || text::can_draw(c))
        .into_iter()
        .map(|chord| {
            let keys: Vec<(String, i32)> = chord
                .into_iter()
                .map(|k| {
                    let w = if k == SHIFT_STR {
                        shift_glyph(ctx, st).0
                    } else {
                        (text::width(ctx, &k, part_style(st, &k)) * ppp).round() as i32
                    };
                    (k, w)
                })
                .collect();
            let inner: i32 = keys.iter().map(|k| k.1).sum::<i32>() + gap * (keys.len() as i32 - 1).max(0);
            // a one-letter cap is square
            Cap {
                w: (inner + 2 * pad).max(h),
                keys,
            }
        })
        .collect();
    CapLayout { caps, h, gap }
}

/// A shortcut hint: a small cap for each chord, its keys together on it ("Ctrl ⇧ S", not a cap for each key;
/// alternatives such as "PgUp PgDn" a cap each, 3 px apart; P54.19, D320), the names as [`cap_name`] has them, on one
/// baseline (a symbol-font glyph sits on the words' line), placed by its anchor at `pos`. A cap is the lettering's
/// line high (`size`, at least the text floor), 4 px each side, keys 3 px apart, at least square. Returns the caps'
/// rect.
pub fn keycap(p: &Painter, label: &str, pos: Pos2, anchor: Align2, size: f32, on: CapOn) -> Rect {
    // on a glass key (the dark themes): a thin outline in the key's ink, the name in it (P34.5)
    let glass = matches!(on, CapOn::Ivory | CapOn::Accent);
    let ink = if glass {
        crate::glass::ink(on == CapOn::Accent).gamma_multiply(0.85)
    } else {
        on.ink()
    };
    let st = Style::new(cap_text(size), 700, ink);
    let ctx = p.ctx();
    let ppp = p.pixels_per_point();
    let s = sc(ppp);
    let lay = cap_layout(ctx, label, size);
    let all = anchored(anchor, ipx(pos.x, ppp), ipx(pos.y, ppp), lay.w(), lay.h);
    let mut cx = all.x;
    for cap in &lay.caps {
        let r = PxRect {
            x: cx,
            y: all.y,
            w: cap.w,
            h: lay.h,
        };
        cx += cap.w + lay.gap;
        let rr = pxr(4.0, s).min(r.h / 2);
        if glass {
            // (glass::cap's outline, with the caps' 4 px corners: a full pill crowds the lettering on a cap this low)
            p.rect_stroke(
                r.to_rect(ppp).shrink(0.5),
                rr as f32 / ppp,
                egui::Stroke::new(1.0, ink.gamma_multiply(0.55)),
                egui::StrokeKind::Inside,
            );
        } else if on == CapOn::Material {
            inset_px(p, r, Some(4.0), 1.5, crate::paint::Fill::Base);
        } else {
            let key = key_of(("engraved", r.w, r.h, rr, on));
            let (tex, sz) = texture(ctx, Store::Small, key, || {
                make_engraved(r.w.max(1) as usize, r.h.max(1) as usize, rr, on)
            });
            blit(p, tex, sz, r.x as f32, r.y as f32, Color32::WHITE);
        }
        // the words' baseline, from Manrope's line (the box is its height)
        let base = r.y as f32 / ppp + text::ascent(ctx, "S", st);
        let inner: i32 =
            cap.keys.iter().map(|k| k.1).sum::<i32>() + lay.gap * (cap.keys.len() as i32 - 1).max(0);
        let mut x = r.x + (r.w - inner) / 2;
        for (k, w) in &cap.keys {
            if k == SHIFT_STR {
                draw_shift(p, x, base, st);
            } else {
                let kst = part_style(st, k);
                let top = base - text::ascent(ctx, k, kst);
                text::draw(p, k, Pos2::new(pt(x, ppp), top), Align2::LEFT_TOP, kst, None);
            }
            x += w + lay.gap;
        }
    }
    all.to_rect(ppp)
}

/// [`keycap`]'s width (0 for no key).
pub fn keycap_width(ctx: &egui::Context, label: &str, size: f32) -> f32 {
    if label.trim().is_empty() {
        return 0.0;
    }
    cap_layout(ctx, label, size).w() as f32 / ctx.pixels_per_point()
}

/// A shortcut's keys ("Ctrl S", "PgUp PgDn"): since P54.19 the same as [`keycap`] (kept for its callers).
pub fn keycaps(p: &Painter, keys: &str, pos: Pos2, anchor: Align2, size: f32, on: CapOn) -> Rect {
    keycap(p, keys, pos, anchor, size, on)
}

/// [`keycaps`]' width.
pub fn keycaps_width(ctx: &egui::Context, keys: &str, size: f32) -> f32 {
    keycap_width(ctx, keys, size)
}

/// A thumb's sprite: its face from `top` to `bot`, a gloss of `gloss` (colour, strength) up-left, a rim of `rim`
/// along its lower edge.
fn make_thumb_with(
    d: usize,
    s: f64,
    (top, bot): ([f32; 3], [f32; 3]),
    gloss: ([f32; 3], f32),
    rim: ([f32; 3], f32),
) -> Image {
    let ss = 3usize;
    let m = pxr(6.0, s);
    let n = (d + 2 * m as usize) * ss;
    let c = n as f32 / 2.0;
    let r = (d * ss) as f32 / 2.0;
    let th = t();
    let disc = Mask::from_fn(n, n, |x, y| {
        let dist = (x as f32 + 0.5 - c).hypot(y as f32 + 0.5 - c);
        (r - dist + 0.5 * ss as f32).clamp(0.0, ss as f32) / ss as f32
    });
    let mut l = Layers::new(n, n);
    let a = th.keysh_a;
    l.over_c(
        th.key_sh,
        &disc
            .blur((2.5 * ss as f64 * s) as f32)
            .shift(0, (2.0 * ss as f64 * s) as i32)
            .scale(a * 0.8),
    );
    l.over_c(
        th.key_sh,
        &disc
            .blur(0.6 * ss as f32)
            .shift(0, (ss as f64 * s) as i32)
            .scale(a),
    );
    let mut face = Vec::with_capacity(n * n);
    let mut rimlo = Mask::new(n, n);
    for y in 0..n {
        let yy = y as f32 + 0.5;
        let v = ((yy - (c - r)) / (2.0 * r)).clamp(0.0, 1.0);
        for x in 0..n {
            let xx = x as f32 + 0.5;
            let mut col: [f32; 3] = std::array::from_fn(|i| top[i] + (bot[i] - top[i]) * v);
            let gl = (1.0 - (xx - (c - 0.2 * r)).hypot(yy - (c - 0.44 * r)) / (0.96 * r)).clamp(0.0, 1.0);
            for (ch, g) in col.iter_mut().zip(gloss.0) {
                *ch = *ch * (1.0 - gloss.1 * gl) + g * gloss.1 * gl;
            }
            face.push(col);
            let dist = (xx - c).hypot(yy - c);
            let i = y * n + x;
            rimlo.v[i] = ((dist - (r - 1.5 * ss as f32)) / (1.5 * ss as f32)).clamp(0.0, 1.0)
                * ((yy - c) / r).clamp(0.0, 1.0)
                * disc.v[i];
        }
    }
    l.over_img(&face, &disc);
    l.over(rim.0, &rimlo.scale(rim.1));
    let out = (d + 2 * m as usize) as i32;
    Surf::from_image(&l.image(None)).smoothscale(out, out).image()
}

/// A thumb (a switch's or slider's; graphite, P37.3, D111) `d` points across (`int(d * s)` pixels, at least 6)
/// centred on `int(center)`. Returns its rect.
pub fn thumb(p: &Painter, center: Pos2, d: f32) -> Rect {
    let ppp = p.pixels_per_point();
    quiet_thumb_px(p, ipx(center.x, ppp), ipx(center.y, ppp), ipx(d, ppp)).to_rect(ppp)
}

/// The quiet look's thumb (P37.3, D111; the dark themes' switches and sliders): a graphite disc `d` pixels across,
/// a faint sheen up-left, no white. Cached per size and theme like the ivory one.
pub(crate) fn quiet_thumb_px(p: &Painter, cx: i32, cy: i32, d: i32) -> PxRect {
    let s = sc(p.pixels_per_point());
    let d = d.max(6);
    let m = pxr(6.0, s);
    let key = key_of(("thumb-q", d, theme::generation()));
    let (tex, size) = texture(p.ctx(), Store::Small, key, || {
        let (top, bot, sheen) = crate::quiet::thumb_colours();
        make_thumb_with(
            d as usize,
            s,
            (rgbf(top), rgbf(bot)),
            (rgbf(sheen), 0.45),
            ([0.0; 3], 0.35),
        )
    });
    let r = PxRect {
        x: cx - d / 2,
        y: cy - d / 2,
        w: d,
        h: d,
    };
    blit(p, tex, size, (r.x - m) as f32, (r.y - m) as f32, Color32::WHITE);
    r
}

// -- gems ------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gem {
    Ruby,
    Emerald,
    /// A ruby unlit (the jewel lamp off; new in quickRS).
    Garnet,
}

pub struct GemSpec {
    pub h: f64,
    pub s: f64,
    pub l: f64,
    pub k: f64,
    pub alt: f64,
    pub ink: Color32,
    pub glow: Color32,
    pub shade: Color32,
}

impl Gem {
    pub fn spec(self) -> GemSpec {
        match self {
            Gem::Ruby => GemSpec {
                h: 349.0,
                s: 76.0,
                l: 31.0,
                k: 15.0,
                alt: 5.0,
                ink: Color32::from_rgb(255, 243, 245),
                glow: Color32::from_rgb(255, 70, 110),
                shade: Color32::from_rgb(40, 0, 8),
            },
            Gem::Emerald => GemSpec {
                h: 154.0,
                s: 74.0,
                l: 24.0,
                k: 15.0,
                alt: 5.0,
                ink: Color32::from_rgb(242, 255, 249),
                glow: Color32::from_rgb(56, 224, 150),
                shade: Color32::from_rgb(0, 30, 18),
            },
            Gem::Garnet => GemSpec {
                h: 347.0,
                s: 55.0,
                l: 15.0,
                k: 11.0,
                alt: 4.0,
                ink: Color32::from_rgb(255, 243, 245),
                glow: Color32::from_rgb(120, 30, 50),
                shade: Color32::from_rgb(20, 0, 4),
            },
        }
    }
}

/// colorsys.hls_to_rgb
pub fn hls_to_rgb(h: f32, l: f32, s: f32) -> (f32, f32, f32) {
    let (r, g, b) = hls_to_rgb64(h as f64, l as f64, s as f64);
    (r as f32, g as f32, b as f32)
}

/// colorsys.hls_to_rgb in Python's f64.
fn hls_to_rgb64(h: f64, l: f64, s: f64) -> (f64, f64, f64) {
    if s == 0.0 {
        return (l, l, l);
    }
    let m2 = if l <= 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let m1 = 2.0 * l - m2;
    let v = |hue: f64| {
        let hue = hue.rem_euclid(1.0);
        if hue < 1.0 / 6.0 {
            m1 + (m2 - m1) * hue * 6.0
        } else if hue < 0.5 {
            m2
        } else if hue < 2.0 / 3.0 {
            m1 + (m2 - m1) * (2.0 / 3.0 - hue) * 6.0
        } else {
            m1
        }
    };
    (v(h + 1.0 / 3.0), v(h), v(h - 1.0 / 3.0))
}

/// A facet's colour at lightness `lum`: bright facets lose saturation, toward white (`_gem_tone`).
fn gem_tone(g: &GemSpec, lum: f64) -> pg::Rgba {
    let lum = lum.clamp(4.0, 97.0);
    let sat = g.s * (1.0 - ((lum - g.l) / 45.0).clamp(0.0, 0.55));
    let (r, gg, b) = hls_to_rgb64(g.h / 360.0, lum / 100.0, sat / 100.0);
    let q = |v: f64| (v * 255.0).round_ties_even().clamp(0.0, 255.0) as u8;
    [q(r), q(gg), q(b), 255]
}

/// `_make_gem`: a round brilliant `d` px across, with its shadow and the coloured light it throws on the panel
/// under it. Returns (surface, margin).
fn make_gem(d: i32, gem: Gem, pressed: bool) -> (Image, i32) {
    let g = gem.spec();
    let th = t();
    let ss = 3i32;
    let m = ((d as f64 * 0.24).ceil() as i32).max(4);
    let n1 = d + 2 * m;
    let n = n1 * ss;
    let c = n as f64 / 2.0;
    let rr = (d as f64 / 2.0 - 0.5) * ss as f64;
    let (rt, rs) = (rr * 0.5, rr * 0.76);
    let pt = |deg: f64, r: f64| {
        let a = deg.to_radians();
        (c + r * a.cos(), c + r * a.sin())
    };
    let light = (-115.0f64).to_radians();
    let lit = |deg: f64| (deg.to_radians() - light).cos();
    let jitter = |i: f64| {
        let x = (i * 12.9898 + g.h).sin() * 43758.5453;
        (x - x.floor()) * 2.0 - 1.0
    };
    let girdle: Vec<(f64, f64)> = (0..16).map(|i| pt(i as f64 * 22.5, rr)).collect();
    // under it: a tight shadow, a soft one and (unless pressed in) the stone's own light on the panel
    let mut under = Surf::new(n1, n1);
    let a_sh = th.keysh_a as f64;
    let k = d as f64 / 56.0;
    let passes: &[(f64, f64, f64)] = if pressed {
        &[(1.0, 1.0, 1.0)]
    } else {
        &[(1.0, 1.0, 1.1), (4.0, 3.0, 0.8)]
    };
    let key_sh = pg::rgb(th.key_sh);
    for &(dy, blur, alpha) in passes {
        let mut layer = Surf::new(n1, n1);
        let pts: Vec<(f64, f64)> = girdle
            .iter()
            .map(|&(x, y)| (x / ss as f64, y / ss as f64 + dy * k + 1.0))
            .collect();
        pg::polygon(&mut layer, key_sh, &pts, 0);
        let mut layer = layer.gaussian_blur(((blur * k).round_ties_even() as i32).max(1));
        layer.fill_mult([255, 255, 255, (255.0 * (a_sh * alpha).min(1.0)) as u8]);
        under.blit(&layer, 0, 0);
    }
    if !pressed {
        let mut glow = Surf::new(n1, n1);
        let (gw, gh) = (d as f64 * 0.72, 12.0 * d as f64 / 64.0);
        let (c1, r1) = (n1 as f64 / 2.0, d as f64 / 2.0 - 0.5);
        pg::ellipse(
            &mut glow,
            pg::rgb(g.glow),
            (c1 - gw / 2.0, c1 + r1 + 7.0 * d as f64 / 64.0 - gh * 0.9, gw, gh),
        );
        let mut glow = glow.gaussian_blur(((5.0 * d as f64 / 64.0).round_ties_even() as i32).max(1));
        glow.fill_mult([255, 255, 255, (255.0 * 0.48) as u8]);
        under.blit(&glow, 0, 0);
    }
    let mut face = Surf::new(n, n);
    pg::polygon(&mut face, gem_tone(&g, g.l - 6.0), &girdle, 0);
    let mut edges: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut facet = |face: &mut Surf, pts: Vec<(f64, f64)>, normal: f64, tilt: f64, i: f64| {
        let tone = gem_tone(&g, g.l + g.k * tilt * lit(normal) + g.alt * 1.3 * jitter(i));
        pg::polygon(face, tone, &pts, 0);
        edges.push(pts);
    };
    for j in 0..8 {
        let a = 22.5 + 45.0 * j as f64;
        let mid = a + 22.5;
        let jf = j as f64;
        facet(
            &mut face,
            vec![pt(a, rt), pt(a - 22.5, rs), pt(a, rr), pt(a + 22.5, rs)],
            a,
            0.9,
            jf,
        );
        facet(
            &mut face,
            vec![pt(mid, rs), pt(mid, rr), pt(a, rr)],
            mid - 11.25,
            1.1,
            8.0 + 2.0 * jf,
        );
        facet(
            &mut face,
            vec![pt(mid, rs), pt(mid, rr), pt(a + 45.0, rr)],
            mid + 11.25,
            1.1,
            9.0 + 2.0 * jf,
        );
        facet(
            &mut face,
            vec![pt(a, rt), pt(a + 45.0, rt), pt(mid, rs)],
            mid,
            0.5,
            24.0 + jf,
        );
    }
    let table: Vec<(f64, f64)> = (0..8).map(|j| pt(22.5 + 45.0 * j as f64, rt)).collect();
    pg::polygon(&mut face, gem_tone(&g, g.l), &table, 0);
    edges.push(table);
    // the facets' edges catch the light (drawn onto their own surface: pygame sets pixels, so shared edges
    // don't add up)
    let mut lines = Surf::new(n, n);
    let lw = ((0.55 * ss as f64) as i32).max(1);
    for pts in &edges {
        pg::polygon(&mut lines, [255, 255, 255, 41], pts, lw);
    }
    pg::polygon(&mut lines, [0, 0, 0, 115], &girdle, ss);
    if d >= 30 {
        // a glint on the upper left
        let (gx, gy) = pt(-135.0, rr * 0.62);
        let sz = (d as f64 * 0.09).min(4.5) * ss as f64;
        let star = [
            (gx, gy - sz),
            (gx + sz * 0.22, gy - sz * 0.22),
            (gx + sz, gy),
            (gx + sz * 0.22, gy + sz * 0.22),
            (gx, gy + sz),
            (gx - sz * 0.22, gy + sz * 0.22),
            (gx - sz, gy),
            (gx - sz * 0.22, gy - sz * 0.22),
        ];
        pg::polygon(&mut lines, [255, 255, 255, 230], &star, 0);
    }
    face.blit(&lines, 0, 0);
    under.blit(&face.smoothscale(n1, n1), 0, 0);
    (under.image(), m)
}

/// A round cut-gem key's body at rect (no icon): ruby or emerald.
pub fn gem_key(p: &Painter, rect: Rect, gem: Gem, pressed: bool) {
    gem_key_px(p, PxRect::of(rect, p.pixels_per_point()), gem, pressed);
}

/// `gem_key` on a rect in whole pixels: the stone `min(w, h)` across, centred as pygame centres it.
pub(crate) fn gem_key_px(p: &Painter, pr: PxRect, gem: Gem, pressed: bool) {
    let d = pr.w.min(pr.h);
    if d < 6 {
        return;
    }
    let key = key_of(("gem", d, gem, pressed, theme::generation()));
    let m = ((d as f64 * 0.24).ceil() as i32).max(4);
    let (tex, size) = texture(p.ctx(), Store::Small, key, || make_gem(d, gem, pressed).0);
    let (cx, cy) = (pr.x + pr.w / 2, pr.y + pr.h / 2);
    blit(
        p,
        tex,
        size,
        (cx - d / 2 - m) as f32,
        (cy - d / 2 - m) as f32,
        Color32::WHITE,
    );
}

/// The jewel lamp: a small cut ruby set in a sunken socket, like an amp's jewel pilot light. `lit` 0 is off (a
/// dark garnet, no light thrown), 1 on (the ruby, its light on the panel round it); in between fades from one to
/// the other, and above 1 (to 2) a halo swells round it (note by note waiting for you). `d` is the stone's
/// diameter (points); the socket is a little wider. Returns the socket's rect.
pub fn jewel_lamp(p: &Painter, center: Pos2, d: f32, lit: f32, hot: bool) -> Rect {
    let ppp = p.pixels_per_point();
    let s = sc(ppp);
    let dp = pxr(d, s).max(6);
    let rim = pxr(2.0, s).max(1);
    let (cx, cy) = (ipx(center.x, ppp), ipx(center.y, ppp));
    let sock = PxRect {
        x: cx - dp / 2 - rim,
        y: cy - dp / 2 - rim,
        w: dp + 2 * rim,
        h: dp + 2 * rim,
    };
    let lit = lit.clamp(0.0, 2.0);
    let on = lit.min(1.0);
    // the halo (in steps, so a handful of textures serve every frame of the swell)
    let swell = ((lit - 1.0).max(0.0) * 8.0).round() / 8.0;
    if on > 0.0 {
        let g = Gem::Ruby.spec().glow;
        let a = ((0.35 + 0.45 * swell) * on * 8.0).round() / 8.0;
        crate::paint::glow_px(
            p,
            PxRect {
                x: sock.x - (swell * rim as f32 * 2.0) as i32,
                y: sock.y - (swell * rim as f32 * 2.0) as i32,
                w: sock.w + 2 * (swell * rim as f32 * 2.0) as i32,
                h: sock.h + 2 * (swell * rim as f32 * 2.0) as i32,
            },
            g,
            7.0 + 5.0 * swell,
            Some(a),
            None,
        );
    }
    inset_px(p, sock, Some((sock.w / 2) as f64), 1.5, crate::paint::Fill::Base);
    let m = ((dp as f64 * 0.24).ceil() as i32).max(4);
    let (x, y) = ((cx - dp / 2 - m) as f32, (cy - dp / 2 - m) as f32);
    let stone = |gem: Gem, pressed: bool, alpha: f32| {
        if alpha <= 0.0 {
            return;
        }
        let key = key_of(("gem", dp, gem, pressed, theme::generation()));
        let (tex, size) = texture(p.ctx(), Store::Small, key, || make_gem(dp, gem, pressed).0);
        blit(
            p,
            tex,
            size,
            x,
            y,
            Color32::from_white_alpha((alpha * 255.0).round() as u8),
        );
    };
    stone(Gem::Garnet, true, 1.0 - on);
    stone(Gem::Ruby, false, on);
    let ctr = pt(cx, ppp);
    let cty = pt(cy, ppp);
    let r = d / 2.0;
    if on > 0.0 {
        // lit from behind: a warm core showing through the stone
        let core = Pos2::new(ctr, cty + r * 0.1);
        let warm = |a: f32| Color32::from_rgba_unmultiplied(255, 110, 140, (a * on) as u8);
        p.circle_filled(core, r * 0.6, warm(55.0));
        p.circle_filled(
            core,
            r * 0.32,
            Color32::from_rgba_unmultiplied(255, 205, 215, (80.0 * on) as u8),
        );
    }
    // a glint on the upper left (the big stones draw theirs into the cut)
    p.circle_filled(
        Pos2::new(ctr - r * 0.32, cty - r * 0.36),
        (r * 0.2).max(0.8),
        Color32::from_white_alpha((90.0 + 110.0 * on) as u8),
    );
    let rect = Rect::from_min_size(
        Pos2::new(pt(sock.x, ppp), pt(sock.y, ppp)),
        egui::vec2(pt(sock.w, ppp), pt(sock.h, ppp)),
    );
    if hot {
        p.circle_stroke(
            rect.center(),
            rect.width() / 2.0 + 1.5,
            egui::Stroke::new(1.0, t().accent.gamma_multiply(0.7)),
        );
    }
    rect
}

/// The ink of a label on a key from `key_face`: the quiet key's text colour, or the glass key's amber on the main
/// action.
pub fn key_ink(accent: bool) -> Color32 {
    if accent { crate::glass::ink(true) } else { t().text }
}

/// A label on a key; on a dark material with a soft shadow under it (`neu._label`: the black text at `shadow`
/// alpha, `max(1, px(1))` lower).
pub fn label(
    p: &Painter,
    label: &str,
    pos: Pos2,
    anchor: Align2,
    st: Style,
    max_w: Option<f32>,
    shadow: f32,
) -> Rect {
    if shadow > 0.0 {
        let ppp = p.pixels_per_point();
        let txt = match max_w {
            Some(m) => text::fit(p.ctx(), label, st, m),
            None => label.to_string(),
        };
        let a = (shadow.clamp(0.0, 1.0) * 255.0) as u8;
        let (x, y) = (ipx(pos.x, ppp), ipx(pos.y, ppp) + pxr(1.0, sc(ppp)).max(1));
        text::draw(
            p,
            &txt,
            Pos2::new(pt(x, ppp), pt(y, ppp)),
            anchor,
            Style {
                color: Color32::from_black_alpha(a),
                ..st
            },
            None,
        );
        return text::draw(p, &txt, pos, anchor, st, None);
    }
    text::draw(p, label, pos, anchor, st, max_w)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P54.20 (D343): a toast's tail that names a key is drawn as a cap; words and numbers stay text.
    #[test]
    fn toast_tails_that_are_keys() {
        for k in [
            "V",
            "S",
            "Ctrl S",
            "F2",
            "Shift ↑",
            "Esc",
            "Shift T",
            "Ctrl Shift Z",
            "[",
        ] {
            assert!(is_key_label(k), "{k}");
        }
        for t_ in [
            "",
            "1 s",
            "off",
            "s",
            "+1 semitone",
            "  ·  in Presets",
            "90%",
            "bars 12-16",
            "5",
            "Saved",
        ] {
            assert!(!is_key_label(t_), "{t_:?}");
        }
    }

    #[test]
    fn only_shortcuts_are_caps_in_a_tooltip() {
        for k in [
            "V",
            "Ctrl S",
            "Shift T",
            "PgUp PgDn",
            "Shift \u{2190} \u{2192}",
            "7 8",
            "1-4",
            "Ctrl+Z",
            "`",
            "F1",
            "Esc",
        ] {
            assert_eq!(shortcut_and_words(k), (k, ""), "{k}");
        }
        for w in [
            "FOLLOW goes back to the song's tones",
            "click to show \u{b7} double-click: off",
            "Ctrl Z brings it back",
            "A classic",
            "Plays the song \u{b7} click: the synth",
        ] {
            assert_eq!(shortcut_and_words(w), ("", w), "{w}");
        }
        assert_eq!(
            shortcut_and_words("1-4 \u{b7} double-click to name"),
            ("1-4", "double-click to name")
        );
        assert_eq!(shortcut_and_words(""), ("", ""));
    }

    /// P54.19 (D320): key names to the caps' glyphs, words where a font lacks the glyph, a Mac's Cmd and Option.
    #[test]
    fn key_names_to_glyphs() {
        let all = |_: char| true;
        let none = |_: char| false;
        let win = |l: &str| cap_keys(l, false, all);
        assert_eq!(win("Shift"), ["\u{21e7}"]);
        assert_eq!(win("Enter"), ["\u{21b5}"]);
        assert_eq!(win("Tab"), ["Tab"]);
        assert_eq!(cap_keys("Tab", true, all), ["\u{21e5}"]);
        assert_eq!(win("Backspace"), ["\u{232b}"]);
        assert_eq!(win("Delete"), ["Del"]);
        assert_eq!(win("Esc"), ["Esc"]);
        assert_eq!(win("Space"), ["Space"]);
        assert_eq!(win("PgUp PgDn"), ["PgUp", "PgDn"]);
        assert_eq!(win("F11"), ["F11"]);
        assert_eq!(win("Ctrl"), ["Ctrl"]);
        assert_eq!(
            win("Alt \u{2190} \u{2192}"),
            ["Alt", "\u{2190}", "Alt", "\u{2192}"]
        );
        // no glyph in the fonts: the word
        assert_eq!(
            cap_keys("Shift Tab Backspace", true, none),
            ["Shift", "Tab", "Shift", "Bksp"]
        );
        // a Mac
        assert_eq!(cap_keys("Ctrl Alt S", true, all), ["\u{2318}", "\u{2325}", "S"]);
        assert_eq!(cap_keys("Ctrl Alt S", true, none), ["Cmd", "Opt", "S"]);
    }

    /// Chords written with spaces or pluses, the plus key itself kept.
    #[test]
    fn chords_parse() {
        let k = |l: &str| cap_keys(l, false, |_| true);
        assert_eq!(k("Ctrl S"), ["Ctrl", "S"]);
        assert_eq!(k("Ctrl+S"), ["Ctrl", "S"]);
        assert_eq!(k("Ctrl+="), ["Ctrl", "="]);
        assert_eq!(k("Ctrl+,"), ["Ctrl", ","]);
        assert_eq!(k("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(k("+"), ["+"]);
        assert_eq!(k("Shift+Enter"), ["\u{21e7}", "\u{21b5}"]);
        assert_eq!(
            k("  Ctrl   \u{2191} \u{2193} "),
            ["Ctrl", "\u{2191}", "Ctrl", "\u{2193}"]
        );
        assert!(k("").is_empty());
        // a cap per chord: keys side by side are alternatives, the modifiers before them go with each
        let c = |l: &str| cap_chords(l, false, |_| true);
        assert_eq!(c("Ctrl Shift S"), [vec!["Ctrl", "\u{21e7}", "S"]]);
        assert_eq!(c("PgUp PgDn"), [vec!["PgUp"], vec!["PgDn"]]);
        assert_eq!(c("7 8"), [vec!["7"], vec!["8"]]);
        assert_eq!(c("[ ]"), [vec!["["], vec!["]"]]);
        assert_eq!(
            c("Shift \u{2190} \u{2192}"),
            [vec!["\u{21e7}", "\u{2190}"], vec!["\u{21e7}", "\u{2192}"]]
        );
        assert_eq!(c("Ctrl , ."), [vec!["Ctrl", ","], vec!["Ctrl", "."]]);
        assert_eq!(c("Ctrl+S"), [vec!["Ctrl", "S"]]);
        assert_eq!(c("Shift"), [vec!["\u{21e7}"]]);
        assert_eq!(c("1\u{2013}6"), [vec!["1\u{2013}6"]]);
    }

    /// The caps take less room than before P54.19 (a cap per key, the name at `size` plus 12 px, 3 px apart), and
    /// are lower (the line's height, not plus 2 px); the bundled and system fonts have every glyph a cap uses.
    #[test]
    fn caps_are_smaller_than_before() {
        let ctx = egui::Context::default();
        text::install(&ctx);
        let ppp = ctx.pixels_per_point();
        let s = sc(ppp);
        let old_one = |k: &str| {
            (text::width(&ctx, k, Style::new(11.0, 700, Color32::WHITE)) * ppp).round() as i32 + pxr(12.0, s)
        };
        let old = |l: &str| {
            let ks: Vec<&str> = l.split(' ').collect();
            (ks.iter().map(|k| old_one(k)).sum::<i32>() + pxr(3.0, s) * (ks.len() as i32 - 1)) as f32 / ppp
        };
        for l in [
            "S",
            "Esc",
            "Space",
            "Enter",
            "Ctrl S",
            "Shift T",
            "Ctrl \u{2191}",
            "PgUp PgDn",
            "Shift Enter",
            "F1",
        ] {
            let new = keycaps_width(&ctx, l, 11.0);
            eprintln!("{l:>12}: {:>5.1} -> {:>5.1}", old(l), new);
            assert!(new < old(l), "{l}: {new} vs {}", old(l));
        }
        assert_eq!(keycap_width(&ctx, "", 11.0), 0.0);
        let old_h = text::line_height(&ctx, Style::new(11.0, 700, Color32::WHITE)) + pxr(2.0, s) as f32 / ppp;
        assert!((cap_layout(&ctx, "S", 11.0).h as f32 / ppp) < old_h);
        // alternatives: a cap each, as wide as the caps alone and the gap
        let two = keycap_width(&ctx, "7 8", 11.0);
        let gap = pxr(3.0, s) as f32 / ppp;
        assert_eq!(
            two,
            keycap_width(&ctx, "7", 11.0) + keycap_width(&ctx, "8", 11.0) + gap
        );
        // every name a cap shows draws as itself (the glyphs fall back to words without them)
        for l in [
            "Shift",
            "Enter",
            "Tab",
            "Backspace",
            "\u{2190} \u{2192} \u{2191} \u{2193}",
            "\u{2212}",
        ] {
            for k in cap_keys(l, false, text::can_draw) {
                assert!(k.chars().all(text::can_draw), "{k}");
            }
        }
    }

    /// The parts pygame draws are compared with the Python app's own surfaces: QRS_NEU_DUMPS=<dir> of raw dumps
    /// (u32 w, u32 h, RGBA) of rsplay.neu's `_make_gem`, `_make_mat_key` and `_make_engraved` at scale 36/35
    /// (skipped without it).
    #[test]
    fn neu_parity_keys() {
        let Ok(dir) = std::env::var("QRS_NEU_DUMPS") else {
            return;
        };
        let _lock = crate::raster::THEME_LOCK.lock();
        let s = 1440.0f64 / 1400.0;
        let mut bad = Vec::new();
        let mut n = 0;
        for th in theme::ThemeName::ALL {
            theme::set_theme(th);
            for (gem, gname) in [(Gem::Ruby, "ruby"), (Gem::Emerald, "emerald")] {
                for d in [29, 30, 31, 57, 58, 70] {
                    for pressed in [false, true] {
                        let name = format!("{}_gem_{gname}_{d}_{}", th.key(), pressed as u8);
                        n += 1;
                        let got = make_gem(d, gem, pressed).0;
                        if let Some(e) = crate::raster::tests_cmp(&dir, &name, &got) {
                            bad.push(e);
                        }
                    }
                }
            }
            for (w, h, rr, mat, mname, pressed, seed) in [
                (122, 45, 14, Mat::Tortoise, "tortoise", false, 0),
                (144, 45, 14, Mat::Abalone, "abalone", false, 3),
                (134, 45, 14, Mat::Aluminium, "aluminium", false, 1),
                (58, 58, 29, Mat::Tortoise, "tortoise", true, 5),
                (196, 41, 13, Mat::Tortoise, "tortoise", false, 2),
                (16, 60, 8, Mat::Aluminium, "aluminium", false, 5),
            ] {
                let name = format!("{}_mat_{mname}_{w}_{h}_{rr}_{}_{seed}", th.key(), pressed as u8);
                n += 1;
                let got = make_mat_key(w, h, rr, mat, pressed, seed, s);
                if let Some(e) = crate::raster::tests_cmp(&dir, &name, &got) {
                    bad.push(e);
                }
            }
            for (w, h, rr, kind, kname) in [
                (30, 18, 6, CapOn::Ivory, "ivory"),
                (41, 18, 6, CapOn::Accent, "accent"),
                (24, 16, 6, CapOn::Dark, "dark"),
                (24, 16, 6, CapOn::Metal, "metal"),
            ] {
                let name = format!("{}_engr_{kname}_{w}_{h}", th.key());
                n += 1;
                if let Some(e) = crate::raster::tests_cmp(&dir, &name, &make_engraved(w, h, rr, kind)) {
                    bad.push(e);
                }
            }
        }
        theme::set_theme(theme::ThemeName::Midnight);
        eprintln!("neu keys parity: {n} cases");
        assert!(bad.is_empty(), "{} of {n} differ:\n{}", bad.len(), bad.join("\n"));
    }
}
