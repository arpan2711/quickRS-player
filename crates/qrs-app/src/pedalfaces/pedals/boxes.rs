//! Templates B to E: the small die-cast box (MXR style, 60 x 112 mm), the boutique and big flat boxes, the
//! overdrive with its kidney-shaped switch plate (TS style). After the mockups' `box()` and `ts()`, and the
//! effects mockups' MXR boxes.

use eframe::egui::{Align2, Color32, Stroke};

use super::super::Lettering;
use super::face::{Lab, LabPos, Led, Look, Pr, RED, Spec, Sw, kn, led};
use super::kit::{self, C, Cv, Finish, Ks};
use super::metal;

/// A plain box's spec: its size, look and corner radius; jacks out of the side walls at `jack_y` (fraction of
/// the height).
fn boxed(id: &'static str, w: f32, h: f32, look: Look, body: fn(&mut Cv, &Spec), art: fn(&Pr)) -> Spec {
    let mut s = Spec::new(id, w, h, body, art);
    s.look = look;
    s.ext = [8.0, 0.0, 8.0, 0.0];
    s
}

fn look(c: C, ink: C, finish: Finish) -> Look {
    Look {
        c,
        ink,
        finish,
        ..Default::default()
    }
}

/// The enclosure: jacks, the shell in its colour and finish, a light inner edge.
fn shell(cv: &mut Cv, s: &Spec, jack_y: f32) {
    let (w, h) = (s.w, s.h);
    if jack_y > 0.0 {
        kit::jacks(cv, w, jack_y * h, 13.0);
    }
    let Some(p) = kit::rrect(0.0, 0.0, w, h, s.radius) else {
        return;
    };
    kit::enclosure(
        cv,
        &p,
        (0.0, 0.0, w, h),
        &kit::body_grad(s.look.c, 0.0, 0.0, w, h),
        s.look.finish,
    );
    if let Some(p) = kit::rrect(1.0, 1.0, w - 2.0, h - 2.0, (s.radius - 1.0).max(0.0)) {
        cv.stroke(&p, &kit::col(0xffffff, 0.2), 0.9);
    }
}

/// An effects-mockup box: a vertical shade of its colour (light top edge, dark bottom).
fn shell_v(cv: &mut Cv, s: &Spec, jack_y: f32) {
    let (w, h, c) = (s.w, s.h, s.look.c);
    if jack_y > 0.0 {
        kit::jacks(cv, w, jack_y * h, 18.0);
    }
    let Some(p) = kit::rrect(0.0, 0.0, w, h, s.radius) else {
        return;
    };
    // the box's depth under it
    if let Some(d) = kit::rrect(0.0, 4.0, w, h, s.radius) {
        cv.fill(&d, &kit::col(kit::dk(c, 0.5), 1.0));
    }
    cv.fill(
        &p,
        &kit::lin(
            0.0,
            0.0,
            0.0,
            h,
            &[
                (0.0, kit::lt(c, 0.14), 1.0),
                (0.26, c, 1.0),
                (0.7, c, 1.0),
                (1.0, kit::dk(c, 0.14), 1.0),
            ],
        ),
    );
    let m = cv.mask(&p);
    s.look.finish.apply(cv, &m, (0.0, 0.0, w, h), &p);
    cv.stroke(&p, &kit::col(0, 0.35), 1.0);
    if let Some(p) = kit::rrect(1.0, 1.0, w - 2.0, h - 2.0, (s.radius - 1.0).max(0.0)) {
        cv.stroke(&p, &kit::col(0xffffff, 0.3), 0.9);
    }
}

fn screws4(cv: &mut Cv, w: f32, h: f32, inset: f32, r: f32) {
    for (i, (x, y)) in [
        (inset, inset),
        (w - inset, inset),
        (inset, h - inset),
        (w - inset, h - inset),
    ]
    .into_iter()
    .enumerate()
    {
        kit::screw(cv, x, y, r, 20.0 + 40.0 * i as f32, true);
    }
}

fn above(size: f32, c: C) -> Lab {
    Lab::new(LabPos::Above, size, c)
}

fn below(size: f32, c: C) -> Lab {
    Lab::new(LabPos::Below, size, c)
}

pub fn of(id: &str) -> Option<Spec> {
    Some(match id {
        "squeeze" => squeeze(),
        "bass_comp" => low_lock(),
        "boost" => echo_pre(),
        "green" => mean_green(),
        "gold" => gold_pegasus(),
        "germanium" => copper_top(),
        "rodent" => rodent(),
        "bass_drive" => bass_pilot(),
        "big_pi" => wall_of_wool(),
        "phaser" => script_phase(),
        "flanger" => jet117(),
        "analog_delay" => graphite_echo(),
        "mod_delay" => mod_delay(),
        "room" => room(),
        "hall" => hall(),
        _ => return None,
    })
}

// -- dynamics ---------------------------------------------------------------------------------------------------------

const MW: f32 = 132.0;
const MH: f32 = 246.4;

fn squeeze() -> Spec {
    let mut s = boxed(
        "squeeze",
        MW,
        MH,
        look(0xc8202a, 0x111111, Finish::Gloss),
        squeeze_body,
        squeeze_art,
    );
    s.radius = MW * 0.045;
    s.knobs = vec![
        kn(
            2,
            0.27 * MW,
            0.15 * MH,
            13.0,
            Ks::Mxr,
            below(6.2, 0x111111).gap(3.0),
        ),
        kn(
            0,
            0.73 * MW,
            0.15 * MH,
            13.0,
            Ks::Mxr,
            below(6.2, 0x111111).gap(3.0),
        ),
        kn(
            1,
            0.5 * MW,
            0.34 * MH,
            7.2,
            Ks::Mxr,
            below(5.6, 0x111111).gap(2.5),
        ),
    ];
    s.led = led(0.5 * MW, 0.062 * MH, 2.3);
    s.switch = Sw::Stomp(0.5 * MW, 0.82 * MH, 16.5);
    s
}

fn squeeze_body(cv: &mut Cv, s: &Spec) {
    shell(cv, s, 0.22);
}

fn squeeze_art(pr: &Pr) {
    // the script's swash, following it up
    let swash: Vec<_> = (0..=16)
        .map(|i| i as f32 / 16.0)
        .map(|t| pr.f.p(25.0 + 85.0 * t, 160.0 - 15.0 * t + 5.0 * t * (t - 1.0)))
        .collect();
    pr.p.add(eframe::egui::Shape::line(
        swash,
        Stroke::new(pr.f.s(1.9).max(0.8), kit::c32(0x111111)),
    ));
    pr.rot(
        "squeeze",
        MW / 2.0,
        0.545 * MH,
        35.0,
        0x111111,
        Lettering::Brush,
        -7.0,
    );
    pr.t(
        "COMPRESSOR",
        MW / 2.0,
        0.685 * MH,
        Align2::CENTER_CENTER,
        8.0,
        0x111111,
        Lettering::Condensed,
        MW * 0.8,
    );
}

const LW: f32 = 206.8;
const LH: f32 = 261.8;

fn low_lock() -> Spec {
    let mut s = boxed(
        "bass_comp",
        LW,
        LH,
        look(0x26384a, 0xdfe8f0, Finish::Grain),
        low_lock_body,
        low_lock_art,
    );
    s.radius = LW * 0.045;
    let lab = |c: C| below(6.0, c).gap(3.0);
    let cyan = 0x38c6e8;
    s.knobs = vec![
        kn(0, 0.27 * LW, 0.17 * LH, 20.0, Ks::Modern(cyan), lab(0xdfe8f0)),
        kn(3, 0.73 * LW, 0.17 * LH, 20.0, Ks::Modern(0xffffff), lab(0xdfe8f0)),
        kn(1, 0.27 * LW, 0.41 * LH, 20.0, Ks::Modern(cyan), lab(0xdfe8f0)),
        kn(2, 0.73 * LW, 0.41 * LH, 20.0, Ks::Modern(0xffffff), lab(0xdfe8f0)),
    ];
    s.led = Some(Led {
        x: 0.5 * LW,
        y: 0.765 * LH,
        r: 2.4,
        c: 0xeaf6ff,
        jewel: false,
        bezel: true,
        slit: false,
    });
    s.switch = Sw::Stomp(0.5 * LW, 0.87 * LH, 21.0);
    s
}

