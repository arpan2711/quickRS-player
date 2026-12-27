//! Rack units and graphic EQs (PLAN.md P21.3), after the approved mockups: the studio compressor with its
//! gain-reduction meter, the four-band console EQ with coloured caps, the plate reverb's remote with its decay
//! meter (19-inch faces with their ears and screws), the five-band slider EQ in its black box, and the two
//! eight-band compacts with sliders. Built on the pedals' face engine (`pedals::face`).

use eframe::egui::{Align2, Color32, Painter, Rect, Stroke, Vec2, vec2};
use qrs_audio::board::Block;
use qrs_audio::board::picture::{self, Picture};
use qrs_ui::raster::Image;

use super::pedals::compact;
use super::pedals::face::{self, Fd, Lab, LabPos, Led, Look, Pr, Spec, Sw, kn};
use super::pedals::kit::{self, C, Cv, Finish, Ks};
use super::{Detail, Hot, Layout, Lettering};

/// What this face prints for knob `k` (None: it isn't one of these faces; Some(None): it prints nothing).
#[cfg(test)]
pub(super) fn printed(b: &Block, k: usize) -> Option<Option<String>> {
    spec(b.def().id).map(|s| super::pedals::face::printed(&s, b, k))
}

fn spec(id: &str) -> Option<Spec> {
    Some(match id {
        "studio_comp" => needle_comp(),
        "studio_eq" => console_eq(),
        "plate" => plate(),
        "eq5" => vshape5(),
        "eq8" => compact::sliders(
            "eq8",
            compact::look(0xd9d6cc, 0x2a2a2a, "Graphic 8"),
            &[
                (0, "50"),
                (1, "100"),
                (2, "200"),
                (3, "400"),
                (4, "800"),
                (5, "1.6k"),
                (6, "3.2k"),
                (7, "6.4k"),
                (8, "LVL"),
            ],
        ),
        "bass_eq8" => compact::sliders(
            "bass_eq8",
            compact::look(0x8fafc2, 0x101c26, "Bass Graphic 8"),
            &[
                (0, "30"),
                (1, "75"),
                (2, "185"),
                (3, "460"),
                (4, "1.1k"),
                (5, "2.7k"),
                (6, "6.8k"),
                (7, "16k"),
                (8, "LVL"),
            ],
        ),
        _ => return None,
    })
}

/// Whether a model has its own drawn rack face.
pub(super) fn has_spec(id: &str) -> bool {
    spec(id).is_some()
}

pub(super) fn layout(b: &Block, r: Rect, detail: Detail) -> Layout {
    match spec(b.def().id) {
        Some(s) => face::layout(&s, r),
        None => super::silver::layout(b, r, detail),
    }
}

/// The body (cached per size): everything that doesn't move.
pub(super) fn body(b: &Block, r: Rect, l: &Layout, ppp: f32) -> Image {
    match spec(b.def().id) {
        Some(s) => face::body(&s, r, ppp),
        None => super::silver::body(b, r, l, ppp),
    }
}

/// What's drawn live over the body: knobs, switches, the LED, labels.
pub(super) fn controls(p: &Painter, r: Rect, b: &Block, l: &Layout, detail: Detail, hot: Hot) {
    match spec(b.def().id) {
        Some(s) => face::controls(&s, p, r, b, detail, hot),
        None => super::silver::controls(p, r, b, l, detail, hot),
    }
}

pub(super) fn board_size(b: &Block) -> Vec2 {
    match spec(b.def().id) {
        Some(s) => face::board_size(&s),
        None => super::silver::board_size(b),
    }
}

// -- the 19-inch face ------------------------------------------------------------------------------------------------------

/// A rack face's width (483 mm) and a rack unit's height (44.45 mm), in the mockups' units.
const RW: f32 = 1063.0;
const U1: f32 = 97.8;

fn rack_spec(id: &'static str, units: f32, look: Look, body: fn(&mut Cv, &Spec), art: fn(&Pr)) -> Spec {
    let mut s = Spec::new(id, RW, units * U1 - 2.0, body, art);
    s.look = look;
    s.radius = 3.0;
    s.wide = true;
    s.drop_small = true;
    s
}

/// The three studio units' faceplates (P57.27): Blender renders of our own models with MOSS-Image finishes
/// (tools/ampface: `blender_rack.py`, README), the plate, its ears, slots and screws, the meter windows, wells under
/// the knobs (and the Needle Comp's knobs and ratio keys themselves, P57.30); 2 px a mockup unit, lossy WebP. The print, knobs, needles, LEDs and keys stay live on top.
const ART: [(&str, &[u8]); 3] = [
    (
        "studio_comp",
        include_bytes!("../../../../assets/ampface/rack_comp.webp"),
    ),
    (
        "studio_eq",
        include_bytes!("../../../../assets/ampface/rack_eq.webp"),
    ),
    (
        "plate",
        include_bytes!("../../../../assets/ampface/rack_plate.webp"),
    ),
];

