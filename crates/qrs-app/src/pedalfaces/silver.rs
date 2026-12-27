//! The generic unit (P37.1, D101): any block without a designed face whose every control is real (a NAM capture, an IR,
//! a capture whose skin doesn't map, a future model without art). A studio rack piece since P61 (it was brushed silver,
//! then a grille head): a brushed black faceplate between two ears, condensed capitals, cream scales. Its real name in
//! amber in a glass display, a NAM or IR mark, a line of facts, and exactly the block's own front knobs from
//! `def().knobs` (drawn from the list, so knobs added to a model later appear by themselves). A file block with no
//! file shows "No capture loaded: you hear your dry guitar".

use eframe::egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use qrs_audio::board::{Block, Face, Unit};
use qrs_ui::knobs::{self, KnobStyle, Scale};
use qrs_ui::raster::Image;
use qrs_ui::text::{self, Style};

use super::amps::{self, Cv, vnoise};
use super::{Detail, Hot, Layout, Lettering, lettering, matrix, names};

/// A rack ear's width, and the space between it and what's on the plate (points at 1x).
const EAR: f32 = 19.0;
const IN: f32 = EAR + 8.0;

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
    let plate_h = 23.0 * s;
    // (8 points clear of the NAM / IR mark: the lamp touched it, P61; more on a small face, where the mark's word
    // keeps its size and the mark is wider for its height)
    let mark = 80.0 + 24.0 * ((1.9 - s) / 0.9).clamp(0.0, 1.0);
    let stamped = def.file;
    l.name = Rect::from_min_size(
        pos2(r.min.x + IN * s, r.min.y + 11.0 * s),
        vec2(
            (w * 0.62)
                .min(w - (2.0 * IN + if stamped { mark + 18.0 } else { 40.0 }) * s)
                .max(30.0),
            plate_h,
        ),
    );
    l.led = pos2(
        r.max.x - (IN + if stamped { mark } else { 14.0 }) * s,
        r.min.y + 22.5 * s,
    );
    l.switch = Rect::from_center_size(l.led, vec2(18.0 * s, 18.0 * s));
    let top = r.min.y + 58.0 * s;
    let bottom = r.max.y - 14.0 * s;
    if two {
        // knobs across, then the switches across under them
        let mid = bottom - 34.0 * s;
        let y = (top + mid) / 2.0 + 2.0 * s;
        let step = (w - 2.0 * IN * s) / dials.len() as f32;
        let d = (step * 0.62).min((mid - top) * 0.55).clamp(12.0, 46.0 * s);
        for (j, &i) in dials.iter().enumerate() {
            l.knobs
                .push((i, pos2(r.min.x + IN * s + step * (j as f32 + 0.5), y), d));
        }
        let cstep = (w - 2.0 * IN * s) / chs.len() as f32;
        for (j, &i) in chs.iter().enumerate() {
            let c = pos2(r.min.x + IN * s + cstep * (j as f32 + 0.5), bottom - 8.0 * s);
            l.choices
                .push((i, Rect::from_center_size(c, vec2(cstep * 0.88, 16.0 * s))));
        }
        return l;
    }
    let n = def.front_len();
    let y = (top + bottom) / 2.0 + 2.0 * s;
    let step = (w - 2.0 * IN * s) / n.max(1) as f32;
    let d = (step * 0.62).min((bottom - top) * 0.62).clamp(12.0, 46.0 * s);
    for i in 0..n {
        let c = pos2(r.min.x + IN * s + step * (i as f32 + 0.5), y);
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

/// The face's inks (P55.1, D531): all on the dark body, so the same in every theme (D291).
pub mod inks {
    use eframe::egui::Color32;
    /// Labels, values, ladder detents, the hover ring.
    pub const LABEL: Color32 = Color32::from_rgb(0xe2, 0xde, 0xd4);
    /// The facts line under the display.
    pub const FACTS: Color32 = Color32::from_rgb(0xc4, 0xbe, 0xb0);
    /// The facts line of a block that plays nothing of its own (red stays miss / error, D310: this is that).
    pub const MISSING: Color32 = Color32::from_rgb(0xff, 0x8a, 0x7a);
    /// Text on an ivory (chosen) option.
    pub const ON_IVORY: Color32 = Color32::from_rgb(0x1c, 0x1d, 0x20);
    /// The name in its display, and the glass behind it.
    pub const NAME: Color32 = Color32::from_rgb(0xff, 0xba, 0x4d);
    pub const GLASS: Color32 = Color32::from_rgb(0x0d, 0x09, 0x05);
    /// The pilot lamp: green while it plays, amber while it plays nothing of its own (never red), dark when off.
    pub const LAMP: Color32 = Color32::from_rgb(0x3e, 0xd4, 0x6d);
    pub const LAMP_IDLE: Color32 = Color32::from_rgb(0xff, 0xb3, 0x47);
    /// A miniature's knob dots.
    pub const DOT: Color32 = Color32::from_rgba_premultiplied(0xb1, 0xae, 0xa6, 0xc8);
}

fn hex(c: Color32) -> u32 {
    (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32
}

/// The rack piece's body (cached per size): the brushed plate, its ears and screws, the display's glass, the knobs'
/// printed scales. Light from the upper left.
pub(super) fn body(b: &Block, r: Rect, l: &Layout, ppp: f32) -> Image {
    let Some(mut cv) = Cv::new(r, ppp) else {
        return Image::new(1, 1);
    };
    let (dials, chs) = split(b);
    let two = !dials.is_empty() && !chs.is_empty();
    let s = (r.height() / if two { 176.0 } else { 124.0 }).clamp(0.05, 3.0);
    let px = 1.0 / ppp;
    let rad = 3.5 * s;
    let small = r.height() < 70.0;
    cv.rr(r, rad, 0x050506, 1.0);
    let q = r.shrink(px);
    let (w, h) = (q.width(), q.height());
    let ear = EAR * s;
    cv.pattern(q, rad - px, |x, y| {
        // black anodised metal, brushed along: long fine streaks, a broad sheen slanting across from the upper left
        let g = (vnoise(x / (26.0 * s), y / (0.34 * s), 3) - 0.5) * 0.034
            + (vnoise(x / (5.0 * s), y / (0.26 * s), 8) - 0.5) * 0.018;
        let at = (x + 0.55 * y) / w;
        let sheen =
            0.050 * (-((at - 0.27) / 0.17).powi(2)).exp() + 0.020 * (-((at - 0.86) / 0.10).powi(2)).exp();
        let down = 0.018 - 0.036 * y / h;
        // (the ears are the chassis behind: a step back, darker)
        let back = if x < ear || x > w - ear { -0.028 } else { 0.0 };
        let v = 0.125 + g * (1.0 + 6.0 * sheen) + sheen + down + back;
        [v, v * 1.005, v * 1.03, 1.0]
    });
    // the bevel
    let e = px * 0.5;
    for (a, z, c, al) in [
        (
            pos2(q.min.x + rad, q.min.y + e),
            pos2(q.max.x - rad, q.min.y + e),
            0xffffff,
            0.30,
        ),
        (
            pos2(q.min.x + e, q.min.y + rad),
            pos2(q.min.x + e, q.max.y - rad),
            0xffffff,
            0.14,
        ),
        (
            pos2(q.min.x + rad, q.max.y - e),
            pos2(q.max.x - rad, q.max.y - e),
            0x000000,
            0.7,
        ),
    ] {
        cv.seg(a, z, px, c, al);
    }
    // the front plate's edges over the ears: lit at the left, its shade on the right ear
    let (x0, x1) = (r.min.x + ear, r.max.x - ear);
    let (y0, y1) = (r.min.y + px, r.max.y - px);
    let shade = |x: f32, d: f32| {
        (
            Rect::from_x_y_ranges((x.min(x + d))..=(x.max(x + d)), y0..=y1),
            x,
            d,
        )
    };
    for (q, x, d) in [shade(x0, -2.5 * s), shade(x1, 5.0 * s)] {
        cv.rr_grad(
            q,
            0.0,
            pos2(x, y0),
            pos2(x + d, y0),
            &[(0.0, 0, 0.62), (1.0, 0, 0.0)],
        );
    }
    cv.seg(pos2(x0 + e, y0), pos2(x0 + e, y1), px, 0xffffff, 0.22);
    cv.seg(pos2(x1 - e, y0), pos2(x1 - e, y1), px, 0x000000, 0.6);
    // the ears' slots, each with its slotted screw
    for cx in [r.min.x + ear * 0.5, r.max.x - ear * 0.5] {
        for cy in [r.min.y + h * 0.2, r.max.y - h * 0.2] {
            let c = pos2(cx, cy);
            let slot = Rect::from_center_size(c, vec2(12.5, 8.0) * s);
            cv.rr(slot.translate(vec2(0.0, px)), 4.0 * s, 0xffffff, 0.16);
            cv.rr(slot, 4.0 * s, 0x030303, 1.0);
            cv.disc(c + vec2(0.5, 0.8) * s, 3.7 * s, 0x000000, 0.6);
            cv.screw(c, 3.3 * s);
        }
    }
    // the display: a lip in the metal, the glass sunk in it, a sheen across its upper left
    let g = l.name;
    let gr = 2.6 * s;
    cv.rr_v(
        g.expand(2.0 * s),
        gr + 2.0 * s,
        &[(0.0, 0x000000, 0.75), (0.5, 0x0b0b0c, 0.9), (1.0, 0x5a5c60, 0.85)],
    );
    cv.rr(g.expand(0.6 * s), gr + 0.6 * s, 0x000000, 1.0);
    let (gw, gh) = (g.width(), g.height());
    let bg = amps::rgbf(hex(inks::GLASS));
    cv.pattern(g, gr, |x, y| {
        let mid = ((x / gw - 0.35) / 0.55).powi(2) + ((y / gh - 0.55) / 0.7).powi(2);
        let warm = 0.045 * (1.0 - mid).max(0.0);
        // (the shade its lip throws in from the top)
        let lip = (y / (3.0 * s)).clamp(0.0, 1.0);
        let slant = x + 0.9 * y;
        let edge = gw * 0.42;
        let glass = if slant < edge {
            0.030 + 0.045 * (1.0 - y / gh)
        } else if (edge + 5.0 * s..edge + 9.0 * s).contains(&slant) {
            0.022
        } else {
            0.0
        };
        let k = 0.55 + 0.45 * lip;
        [
            (bg[0] + warm + glass) * k,
            (bg[1] + warm * 0.62 + glass) * k,
            (bg[2] + warm * 0.22 + glass * 1.05) * k,
            1.0,
        ]
    });
    if small || super::mini_now() {
        return cv.image();
    }
    // the scales: cream, printed on the plate (a capture's Gain has its own marks, one per capture, drawn live)
    let def = b.def();
    let cream = hex(inks::LABEL);
    for &(i, c, d) in &l.knobs {
        let kd = def.knobs[i];
        if def.file && kd.key == "gain" {
            continue;
        }
        let zero = kd.centred().then(|| kd.to_u(0.0));
        for j in 0..=20 {
            let u = j as f32 / 20.0;
            let long = j % 10 == 0 || zero.is_some_and(|z| (z - u).abs() < 0.02);
            let (sn, cs) = (-135.0 + 270.0 * u).to_radians().sin_cos();
            let at = |v: f32| c + vec2(sn, -cs) * (d * 0.5 + v * s);
            cv.seg(
                at(3.4),
                at(if long { 7.6 } else { 5.8 }),
                if long { 1.0 } else { 0.7 } * s,
                cream,
                if long { 0.8 } else { 0.45 },
            );
        }
    }
    cv.image()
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
        "cab_ir" => Some("IR"),
        _ if def.file => Some("NAM"),
        _ => None,
    };
    // (the badge says NAM: the kind line says what of, P54.16)
    let kind = match def.id {
        "amp_nam" => "AMP CAPTURE",
        "pedal_nam" => "PEDAL CAPTURE",
        "cab_ir" => "IMPULSE RESPONSE",
        _ => "",
    };
    if !def.file {
        return (def.shown_name(), def.kind.label().to_uppercase(), stamp);
    }
    let heard = crate::player::board::captures::heard_asset(b);
    let item = crate::captures::with(|l| l.get(heard).cloned());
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
            if i.source == "tone3000" {
                facts.push("TONE3000".into());
            }
            (i.name.clone(), facts.join("  \u{b7}  "), stamp)
        }
        None => (
            if b.asset == 0 {
                // (short enough for the Rig card's display whole)
                if def.id == "cab_ir" {
                    "No file"
                } else {
                    "No capture"
                }
                .into()
            } else {
                "Its file isn't in your library".into()
            },
            // (the display says it, and the room's line under the face what to do: no third one here, P61)
            String::new(),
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
    if !small {
        name_in(p, &name, l.name.shrink2(vec2(7.0 * s, 1.5 * s)), s);
        // (the facts line only where it clears the knobs' labels under it: with large text on a small face it ran
        // through them, "you hear yourself dry" over "In Out Gain"; the plate says it already, P54.35)
        let fy = l.name.max.y + 10.0 * s;
        let fz = (8.5 * s).clamp(5.0, 13.0);
        let lab = (8.5 * s).clamp(5.0, 13.0);
        let label_top = l
            .knobs
            .iter()
            .map(|&(_, c, d)| c.y - d * 0.5 - 13.5 * s)
            .fold(f32::INFINITY, f32::min)
            - text::line_height(p.ctx(), Style::caps(lab, ink)) / 2.0;
        if fy + text::line_height(p.ctx(), Style::caps(fz, ink)) / 2.0 <= label_top {
            print(
                p,
                &facts,
                pos2(l.name.min.x, fy),
                Align2::LEFT_CENTER,
                fz * 1.12,
                if missing(b) { inks::MISSING } else { inks::FACTS },
                r.width() - 2.0 * IN * s,
            );
        }
    }
    // the mark (NAM / IR) at the top right (P54.16, D310: the red stamp's place; the glyph alone when small)
    if let Some(word) = stamp {
        let h = (18.0 * s).clamp(9.0, 30.0);
        let at = pos2(r.max.x - IN * s, r.min.y + 13.5 * s);
        if small {
            qrs_ui::capmark::on_face(p, at, Align2::RIGHT_TOP, h.min(px_glyph()), word == "IR");
        } else {
            badge(p, at, h, word);
        }
    }
    // the LED (lit while on; amber while it plays nothing of its own)
    let lit = if missing(b) { inks::LAMP_IDLE } else { inks::LAMP };
    let lr = 5.8 * s;
    amps::jewel(p, l.led, lr * 2.0, hex(lit), b.on, false);
    if hot.switch {
        p.circle_stroke(l.led, lr + 3.0 * s, Stroke::new(1.0, ink));
    }
    // the knobs
    // (a miniature's dots are light on this dark body, P55.1)
    let dot = super::knob_dot(Face::Rack, r.height()).0;
    // (each label's room: to its nearest neighbour in its row)
    let room_of = |i: usize, c: Pos2, d: f32| {
        let pitch = l
            .knobs
            .iter()
            .filter(|o| o.0 != i && (o.1.y - c.y).abs() < d * 0.5)
            .map(|o| (o.1.x - c.x).abs())
            .fold(f32::INFINITY, f32::min);
        if pitch.is_finite() {
            (pitch - 4.0 * s).max(d)
        } else {
            d * 2.6
        }
    };
    // (P57.31: one print size for a row's labels, the smallest any of them needs: "Input" was set larger than
    // "Output" and "Treble" beside it. P61 R3: 11 px capitals where there's room)
    let ppp = p.pixels_per_point();
    let lab0 = ((8.5 * s).clamp(5.0, 13.0) * 1.25).max((names::cap_px(ppp) / names::CAP / ppp).min(12.0 * s));
    let wide = |t: &str| names::breadth(p.ctx(), t, Lettering::Condensed).max(0.1);
    let fitted: Vec<(f32, f32)> = l
        .knobs
        .iter()
        .filter(|k| !small && k.0 < def.knobs.len())
        .map(|&(i, c, d)| (c.y, lab0.min(room_of(i, c, d) / wide(def.knobs[i].label))))
        .collect();
    let row_size = |c: Pos2, d: f32| {
        fitted
            .iter()
            .filter(|f| (f.0 - c.y).abs() < d * 0.5)
            .map(|f| f.1)
            .fold(lab0, f32::min)
            .max(6.0)
    };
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
                ticks: false,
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
        // (P41.3: a small face, as in the Rig tile, ran its labels together, "InputOutp... TrebleGate": each label
        // and value fits the space to its neighbours, in smaller print, then shortened, never over the next one)
        let room_w = room_of(i, c, d);
        let lab_l = row_size(c, d);
        let label = if wide(kd.label) * lab_l <= room_w + 0.5 {
            kd.label
        } else {
            short(kd.label)
        };
        // (clear of the tick arc round the knob, P37.6c: "Input", "Lo-mid" sat on it; P57.31: two more points, the
        // top tick touched it)
        print(
            p,
            label,
            pos2(c.x, c.y - d * 0.5 - 13.5 * s),
            Align2::CENTER_CENTER,
            lab_l,
            ink,
            room_w,
        );
        let shown = hot.active == Some(i) || hot.hover == Some(i) || detail == Detail::Full;
        if shown {
            let full = knob_text(b, i);
            let vs = lab_l * 0.92;
            let v = if wide(&full) * vs > room_w {
                // ("6.5 · 4 of 4" reads "6.5" where it doesn't fit; "one capture" / "as captured" a dash, their
                // words in the knob's hint: in the Rig tile they read "one…", QA P57.28)
                match full.as_str() {
                    "one capture" if wide("only one") * vs <= room_w => "only one".to_string(),
                    "one capture" | "as captured" => "\u{2014}".to_string(),
                    _ => full.split(" \u{b7} ").next().unwrap_or(&full).to_string(),
                }
            } else {
                full
            };
            // (in the unit's own condensed capitals, P61 R3: the app's letters under the knobs weren't the gear's)
            print(
                p,
                &v,
                pos2(c.x, c.y + d * 0.5 + 10.0 * s),
                Align2::CENTER_CENTER,
                vs,
                ink,
                room_w,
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
                    print(
                        p,
                        o,
                        or.center(),
                        Align2::CENTER_CENTER,
                        lab0.min(cr.height() * 0.78) * 0.94,
                        if on { inks::ON_IVORY } else { ink },
                        cw - 4.0 * s,
                    );
                }
            }
        }
        if !small {
            print(
                p,
                kd.label,
                pos2(cr.center().x, cr.min.y - 7.5 * s),
                Align2::CENTER_CENTER,
                lab0.min(12.0 * s),
                ink,
                cr.width(),
            );
        }
    }
}