fn low_lock_body(cv: &mut Cv, s: &Spec) {
    shell(cv, s, 0.22);
    // a padlock: its shackle stands round the meter, its body carries the name (P61 R3, D1082)
    let (cx, r, top, foot) = (LW / 2.0, 17.0, 34.0, PADLOCK.1 + 8.0);
    let hoop = |dx: f32, dy: f32, r: f32| {
        let mut pts = vec![(cx - r + dx, foot + dy)];
        pts.extend(kit::arc_pts(cx + dx, top + dy, r, 180.0, 360.0, 30));
        pts.push((cx + r + dx, foot + dy));
        qrs_ui::raster::polyline(&pts)
    };
    for (dx, dy, r, c, a, w) in [
        (1.6, 3.0, r, 0x000000, 0.35, 11.0),
        (0.0, 0.0, r, 0x14181d, 1.0, 10.0),
        (0.0, 0.0, r, 0x5d6873, 1.0, 7.6),
        (-0.6, -0.4, r, 0x8b97a3, 1.0, 3.6),
        (-1.0, -0.8, r + 0.6, 0xdfe7ee, 0.8, 1.0),
    ] {
        if let Some(p) = hoop(dx, dy, r) {
            cv.stroke(&p, &kit::col(c, a), w);
        }
    }
    let (x, y, w, h) = PADLOCK;
    cv.rect(x + 1.0, y + 3.0, w, h, 8.0, &kit::col(0, 0.45));
    if let Some(p) = kit::rrect(x, y, w, h, 8.0) {
        cv.fill(
            &p,
            &kit::lin(
                0.0,
                y,
                0.0,
                y + h,
                &[(0.0, 0xf3bd4b, 1.0), (0.45, 0xdd9a22, 1.0), (1.0, 0xa96a10, 1.0)],
            ),
        );
        cv.stroke(&p, &kit::col(0x4a2c06, 1.0), 1.4);
    }
    if let Some(p) = kit::rrect(x + 1.6, y + 1.6, w - 3.2, h - 3.2, 6.6) {
        cv.stroke(&p, &kit::col(0xfff0c0, 0.55), 0.8);
    }
    // the keyhole
    let (kx, ky) = (x + w - 17.0, y + h * 0.42);
    cv.circle(kx, ky, 5.6, &kit::col(0x241503, 1.0));
    if let Some(p) = kit::poly(&[
        (kx - 2.2, ky + 2.0),
        (kx + 2.2, ky + 2.0),
        (kx + 4.2, y + h * 0.82),
        (kx - 4.2, y + h * 0.82),
    ]) {
        cv.fill(&p, &kit::col(0x241503, 1.0));
    }
}

/// The padlock's body: x, y, width, height.
const PADLOCK: (f32, f32, f32, f32) = (22.0, 149.0, LW - 44.0, 41.0);

fn low_lock_art(pr: &Pr) {
    pr.keep(LW / 2.0 - 22.0, 12.0, 44.0, 138.0);
    pr.keep(PADLOCK.0, PADLOCK.1, PADLOCK.2, PADLOCK.3);
    // the gain-reduction bar: amber and green lit while it's on
    let (bx, by) = (LW / 2.0 - 4.0, 0.12 * LH);
    for (i, (c, lit)) in [(0xf0645a, false), (0xf2b53c, true), (0x3ec46d, true)]
        .into_iter()
        .enumerate()
    {
        let y = by + i as f32 * 26.0;
        let on = lit && pr.on();
        let r = pr.f.rect(bx, y, 8.0, 22.0);
        if on {
            pr.p.rect_filled(r.expand(pr.f.s(2.5)), 4.0, kit::c32a(c, 0.3));
        }
        pr.p.rect_filled(r, pr.f.s(2.5), kit::c32(if on { c } else { kit::mix(c, 0, 0.7) }));
        pr.p.rect_filled(
            pr.f.rect(bx + 1.5, y + 1.5, 2.0, 9.0),
            1.0,
            Color32::from_white_alpha(if on { 120 } else { 30 }),
        );
    }
    pr.t(
        "GR",
        LW / 2.0,
        by + 86.0,
        Align2::CENTER_CENTER,
        7.0,
        0x8fa0b0,
        Lettering::Condensed,
        20.0,
    );
    pr.t(
        "LOW LOCK",
        PADLOCK.0 + (PADLOCK.2 - 26.0) / 2.0,
        PADLOCK.1 + 17.5,
        Align2::CENTER_CENTER,
        19.0,
        0x241503,
        Lettering::Heavy,
        PADLOCK.2 - 42.0,
    );
    pr.t(
        "MULTIBAND BASS COMPRESSOR",
        PADLOCK.0 + (PADLOCK.2 - 26.0) / 2.0,
        PADLOCK.1 + 32.5,
        Align2::CENTER_CENTER,
        7.6,
        0x4a2c06,
        Lettering::Condensed,
        PADLOCK.2 - 42.0,
    );
}

const EW: f32 = 83.6;
const EH: f32 = 198.0;
const BROWN: C = 0x3b2a1c;

fn echo_pre() -> Spec {
    let mut s = boxed(
        "boost",
        EW,
        EH,
        look(0xd9d3c4, BROWN, Finish::Gloss),
        echo_pre_body,
        echo_pre_art,
    );
    s.radius = EW * 0.06;
    s.knobs = vec![
        kn(
            0,
            0.5 * EW,
            0.215 * EH,
            18.0,
            Ks::Mxr,
            Lab::new(LabPos::At(EW / 2.0, 0.34 * EH), 6.4, BROWN),
        ),
        kn(
            1,
            0.5 * EW,
            0.455 * EH,
            7.5,
            Ks::Mxr,
            Lab::new(LabPos::At(EW / 2.0, 0.53 * EH), 5.8, BROWN),
        ),
    ];
    s.led = Some(Led {
        x: 0.5 * EW,
        y: 0.055 * EH,
        r: 2.7,
        c: 0x3aa0ff,
        jewel: false,
        bezel: true,
        slit: false,
    });
    s.switch = Sw::Stomp(0.5 * EW, 0.855 * EH, 14.5);
    s
}

fn echo_pre_body(cv: &mut Cv, s: &Spec) {
    shell(cv, s, 0.3);
    let p = kit::col(BROWN, 1.0);
    cv.rect(0.12 * EW, 0.585 * EH, 0.76 * EW, 0.8, 0.0, &p);
    cv.rect(0.12 * EW, 0.594 * EH, 0.76 * EW, 0.5, 0.0, &p);
    cv.rect(0.12 * EW, 0.717 * EH, 0.76 * EW, 0.5, 0.0, &p);
    cv.rect(0.12 * EW, 0.725 * EH, 0.76 * EW, 0.8, 0.0, &p);
}

fn echo_pre_art(pr: &Pr) {
    pr.t(
        "ECHO",
        EW / 2.0,
        0.627 * EH,
        Align2::CENTER_CENTER,
        12.5,
        BROWN,
        Lettering::Condensed,
        EW * 0.76,
    );
    pr.t(
        "PRE",
        EW / 2.0,
        0.688 * EH,
        Align2::CENTER_CENTER,
        12.5,
        BROWN,
        Lettering::Condensed,
        EW * 0.76,
    );
}

// -- drive ------------------------------------------------------------------------------------------------------------------

const TW: f32 = 162.8;
const TH: f32 = 272.8;

fn mean_green() -> Spec {
    let mut s = boxed(
        "green",
        TW,
        TH,
        look(0x3f8a4a, 0xf4f4f0, Finish::Satin),
        mean_green_body,
        mean_green_art,
    );
    s.radius = TW * 0.07;
    let lab = above(6.2, 0xf4f4f0).gap(4.0);
    s.knobs = vec![
        kn(0, 0.25 * TW, 0.135 * TH, 16.0, Ks::Mxr, lab.text("OVERDRIVE")),
        kn(2, 0.75 * TW, 0.135 * TH, 16.0, Ks::Mxr, lab),
        kn(1, 0.5 * TW, 0.265 * TH, 11.5, Ks::Mxr, lab),
    ];
    s.led = led(TW / 2.0, 0.07 * TH, 2.4);
    let (x0, x1) = (0.065 * TW, 0.935 * TW);
    s.switch = Sw::Area(x0, 0.422 * TH, x1 - x0, 0.556 * TH);
    s
}

fn kidney() -> Option<tiny_skia::Path> {
    let (w, h) = (TW, TH);
    let (x0, x1) = (0.065 * w, 0.935 * w);
    let mut b = tiny_skia::PathBuilder::new();
    b.move_to(x0, 0.53 * h);
    b.cubic_to(x0, 0.462 * h, 0.2 * w, 0.428 * h, 0.5 * w, 0.422 * h);
    b.cubic_to(0.8 * w, 0.428 * h, x1, 0.462 * h, x1, 0.53 * h);
    b.cubic_to(x1 - 0.025 * w, 0.68 * h, x1 - 0.025 * w, 0.8 * h, x1, 0.915 * h);
    b.quad_to(x1, 0.978 * h, 0.84 * w, 0.978 * h);
    b.line_to(0.16 * w, 0.978 * h);
    b.quad_to(x0, 0.978 * h, x0, 0.915 * h);
    b.cubic_to(x0 + 0.025 * w, 0.8 * h, x0 + 0.025 * w, 0.68 * h, x0, 0.53 * h);
    b.close();
    b.finish()
}