/// The faceplate of a unit with rendered art, decoded once (premultiplied, so a resize keeps its edge).
fn art(id: &str) -> Option<&'static image::RgbaImage> {
    static ARTS: std::sync::OnceLock<Vec<image::RgbaImage>> = std::sync::OnceLock::new();
    let k = ART.iter().position(|(i, _)| *i == id)?;
    let all = ARTS.get_or_init(|| {
        ART.iter()
            .map(|(_, bytes)| {
                let mut im = image::load_from_memory(bytes)
                    .expect("assets/ampface rack art")
                    .to_rgba8();
                for p in im.pixels_mut() {
                    let a = p[3] as u32;
                    for c in 0..3 {
                        p[c] = ((p[c] as u32 * a + 127) / 255) as u8;
                    }
                }
                im
            })
            .collect()
    });
    all.get(k)
}

/// The rendered faceplate (with its drop shadow): everything of the panel that doesn't move.
fn rack_face(cv: &mut Cv, s: &Spec) {
    cv.rect(0.0, 3.0, s.w, s.h, 3.0, &kit::col(0, 0.5));
    if let Some(im) = art(s.id) {
        cv.picture(im, (0.0, 0.0, s.w, s.h));
    }
}

/// The print on the dark faceplates (all three units: one dark set in every theme, D291): names and labels in a
/// warm white, small print and scales a step down, brass for the maker's line.
const PRINT: C = 0xe8e3d8;
const SMALL: C = 0xbab4a6;
const SCALE: C = 0xc9c3b6;
const BRASS: C = 0xc9a46a;
/// Print on a meter's cream card.
const CARD_INK: C = 0x1d1a14;

fn ticks_round(cv: &mut Cv, cx: f32, cy: f32, r0: f32, r1: f32, n: usize, c: C, w: f32) {
    for t in 0..n {
        let a = -135.0 + 270.0 * t as f32 / (n - 1).max(1) as f32;
        let (x0, y0) = kit::polar(cx, cy, r0, a);
        let (x1, y1) = kit::polar(cx, cy, r1, a);
        cv.line(x0, y0, x1, y1, &kit::col(c, 1.0), w);
    }
}

fn scale_labels(pr: &Pr, cx: f32, cy: f32, r: f32, labels: &[(f32, &str)], size: f32, c: C) {
    for &(u, t) in labels {
        let (x, y) = kit::polar(cx, cy, r, -135.0 + 270.0 * u);
        pr.t(
            t,
            x,
            y,
            Align2::CENTER_CENTER,
            size,
            c,
            Lettering::Condensed,
            40.0,
        );
    }
}

/// A moving-coil meter's printed scale on its cream card: the arc, the ticks, the red part (the bezel, the card and
/// the hood over the pivot are in the rendered faceplate, P57.27; the needle is drawn live).
fn meter(cv: &mut Cv, x: f32, y: f32, w: f32, h: f32, marks: &[(f32, bool)], red: Option<f32>) {
    let (px, py, r) = (x + w / 2.0, y + h * 1.18, h * 0.98);
    let pt = |fr: f32, rr: f32| {
        let a = (-47.0 + 94.0 * fr).to_radians();
        (px + a.sin() * rr, py - a.cos() * rr)
    };
    let arc: Vec<(f32, f32)> = (0..=30).map(|i| pt(i as f32 / 30.0, r * 0.78)).collect();
    if let Some(p) = qrs_ui::raster::polyline(&arc) {
        cv.stroke(&p, &kit::col(CARD_INK, 1.0), 1.6);
    }
    if let Some(rf) = red {
        let arc: Vec<(f32, f32)> = (0..=12)
            .map(|i| pt(rf + (1.0 - rf) * i as f32 / 12.0, r * 0.8))
            .collect();
        if let Some(p) = qrs_ui::raster::polyline(&arc) {
            cv.stroke(&p, &kit::col(0xc4271c, 1.0), 5.0);
        }
    }
    for &(fr, major) in marks {
        let (xa, ya) = pt(fr, r * 0.78);
        let (xb, yb) = pt(fr, r * if major { 0.88 } else { 0.84 });
        let c = if red.is_some_and(|rf| fr > rf + 1e-3) {
            0xc4271c
        } else {
            CARD_INK
        };
        cv.line(xa, ya, xb, yb, &kit::col(c, 1.0), if major { 1.6 } else { 1.0 });
    }
}