/// The unit's print: condensed capitals.
fn print(p: &Painter, s: &str, at: Pos2, al: Align2, size: f32, ink: Color32, max_w: f32) {
    lettering(p, s, at, al, size, ink, max_w, Lettering::Condensed, true);
}

/// The NAM (or IR) badge engraved in the plate (P61 R3; it was the app's violet sticker): the mark's own glyph and its
/// word in a pill, cut into the metal and filled with its violet, dulled. Its right top at `at`, `h` high.
fn badge(p: &Painter, at: Pos2, h: f32, word: &str) {
    let ir = word == "IR";
    let size = h * 0.5;
    let tw = names::breadth(p.ctx(), word, Lettering::Wide) * size;
    let gs = h * 0.56;
    let lead = if ir { 0.0 } else { gs * 1.6 + h * 0.24 };
    let w = h * 0.84 + lead + tw;
    let r = Rect::from_min_size(pos2(at.x - w, at.y), vec2(w, h));
    let px = 1.0 / p.pixels_per_point();
    let fill = if ir {
        inks::FACTS
    } else {
        Color32::from_rgb(0xb3, 0xa9, 0xdc)
    };
    let cut = (h * 0.035).max(px);
    // the far edge of the cut catches the light, the near one is in shade, then the paint
    for (d, c) in [
        (vec2(cut, cut), Color32::from_white_alpha(46)),
        (vec2(-cut, -cut), Color32::from_black_alpha(230)),
        (Vec2::ZERO, fill),
    ] {
        let q = r.translate(d);
        p.rect_stroke(
            q,
            h * 0.5,
            Stroke::new((h * 0.055).max(px), c),
            eframe::egui::StrokeKind::Inside,
        );
        if !ir {
            let c_at = pos2(q.min.x + h * 0.42 + gs * 0.8, q.center().y);
            qrs_ui::capmark::glyph(p, c_at, gs, c);
        }
        lettering(
            p,
            word,
            pos2(q.min.x + h * 0.42 + lead, q.center().y),
            Align2::LEFT_CENTER,
            size,
            c,
            f32::INFINITY,
            Lettering::Wide,
            true,
        );
    }
}