fn mean_green_body(cv: &mut Cv, s: &Spec) {
    shell(cv, s, 0.2);
    let Some(d) = kidney() else { return };
    if let Some(sh) = d
        .clone()
        .transform(tiny_skia::Transform::from_translate(0.0, 2.0))
    {
        cv.fill(&sh, &kit::col(0, 0.4));
    }
    cv.fill(&d, &kit::body_grad(s.look.c, 0.0, 0.42 * TH, TW, 0.56 * TH));
    cv.fill(&d, &kit::gloss(0.0, 0.42 * TH, TW, 0.56 * TH));
    cv.stroke(&d, &kit::col(0, 0.6), 1.3);
    let m = cv.mask(&d);
    if let Some(d2) = d
        .clone()
        .transform(tiny_skia::Transform::from_translate(0.0, 1.1))
    {
        cv.stroke_in(&d2, &kit::col(0xffffff, 0.3), 0.8, &m);
    }
    let ink = s.look.ink;
    cv.rect(0.17 * TW, 0.535 * TH, 0.66 * TW, 0.9, 0.0, &kit::col(ink, 0.8));
    cv.rect(0.17 * TW, 0.618 * TH, 0.66 * TW, 0.9, 0.0, &kit::col(ink, 0.8));
}

fn mean_green_art(pr: &Pr) {
    let ink = 0xf4f4f0;
    pr.t(
        "OVER DRIVE",
        TW / 2.0,
        0.5 * TH,
        Align2::CENTER_CENTER,
        7.4,
        ink,
        Lettering::Condensed,
        TW * 0.6,
    );
    pr.t(
        "MEAN GREEN",
        TW / 2.0,
        0.577 * TH,
        Align2::CENTER_CENTER,
        15.0,
        ink,
        Lettering::Heavy,
        TW * 0.64,
    );
    pr.ta(
        "quickRS",
        TW / 2.0,
        0.915 * TH,
        Align2::CENTER_CENTER,
        8.0,
        ink,
        Lettering::Heavy,
        TW * 0.5,
    );
}

const PW: f32 = 206.8;
const PH: f32 = 259.6;
const OX: C = 0x5a1a1a;

/// The winged horse, rearing: solid shapes stamped into the lid (true) and the gap that frees the wing (false), about
/// 100 units square. An original drawing.
const PEGASUS: &[(&str, bool)] = &[
    (
        "M33.0 57.0 C31.9 54.8 29.8 53.4 27.5 52.8 C25.0 52.1 22.4 52.3 20.0 53.4 C17.3 54.6 15.2 56.5 13.6 59.0 C12.0 61.6 11.7 64.4 11.2 67.5 C10.7 70.4 11.6 73.1 10.8 76.0 C9.9 79.4 7.8 83.0 6.6 85.0 C8.6 84.4 12.2 83.4 14.6 81.4 C16.6 79.7 17.9 72.5 18.6 75.0 C19.7 78.7 17.2 82.0 15.8 85.6 C15.1 87.5 13.5 89.5 12.6 90.6 C14.9 89.7 19.2 88.1 21.6 85.4 C24.0 82.7 24.6 79.4 25.6 76.0 C26.3 73.3 25.7 70.7 26.4 68.0 C26.9 66.2 27.4 64.4 29.0 63.4 C30.2 62.7 32.2 65.2 33.0 64.0 C34.3 61.9 34.1 59.2 33.0 57.0 Z",
        true,
    ),
    (
        "M44.0 68.0 C46.8 65.2 51.1 64.0 55.0 65.0 C57.8 65.7 58.9 69.2 59.4 72.0 C59.9 74.5 58.5 76.7 57.6 79.0 C57.0 80.6 54.9 81.3 55.0 83.0 C55.1 85.2 56.8 86.7 58.0 88.5 C58.9 89.8 59.8 90.9 61.0 92.0 C62.1 93.0 63.6 93.9 64.4 94.4 C62.4 94.9 59.8 95.7 57.8 96.2 C57.3 95.3 56.5 93.7 55.6 92.4 C54.3 90.4 52.8 89.0 51.6 87.0 C50.7 85.4 49.8 84.0 49.6 82.2 C49.4 80.4 51.1 78.8 50.6 77.0 C50.1 75.2 48.1 74.5 47.0 73.0 C45.8 71.4 42.6 69.4 44.0 68.0 Z",
        true,
    ),
    (
        "M63.0 13.0 C64.1 11.2 64.8 8.8 65.2 7.5 C65.6 8.8 66.3 11.1 67.6 12.6 C68.8 14.0 70.7 14.2 72.0 15.5 C73.8 17.2 74.9 19.1 76.5 21.0 C78.1 22.9 79.6 24.5 81.0 26.5 C81.6 27.3 82.2 28.2 82.2 29.2 C82.2 30.2 81.6 31.1 80.8 31.6 C79.8 32.2 78.7 32.3 77.6 32.0 C76.3 31.6 75.7 30.4 74.5 29.8 C73.2 29.1 72.0 28.0 70.5 28.2 C69.4 28.3 68.5 29.4 68.2 30.5 C67.7 32.4 68.0 34.1 68.4 36.0 C69.0 38.6 70.6 40.4 71.0 43.0 C71.3 45.4 71.4 47.6 70.4 49.8 C69.2 52.6 67.1 54.3 65.0 56.5 C62.9 58.6 60.8 60.1 58.5 62.0 C56.6 63.6 54.5 64.5 53.0 66.5 C52.0 67.8 52.3 69.5 51.5 71.0 C50.4 73.1 49.1 74.7 47.5 76.5 C46.1 78.1 44.0 78.7 43.0 80.6 C42.4 81.8 42.8 83.2 43.2 84.5 C43.9 86.7 45.1 88.4 46.2 90.5 C46.7 91.4 47.2 92.2 47.8 93.0 C48.7 94.3 49.9 95.8 50.6 96.6 C48.4 96.6 45.6 96.6 43.4 96.6 C43.1 95.8 42.6 94.2 42.0 93.0 C41.0 91.0 39.9 89.4 38.8 87.5 C37.6 85.5 36.3 83.9 35.6 81.6 C35.2 80.4 35.7 79.2 36.0 78.0 C36.4 76.4 38.0 75.0 37.4 73.5 C36.6 71.3 34.0 70.9 32.6 69.0 C31.1 66.9 29.8 65.0 29.4 62.5 C29.0 60.0 29.3 57.6 30.6 55.5 C32.1 52.8 34.6 51.4 37.0 49.5 C39.3 47.7 41.7 46.8 44.0 45.0 C46.3 43.3 48.4 41.9 50.0 39.5 C51.8 36.8 52.4 34.0 53.5 31.0 C54.7 27.9 55.2 25.0 56.5 22.0 C57.5 19.8 58.6 18.0 60.0 16.0 C60.9 14.8 62.2 14.3 63.0 13.0 Z",
        true,
    ),
    (
        "M62.0 42.0 C63.6 39.7 67.2 42.6 70.0 42.5 C72.5 42.4 74.6 42.0 77.0 41.5 C79.8 41.0 82.1 39.7 85.0 39.6 C86.2 39.5 87.7 39.9 88.2 41.0 C88.8 42.3 88.0 43.6 87.6 45.0 C87.0 47.0 86.0 48.6 85.4 50.6 C85.1 51.5 85.0 52.4 85.2 53.4 C85.5 54.9 86.2 56.7 86.6 57.6 C85.0 57.1 82.8 56.5 81.2 56.0 C81.3 55.1 81.4 53.4 81.6 52.0 C81.9 50.2 82.5 48.8 82.6 47.0 C82.6 46.5 82.5 45.5 82.0 45.6 C79.7 46.2 78.1 47.6 76.0 48.6 C73.6 49.8 71.5 51.0 69.0 52.0 C66.6 52.9 63.5 56.1 62.0 54.0 C59.6 50.6 59.6 45.4 62.0 42.0 Z",
        true,
    ),
    (
        "M60.0 50.0 C61.6 48.1 64.7 49.7 67.0 50.6 C69.4 51.5 70.9 53.5 73.0 55.0 C75.3 56.6 77.7 57.4 79.6 59.4 C80.4 60.2 80.6 61.6 80.0 62.6 C79.1 64.1 77.4 64.6 76.0 65.6 C74.5 66.6 73.0 67.3 71.6 68.4 C70.9 69.0 70.3 69.6 70.0 70.4 C69.5 71.7 69.4 73.5 69.4 74.4 C68.1 73.3 66.3 71.7 65.0 70.6 C65.4 69.8 66.1 68.3 67.0 67.4 C68.6 65.8 70.3 64.8 72.0 63.4 C72.5 63.0 74.0 62.4 73.4 62.0 C71.6 60.9 69.6 61.3 67.6 60.8 C64.9 60.2 61.6 61.2 60.0 59.0 C58.2 56.4 58.0 52.4 60.0 50.0 Z",
        true,
    ),
    (
        "M64.4 11.6 C63.7 9.0 59.7 9.6 57.0 9.6 C54.6 9.6 52.8 11.5 50.4 11.6 C48.3 11.7 45.9 10.7 44.6 10.2 C45.3 11.3 46.6 13.3 48.0 14.6 C49.2 15.7 52.9 15.8 52.0 17.2 C50.8 19.0 48.1 17.9 46.0 17.6 C44.0 17.3 41.8 16.2 40.6 15.6 C41.1 16.9 41.9 19.2 43.4 20.6 C45.2 22.3 48.6 21.7 49.6 24.0 C50.3 25.5 46.6 24.5 45.0 24.2 C43.4 23.9 41.7 22.9 40.8 22.4 C41.3 23.7 42.2 26.0 43.6 27.4 C45.5 29.3 47.6 30.3 50.0 31.6 C52.0 32.7 53.8 34.6 56.0 34.0 C58.8 33.1 61.0 30.8 62.0 28.0 C64.0 22.6 65.9 17.2 64.4 11.6 Z",
        true,
    ),
    (
        "M63.0 44.0 C62.8 41.3 61.7 39.1 60.0 37.0 C57.7 34.2 55.1 32.4 52.0 30.5 C48.7 28.5 45.6 27.4 42.0 26.0 C37.9 24.4 33.9 24.1 30.0 22.0 C26.1 19.9 23.1 17.3 20.0 14.0 C17.4 11.2 16.9 7.4 14.0 5.0 C12.4 3.6 9.4 2.4 8.0 4.0 C5.6 6.7 6.0 10.4 6.0 14.0 C6.0 18.3 6.5 22.0 8.0 26.0 C9.4 29.8 11.4 32.8 14.0 36.0 C16.4 38.9 19.0 40.8 22.0 43.0 C25.3 45.4 28.3 47.2 32.0 49.0 C36.1 51.0 39.6 52.7 44.0 54.0 C47.4 55.0 50.5 56.1 54.0 55.5 C56.9 55.0 59.2 53.3 61.0 51.0 C62.6 49.0 63.2 46.5 63.0 44.0 Z",
        false,
    ),
    (
        "M60.6 45.0 C60.4 42.5 59.3 40.4 57.6 38.6 C55.4 36.2 52.8 34.9 50.0 33.4 C46.9 31.7 43.9 31.0 40.6 29.6 C37.2 28.2 34.1 27.3 31.0 25.4 C27.9 23.5 25.4 21.4 23.0 18.6 C20.3 15.4 18.7 12.0 16.6 8.4 C15.2 6.1 13.8 3.2 13.0 1.6 C12.5 3.5 11.5 7.0 11.6 10.0 C11.7 12.7 12.4 15.1 13.4 17.6 C14.2 19.5 18.7 22.8 16.6 22.6 C13.1 22.2 10.1 18.8 8.4 17.0 C8.4 18.8 8.5 22.1 9.6 24.6 C10.8 27.2 12.5 29.1 14.6 31.0 C16.2 32.4 22.1 33.7 20.0 34.0 C16.7 34.5 12.9 32.6 10.8 31.6 C11.5 33.2 12.8 36.1 14.6 38.0 C16.4 39.9 18.6 40.9 21.0 42.0 C22.8 42.8 28.4 42.5 26.6 43.4 C23.8 44.9 19.8 44.2 17.6 43.8 C18.9 44.8 21.3 46.6 23.6 47.6 C26.1 48.6 28.4 49.1 31.0 49.4 C32.7 49.6 37.2 47.7 36.0 49.0 C34.1 51.1 30.5 51.7 28.6 52.0 C30.3 52.6 33.3 53.8 36.0 54.0 C38.8 54.3 41.2 53.6 44.0 53.4 C46.8 53.2 49.3 53.6 52.0 53.0 C54.5 52.4 56.7 51.7 58.6 50.0 C60.0 48.7 60.8 46.9 60.6 45.0 Z",
        true,
    ),
];