/// A meter's live print and needle. Its caption sits low, the title left of the needle's rest and the unit right of
/// it, so the needle crosses them only near full scale (P57.30: it ran through the middle of "GAIN REDUCTION"); the
/// scale's numbers are left off where they'd merge (the Rig tile), only the title kept.
#[allow(clippy::too_many_arguments)]
fn meter_live(
    pr: &Pr,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fr: f32,
    labels: &[(f32, &str)],
    title: &str,
    sub: &str,
    style: Lettering,
) {
    let (px, py, r) = (x + w / 2.0, y + h * 1.18, h * 0.98);
    if shown(pr, h * 0.085) {
        for &(f, t) in labels {
            let a = (-47.0 + 94.0 * f).to_radians();
            pr.t(
                t,
                px + a.sin() * r * 0.97,
                py - a.cos() * r * 0.97,
                Align2::CENTER_CENTER,
                h * 0.09,
                CARD_INK,
                Lettering::Condensed,
                30.0,
            );
        }
    }
    // (the caption only where it reads: at the Rig tile's size it was a blob under the needle)
    if pr.f.s(h * 0.12) >= 7.0 {
        pr.t(
            title,
            x + w * 0.07,
            y + h * 0.78,
            Align2::LEFT_CENTER,
            h * 0.12,
            CARD_INK,
            style,
            w * 0.4,
        );
        if !sub.is_empty() {
            // (in the app's plain print: the condensed capitals have no "dB")
            pr.plain(
                sub,
                x + w * 0.93,
                y + h * 0.78,
                Align2::RIGHT_CENTER,
                h * 0.1,
                0x3a3220,
                800,
            );
        }
    }
    let a = (-47.0 + 94.0 * fr.clamp(0.0, 1.0)).to_radians();
    let t0 = (py - (y + h * 0.86)) / a.cos().max(0.2);
    let p0 = (px + a.sin() * t0, py - a.cos() * t0);
    let p1 = (px + a.sin() * r * 0.95, py - a.cos() * r * 0.95);
    let mid = (p0.0 + (p1.0 - p0.0) * 0.78, p0.1 + (p1.1 - p0.1) * 0.78);
    let wpx = pr.f.s(1.8).max(1.0);
    pr.p.line_segment(
        [pr.f.p(p0.0, p0.1), pr.f.p(mid.0, mid.1)],
        Stroke::new(wpx, Color32::from_rgb(21, 21, 21)),
    );
    pr.p.line_segment(
        [pr.f.p(mid.0, mid.1), pr.f.p(p1.0, p1.1)],
        Stroke::new(wpx, Color32::from_rgb(209, 32, 26)),
    );
    kit::vgrad(
        pr.p,
        pr.f.rect(x, y, w, h * 0.45),
        Color32::from_white_alpha(34),
        Color32::from_white_alpha(0),
    );
}

// -- the compressor ------------------------------------------------------------------------------------------------------------------

/// The Needle Comp's gain-reduction meter (the hero of its 3U face, P57.30) and its ratio keys (mockup units; the
/// same numbers are in `tools/ampface/blender_rack.py`).
const CM: (f32, f32, f32, f32) = (360.0, 44.0, 316.0, 186.0);
const RATIO_KEYS: [(f32, f32, f32); 4] = [
    (765.0, 116.0, 4.0),
    (811.0, 116.0, 8.0),
    (765.0, 150.0, 12.0),
    (811.0, 150.0, 20.0),
];

fn needle_comp() -> Spec {
    let look = Look {
        c: 0x2a2c31,
        ink: PRINT,
        finish: Finish::Satin,
        ..Default::default()
    };
    let mut s = rack_spec("studio_comp", 3.0, look, comp_body, comp_art);
    let above = |x: f32, y: f32| Lab::new(LabPos::At(x, y), 11.0, PRINT);
    // (the big knobs' names clear of their scales' top numbers)
    s.knobs = vec![
        kn(0, 150.0, 190.0, 46.0, Ks::Baked, above(150.0, 101.0)),
        kn(2, 300.0, 128.0, 22.0, Ks::Baked, above(300.0, 86.0)),
        kn(3, 300.0, 236.0, 22.0, Ks::Baked, above(300.0, 194.0)),
        // (the ratio, drawn as its four keys: a turn of the control lights the nearest, `comp_art`)
        kn(
            1,
            788.0,
            133.0,
            40.0,
            Ks::Hidden,
            Lab::new(LabPos::At(788.0, 84.0), 11.0, PRINT),
        ),
        kn(4, 930.0, 190.0, 46.0, Ks::Baked, above(930.0, 101.0)),
    ];
    s.led = Some(Led {
        x: 752.0,
        y: 232.0,
        r: 8.0,
        c: 0xe2231a,
        jewel: true,
        bezel: false,
        slit: false,
    });
    s.switch = Sw::Toggle(814.0, 238.0, 7.0);
    s
}