/// A capture's name in its display: in amber dots (P61 R3), else, where they'd have no room, in condensed capitals on
/// one line or two, cut only past that (P37.6c); a name in letters neither has (Cyrillic) in the app's.
fn name_in(p: &Painter, name: &str, r: Rect, s: f32) {
    if matrix::show(p, name, r, inks::NAME) {
        return;
    }
    let slim = name.chars().all(|c| (' '..='\u{ff}').contains(&c));
    let k = if slim { 1.25 } else { 1.0 };
    let (big, two) = ((12.4 * s).clamp(8.0, 32.0) * k, (8.4 * s).clamp(7.0, 21.6) * k);
    let style = |z: f32| Style::new(z, 800, inks::NAME);
    let width = |t: &str, z: f32| {
        if slim {
            names::breadth(p.ctx(), t, Lettering::Condensed) * z
        } else {
            text::width(p.ctx(), t, style(z))
        }
    };
    let set = |t: &str, y: f32, z: f32| {
        let at = pos2(r.min.x, y);
        if slim {
            print(p, t, at, Align2::LEFT_CENTER, z, inks::NAME, r.width());
        } else {
            text::draw(p, t, at, Align2::LEFT_CENTER, style(z), Some(r.width()));
        }
    };
    if width(name, big) <= r.width() {
        set(name, r.center().y, big);
        return;
    }
    let step = r.height() / 2.0;
    // (a tile's display is too low for two lines: they ran into each other)
    let line = if slim {
        two * 1.2
    } else {
        text::line_height(p.ctx(), style(two)) * 0.8
    };
    if step < line {
        let mut z = two;
        while z > 5.5 && width(name, z) > r.width() {
            z -= 0.5;
        }
        set(name, r.center().y, z);
        return;
    }
    let lines = two_lines(name, r.width(), |t| width(t, two));
    for (i, t) in lines.iter().enumerate() {
        let y = if lines.len() == 1 { 0.5 } else { i as f32 } * step + step * 0.5;
        set(t, r.min.y + y, two);
    }
}