fn gold_pegasus() -> Spec {
    let mut l = look(0xc9a54c, OX, Finish::None);
    l.style = Lettering::Engraved;
    let mut s = boxed("gold", PW, PH, l, gold_body, gold_art);
    s.radius = PW * 0.05;
    let lab = above(6.6, OX).style(Lettering::Engraved);
    s.knobs = vec![
        kn(0, 0.2 * PW, 0.17 * PH, 17.0, Ks::Mxr, lab),
        kn(1, 0.5 * PW, 0.17 * PH, 17.0, Ks::Mxr, lab),
        kn(2, 0.8 * PW, 0.17 * PH, 17.0, Ks::Mxr, lab),
    ];
    s.led = led(0.5 * PW, 0.725 * PH, 2.6);
    s.switch = Sw::Stomp(0.5 * PW, 0.865 * PH, 21.0);
    s
}

fn gold_body(cv: &mut Cv, s: &Spec) {
    kit::jacks(cv, PW, 0.22 * PH, 13.0);
    let Some(p) = kit::rrect(0.0, 0.0, PW, PH, s.radius) else {
        return;
    };
    let gold = kit::lin(
        0.0,
        0.0,
        0.8 * PW,
        PH,
        &[
            (0.0, 0xecd58e, 1.0),
            (0.25, 0xcfae58, 1.0),
            (0.5, 0xe2c779, 1.0),
            (0.78, 0xb8953f, 1.0),
            (1.0, 0x8f7230, 1.0),
        ],
    );
    kit::enclosure(cv, &p, (0.0, 0.0, PW, PH), &gold, Finish::None);
    metal::blasted(cv, &p, (0.0, 0.0, PW, PH));
    metal::stamped(cv, PEGASUS, (6.0, 74.0, 1.05), OX, 0xfff0bd);
    cv.rect(0.52 * PW, 144.0, 0.42 * PW, 0.9, 0.0, &kit::col(OX, 1.0));
}

fn gold_art(pr: &Pr) {
    let x = 0.73 * PW;
    let line = |s: &str, y: f32, size: f32| {
        pr.t(
            s,
            x,
            y,
            Align2::CENTER_CENTER,
            size,
            OX,
            Lettering::Engraved,
            0.43 * PW,
        );
    };
    line("GOLD", 107.0, 27.0);
    line("PEGASUS", 131.0, 16.5);
    line("OVERDRIVE", 154.0, 9.5);
}

const CREAM: C = 0xefe3c6;

fn copper_top() -> Spec {
    let mut s = boxed(
        "germanium",
        PW,
        261.8,
        look(0xb45a2e, CREAM, Finish::None),
        copper_body,
        copper_art,
    );
    let h = 261.8;
    s.radius = PW * 0.045;
    let lab = below(6.2, CREAM).gap(3.0);
    s.knobs = vec![
        kn(0, 0.2 * PW, 0.18 * h, 18.0, Ks::Chrome, lab),
        kn(1, 0.5 * PW, 0.18 * h, 18.0, Ks::Chrome, lab),
        kn(2, 0.8 * PW, 0.18 * h, 18.0, Ks::Chrome, lab),
    ];
    s.led = Some(Led {
        x: 0.5 * PW,
        y: 0.71 * h,
        r: 2.6,
        c: 0xffb000,
        jewel: false,
        bezel: true,
        slit: false,
    });
    s.switch = Sw::Stomp(0.5 * PW, 0.855 * h, 21.0);
    s
}

fn copper_body(cv: &mut Cv, s: &Spec) {
    shell(cv, s, 0.22);
    let (w, h) = (s.w, s.h);
    if let Some(p) = kit::rrect(1.0, 1.0, w - 2.0, h - 2.0, s.radius - 1.0) {
        metal::hammered(cv, &p, (0.0, 0.0, w, h), 6.5, 0.38, 0xffd8bc, Some(0x5fa88c));
        cv.stroke(&p, &kit::col(0xffe2cc, 0.35), 0.9);
    }
    screws4(cv, w, h, 9.0, 3.0);
    let (lx, ly, lw, lh) = (0.15 * w, 0.40 * h, 0.70 * w, 0.23 * h);
    cv.rect(lx + 0.6, ly + 1.6, lw, lh, 3.0, &kit::col(0, 0.4));
    cv.rect(lx, ly, lw, lh, 3.0, &kit::col(CREAM, 1.0));
    if let Some(p) = kit::rrect(lx, ly, lw, lh, 3.0) {
        cv.stroke(&p, &kit::col(0x6b3a1c, 1.0), 0.8);
    }
    if let Some(p) = kit::rrect(lx + 3.0, ly + 3.0, lw - 6.0, lh - 6.0, 2.0) {
        cv.stroke(&p, &kit::col(0x1c1a17, 1.0), 0.7);
    }
    cv.rect(lx + 8.0, ly + 9.0, 34.0, 38.0, 1.5, &kit::col(0xfff8e8, 1.0));
    if let Some(p) = kit::rrect(lx + 8.0, ly + 9.0, 34.0, 38.0, 1.5) {
        cv.stroke(&p, &kit::col(0x1c1a17, 1.0), 1.2);
    }
}

fn copper_art(pr: &Pr) {
    let (w, h) = (pr.spec.w, pr.spec.h);
    let (lx, ly, lw, lh) = (0.15 * w, 0.40 * h, 0.70 * w, 0.23 * h);
    let ink = 0x1c1a17;
    pr.t(
        "32",
        lx + 11.0,
        ly + 14.0,
        Align2::LEFT_CENTER,
        6.0,
        ink,
        Lettering::Condensed,
        14.0,
    );
    pr.ta(
        "Ge",
        lx + 25.0,
        ly + 30.0,
        Align2::CENTER_CENTER,
        18.0,
        ink,
        Lettering::Heavy,
        30.0,
    );
    pr.t(
        "72.63",
        lx + 25.0,
        ly + 42.0,
        Align2::CENTER_CENTER,
        4.6,
        ink,
        Lettering::Condensed,
        30.0,
    );
    pr.t(
        "COPPER",
        lx + 50.0,
        ly + 20.0,
        Align2::LEFT_CENTER,
        17.0,
        ink,
        Lettering::Condensed,
        lw - 56.0,
    );
    pr.t(
        "TOP",
        lx + 50.0,
        ly + 37.0,
        Align2::LEFT_CENTER,
        17.0,
        ink,
        Lettering::Condensed,
        lw - 56.0,
    );
    pr.t(
        "GERMANIUM OVERDRIVE",
        lx + lw / 2.0,
        ly + lh - 7.0,
        Align2::CENTER_CENTER,
        5.0,
        ink,
        Lettering::Condensed,
        lw - 10.0,
    );
}