fn comp_body(cv: &mut Cv, s: &Spec) {
    rack_face(cv, s);
    ticks_round(cv, 150.0, 190.0, 52.0, 60.0, 11, SCALE, 1.5);
    ticks_round(cv, 930.0, 190.0, 52.0, 60.0, 11, SCALE, 1.5);
    ticks_round(cv, 300.0, 128.0, 27.0, 32.0, 7, SCALE, 1.2);
    ticks_round(cv, 300.0, 236.0, 27.0, 32.0, 7, SCALE, 1.2);
    let marks: Vec<(f32, bool)> = [0.0, 0.2, 0.36, 0.5, 0.64, 0.74, 0.84, 0.93]
        .iter()
        .zip([true, true, false, true, false, false, false, true])
        .map(|(&a, b)| (a, b))
        .collect();
    let (x, y, w, h) = CM;
    meter(cv, x, y, w, h, &marks, None);
}

/// Whether print of this size (mockup units) is drawn: left off where it would be blown up past legibility (P57.30).
fn shown(pr: &Pr, size: f32) -> bool {
    pr.f.s(size) >= pr.min() * 0.75
}

fn comp_art(pr: &Pr) {
    // (the names keep clear of the brass line and the meter's frame)
    pr.keep(58.0, 84.0, 188.0, 3.0);
    pr.keep(CM.0 - 28.0, 20.0, CM.2 + 56.0, 250.0);
    pr.t(
        "NEEDLE COMP",
        58.0,
        42.0,
        Align2::LEFT_CENTER,
        28.0,
        PRINT,
        Lettering::Condensed,
        200.0,
    );
    if shown(pr, 10.0) {
        pr.t(
            "STUDIO COMPRESSOR \u{b7} NC-1",
            60.0,
            70.0,
            Align2::LEFT_CENTER,
            10.0,
            SMALL,
            Lettering::Condensed,
            186.0,
        );
        pr.ta(
            "quickRS",
            246.0,
            70.0,
            Align2::RIGHT_CENTER,
            10.0,
            BRASS,
            Lettering::Heavy,
            70.0,
        );
        for (t, y) in [("IN", 224.0), ("OUT", 254.0)] {
            pr.t(
                t,
                832.0,
                y,
                Align2::LEFT_CENTER,
                10.0,
                PRINT,
                Lettering::Condensed,
                30.0,
            );
        }
        pr.t(
            "POWER",
            752.0,
            260.0,
            Align2::CENTER_CENTER,
            10.0,
            PRINT,
            Lettering::Condensed,
            50.0,
        );
        scale_labels(
            pr,
            150.0,
            190.0,
            70.0,
            &[(0.0, "-40"), (0.5, "-20"), (1.0, "0")],
            10.0,
            PRINT,
        );
        scale_labels(
            pr,
            930.0,
            190.0,
            70.0,
            &[(0.0, "0"), (0.5, "12"), (1.0, "24")],
            10.0,
            PRINT,
        );
    }
    // the ratio keys: the one nearest the ratio (in octaves) lit, each with its number
    let ratio = pr.b.v[1].max(1.0);
    let lit = RATIO_KEYS
        .iter()
        .enumerate()
        .min_by(|a, b| {
            let d = |r: f32| (r.ln() - ratio.ln()).abs();
            d(a.1.2).total_cmp(&d(b.1.2))
        })
        .map(|(i, _)| i)
        .unwrap_or(0);
    for (i, &(kx, ky, r)) in RATIO_KEYS.iter().enumerate() {
        let key = pr.f.rect(kx - 18.0, ky - 12.0, 36.0, 24.0);
        let on = i == lit;
        if on {
            let glow = if pr.on() { 1.0 } else { 0.55 };
            pr.p.rect_filled(
                key.expand(pr.f.s(2.0)),
                pr.f.s(5.0),
                kit::c32a(0xffb347, 0.22 * glow),
            );
            kit::vgrad(pr.p, key, kit::c32a(0xffe2a8, glow), kit::c32a(0xe89a3c, glow));
        }
        if shown(pr, 11.0) || pr.detail == Detail::Full {
            pr.key(
                &format!("{r}"),
                kx,
                ky,
                12.0,
                if on { 0x241604 } else { PRINT },
                Lettering::Condensed,
                34.0,
            );
        }
    }
    // the gain-reduction needle: more with a lower threshold and a higher ratio
    let thr = pr.b.v[0];
    let gr = ((-thr) / 40.0 * (1.0 - 1.0 / ratio)).clamp(0.0, 1.0);
    let fr = if pr.on() { 0.93 - 0.8 * gr } else { 0.93 };
    let labels = [
        (0.0, "-20"),
        (0.2, "-10"),
        (0.36, "-7"),
        (0.5, "-5"),
        (0.64, "-3"),
        (0.74, "-2"),
        (0.84, "-1"),
        (0.93, "0"),
    ];
    let (x, y, w, h) = CM;
    meter_live(
        pr,
        x,
        y,
        w,
        h,
        fr,
        &labels,
        "GAIN REDUCTION",
        "dB",
        Lettering::Condensed,
    );
}