/// `s` broken at its spaces into at most two lines `w` wide, the second cut with "\u{2026}" when there's more.
fn two_lines(s: &str, w: f32, width: impl Fn(&str) -> f32) -> Vec<String> {
    let cut = |t: &str| {
        let mut t: String = t.trim().to_string();
        if width(&t) <= w {
            return t;
        }
        while !t.is_empty() && width(&format!("{t}\u{2026}")) > w {
            t.pop();
        }
        format!("{}\u{2026}", t.trim_end())
    };
    if width(s) <= w {
        return vec![s.trim().to_string()];
    }
    // (both lines fit: about as long as each other, never "3" alone on the second)
    let even = s
        .match_indices(' ')
        .map(|(i, _)| (width(&s[..i]).max(width(s[i..].trim())), i))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((widest, i)) = even
        && widest <= w
    {
        return vec![s[..i].to_string(), s[i..].trim().to_string()];
    }
    // (else the last break that keeps the first line in; a first word too long for the line is cut across)
    let breaks = s.match_indices(' ').map(|(i, _)| i).chain([s.len()]);
    let at = breaks.take_while(|&i| width(&s[..i]) <= w).last();
    let at = at.filter(|&i| i > 0).unwrap_or_else(|| {
        s.char_indices()
            .map(|(i, _)| i)
            .take_while(|&i| width(&s[..i]) <= w)
            .last()
            .unwrap_or(0)
    });
    let (a, b) = s.split_at(at);
    if b.trim().is_empty() {
        vec![cut(a)]
    } else {
        vec![a.to_string(), cut(b)]
    }
}