const RW: f32 = 220.0;
const RH: f32 = 259.6;

fn rodent() -> Spec {
    let mut s = boxed(
        "rodent",
        RW,
        RH,
        look(0x1d1e21, 0xf0f0ee, Finish::Crinkle),
        rodent_body,
        rodent_art,
    );
    s.radius = RW * 0.035;
    let lab = above(6.4, 0xf0f0ee);
    s.knobs = vec![
        kn(0, 0.2 * RW, 0.145 * RH, 14.0, Ks::Mxr, lab),
        kn(1, 0.5 * RW, 0.145 * RH, 14.0, Ks::Mxr, lab),
        kn(2, 0.8 * RW, 0.145 * RH, 14.0, Ks::Mxr, lab),
    ];
    s.led = led(0.5 * RW, 0.715 * RH, 2.6);
    s.switch = Sw::Stomp(0.5 * RW, 0.85 * RH, 23.0);
    s
}

fn rodent_body(cv: &mut Cv, s: &Spec) {
    shell(cv, s, 0.22);
}

fn rodent_art(pr: &Pr) {
    let r = pr.t(
        "RODENT",
        RW / 2.0,
        0.49 * RH,
        Align2::CENTER_CENTER,
        44.0,
        0xf4f4f2,
        Lettering::Heavy,
        0.8 * RW,
    );
    // worn print: dark specks over the logo
    let n = 70;
    for i in 0..n {
        let x = r.min.x + kit::hash01(i * 3 + 500) * r.width();
        let y = r.min.y + r.height() * (0.2 + 0.6 * kit::hash01(i * 3 + 501));
        let rad = pr.f.s(0.5 + 1.0 * kit::hash01(i * 3 + 502)).max(0.4);
        pr.p.circle_filled(eframe::egui::pos2(x, y), rad, Color32::from_rgb(29, 30, 33));
    }
    pr.plain(
        "distortion",
        RW / 2.0,
        0.6 * RH,
        Align2::CENTER_CENTER,
        10.0,
        0xe8e8e6,
        800,
    );
}

const BW: f32 = 209.0;
const BH: f32 = 264.0;

fn bass_pilot() -> Spec {
    let mut s = boxed(
        "bass_drive",
        BW,
        BH,
        look(0xbfc1c2, 0x151515, Finish::None),
        bass_pilot_body,
        bass_pilot_art,
    );
    s.radius = BW * 0.04;
    let lab = above(6.0, 0x151515);
    s.knobs = vec![
        kn(3, 0.14 * BW, 0.15 * BH, 12.0, Ks::Mxr, lab),
        kn(1, 0.38 * BW, 0.15 * BH, 12.0, Ks::Mxr, lab),
        kn(2, 0.62 * BW, 0.15 * BH, 12.0, Ks::Mxr, lab),
        kn(0, 0.86 * BW, 0.15 * BH, 12.0, Ks::Mxr, lab),
    ];
    s.led = led(0.28 * BW + 34.0, 0.815 * BH, 2.5);
    s.switch = Sw::Stomp(0.28 * BW, 0.815 * BH, 21.0);
    s
}

const NAVY: C = 0x182c5c;
const BRASS: C = 0xb0863a;

/// The badge's right wing, longest feather first, and the bass clef in its roundel: about its centre.
const FEATHERS: [&str; 5] = [
    "M12.0 -17.7 C18.4 -18.8 30.2 -20.8 40.0 -22.1 C51.2 -23.7 60.8 -24.5 72.0 -25.9 C78.0 -26.6 83.0 -28.8 89.0 -28.1 C90.9 -27.9 92.5 -25.5 92.0 -23.7 C91.5 -21.7 88.9 -21.3 87.0 -20.6 C80.5 -18.2 74.8 -16.3 68.0 -14.8 C56.9 -12.3 47.3 -10.6 36.0 -9.2 C27.7 -8.1 17.5 -7.9 12.0 -7.8 C12.0 -10.7 12.0 -14.7 12.0 -17.7 Z",
    "M12.0 -9.8 C17.6 -10.6 27.9 -12.2 36.5 -13.2 C46.3 -14.2 54.7 -14.7 64.5 -15.4 C69.6 -15.8 74.0 -17.2 79.0 -16.4 C80.7 -16.1 82.5 -14.0 82.0 -12.4 C81.4 -10.4 78.9 -10.1 77.0 -9.5 C71.5 -7.7 66.7 -6.5 61.0 -5.5 C51.3 -3.8 42.8 -2.7 33.0 -1.7 C25.7 -1.0 16.8 -0.8 12.0 -0.8 C12.0 -3.5 12.0 -7.1 12.0 -9.8 Z",
    "M12.0 -2.5 C16.5 -3.2 24.9 -4.5 31.9 -5.1 C39.9 -5.8 46.8 -5.9 54.8 -6.1 C58.7 -6.2 62.2 -7.0 66.0 -5.9 C67.6 -5.4 69.5 -3.7 69.0 -2.1 C68.4 -0.2 65.9 0.0 64.0 0.6 C59.9 1.8 56.2 2.5 51.9 3.1 C44.0 4.2 37.1 4.8 29.1 5.4 C23.1 5.9 15.9 6.0 12.0 6.0 C12.0 3.4 12.0 0.0 12.0 -2.5 Z",
    "M12.0 4.2 C15.4 3.7 21.7 2.6 27.0 2.3 C33.1 1.9 38.2 1.9 44.2 2.1 C47.0 2.2 49.5 2.0 52.0 3.1 C53.5 3.7 55.5 5.1 55.0 6.6 C54.4 8.5 51.9 8.6 50.0 9.1 C47.3 9.9 44.9 10.2 42.1 10.5 C36.1 11.2 30.9 11.6 24.9 11.9 C20.4 12.2 14.9 12.2 12.0 12.2 C12.0 9.8 12.0 6.6 12.0 4.2 Z",
    "M12.0 10.6 C14.3 10.1 18.6 9.3 22.1 9.1 C26.2 8.9 29.7 9.0 33.8 9.4 C35.3 9.6 36.7 9.9 38.0 10.7 C39.3 11.5 41.5 12.5 41.0 13.9 C40.3 15.7 37.8 15.6 36.0 16.2 C34.8 16.6 33.6 16.8 32.3 16.9 C28.3 17.3 24.8 17.5 20.7 17.7 C17.7 17.8 14.0 17.8 12.0 17.8 C12.0 15.6 12.0 12.7 12.0 10.6 Z",
];
const CLEF: &str = "M-5.5 -2.6 C-6.8 -2.9 -7.0 -5.1 -6.6 -6.4 C-6.1 -8.2 -4.8 -9.6 -3.2 -10.6 C-1.6 -11.5 0.2 -11.9 2.0 -11.4 C4.0 -10.9 5.8 -9.8 6.8 -8.0 C7.8 -6.1 7.5 -4.0 7.0 -2.0 C6.3 0.5 5.1 2.6 3.4 4.6 C1.7 6.7 -0.4 7.9 -2.6 9.4 C-4.4 10.6 -6.7 11.8 -8.0 12.4 C-6.8 11.4 -4.5 9.7 -2.8 8.0 C-1.1 6.4 0.6 5.1 1.8 3.0 C2.8 1.2 3.2 -0.6 3.4 -2.6 C3.5 -4.3 3.5 -5.9 2.6 -7.4 C1.9 -8.5 0.7 -9.2 -0.6 -9.2 C-1.7 -9.2 -2.7 -8.5 -3.4 -7.6 C-3.8 -7.0 -2.9 -6.2 -3.2 -5.6 C-3.7 -4.4 -4.2 -2.3 -5.5 -2.6 Z";