// -- the console EQ -------------------------------------------------------------------------------------------------------------------

const BANDS: [(&str, C, &str, &str); 4] = [
    ("BASS", 0x3b2f28, "50", "500"),
    ("LO-MID", 0x2f66b3, "100", "2k"),
    ("HI-MID", 0x3c9a4e, "500", "8k"),
    ("TREBLE", 0xc8323a, "1.5k", "16k"),
];

/// The console EQ's knob rows: each band a column like a console channel strip's EQ (gain over frequency, P57.30).
const EQ_GAIN_Y: f32 = 112.0;
const EQ_FREQ_Y: f32 = 216.0;

fn console_eq() -> Spec {
    let look = Look {
        c: 0x1d1f23,
        ink: PRINT,
        finish: Finish::Satin,
        ..Default::default()
    };
    let mut s = rack_spec("studio_eq", 3.0, look, eq_body, eq_art);
    for (i, (_, cap, _, _)) in BANDS.iter().enumerate() {
        let cx = 252.0 + i as f32 * 192.0 + 89.0;
        s.knobs.push(kn(
            i * 2,
            cx,
            EQ_GAIN_Y,
            34.0,
            Ks::Ssl(*cap),
            Lab::new(LabPos::At(cx, 168.0), 11.0, PRINT).text("GAIN"),
        ));
        s.knobs.push(kn(
            i * 2 + 1,
            cx,
            EQ_FREQ_Y,
            24.0,
            Ks::Ssl(*cap),
            Lab::new(LabPos::At(cx, 262.0), 11.0, PRINT).text("FREQ"),
        ));
    }
    s.led = Some(Led {
        x: 140.0,
        y: 155.0,
        r: 5.0,
        c: 0x5df08a,
        jewel: false,
        bezel: true,
        slit: false,
    });
    s.switch = Sw::Key(58.0, 138.0, 54.0, 34.0, "IN");
    s
}

/// The console EQ's window under its key: x, y, width, height.
const CURVE: (f32, f32, f32, f32) = (58.0, 192.0, 170.0, 76.0);

fn eq_body(cv: &mut Cv, s: &Spec) {
    rack_face(cv, s);
    let (x, y, w, h) = CURVE;
    cv.rect(x - 2.0, y - 2.0, w + 4.0, h + 4.0, 5.0, &kit::col(0x07080a, 1.0));
    cv.rect(x - 2.0, y + h + 1.2, w + 4.0, 1.0, 0.5, &kit::col(0xffffff, 0.16));
    cv.rect(
        x,
        y,
        w,
        h,
        4.0,
        &kit::lin(0.0, y, 0.0, y + h, &[(0.0, 0x0a0e12, 1.0), (1.0, 0x141b21, 1.0)]),
    );
    for k in 1..4 {
        let gy = y + h * k as f32 / 4.0;
        let a = if k == 2 { 0.26 } else { 0.1 };
        cv.line(x + 4.0, gy, x + w - 4.0, gy, &kit::col(0xffffff, a), 1.0);
    }
    for i in 0..BANDS.len() {
        let cx = 252.0 + i as f32 * 192.0 + 89.0;
        ticks_round(cv, cx, EQ_GAIN_Y, 39.0, 46.0, 11, SCALE, 1.3);
        ticks_round(cv, cx, EQ_FREQ_Y, 29.0, 34.0, 9, SCALE, 1.1);
    }
}

/// What the four bands add up to, in the window, each band's dot on it in its cap's colour.
fn eq_curve(pr: &Pr) {
    let Picture::Response(pts) = picture::picture(pr.b) else {
        return;
    };
    let (x, y, w, h) = CURVE;
    let at = |f: f32, db: f32| {
        let u = (f.max(20.0) / 20.0).ln() / 1000f32.ln();
        pr.f.p(
            x + 5.0 + (w - 10.0) * u,
            y + h / 2.0 - (db / 14.0).clamp(-1.0, 1.0) * (h / 2.0 - 7.0),
        )
    };
    let lit = if pr.on() { 1.0 } else { 0.35 };
    let line: Vec<_> = pts.iter().step_by(2).map(|&(f, d)| at(f, d)).collect();
    pr.p.add(eframe::egui::Shape::line(
        line,
        Stroke::new(pr.f.s(2.6).max(1.0), kit::c32a(0xf0c878, lit)),
    ));
    for (i, (_, cap, ..)) in BANDS.iter().enumerate() {
        let f = pr.b.v[i * 2 + 1];
        let near = pts
            .iter()
            .min_by(|a, b| (a.0 / f).ln().abs().total_cmp(&(b.0 / f).ln().abs()));
        let Some(&(_, d)) = near else { continue };
        pr.p.circle_filled(
            at(f, d),
            pr.f.s(5.6).max(1.8),
            kit::c32a(kit::lt(*cap, 0.28), lit),
        );
    }
}