/// A knob's label in short, where the whole word doesn't fit even small.
fn short(label: &'static str) -> &'static str {
    match label {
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
    }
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

    /// The body of a NAM amp `h` tall, `ppp` pixels a point.
    fn drawn(id: &str, h: f32, ppp: f32) -> (Image, Rect, Layout) {
        let b = Block::of(id).expect("model");
        let sz = board_size(&b);
        let r = Rect::from_min_size(Pos2::ZERO, sz * (h / sz.y));
        let l = layout(&b, r, Detail::Full);
        (body(&b, r, &l, ppp), r, l)
    }

    /// The body's mean colour over `q` (points).
    fn mean(im: &Image, r: Rect, q: Rect) -> [f64; 3] {
        let k = im.w as f32 / r.width();
        let mut sum = [0.0; 3];
        let mut n = 0.0;
        for y in (q.min.y * k) as usize..(q.max.y * k) as usize {
            for x in (q.min.x * k) as usize..(q.max.x * k) as usize {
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
    fn the_rack_piece_renders_at_every_size() {
        // the open unit on a 4K screen, the room, the board, the rig tile, the chain
        for id in ["amp_nam", "pedal_nam", "cab_ir"] {
            for (h, ppp) in [(300.0, 3.6), (300.0, 1.4), (124.0, 1.0), (55.0, 1.0), (19.0, 1.0)] {
                let (im, r, _) = drawn(id, h, ppp);
                assert_eq!(im.h, (r.height() * ppp).round() as usize);
                let mid = ((im.h / 2) * im.w + im.w / 2) * 4;
                assert_eq!(im.rgba[mid + 3], 255, "{id} at {h}: the middle");
                if h > 100.0 {
                    assert!(im.rgba[3] < 128, "{id} at {h}: the corner is round");
                }
            }
        }
    }

    #[test]
    fn the_inks_read_on_the_body() {
        let (im, r, l) = drawn("amp_nam", 248.0, 1.0);
        // labels, facts and values on the plate; the name in its display, in the brightest of the glass's sheen
        let y = l.name.max.y;
        let plate = mean(
            &im,
            r,
            Rect::from_min_max(pos2(80.0, y + 8.0), pos2(500.0, y + 30.0)),
        );
        assert!(contrast(rgb(inks::LABEL), plate) >= 7.0, "labels {plate:?}");
        assert!(contrast(rgb(inks::FACTS), plate) >= 4.5, "facts");
        assert!(contrast(rgb(inks::MISSING), plate) >= 4.5, "missing");
        let g = l.name.shrink(6.0);
        let glass = mean(
            &im,
            r,
            Rect::from_min_size(g.min, vec2(g.width() * 0.2, g.height())),
        );
        assert!(contrast(rgb(inks::NAME), glass) >= 7.0, "name {glass:?}");
        let off = over(Color32::from_white_alpha(20), plate);
        assert!(contrast(rgb(inks::LABEL), off) >= 4.5, "an option's print");
        assert!(contrast(rgb(inks::ON_IVORY), rgb(inks::LABEL)) >= 7.0);
        assert!(contrast(over(inks::DOT, plate), plate) >= 3.0, "dots");
        // the pilot lamp is green or amber, never red (red is miss / REC / error, D310)
        let [r, g, _, _] = inks::LAMP.to_srgba_unmultiplied();
        assert!(g > r);
        let [r, g, b, _] = inks::LAMP_IDLE.to_srgba_unmultiplied();
        assert!(r > g && g > b && g as f32 > r as f32 * 0.6, "amber, not red");
    }

    /// A long name takes two lines and is cut only past them.
    /// The speaker-file unit has no file, not "No capture" (P61 R3).
    #[test]
    fn an_empty_unit_says_what_it_lacks() {
        let says = |id: &str| words(&Block::new(qrs_audio::board::catalog::find(id).unwrap())).0;
        assert_eq!(says("cab_ir"), "No file");
        assert_eq!(says("amp_nam"), "No capture");
    }

    #[test]
    fn a_long_name_breaks_at_a_space() {
        let w = |s: &str| s.chars().count() as f32;
        assert_eq!(two_lines("one two three", 8.0, w), ["one two", "three"]);
        assert_eq!(
            two_lines("one two three four", 8.0, w),
            ["one two", "three f\u{2026}"]
        );
        assert_eq!(
            two_lines("onetwothreefour five", 8.0, w),
            ["onetwoth", "reefour\u{2026}"]
        );
        assert_eq!(two_lines("short", 8.0, w), ["short"]);
        assert_eq!(two_lines("one two three 4", 13.0, w), ["one two", "three 4"]);
    }
}