/// The enamel wings: navy between brass, a cream roundel with the bass clef.
fn pilot_badge(cv: &mut Cv, cx: f32, cy: f32, k: f32) {
    let brass = || {
        kit::lin(
            cx,
            cy - 30.0 * k,
            cx,
            cy + 26.0 * k,
            &[
                (0.0, 0xf6dd9c, 1.0),
                (0.45, BRASS, 1.0),
                (0.75, 0x7c5a20, 1.0),
                (1.0, 0xd2a856, 1.0),
            ],
        )
    };
    let wings: Vec<tiny_skia::Path> = FEATHERS
        .iter()
        .rev()
        .filter_map(|d| kit::svg_path(d, 0.0, 0.0, k))
        .flat_map(|p| {
            [1.0f32, -1.0].map(|side| {
                p.clone()
                    .transform(tiny_skia::Transform::from_row(side, 0.0, 0.0, 1.0, cx, cy))
            })
        })
        .flatten()
        .collect();
    // its shadow, then the brass back plate
    for p in &wings {
        if let Some(sh) = p
            .clone()
            .transform(tiny_skia::Transform::from_translate(0.8, 2.2))
        {
            cv.stroke(&sh, &kit::col(0, 0.16), 4.4 * k);
            cv.fill(&sh, &kit::col(0, 0.3));
        }
    }
    cv.circle(cx + 0.8, cy + 2.4, 24.6 * k, &kit::col(0, 0.35));
    for p in &wings {
        cv.stroke(p, &brass(), 3.6 * k);
    }
    // each feather's enamel, light along its top, and the brass wire round it
    let enamel = kit::lin(
        cx,
        cy - 28.0 * k,
        cx,
        cy + 20.0 * k,
        &[(0.0, 0x3d5fae, 1.0), (0.4, 0x213c7c, 1.0), (1.0, 0x122146, 1.0)],
    );
    for p in &wings {
        cv.fill(p, &enamel);
        let m = cv.mask(p);
        if let Some(hl) = p
            .clone()
            .transform(tiny_skia::Transform::from_translate(0.0, 1.3 * k))
        {
            cv.stroke_in(&hl, &kit::col(0xbcd0ff, 0.3), 0.8 * k, &m);
        }
        cv.stroke(p, &brass(), 1.1 * k);
    }
    // the roundel
    cv.circle(cx, cy, 23.4 * k, &brass());
    cv.circle(cx, cy, 21.4 * k, &kit::col(NAVY, 1.0));
    cv.circle(cx, cy, 18.4 * k, &brass());
    cv.circle(
        cx,
        cy,
        17.2 * k,
        &kit::rad(
            cx - 5.0 * k,
            cy - 6.0 * k,
            25.0 * k,
            25.0 * k,
            &[(0.0, 0xfffaf0, 1.0), (0.6, 0xf1e6ca, 1.0), (1.0, 0xcdbb92, 1.0)],
        ),
    );
    let ink = kit::col(NAVY, 1.0);
    if let Some(p) = kit::svg_path(CLEF, cx, cy, k) {
        cv.fill(&p, &ink);
    }
    for (x, y, r) in [(-3.6, -4.2, 2.9), (10.4, -6.2, 1.6), (10.4, 0.4, 1.6)] {
        cv.circle(cx + x * k, cy + y * k, r * k, &ink);
    }
}

fn bass_pilot_body(cv: &mut Cv, s: &Spec) {
    shell(cv, s, 0.22);
    let Some(p) = kit::rrect(0.5, 0.5, BW - 1.0, BH - 1.0, s.radius) else {
        return;
    };
    metal::blasted(cv, &p, (0.0, 0.0, BW, BH));
    // the painted band under the knobs
    let m = cv.mask(&p);
    for (y, h, c) in [(61.0, 11.0, NAVY), (74.0, 2.2, 0x8c2f2a)] {
        if let Some(b) = kit::rrect(0.0, y, BW, h, 0.0) {
            cv.fill_in(&b, &kit::col(c, 1.0), &m);
        }
    }
    screws4(cv, BW, BH, 9.0, 3.0);
    pilot_badge(cv, BW / 2.0, 114.0, 0.93);
    // the XLR socket
    let (cx, cy, r) = (0.74 * BW, 0.815 * BH, 15.0);
    cv.rect(
        cx - r * 1.2 + 0.8,
        cy - r * 1.42 + 1.2,
        r * 2.4,
        r * 2.75,
        3.0,
        &kit::col(0, 0.35),
    );
    cv.rect(
        cx - r * 1.2,
        cy - r * 1.42,
        r * 2.4,
        r * 2.75,
        3.0,
        &kit::chrome(cx - r, cy - r, 2.0 * r, 2.0 * r),
    );
    kit::screw(cv, cx - r * 0.92, cy + r * 1.08, 1.6, 20.0, true);
    kit::screw(cv, cx + r * 0.92, cy - r * 1.14, 1.6, 70.0, true);
    cv.circle(cx, cy, r, &kit::col(0x1b1c1f, 1.0));
    cv.circle(cx, cy, r * 0.84, &kit::col(0x0d0d0f, 1.0));
    for k in 0..3 {
        let a = (-90.0f32 + 120.0 * k as f32 + 60.0).to_radians();
        cv.circle(
            cx + r * 0.45 * a.cos(),
            cy + r * 0.45 * a.sin(),
            r * 0.13,
            &kit::col(0x555a60, 1.0),
        );
    }
}

fn bass_pilot_art(pr: &Pr) {
    pr.t(
        "BASS PILOT",
        BW / 2.0,
        156.0,
        Align2::CENTER_CENTER,
        24.0,
        0x151515,
        Lettering::Rounded,
        BW * 0.82,
    );
    pr.t(
        "TUBE-STYLE BASS PREAMP \u{b7} DI",
        BW / 2.0,
        175.0,
        Align2::CENTER_CENTER,
        8.4,
        0x222222,
        Lettering::Condensed,
        BW * 0.8,
    );
    pr.t(
        "DI OUT",
        0.74 * BW,
        0.815 * BH + 29.0,
        Align2::CENTER_CENTER,
        8.0,
        0x222222,
        Lettering::Condensed,
        50.0,
    );
}

// -- fuzz -----------------------------------------------------------------------------------------------------------------

const WW: f32 = 363.0;
const WH: f32 = 286.0;
const WOOL_RED: C = 0xc8102e;

fn wall_of_wool() -> Spec {
    let mut s = boxed(
        "big_pi",
        WW,
        WH,
        look(0xc3c6ca, 0x111111, Finish::Grain),
        wool_body,
        wool_art,
    );
    s.radius = WW * 0.025;
    let lab = below(7.0, 0x111111).style(Lettering::Heavy).gap(3.0);
    s.knobs = vec![
        kn(2, 0.2 * WW, 0.155 * WH, 21.0, Ks::SilverCap, lab),
        kn(1, 0.5 * WW, 0.155 * WH, 21.0, Ks::SilverCap, lab),
        kn(0, 0.8 * WW, 0.155 * WH, 21.0, Ks::SilverCap, lab),
    ];
    s.led = led(0.5 * WW, 0.72 * WH, 2.8);
    s.switch = Sw::Stomp(0.5 * WW, 0.85 * WH, 25.0);
    s
}

fn wool_body(cv: &mut Cv, s: &Spec) {
    shell(cv, s, 0.22);
    // the ball of wool
    let (bx, by, br) = (0.86 * WW, 0.505 * WH, 30.0);
    cv.circle(bx + 1.0, by + 2.0, br, &kit::col(0, 0.25));
    cv.circle(bx, by, br, &kit::col(0x111111, 1.0));
    let strands = [
        [(-0.9, -0.3), (-0.2, -0.9), (0.5, -0.5), (0.95, 0.1)],
        [(-0.95, 0.05), (-0.2, -0.5), (0.5, -0.1), (0.85, 0.5)],
        [(-0.85, 0.45), (-0.2, -0.05), (0.45, 0.35), (0.6, 0.8)],
        [(-0.3, -0.95), (0.2, -0.3), (0.1, 0.4), (-0.35, 0.93)],
        [(0.25, -0.97), (0.65, -0.3), (0.55, 0.4), (0.2, 0.97)],
    ];
    for st in strands {
        let p = |i: usize| (bx + br * st[i].0, by + br * st[i].1);
        let mut b = tiny_skia::PathBuilder::new();
        b.move_to(p(0).0, p(0).1);
        b.cubic_to(p(1).0, p(1).1, p(2).0, p(2).1, p(3).0, p(3).1);
        if let Some(path) = b.finish() {
            cv.stroke(&path, &kit::col(0xc3c6ca, 1.0), 1.6);
        }
    }
    let mut b = tiny_skia::PathBuilder::new();
    b.move_to(bx + br * 0.6, by + br * 0.8);
    b.cubic_to(
        bx + br * 0.9,
        by + br * 1.3,
        bx + br * 0.2,
        by + br * 1.45,
        bx - br * 0.4,
        by + br * 1.5,
    );
    if let Some(path) = b.finish() {
        cv.stroke(&path, &kit::col(0x111111, 1.0), 2.0);
    }
}

fn wool_art(pr: &Pr) {
    pr.ta(
        "woolly-works",
        0.4 * WW,
        0.315 * WH,
        Align2::CENTER_CENTER,
        15.0,
        WOOL_RED,
        Lettering::Brush,
        WW * 0.5,
    );
    pr.t(
        "WALL OF WOOL",
        0.4 * WW,
        0.5 * WH,
        Align2::CENTER_CENTER,
        34.0,
        0x111111,
        Lettering::Heavy,
        0.68 * WW,
    );
    pr.t(
        "FUZZ \u{b7} WOOL \u{b7} SUSTAINER",
        0.4 * WW,
        0.615 * WH,
        Align2::CENTER_CENTER,
        8.5,
        WOOL_RED,
        Lettering::Condensed,
        0.6 * WW,
    );
}