fn eq_art(pr: &Pr) {
    eq_curve(pr);
    pr.t(
        "CONSOLE EQ",
        58.0,
        44.0,
        Align2::LEFT_CENTER,
        28.0,
        PRINT,
        Lettering::Condensed,
        170.0,
    );
    if shown(pr, 10.0) {
        pr.t(
            "FOUR-BAND PARAMETRIC",
            60.0,
            72.0,
            Align2::LEFT_CENTER,
            10.0,
            SMALL,
            Lettering::Condensed,
            170.0,
        );
    }
    for (i, (name, _, lo, hi)) in BANDS.iter().enumerate() {
        let bx = 252.0 + i as f32 * 192.0;
        let cx = bx + 89.0;
        // (the band's frame)
        pr.keep(bx, 278.0, 178.0, 3.0);
        pr.key(name, cx, 32.0, 17.0, PRINT, Lettering::Condensed, 150.0);
        if shown(pr, 9.0) {
            scale_labels(
                pr,
                cx,
                EQ_GAIN_Y,
                56.0,
                &[(0.0, "-12"), (1.0, "+12")],
                11.5,
                PRINT,
            );
            scale_labels(pr, cx, EQ_FREQ_Y, 44.0, &[(0.0, lo), (1.0, hi)], 11.5, PRINT);
        }
    }
}

// -- the plate reverb ----------------------------------------------------------------------------------------------------------------

fn plate() -> Spec {
    let look = Look {
        c: 0x1f3327,
        ink: PRINT,
        finish: Finish::Hammer,
        ..Default::default()
    };
    let mut s = rack_spec("plate", 3.0, look, plate_body, plate_art);
    s.knobs = vec![
        kn(
            0,
            726.0,
            136.0,
            52.0,
            Ks::Chicken(true),
            Lab::new(LabPos::At(726.0, 52.0), 13.0, PRINT),
        ),
        kn(
            1,
            846.0,
            136.0,
            23.0,
            Ks::Chicken(true),
            Lab::new(LabPos::At(846.0, 94.0), 10.5, PRINT),
        ),
        kn(
            2,
            916.0,
            136.0,
            23.0,
            Ks::Chicken(true),
            Lab::new(LabPos::At(916.0, 94.0), 10.5, PRINT),
        ),
        kn(
            3,
            986.0,
            136.0,
            23.0,
            Ks::Chicken(true),
            Lab::new(LabPos::At(986.0, 94.0), 10.5, PRINT),
        ),
    ];
    s.led = Some(Led {
        x: 916.0,
        y: 220.0,
        r: 4.5,
        c: 0xffc94a,
        jewel: false,
        bezel: true,
        slit: false,
    });
    s.switch = Sw::Area(896.0, 206.0, 40.0, 42.0);
    s
}

fn plate_body(cv: &mut Cv, s: &Spec) {
    rack_face(cv, s);
    // the decay meter, in seconds
    let marks: Vec<(f32, bool)> = (0..9).map(|i| (i as f32 / 8.0, i % 2 == 0)).collect();
    meter(cv, 334.0, 40.0, 300.0, 176.0, &marks, None);
    // the dials' scales
    ticks_round(cv, 726.0, 136.0, 56.0, 64.0, 9, SCALE, 1.6);
    for x in [846.0, 916.0, 986.0] {
        ticks_round(cv, x, 136.0, 26.0, 31.0, 7, SCALE, 1.2);
    }
}

