//! The generic brushed-silver unit (P37.1, D101; the audit's mock 3): any block without a designed face whose every
//! control is real (a NAM capture, an IR, a capture whose skin doesn't map, a future model without art). Its real
//! name on a black plate, a NAM or IR stamp, a line of facts, and exactly the block's own front knobs from
//! `def().knobs` (drawn from the list, so knobs added to a model later appear by themselves). A file block with no
//! file shows "No capture loaded: you hear your dry guitar".

use eframe::egui::{Align2, Color32, Painter, Rect, Stroke, Vec2, pos2, vec2};
use qrs_audio::board::{Block, Face, Unit};
use qrs_ui::knobs::{self, KnobStyle, Scale};
use qrs_ui::raster::Image;
use qrs_ui::text::{self, Style};

use super::{Detail, Hot, Layout};

/// The unit's dials and switches (front controls).
fn split(b: &Block) -> (Vec<usize>, Vec<usize>) {
    let def = b.def();
    (0..def.front_len()).partition(|&i| !matches!(def.knobs[i].unit, Unit::Choice(_)))
}

/// The unit's size on the board (points): wide enough for its knobs; a second row for its switches when it has both.
pub(super) fn board_size(b: &Block) -> Vec2 {
    let (dials, chs) = split(b);
    if dials.is_empty() || chs.is_empty() {
        let n = b.def().front_len().max(2) as f32;
        return vec2((n * 58.0 + 60.0).max(240.0), 124.0);
    }
    let w = (dials.len() as f32 * 62.0).max(chs.len() as f32 * 116.0) + 40.0;
    vec2(w.max(240.0), 176.0)
}

/// The knob row (and the switch row), the plate, the stamp, the LED and the on/off key.
pub(super) fn layout(b: &Block, r: Rect, _detail: Detail) -> Layout {
    let def = b.def();
    let (w, h) = (r.width(), r.height());
    let (dials, chs) = split(b);
    let two = !dials.is_empty() && !chs.is_empty();
    let s = (h / if two { 176.0 } else { 124.0 }).clamp(0.3, 3.0);
    let mut l = Layout {
        radius: 5.0 * s,
        panel: r,
        ..Default::default()
    };
    let plate_h = 22.0 * s;
    l.name = Rect::from_min_size(
        pos2(r.min.x + 14.0 * s, r.min.y + 10.0 * s),
        vec2((w * 0.62).min(w - 110.0 * s).max(40.0), plate_h),
    );
    l.led = pos2(r.max.x - 92.0 * s, r.min.y + 21.0 * s);
    l.switch = Rect::from_center_size(l.led, vec2(18.0 * s, 18.0 * s));
    let top = r.min.y + 58.0 * s;
    let bottom = r.max.y - 14.0 * s;
    if two {
        // knobs across, then the switches across under them
        let mid = bottom - 34.0 * s;
        let y = (top + mid) / 2.0 + 2.0 * s;
        let step = (w - 28.0 * s) / dials.len() as f32;
        let d = (step * 0.62).min((mid - top) * 0.55).clamp(12.0, 46.0 * s);
        for (j, &i) in dials.iter().enumerate() {
            l.knobs
                .push((i, pos2(r.min.x + 14.0 * s + step * (j as f32 + 0.5), y), d));
        }
        let cstep = (w - 28.0 * s) / chs.len() as f32;
        for (j, &i) in chs.iter().enumerate() {
            let c = pos2(r.min.x + 14.0 * s + cstep * (j as f32 + 0.5), bottom - 8.0 * s);
            l.choices
                .push((i, Rect::from_center_size(c, vec2(cstep * 0.88, 16.0 * s))));
        }
        return l;
    }
    let n = def.front_len();
    let y = (top + bottom) / 2.0 + 2.0 * s;
    let step = (w - 28.0 * s) / n.max(1) as f32;
    let d = (step * 0.62).min((bottom - top) * 0.62).clamp(12.0, 46.0 * s);
    for i in 0..n {
        let c = pos2(r.min.x + 14.0 * s + step * (i as f32 + 0.5), y);
        if matches!(def.knobs[i].unit, Unit::Choice(_)) {
            l.choices.push((
                i,
                Rect::from_center_size(c, vec2((step * 0.86).min(90.0 * s), 18.0 * s)),
            ));
        } else {
            l.knobs.push((i, c, d));
        }
    }
    l
}