// -- modulation ---------------------------------------------------------------------------------------------------------------

fn script_phase() -> Spec {
    let ink = 0x1a0b03;
    let mut s = boxed(
        "phaser",
        MW,
        MH,
        look(0xe0561c, ink, Finish::Gloss),
        script_body,
        script_art,
    );
    s.radius = 6.0;
    let lab = |at: (f32, f32)| {
        Lab::new(LabPos::At(at.0, at.1), 10.0, ink)
            .style(Lettering::Script)
            .text("")
    };
    s.knobs = vec![
        kn(
            0,
            MW / 2.0,
            60.0,
            23.0,
            Ks::Mxr,
            lab((MW / 2.0, 28.0)).text("speed"),
        ),
        kn(1, 38.0, 103.0, 11.0, Ks::Mxr, lab((38.0, 121.0)).text("depth")),
        kn(2, 94.0, 103.0, 11.0, Ks::Mxr, lab((94.0, 121.0)).text("mix")),
    ];
    s.led = led(MW / 2.0, 13.0, 2.6);
    s.switch = Sw::Stomp(MW / 2.0, MH * 0.845, 16.0);
    s
}

fn script_body(cv: &mut Cv, s: &Spec) {
    shell_v(cv, s, 0.27);
}

fn script_art(pr: &Pr) {
    let ink = 0x1a0b03;
    pr.rot("Script", 50.0, 147.0, 34.0, ink, Lettering::Script, -7.0);
    pr.rot("Phase", 84.0, 172.0, 34.0, ink, Lettering::Script, -7.0);
}

const JW: f32 = 330.0;
const JH: f32 = 231.0;

fn jet117() -> Spec {
    let ink = 0xf4ecf1;
    let mut s = boxed(
        "flanger",
        JW,
        JH,
        look(0x5a2747, ink, Finish::Gloss),
        jet_body,
        jet_art,
    );
    s.radius = 7.0;
    let lab = Lab::new(LabPos::Above, 9.0, ink).gap(5.0);
    s.knobs = [0usize, 1, 2, 3]
        .iter()
        .zip([60.0f32, 130.0, 200.0, 270.0])
        .map(|(&i, x)| kn(i, x, 60.0, 21.0, Ks::Mxr, lab))
        .collect();
    s.led = led(JW / 2.0 + 52.0, 196.0, 3.6);
    s.switch = Sw::Stomp(JW / 2.0, 196.0, 18.0);
    s
}

fn jet_body(cv: &mut Cv, s: &Spec) {
    shell_v(cv, s, 0.3);
    screws4(cv, JW, JH, 12.0, 4.5);
    cv.rect(24.0, 91.0, JW - 48.0, 2.0, 0.0, &kit::col(0xf4ecf1, 0.85));
    cv.rect(24.0, 95.0, JW - 48.0, 1.0, 0.0, &kit::col(0xf4ecf1, 0.6));
}

fn jet_art(pr: &Pr) {
    pr.t(
        "JET 117",
        JW / 2.0,
        128.0,
        Align2::CENTER_CENTER,
        40.0,
        0xf8f2f5,
        Lettering::Heavy,
        JW * 0.8,
    );
    pr.t(
        "F L A N G E R",
        JW / 2.0,
        161.0,
        Align2::CENTER_CENTER,
        12.0,
        0xf4ecf1,
        Lettering::Condensed,
        JW * 0.6,
    );
}

// -- delay -----------------------------------------------------------------------------------------------------------------------

const SILVER: C = 0xdfe5e1;

fn graphite_echo() -> Spec {
    let mut s = boxed(
        "analog_delay",
        MW,
        MH,
        look(0x1f4a33, SILVER, Finish::Gloss),
        graphite_body,
        graphite_art,
    );
    s.radius = 6.0;
    let lab = |x: f32, y: f32| Lab::new(LabPos::At(x, y), 7.6, SILVER);
    s.knobs = vec![
        kn(1, 36.0, 50.0, 17.0, Ks::Mxr, lab(36.0, 28.0)),
        kn(2, 96.0, 50.0, 17.0, Ks::Mxr, lab(96.0, 28.0)),
        kn(3, MW / 2.0, 49.0, 8.0, Ks::Mxr, lab(MW / 2.0, 33.5)),
        kn(0, MW / 2.0, 98.0, 18.0, Ks::Mxr, lab(MW / 2.0, 125.0)),
    ];
    s.led = led(MW / 2.0, 12.0, 2.6);
    s.switch = Sw::Stomp(MW / 2.0, MH * 0.86, 15.0);
    s
}

fn graphite_body(cv: &mut Cv, s: &Spec) {
    shell_v(cv, s, 0.27);
    // the diagonal pinstripe
    if let Some(p) = kit::rrect(0.0, 0.0, MW, MH, 6.0) {
        let m = cv.mask(&p);
        let mut k = -MH;
        while k < MW {
            if let Some(l) = qrs_ui::raster::polyline(&[(k, MH), (k + MH, 0.0)]) {
                cv.stroke_in(&l, &kit::col(0, 0.09), 3.0, &m);
            }
            k += 9.0;
        }
    }
    kit::led_bezel(cv, MW / 2.0, 66.0, 1.8);
}

fn graphite_art(pr: &Pr) {
    // the modulation LED
    kit::led_lens(
        pr.p,
        &pr.f,
        MW / 2.0,
        66.0,
        1.8,
        RED,
        pr.on() && pr.u(3) > 0.02,
        false,
    );
    pr.t(
        "GRAPHITE",
        MW / 2.0,
        150.0,
        Align2::CENTER_CENTER,
        19.0,
        0xf2f5f3,
        Lettering::Heavy,
        MW * 0.86,
    );
    pr.t(
        "ECHO",
        MW / 2.0,
        170.0,
        Align2::CENTER_CENTER,
        15.0,
        0xb8c2bc,
        Lettering::Heavy,
        MW * 0.6,
    );
    pr.t(
        "ANALOG DELAY",
        MW / 2.0,
        186.0,
        Align2::CENTER_CENTER,
        7.5,
        SILVER,
        Lettering::Condensed,
        MW * 0.7,
    );
}

const DW: f32 = 374.0;
const DH: f32 = 264.0;

fn mod_delay() -> Spec {
    let mut s = boxed(
        "mod_delay",
        DW,
        DH,
        look(0xc9ccce, 0x111111, Finish::None),
        mod_delay_body,
        mod_delay_art,
    );
    s.radius = 7.0;
    let xs = [50.0f32, 118.0, 187.0, 256.0, 324.0];
    s.knobs = xs
        .iter()
        .enumerate()
        .map(|(i, &x)| {
            let c = if i >= 3 { 0xc81e1e } else { 0x111111 };
            kn(
                i,
                x,
                62.0,
                21.0,
                Ks::Mxr,
                Lab::new(LabPos::Above, 9.5, c).gap(5.0),
            )
        })
        .collect();
    s.led = led(DW / 2.0 + 46.0, 222.0, 3.6);
    s.switch = Sw::Stomp(DW / 2.0, 222.0, 18.0);
    s
}

/// The echoes on the lid: a wave and its repeats, each lower, thinner and further from red to blue, all dying away to
/// the right.
fn echo_waves(cv: &mut Cv, m: &tiny_skia::Mask) {
    const N: usize = 5;
    for i in (0..N).rev() {
        let n = i as f32;
        let at = |x: f32| {
            let swing = 25.0 * (-x / 200.0).exp() * (1.0 - 0.12 * n);
            122.0 + 11.0 * n + swing * (x / 94.0 * std::f32::consts::TAU - 0.7).sin()
        };
        let half = |x: f32| 4.9 * (1.0 - 0.17 * n) * (1.0 - 0.62 * x / DW);
        // (a ribbon as thick across its slope as on the level)
        let edge = |x: f32, side: f32| {
            let dy = at(x + 0.5) - at(x - 0.5);
            let k = side * half(x) / (1.0 + dy * dy).sqrt();
            (x - dy * k, at(x) + k)
        };
        let xs = || (-4..=DW as i32 / 2 + 4).map(|n| n as f32 * 2.0);
        let mut pts: Vec<(f32, f32)> = xs().map(|x| edge(x, -1.0)).collect();
        pts.extend(xs().rev().map(|x| edge(x, 1.0)));
        if let Some(p) = kit::poly(&pts) {
            let c = kit::mix(0xd02020, 0x1f4a92, n / (N - 1) as f32);
            let ink = kit::lin(0.0, 0.0, DW, 0.0, &[(0.0, c, 1.0), (0.4, c, 0.95), (1.0, c, 0.3)]);
            cv.fill_in(&p, &ink, m);
        }
    }
}

fn mod_delay_body(cv: &mut Cv, s: &Spec) {
    shell_v(cv, s, 0.3);
    if let Some(p) = kit::rrect(0.5, 0.5, DW - 1.0, DH - 1.0, s.radius) {
        metal::blasted(cv, &p, (0.0, 0.0, DW, DH));
        let m = cv.mask(&p);
        echo_waves(cv, &m);
    }
    screws4(cv, DW, DH, 12.0, 4.5);
    kit::led_bezel(cv, 337.0, 206.0, 3.0);
}