fn plate_art(pr: &Pr) {
    pr.t(
        "PLATE 140",
        84.0,
        46.0,
        Align2::LEFT_CENTER,
        36.0,
        PRINT,
        Lettering::Condensed,
        240.0,
    );
    if shown(pr, 10.0) {
        pr.t(
            "ECHO PLATE \u{b7} REMOTE CONTROL",
            88.0,
            78.0,
            Align2::LEFT_CENTER,
            11.0,
            SMALL,
            Lettering::Condensed,
            200.0,
        );
        pr.t(
            "DRIVER",
            150.0,
            250.0,
            Align2::CENTER_CENTER,
            10.0,
            SMALL,
            Lettering::Condensed,
            60.0,
        );
        pr.t(
            "PICKUPS",
            232.0,
            250.0,
            Align2::CENTER_CENTER,
            10.0,
            SMALL,
            Lettering::Condensed,
            60.0,
        );
        pr.t(
            "ON",
            916.0,
            262.0,
            Align2::CENTER_CENTER,
            10.0,
            PRINT,
            Lettering::Condensed,
            30.0,
        );
    }
    // the decay meter reads the Time knob in seconds (0.5 to 6 s across the arc)
    let secs = pr.b.v[0];
    let fr = ((secs - 0.5) / 5.5).clamp(0.0, 1.0);
    let labels: Vec<(f32, String)> = [0.5f32, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
        .iter()
        .map(|s| ((s - 0.5) / 5.5, format!("{}", s)))
        .collect();
    let lr: Vec<(f32, &str)> = labels.iter().map(|(f, s)| (*f, s.as_str())).collect();
    meter_live(
        pr,
        334.0,
        40.0,
        300.0,
        176.0,
        fr,
        &lr,
        "DECAY",
        "SECONDS",
        Lettering::Condensed,
    );
}

// -- the five-band slider EQ ------------------------------------------------------------------------------------------------------

const VW: f32 = 374.0;
const VH: f32 = 264.0;
const VINK: C = 0xecebe6;

fn vshape5() -> Spec {
    let look = Look {
        c: 0x141414,
        ink: VINK,
        finish: Finish::Satin,
        ..Default::default()
    };
    let mut s = Spec::new("eq5", VW, VH, vshape_body, vshape_art);
    s.look = look;
    s.radius = 7.0;
    s.ext = [8.0, 0.0, 8.0, 0.0];
    let xs = [62.0f32, 112.0, 162.0, 212.0, 262.0, 326.0];
    s.faders = xs
        .iter()
        .enumerate()
        .map(|(i, &x)| Fd {
            i,
            x,
            y0: 34.0,
            y1: 168.0,
            cap: vec2(26.0, 16.0),
            chrome: true,
            lab: Lab::new(LabPos::At(x, 184.0), 9.0, VINK),
        })
        .collect();
    s.led = Some(Led {
        x: 232.0,
        y: 228.0,
        r: 3.5,
        c: 0xff3b30,
        jewel: false,
        bezel: true,
        slit: false,
    });
    s.switch = Sw::Stomp(300.0, 226.0, 18.0);
    s
}

fn vshape_body(cv: &mut Cv, s: &Spec) {
    let (w, h) = (VW, VH);
    kit::jacks(cv, w, 0.3 * h, 18.0);
    if let Some(p) = kit::rrect(0.0, 4.0, w, h, 7.0) {
        cv.fill(&p, &kit::col(0x0a0a0a, 1.0));
    }
    if let Some(p) = kit::rrect(0.0, 0.0, w, h, 7.0) {
        cv.fill(
            &p,
            &kit::lin(
                0.0,
                0.0,
                0.0,
                h,
                &[(0.0, 0x2e2e2e, 1.0), (0.26, 0x141414, 1.0), (1.0, 0x0e0e0e, 1.0)],
            ),
        );
        cv.stroke(&p, &kit::col(0xffffff, 0.15), 1.0);
    }
    for (i, (x, y)) in [
        (12.0, 12.0),
        (w - 12.0, 12.0),
        (12.0, h - 12.0),
        (w - 12.0, h - 12.0),
    ]
    .into_iter()
    .enumerate()
    {
        kit::screw(cv, x, y, 4.5, 70.0 + 10.0 * i as f32, true);
    }
    let (top, bot) = (34.0, 168.0);
    for k in 0..9 {
        let y = top + (bot - top) * k as f32 / 8.0;
        cv.rect(
            44.0,
            y,
            240.0,
            1.0,
            0.0,
            &kit::col(VINK, if k == 4 { 0.38 } else { 0.12 }),
        );
    }
    cv.rect(
        297.0,
        top - 8.0,
        1.0,
        bot - top + 16.0,
        0.0,
        &kit::col(VINK, 0.18),
    );
    for fd in &s.faders {
        cv.rect(
            fd.x - 3.0,
            top - 6.0,
            6.0,
            bot - top + 12.0,
            3.0,
            &kit::col(0, 1.0),
        );
        cv.rect(fd.x - 3.0, bot + 6.0, 6.0, 1.0, 0.0, &kit::col(0xffffff, 0.12));
    }
}

fn vshape_art(pr: &Pr) {
    let s = pr.spec;
    pr.t(
        "+15",
        22.0,
        34.0,
        Align2::LEFT_CENTER,
        8.0,
        0xa7a6a0,
        Lettering::Condensed,
        20.0,
    );
    pr.t(
        "0",
        28.0,
        101.0,
        Align2::LEFT_CENTER,
        8.0,
        0xa7a6a0,
        Lettering::Condensed,
        20.0,
    );
    pr.t(
        "-15",
        22.0,
        168.0,
        Align2::LEFT_CENTER,
        8.0,
        0xa7a6a0,
        Lettering::Condensed,
        20.0,
    );
    // the curve the caps draw
    let def = pr.b.def();
    let pts: Vec<_> = s
        .faders
        .iter()
        .take(5)
        .map(|fd| {
            let u = def.knobs[fd.i].to_u(pr.b.v[fd.i]);
            pr.f.p(fd.x, fd.y1 - (fd.y1 - fd.y0) * u)
        })
        .collect();
    pr.p.add(eframe::egui::Shape::line(
        pts,
        Stroke::new(
            pr.f.s(2.0).max(1.0),
            Color32::from_rgba_unmultiplied(242, 181, 60, 140),
        ),
    ));
    pr.t(
        "V-SHAPE 5",
        22.0,
        224.0,
        Align2::LEFT_CENTER,
        20.0,
        VINK,
        Lettering::Condensed,
        160.0,
    );
    pr.t(
        "FIVE-BAND GRAPHIC",
        24.0,
        244.0,
        Align2::LEFT_CENTER,
        8.5,
        0xa7a6a0,
        Lettering::Condensed,
        160.0,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Rect, pos2};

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

    fn contrast(a: [f64; 3], b: [f64; 3]) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    fn rgb(c: C) -> [f64; 3] {
        let [r, g, b] = kit::rgb(c);
        [r as f64, g as f64, b as f64]
    }

    /// The art's mean colour over a box in mockup units (premultiplied pixels, opaque there).
    fn mean(im: &image::RgbaImage, (x0, y0, x1, y1): (f32, f32, f32, f32)) -> [f64; 3] {
        let k = im.width() as f32 / RW;
        let mut s = [0.0; 3];
        let mut n = 0.0;
        for y in (y0 * k) as u32..(y1 * k) as u32 {
            for x in (x0 * k) as u32..(x1 * k) as u32 {
                let p = im.get_pixel(x, y);
                for c in 0..3 {
                    s[c] += p[c] as f64;
                }
                n += 1.0;
            }
        }
        s.map(|v| v / n)
    }

    /// Each unit with rendered art has it, at 2 px a mockup unit, the shape of its faceplate, opaque inside.
    #[test]
    fn the_rack_art_loads_at_its_plates_size() {
        for (id, _) in ART {
            let s = spec(id).expect("a rack spec");
            let im = art(id).expect("rack art");
            assert_eq!(im.width(), (s.w * 2.0) as u32, "{id}");
            assert!(
                (im.height() as f32 - s.h * 2.0).abs() <= 1.0,
                "{id}: {}",
                im.height()
            );
            assert_eq!(im.get_pixel(im.width() / 2, im.height() / 2)[3], 255, "{id}");
            assert_eq!(im.get_pixel(0, 0)[3], 0, "{id}: the corner is round");
        }
    }

    /// The live print reads on the dark plates (titles 4.5:1 and more, small print 3:1), and the meters' print on
    /// their cream cards.
    #[test]
    fn the_print_reads_on_the_rendered_plates() {
        // (a patch of plain plate by each unit's title, and the middle of each meter's card)
        let plates = [
            ("studio_comp", (40.0, 20.0, 230.0, 60.0)),
            ("studio_eq", (40.0, 20.0, 230.0, 60.0)),
            ("plate", (60.0, 30.0, 300.0, 70.0)),
        ];
        for (id, area) in plates {
            let bg = mean(art(id).expect("art"), area);
            assert!(
                contrast(rgb(PRINT), bg) >= 4.5,
                "{id}: print {:.2}",
                contrast(rgb(PRINT), bg)
            );
            assert!(
                contrast(rgb(SMALL), bg) >= 3.0,
                "{id}: small {:.2}",
                contrast(rgb(SMALL), bg)
            );
            assert!(
                contrast(rgb(SCALE), bg) >= 3.0,
                "{id}: scale {:.2}",
                contrast(rgb(SCALE), bg)
            );
        }
        for (id, area) in [
            ("studio_comp", (400.0, 70.0, 640.0, 160.0)),
            ("plate", (380.0, 60.0, 590.0, 170.0)),
        ] {
            let card = mean(art(id).expect("art"), area);
            assert!(
                contrast(rgb(CARD_INK), card) >= 7.0,
                "{id}: card {:.2}",
                contrast(rgb(CARD_INK), card)
            );
        }
    }

    /// The body draws the art (not an empty plate) at a miniature's size, the board's and the room's.
    #[test]
    fn the_rendered_body_is_drawn_at_every_size() {
        for (id, _) in ART {
            let b = Block::of(id).expect("model");
            for w in [120.0f32, 300.0, 980.0] {
                let s = spec(id).expect("spec");
                let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, w * s.h / s.w));
                let im = body(&b, r, &layout(&b, r, Detail::Full), 2.0);
                let mid = &im.rgba[(im.h / 2 * im.w + im.w / 2) * 4..][..4];
                assert_eq!(mid[3], 255, "{id} at {w}: the plate is drawn");
            }
        }
    }
}