/// The grille head's body art (P55.1, D530): per height (124 points: one row of controls; 176: knobs over switches),
/// a left cap, a middle tile and a right cap, rendered at `ART_PX` px a point (tools/ampface).
const ART: [[&[u8]; 3]; 2] = [
    [
        include_bytes!("../../../../assets/ampface/grille_124_l.webp"),
        include_bytes!("../../../../assets/ampface/grille_124_m.webp"),
        include_bytes!("../../../../assets/ampface/grille_124_r.webp"),
    ],
    [
        include_bytes!("../../../../assets/ampface/grille_176_l.webp"),
        include_bytes!("../../../../assets/ampface/grille_176_m.webp"),
        include_bytes!("../../../../assets/ampface/grille_176_r.webp"),
    ],
];

/// The body art's resolution (px a point).
#[cfg(test)]
const ART_PX: u32 = 4;

/// The face's inks (P55.1, D531): all on the dark body, so the same in every theme (D291).
pub mod inks {
    use eframe::egui::Color32;
    /// Labels, values, ladder detents, the hover ring.
    pub const LABEL: Color32 = Color32::from_rgb(0xe2, 0xde, 0xd4);
    /// The facts line under the badge.
    pub const FACTS: Color32 = Color32::from_rgb(0xc4, 0xbe, 0xb0);
    /// The facts line of a block that plays nothing of its own (red stays miss / error, D310: this is that).
    pub const MISSING: Color32 = Color32::from_rgb(0xff, 0x8a, 0x7a);
    /// Text on an ivory (chosen) option.
    pub const ON_IVORY: Color32 = Color32::from_rgb(0x1c, 0x1d, 0x20);
    /// The badge (the name plate) and its cream rim.
    pub const BADGE: Color32 = Color32::from_rgb(0x17, 0x18, 0x1b);
    pub const BADGE_RIM: Color32 = Color32::from_rgba_premultiplied(0x54, 0x50, 0x46, 0x60);
    pub const NAME: Color32 = Color32::from_rgb(0xf2, 0xf2, 0xf0);
    /// The pilot lamp: green while it plays, amber while it plays nothing of its own (never red), dark when off.
    pub const LAMP: Color32 = Color32::from_rgb(0x3e, 0xd4, 0x6d);
    pub const LAMP_IDLE: Color32 = Color32::from_rgb(0xff, 0xb3, 0x47);
    pub const LAMP_OFF: Color32 = Color32::from_rgb(0x4a, 0x4d, 0x52);
    /// A miniature's knob dots.
    pub const DOT: Color32 = Color32::from_rgba_premultiplied(0xb1, 0xae, 0xa6, 0xc8);
}

/// The body art decoded once (premultiplied, so a resize doesn't darken the anti-aliased edge).
struct Art {
    l: image::RgbaImage,
    m: image::RgbaImage,
    r: image::RgbaImage,
}

fn art(two: bool) -> &'static Art {
    static ARTS: std::sync::OnceLock<[Art; 2]> = std::sync::OnceLock::new();
    let load = |i: usize| {
        let dec = |j: usize| {
            let mut im = image::load_from_memory(ART[i][j])
                .expect("assets/ampface sprite")
                .to_rgba8();
            for p in im.pixels_mut() {
                let a = p[3] as u32;
                for c in 0..3 {
                    p[c] = ((p[c] as u32 * a + 127) / 255) as u8;
                }
            }
            im
        };
        Art {
            l: dec(0),
            m: dec(1),
            r: dec(2),
        }
    };
    &ARTS.get_or_init(|| [load(0), load(1)])[two as usize]
}