fn mod_delay_art(pr: &Pr) {
    for (s, y, c) in [("MOD", 206.0, 0xc81e1e), ("DELAY", 232.0, 0x141414)] {
        pr.t(s, 26.0, y, Align2::LEFT_CENTER, 29.0, c, Lettering::Heavy, 130.0);
    }
    kit::led_lens(pr.p, &pr.f, 337.0, 206.0, 3.0, RED, pr.on(), false);
    pr.t(
        "LFO",
        328.0,
        206.0,
        Align2::RIGHT_CENTER,
        9.0,
        0x2c2f32,
        Lettering::Condensed,
        30.0,
    );
    pr.t(
        "CHORUS ON THE REPEATS",
        342.0,
        224.0,
        Align2::RIGHT_CENTER,
        9.0,
        0x2c2f32,
        Lettering::Condensed,
        96.0,
    );
}

// -- reverb ------------------------------------------------------------------------------------------------------------------------

const OW: f32 = 207.0;
const OH: f32 = 262.0;

fn room() -> Spec {
    let ink = 0xe3e8ef;
    let mut s = boxed(
        "room",
        OW,
        OH,
        look(0x4a5568, ink, Finish::Gloss),
        room_body,
        room_art,
    );
    s.radius = 7.0;
    let lab = Lab::new(LabPos::Above, 8.5, ink).gap(5.0);
    s.knobs = vec![
        kn(0, 40.0, 54.0, 19.0, Ks::Mxr, lab),
        kn(1, 103.5, 54.0, 19.0, Ks::Mxr, lab),
        kn(2, 167.0, 54.0, 19.0, Ks::Mxr, lab),
    ];
    s.led = led(OW / 2.0, 10.0, 2.6);
    s.switch = Sw::Stomp(OW / 2.0, 234.0, 16.0);
    s
}

fn room_body(cv: &mut Cv, s: &Spec) {
    shell_v(cv, s, 0.27);
    // the room seen from above: walls, the amp, its first reflections, a mic
    let (ox, oy) = (24.0, 86.0);
    let ink = 0xe3e8ef;
    cv.rect(ox + 6.0, oy + 6.0, 148.0, 84.0, 2.0, &kit::col(0, 0.18));
    if let Some(p) = kit::rrect(ox + 6.0, oy + 6.0, 148.0, 84.0, 2.0) {
        cv.stroke(&p, &kit::col(ink, 1.0), 2.0);
    }
    if let Some(p) = kit::rrect(ox + 22.0, oy + 18.0, 116.0, 60.0, 1.0) {
        cv.dashed(&p, &kit::col(ink, 0.35), 1.0, 3.0, 3.0);
    }
    cv.rect(ox + 20.0, oy + 56.0, 18.0, 14.0, 2.0, &kit::col(ink, 1.0));
    for (pts, a) in [
        (
            vec![
                (38.0, 63.0),
                (96.0, 6.0),
                (154.0, 52.0),
                (110.0, 90.0),
                (38.0, 63.0),
            ],
            0.6,
        ),
        (vec![(38.0, 60.0), (6.0, 30.0), (70.0, 6.0)], 0.45),
    ] {
        let pts: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| (ox + x, oy + y)).collect();
        if let Some(p) = qrs_ui::raster::polyline(&pts) {
            cv.stroke(&p, &kit::col(ink, a), 1.0);
        }
    }
    cv.ring(ox + 124.0, oy + 34.0, 5.0, &kit::col(ink, 1.0), 1.6);
}

fn room_art(pr: &Pr) {
    pr.t(
        "R O O M",
        OW / 2.0,
        201.0,
        Align2::CENTER_CENTER,
        18.0,
        0xe3e8ef,
        Lettering::Wide,
        OW * 0.8,
    );
}

const HW: f32 = 330.0;
const HH: f32 = 264.0;

fn hall() -> Spec {
    let ink = 0xe3e9f4;
    let mut s = boxed(
        "hall",
        HW,
        HH,
        look(0x28406a, ink, Finish::Gloss),
        hall_body,
        hall_art,
    );
    s.radius = 7.0;
    let lab = Lab::new(LabPos::Above, 9.0, ink).gap(5.0);
    s.knobs = [0usize, 1, 2, 3]
        .iter()
        .zip([62.0f32, 131.0, 200.0, 269.0])
        .map(|(&i, x)| kn(i, x, 58.0, 20.0, Ks::Mxr, lab))
        .collect();
    s.led = led(HW / 2.0 + 44.0, 228.0, 3.4);
    s.switch = Sw::Stomp(HW / 2.0, 228.0, 17.0);
    s
}

fn hall_body(cv: &mut Cv, s: &Spec) {
    shell_v(cv, s, 0.3);
    screws4(cv, HW, HH, 12.0, 4.5);
    let (x, y, w, h) = (HW / 2.0 - 80.0, 94.0, 160.0, 56.0);
    cv.rect(x - 2.0, y - 2.0, w + 4.0, h + 4.0, 7.0, &kit::col(0x0b0f18, 1.0));
    cv.rect(
        x,
        y,
        w,
        h,
        6.0,
        &kit::lin(x, y, x, y + h, &[(0.0, 0x120607, 1.0), (1.0, 0x1d0a0b, 1.0)]),
    );
}

/// Seven-segment digits.
fn seven_seg(pr: &Pr, s: &str, x: f32, y: f32, h: f32, on: Color32, off: Color32) -> f32 {
    // segments a..g as line pairs in a 0..1 x 0..2 cell
    const SEG: [((f32, f32), (f32, f32)); 7] = [
        ((0.0, 0.0), (1.0, 0.0)),
        ((1.0, 0.0), (1.0, 1.0)),
        ((1.0, 1.0), (1.0, 2.0)),
        ((0.0, 2.0), (1.0, 2.0)),
        ((0.0, 1.0), (0.0, 2.0)),
        ((0.0, 0.0), (0.0, 1.0)),
        ((0.0, 1.0), (1.0, 1.0)),
    ];
    let digit = |c: char| -> u8 {
        match c {
            '0' => 0b0111111,
            '1' => 0b0000110,
            '2' => 0b1011011,
            '3' => 0b1001111,
            '4' => 0b1100110,
            '5' => 0b1101101,
            '6' => 0b1111101,
            '7' => 0b0000111,
            '8' => 0b1111111,
            '9' => 0b1101111,
            _ => 0,
        }
    };
    let u = h / 2.0;
    let cw = u * 1.0;
    let mut cx = x;
    let sk = 0.12; // a slant
    for ch in s.chars() {
        if ch == '.' {
            pr.p.circle_filled(pr.f.p(cx - u * 0.15, y + h), pr.f.s(u * 0.12).max(1.0), on);
            cx += u * 0.25;
            continue;
        }
        let bits = digit(ch);
        for (k, ((x0, y0), (x1, y1))) in SEG.iter().enumerate() {
            let lit = bits & (1 << k) != 0;
            let px = |xx: f32, yy: f32| pr.f.p(cx + xx * cw + (2.0 - yy) * u * sk, y + yy * u);
            // shorten the ends a little so the segments don't touch
            let a = px(x0 + (x1 - x0) * 0.1, y0 + (y1 - y0) * 0.1);
            let b = px(x0 + (x1 - x0) * 0.9, y0 + (y1 - y0) * 0.9);
            pr.p.line_segment(
                [a, b],
                Stroke::new(pr.f.s(u * 0.2).max(1.0), if lit { on } else { off }),
            );
        }
        cx += cw + u * 0.5;
    }
    cx
}

fn hall_art(pr: &Pr) {
    let def = pr.b.def();
    let secs = def.knobs[0].text(pr.b.v[0]).replace(" s", "");
    let (on, off) = if pr.on() {
        (
            Color32::from_rgb(255, 59, 47),
            Color32::from_rgba_unmultiplied(255, 60, 40, 22),
        )
    } else {
        (
            Color32::from_rgb(110, 30, 26),
            Color32::from_rgba_unmultiplied(255, 60, 40, 14),
        )
    };
    if pr.on() {
        let glow = pr.f.rect(HW / 2.0 - 76.0, 84.0, 122.0, 74.0);
        super::super::light::pool(pr.p, glow, Color32::from_rgba_unmultiplied(255, 40, 20, 34));
    }
    seven_seg(pr, &secs, HW / 2.0 - 56.0, 104.0, 34.0, on, off);
    pr.t(
        "SEC",
        HW / 2.0 + 52.0,
        136.0,
        Align2::CENTER_CENTER,
        10.0,
        0xff3b2f,
        Lettering::Condensed,
        30.0,
    );
    pr.t(
        "H A L L",
        HW / 2.0,
        171.0,
        Align2::CENTER_CENTER,
        18.0,
        0xe3e9f4,
        Lettering::Wide,
        HW * 0.6,
    );
    pr.t(
        "DIGITAL REVERB \u{b7} DECAY",
        HW / 2.0,
        193.0,
        Align2::CENTER_CENTER,
        8.0,
        0xa9b8d4,
        Lettering::Condensed,
        HW * 0.6,
    );
}