/// Whether a block's unit is the two-row one (knobs over switches: 176 points tall at 1x).
fn two_rows(b: &Block) -> bool {
    let (dials, chs) = split(b);
    !dials.is_empty() && !chs.is_empty()
}

/// The panel: the grille head (P55.1, D530; was brushed aluminium with screws): the caps at the ends and copies of the
/// middle between them, stretched to fill, all scaled to the face's height (cached per size by the caller).
pub(super) fn body(b: &Block, r: Rect, _l: &Layout, ppp: f32) -> Image {
    grille_body(two_rows(b), r.width() * ppp, r.height() * ppp)
}

/// The grille head `w` x `h` pixels (rounded as `Cv` rounds).
pub fn grille_body(two: bool, w: f32, h: f32) -> Image {
    use image::imageops::{self, FilterType};
    let (w, h) = (w.round().max(2.0) as u32, h.round().max(2.0) as u32);
    let a = art(two);
    let k = h as f32 / a.l.height() as f32;
    let cap = ((a.l.width() as f32 * k).round() as u32).clamp(1, w / 2);
    let mut out = image::RgbaImage::new(w, h);
    let mid = w - 2 * cap;
    if mid > 0 {
        // (whole copies of the tile, stretched to fill: its texture wraps, so the joins don't show)
        let n = (mid as f32 / (a.m.width() as f32 * k)).round().max(1.0) as u32;
        let tw = a.m.width();
        let strip = image::RgbaImage::from_fn(tw * n, a.m.height(), |x, y| *a.m.get_pixel(x % tw, y));
        imageops::replace(
            &mut out,
            &imageops::resize(&strip, mid, h, FilterType::CatmullRom),
            cap as i64,
            0,
        );
    }
    imageops::replace(
        &mut out,
        &imageops::resize(&a.l, cap, h, FilterType::CatmullRom),
        0,
        0,
    );
    imageops::replace(
        &mut out,
        &imageops::resize(&a.r, cap, h, FilterType::CatmullRom),
        (w - cap) as i64,
        0,
    );
    let mut rgba = out.into_raw();
    for p in rgba.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            for c in 0..3 {
                p[c] = ((p[c] as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Image {
        w: w as usize,
        h: h as usize,
        rgba,
    }
}

/// A knob's value as read on the unit: a capture step of -1 is "as captured" (the sound agent's Gain on NAM blocks).
pub fn knob_text(b: &Block, k: usize) -> String {
    let def = b.def();
    let Some(kd) = def.knobs.get(k) else {
        return String::new();
    };
    let v = b.v[k];
    if def.file && kd.key == "gain" {
        // (the steps of its unit's gain ladder, P37.6c: one capture has none)
        let steps = qrs_audio::board::nam::ladder(b.asset);
        if steps.len() <= 1 {
            return "one capture".into();
        }
        if v < -0.5 {
            return "as captured".into();
        }
        let n = steps
            .iter()
            .enumerate()
            .min_by(|a, c| (a.1.1 - v).abs().total_cmp(&(c.1.1 - v).abs()))
            .map_or(0, |(j, _)| j);
        return format!("{:.1} \u{b7} {} of {}", steps[n].1, n + 1, steps.len());
    }
    kd.text(v)
}

/// A capture Gain knob's steps as turns of the knob (0..1), when it has more than one (P37.6c).
fn ladder_turns(b: &Block, k: usize) -> Option<Vec<f32>> {
    let def = b.def();
    let kd = def.knobs.get(k)?;
    if !def.file || kd.key != "gain" {
        return None;
    }
    let steps = qrs_audio::board::nam::ladder(b.asset);
    Some(steps.iter().map(|s| kd.to_u(s.1)).collect())
}

/// The name on the plate and the facts line.
fn words(b: &Block) -> (String, String, Option<&'static str>) {
    let def = b.def();
    let stamp = match def.id {
        "cab_ir" | "space_ir" => Some("IR"),
        _ if def.file => Some("NAM"),
        _ => None,
    };
    // (the badge says NAM: the kind line says what of, P54.16)
    let kind = match def.id {
        "amp_nam" => "AMP CAPTURE",
        "pedal_nam" => "PEDAL CAPTURE",
        "cab_ir" => "CAB (IMPULSE RESPONSE)",
        "studio_nam" => "STUDIO GEAR CAPTURE",
        "space_ir" => "REVERB (IMPULSE RESPONSE)",
        _ => "",
    };
    if !def.file {
        return (def.shown_name(), def.kind.label().to_uppercase(), stamp);
    }
    let item = crate::captures::with(|l| l.get(b.asset).cloned());
    match item {
        Some(i) => {
            let mut facts = vec![kind.to_string()];
            if let Some(s) = &i.size {
                facts.push(s.clone());
            }
            if def.id == "amp_nam" {
                facts.push(match i.cab {
                    Some(true) => "includes cab".into(),
                    Some(false) => "no cab: plays into a cab".into(),
                    None => "cab: not said".into(),
                });
            }
            if let Some(c) = &i.creator {
                facts.push(format!("by {c}"));
            }
            if i.source == "tone3000" || i.tone_url.is_some() {
                facts.push("TONE3000".into());
            }
            (i.name.clone(), facts.join("  \u{b7}  "), stamp)
        }
        None => (
            if b.asset == 0 {
                "No capture loaded".into()
            } else {
                "Its file isn't in your library".into()
            },
            "you hear yourself dry".into(),
            stamp,
        ),
    }
}

/// The tallest mark that shows the glyph alone (a miniature's mark never prints its word).
fn px_glyph() -> f32 {
    qrs_ui::units::px(qrs_ui::capmark::FACE_GLYPH_ONLY - 0.5)
}

/// Whether a file block plays nothing of its own (no file, or one not in the library): the dry guitar passes.
pub fn missing(b: &Block) -> bool {
    b.def().file && crate::captures::with(|l| l.get(b.asset).is_none())
}

/// What's drawn live over the panel: the plate, stamp, facts, LED, knobs with their labels and values.
pub(super) fn controls(p: &Painter, r: Rect, b: &Block, l: &Layout, detail: Detail, hot: Hot) {
    let def = b.def();
    let (dials, chs) = split(b);
    let base_h = if !dials.is_empty() && !chs.is_empty() {
        176.0
    } else {
        124.0
    };
    let s = (r.height() / base_h).clamp(0.3, 3.0);
    let ink = inks::LABEL;
    let (name, facts, stamp) = words(b);
    // (a miniature, P37.12: knobs as dots, no print)
    let mini = super::mini_now();
    let small = r.height() < 70.0 || mini;
    // the plate
    // the badge on the grille band: a raised dark plate with a cream rim (P55.1)
    p.rect_filled(
        l.name.translate(vec2(0.0, 1.2 * s)),
        4.0 * s,
        Color32::from_black_alpha(120),
    );
    p.rect_filled(l.name, 4.0 * s, inks::BADGE);
    p.rect_stroke(
        l.name,
        4.0 * s,
        Stroke::new((0.9 * s).max(0.75), inks::BADGE_RIM),
        eframe::egui::StrokeKind::Inside,
    );
    if !small {
        // (a long name wraps onto two smaller lines on the plate, never cut, P37.6c)
        let white = inks::NAME;
        let big = Style::new((12.5 * s).clamp(6.0, 20.0), 800, white);
        let room = l.name.width() - 14.0 * s;
        if text::width(p.ctx(), &name, big) <= room {
            text::draw(
                p,
                &name,
                pos2(l.name.min.x + 8.0 * s, l.name.center().y),
                Align2::LEFT_CENTER,
                big,
                Some(room),
            );
        } else {
            let st = Style::new((9.0 * s).clamp(5.0, 15.0), 800, white);
            let lh = l.name.height() / 2.0;
            // (two lines only where they fit the plate: at a card's size the smallest letters are taller than half
            // the plate and the second line ran over the kind line, P54.16; one line, cut, there)
            if text::line_height(p.ctx(), st) <= lh * 1.08 {
                let lines = text::wrap(p.ctx(), &name, st, room);
                for (n, line) in lines.iter().take(2).enumerate() {
                    text::draw(
                        p,
                        line,
                        pos2(l.name.min.x + 8.0 * s, l.name.min.y + lh * (n as f32 + 0.5)),
                        Align2::LEFT_CENTER,
                        st,
                        Some(room),
                    );
                }
            } else {
                text::draw(
                    p,
                    &name,
                    pos2(l.name.min.x + 8.0 * s, l.name.center().y),
                    Align2::LEFT_CENTER,
                    st,
                    Some(room),
                );
            }
        }
        // (the facts line only where it clears the knobs' labels under it: with large text on a small face it ran
        // through them, "you hear yourself dry" over "In Out Gain"; the plate says it already, P54.35)
        let fy = l.name.max.y + 10.0 * s;
        let fz = (8.5 * s).clamp(5.0, 13.0);
        let lab = (8.5 * s).clamp(5.0, 13.0);
        let label_top = l
            .knobs
            .iter()
            .map(|&(_, c, d)| c.y - d * 0.85 - 4.0 * s)
            .fold(f32::INFINITY, f32::min)
            - text::line_height(p.ctx(), Style::caps(lab, ink)) / 2.0;
        if fy + text::line_height(p.ctx(), Style::caps(fz, ink)) / 2.0 <= label_top {
            text::caps(
                p,
                &facts,
                pos2(l.name.min.x + 2.0 * s, fy),
                fz,
                if missing(b) { inks::MISSING } else { inks::FACTS },
                Align2::LEFT_CENTER,
                Some(r.width() - 30.0 * s),
            );
        }
    }
    // the mark (NAM / IR) at the top right (P54.16, D310: the red stamp's place; the glyph alone when small)
    if let Some(word) = stamp {
        let h = (18.0 * s).clamp(9.0, 30.0);
        qrs_ui::capmark::on_face(
            p,
            pos2(r.max.x - 18.0 * s, r.min.y + 12.0 * s),
            Align2::RIGHT_TOP,
            if small { h.min(px_glyph()) } else { h },
            word == "IR",
        );
    }
    // the LED (lit while on; amber while it plays nothing of its own)
    let lit = if missing(b) { inks::LAMP_IDLE } else { inks::LAMP };
    let lr = 4.5 * s;
    p.circle_filled(l.led, lr + 1.5 * s, Color32::from_black_alpha(90));
    p.circle_filled(l.led, lr, if b.on { lit } else { inks::LAMP_OFF });
    if hot.switch {
        p.circle_stroke(l.led, lr + 4.0 * s, Stroke::new(1.0, ink));
    }
    // the knobs
    // (a miniature's dots are light on this dark body, P55.1)
    let dot = super::knob_dot(Face::Rack, r.height()).0;
    for &(i, c, d) in &l.knobs {
        if mini {
            p.circle_filled(c, dot, inks::DOT);
            continue;
        }
        let kd = def.knobs[i];
        let steps = ladder_turns(b, i);
        let u = match &steps {
            // (one capture: nothing to step to, the knob rests at its bottom, dimmed)
            Some(t) if t.len() <= 1 => 0.0,
            _ => kd.to_u(b.v[i]),
        };
        knobs::knob(
            p,
            c,
            d,
            u,
            Scale {
                zero: kd.centred().then(|| kd.to_u(0.0)),
                ticks: steps.is_none(),
                ..Default::default()
            },
            Some(KnobStyle::Chrome),
        );
        if let Some(t) = &steps {
            if t.len() <= 1 {
                p.circle_filled(c, d * 0.5 + 2.0, Color32::from_black_alpha(115));
            } else {
                // a detent per capture of the unit, where its gain sits on the dial
                for &tu in t {
                    let a = (-135.0 + 270.0 * tu).to_radians();
                    let q = c + vec2(a.sin(), -a.cos()) * (d * 0.5 + 6.0 * s);
                    p.circle_filled(q, (2.2 * s).max(1.5), ink);
                }
            }
        }
        if small {
            continue;
        }
        let lab = (8.5 * s).clamp(5.0, 13.0);
        // (P41.3: a small face, as in the Rig tile, ran its labels together, "InputOutp... TrebleGate": each label
        // and value fits the space to its neighbours, in smaller print, then shortened, never over the next one)
        let pitch = l
            .knobs
            .iter()
            .filter(|o| o.0 != i && (o.1.y - c.y).abs() < d * 0.5)
            .map(|o| (o.1.x - c.x).abs())
            .fold(f32::INFINITY, f32::min);
        let room_w = if pitch.is_finite() {
            (pitch - 4.0 * s).max(d)
        } else {
            d * 2.6
        };
        let (label, lab_l) = fit_label(p.ctx(), kd.label, lab, room_w, ink);
        // (clear of the tick arc round the knob, P37.6c: "Input", "Lo-mid" sat on it)
        text::caps(
            p,
            label,
            pos2(c.x, c.y - d * 0.85 - 4.0 * s),
            lab_l,
            ink,
            Align2::CENTER_CENTER,
            None,
        );
        let shown = hot.active == Some(i) || hot.hover == Some(i) || detail == Detail::Full;
        if shown {
            let full = knob_text(b, i);
            let v = if text::width(p.ctx(), &full, Style::new(lab, 800, ink)) > room_w {
                // ("6.5 · 4 of 4" reads "6.5" where it doesn't fit)
                full.split(" \u{b7} ").next().unwrap_or(&full).to_string()
            } else {
                full
            };
            let mut vs = lab;
            while vs > 5.0 && text::width(p.ctx(), &v, Style::new(vs, 800, ink)) > room_w {
                vs -= 0.5;
            }
            text::draw(
                p,
                &v,
                pos2(c.x, c.y + d * 0.5 + 9.0 * s),
                Align2::CENTER_CENTER,
                Style::new(vs, 800, ink),
                Some(room_w),
            );
        }
    }
    // choices: their options as a row, the chosen one ivory (dark print on it)
    for &(i, cr) in &l.choices {
        let kd = def.knobs[i];
        let Unit::Choice(opts) = kd.unit else { continue };
        let n = opts.len().max(1);
        let cw = cr.width() / n as f32;
        if stepped(p.ctx(), opts, cr, s) {
            // (too many words for its row: the value between arrows; a click's side steps it, P37.13)
            p.rect_filled(cr.shrink(1.0), 3.0 * s, inks::LABEL);
            let st = Style::new((8.0 * s).clamp(5.0, 12.0), 800, inks::ON_IVORY);
            let cur = opts.get(b.v[i].round() as usize).copied().unwrap_or("");
            text::draw(
                p,
                cur,
                cr.center(),
                Align2::CENTER_CENTER,
                st,
                Some(cr.width() - 24.0 * s),
            );
            let y = cr.center().y;
            text::draw(
                p,
                "\u{2039}",
                pos2(cr.min.x + 7.0 * s, y),
                Align2::CENTER_CENTER,
                st,
                None,
            );
            text::draw(
                p,
                "\u{203a}",
                pos2(cr.max.x - 7.0 * s, y),
                Align2::CENTER_CENTER,
                st,
                None,
            );
        } else {
            for (j, o) in opts.iter().enumerate() {
                let or = Rect::from_min_size(pos2(cr.min.x + cw * j as f32, cr.min.y), vec2(cw, cr.height()));
                let on = b.v[i].round() as usize == j;
                p.rect_filled(
                    or.shrink(1.0),
                    3.0 * s,
                    if on {
                        inks::LABEL
                    } else {
                        Color32::from_white_alpha(20)
                    },
                );
                if !small {
                    text::draw(
                        p,
                        o,
                        or.center(),
                        Align2::CENTER_CENTER,
                        Style::new(
                            (8.0 * s).clamp(5.0, 12.0),
                            800,
                            if on { inks::ON_IVORY } else { ink },
                        ),
                        Some(cw - 2.0),
                    );
                }
            }
        }
        if !small {
            text::caps(
                p,
                kd.label,
                pos2(cr.center().x, cr.min.y - 9.0 * s),
                (8.5 * s).clamp(5.0, 13.0),
                ink,
                Align2::CENTER_CENTER,
                None,
            );
        }
    }
}

/// A knob's label that fits `w`: smaller print down to 5 pt, then its short form ("Output" "OUT"), never cut into
/// its neighbour's. Returns (the words, their size).
fn fit_label(
    ctx: &eframe::egui::Context,
    label: &'static str,
    size: f32,
    w: f32,
    ink: Color32,
) -> (&'static str, f32) {
    let fits = |s: &str, z: f32| text::width(ctx, s, Style::caps(z, ink)) <= w;
    let mut z = size;
    while z > 5.0 && !fits(label, z) {
        z -= 0.5;
    }
    if fits(label, z) {
        return (label, z);
    }
    let short = match label {
        "Input" => "In",
        "Output" => "Out",
        "Treble" => "Treb",
        "Presence" => "Pres",
        "Threshold" => "Thr",
        "Release" => "Rel",
        "Distance" => "Dist",
        "Intensity" => "Int",
        "Volume" => "Vol",
        "Master" => "Mstr",
        _ => label.get(..label.len().min(4)).unwrap_or(label),
    };
    (short, z)
}

/// Whether a silver unit's choice is drawn as a stepper (its options don't fit its row).
fn stepped(ctx: &eframe::egui::Context, opts: &[&str], cr: Rect, s: f32) -> bool {
    let cw = cr.width() / opts.len().max(1) as f32 - 4.0;
    let st = Style::new((8.0 * s).clamp(5.0, 12.0), 800, Color32::WHITE);
    opts.iter().any(|o| text::width(ctx, o, st) > cw)
}

/// Whether the face's choice `k` at `cr` is a stepper (a click on its left half steps back, else on).
pub fn choice_stepped(ctx: &eframe::egui::Context, b: &Block, k: usize, cr: Rect, face_h: f32) -> bool {
    if super::family(b.def()) != super::Family::Silver {
        return false;
    }
    let Unit::Choice(opts) = b.def().knobs[k].unit else {
        return false;
    };
    let (dials, chs) = split(b);
    let base_h = if !dials.is_empty() && !chs.is_empty() {
        176.0
    } else {
        124.0
    };
    stepped(ctx, opts, cr, (face_h / base_h).clamp(0.3, 3.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lum(c: [f64; 3]) -> f64 {
        let f = |v: f64| {
            let v = v / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
    }

    fn rgb(c: Color32) -> [f64; 3] {
        let [r, g, b, _] = c.to_srgba_unmultiplied();
        [r as f64, g as f64, b as f64]
    }

    fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// `c` (unmultiplied, with alpha) over the opaque `bg`.
    fn over(c: Color32, bg: [f64; 3]) -> [f64; 3] {
        let [r, g, b, a] = c.to_srgba_unmultiplied();
        let a = a as f64 / 255.0;
        [
            r as f64 * a + bg[0] * (1.0 - a),
            g as f64 * a + bg[1] * (1.0 - a),
            b as f64 * a + bg[2] * (1.0 - a),
        ]
    }

    /// The body's mean colour between two heights (points at 1x) across its middle, as rendered.
    fn band(two: bool, y0: f32, y1: f32) -> [f64; 3] {
        let h = if two { 176.0 } else { 124.0 };
        let im = grille_body(two, 466.0 * 2.0, h * 2.0);
        let mut sum = [0.0; 3];
        let mut n = 0.0;
        for y in (y0 * 2.0) as usize..(y1 * 2.0) as usize {
            for x in 60..im.w - 60 {
                let p = &im.rgba[(y * im.w + x) * 4..][..4];
                assert_eq!(p[3], 255, "the body is opaque inside ({x}, {y})");
                for c in 0..3 {
                    sum[c] += p[c] as f64;
                }
                n += 1.0;
            }
        }
        sum.map(|v| v / n)
    }

    #[test]
    fn the_grille_head_renders_at_every_size() {
        // the open unit at 2.4x on a 150% screen, the board, the rig tile, the chain, a catalogue card, the list
        for two in [false, true] {
            let h = if two { 176.0 } else { 124.0 };
            for (w, hh) in [
                (600.0 * 3.6, h * 3.6),
                (466.0, h),
                (466.0 * 0.6, h * 0.6),
                (300.0, 90.0),
                (185.0, 55.0),
                (64.0, 19.0),
                (240.0, 124.0),
                (3.0, 40.0),
                (1.0, 1.0),
            ] {
                let im = grille_body(two, w, hh);
                assert_eq!(
                    (im.w, im.h),
                    (w.round().max(2.0) as usize, hh.round().max(2.0) as usize)
                );
                assert_eq!(im.rgba.len(), im.w * im.h * 4);
                if im.w >= 40 && im.h >= 15 {
                    // rounded corners see through (where they're a few pixels round), the middle is solid
                    if im.h >= 50 {
                        assert!(im.rgba[3] < 128, "corner at {w}x{hh}");
                    }
                    let mid = ((im.h / 2) * im.w + im.w / 2) * 4;
                    assert_eq!(im.rgba[mid + 3], 255, "middle at {w}x{hh}");
                }
            }
        }
    }

    #[test]
    fn the_new_assets_load() {
        for two in [false, true] {
            let a = art(two);
            let h = if two { 176 } else { 124 } * ART_PX;
            assert_eq!(a.l.height(), h);
            assert_eq!(a.m.height(), h);
            assert_eq!(a.r.height(), h);
            assert_eq!(a.l.width(), 32 * ART_PX);
            assert_eq!(a.r.width(), 32 * ART_PX);
            assert_eq!(a.m.width(), 128 * ART_PX);
        }
    }

    #[test]
    fn the_inks_read_on_the_body() {
        for two in [false, true] {
            let panel = band(two, 60.0, if two { 160.0 } else { 110.0 });
            let tolex = band(two, 38.0, 46.0);
            let grille = band(two, 10.0, 31.0);
            // labels, values and the choices' print on the panel
            assert!(contrast(rgb(inks::LABEL), panel) >= 7.0, "labels {panel:?}");
            let off = over(Color32::from_white_alpha(20), panel);
            assert!(contrast(rgb(inks::LABEL), off) >= 4.5, "an option's print");
            assert!(
                contrast(rgb(inks::ON_IVORY), rgb(inks::LABEL)) >= 7.0,
                "the chosen option's print"
            );
            // the facts line on the tolex under the grille (a missing file's in a light red)
            assert!(contrast(rgb(inks::FACTS), tolex) >= 4.5, "facts {tolex:?}");
            assert!(contrast(rgb(inks::MISSING), tolex) >= 4.5, "missing");
            // the name on its badge, and the badge apart from the grille band
            assert!(contrast(rgb(inks::NAME), rgb(inks::BADGE)) >= 7.0);
            assert!(
                contrast(rgb(inks::BADGE), grille) >= 2.0,
                "badge on the grille {grille:?}"
            );
            // the grille band is told from the tolex at the list's size (the art lead's caveat, D530)
            assert!(
                contrast(grille, tolex) >= 1.8,
                "grille {grille:?} / tolex {tolex:?}"
            );
            // a miniature's dots and the lamp off still show
            assert!(contrast(over(inks::DOT, panel), panel) >= 3.0, "dots");
            assert!(contrast(rgb(inks::LAMP_OFF), panel) >= 1.5, "lamp off");
        }
        // the pilot lamp is green or amber, never red (red is miss / REC / error, D310)
        let [r, g, _, _] = inks::LAMP.to_srgba_unmultiplied();
        assert!(g > r);
        let [r, g, b, _] = inks::LAMP_IDLE.to_srgba_unmultiplied();
        assert!(r > g && g > b && g as f32 > r as f32 * 0.6, "amber, not red");
    }
}
