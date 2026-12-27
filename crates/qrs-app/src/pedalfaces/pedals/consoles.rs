//! The tabletop units: the tape echo with its VU meter and tape window, the photo-cell vibe console, the rotary
//! speaker cabinet and the spring reverb box in brown tolex. After the effects mockups' `space_tape`,
//! `machine_vibe`, `rotary122` and `spring63`. None has a footswitch: the pilot lamp (or the badge) turns them on.

use std::f32::consts::FRAC_1_SQRT_2;

use eframe::egui::{Align2, Color32, Rect, Stroke, Vec2};

use qrs_audio::board::catalog::{HEAD_BITS, HEADS};

use super::super::Lettering;
use super::face::{ChK, Chs, Lab, LabPos, Led, Look, Pr, Spec, Sw, kn};
use super::kit::{self, C, Cv, Finish, Ks};
use super::metal;

pub fn of(id: &str) -> Option<Spec> {
    Some(match id {
        "tape_echo" => space_tape(),
        "vibe" => machine_vibe(),
        "rotary" => rotary(),
        "spring" => spring(),
        _ => return None,
    })
}

fn look(c: C, ink: C) -> Look {
    Look {
        c,
        ink,
        finish: Finish::None,
        ..Default::default()
    }
}

/// A moving-coil meter's face: an arc of ticks from -47 to 47 degrees, the red part from `red`, a title.
#[allow(clippy::too_many_arguments)]
fn meter_face(
    cv: &mut Cv,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    marks: &[(f32, bool)],
    red: Option<f32>,
    face: (C, C),
    bezel: C,
) {
    cv.rect(x - 5.0, y - 5.0, w + 10.0, h + 10.0, 8.0, &kit::col(bezel, 1.0));
    cv.rect(x - 6.0, y - 6.0, w + 12.0, 1.0, 0.0, &kit::col(0xffffff, 0.12));
    cv.rect(
        x,
        y,
        w,
        h,
        6.0,
        &kit::rad(
            x + w / 2.0,
            y + h * 0.85,
            w * 0.9,
            h * 0.9,
            &[(0.0, face.0, 1.0), (1.0, face.1, 1.0)],
        ),
    );
    let (px, py, r) = (x + w / 2.0, y + h * 1.18, h * 0.98);
    let pt = |fr: f32, rr: f32| {
        let a = (-47.0 + 94.0 * fr).to_radians();
        (px + a.sin() * rr, py - a.cos() * rr)
    };
    let arc: Vec<(f32, f32)> = (0..=30).map(|i| pt(i as f32 / 30.0, r * 0.78)).collect();
    if let Some(p) = qrs_ui::raster::polyline(&arc) {
        cv.stroke(&p, &kit::col(0x1d1a14, 1.0), 1.6);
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
            0x1d1a14
        };
        cv.line(xa, ya, xb, yb, &kit::col(c, 1.0), if major { 1.6 } else { 1.0 });
    }
    // the pivot's cover
    cv.rect(
        x,
        y + h * 0.86,
        w,
        h * 0.14,
        0.0,
        &kit::lin(
            0.0,
            y + h * 0.86,
            0.0,
            y + h,
            &[(0.0, 0x2a2a2a, 1.0), (1.0, 0x0e0e0e, 1.0)],
        ),
    );
}

/// A meter's needle at `fr` (0..1) and its glass.
fn meter_needle(pr: &Pr, x: f32, y: f32, w: f32, h: f32, fr: f32) {
    let (px, py, r) = (x + w / 2.0, y + h * 1.18, h * 0.98);
    let a = (-47.0 + 94.0 * fr.clamp(0.0, 1.0)).to_radians();
    // the needle from where it shows above the pivot cover to its tip
    let t0 = (py - (y + h * 0.86)) / a.cos().max(0.2);
    let p0 = (px + a.sin() * t0, py - a.cos() * t0);
    let p1 = (px + a.sin() * r * 0.95, py - a.cos() * r * 0.95);
    let mid = (p0.0 + (p1.0 - p0.0) * 0.78, p0.1 + (p1.1 - p0.1) * 0.78);
    let wpx = pr.f.s(1.6).max(1.0);
    pr.p.line_segment(
        [pr.f.p(p0.0, p0.1), pr.f.p(mid.0, mid.1)],
        Stroke::new(wpx, Color32::from_rgb(21, 21, 21)),
    );
    pr.p.line_segment(
        [pr.f.p(mid.0, mid.1), pr.f.p(p1.0, p1.1)],
        Stroke::new(wpx, Color32::from_rgb(209, 32, 26)),
    );
    // glass
    let g = pr.f.rect(x, y, w, h * 0.45);
    kit::vgrad(
        pr.p,
        g,
        Color32::from_white_alpha(60),
        Color32::from_white_alpha(0),
    );
}

/// Numbers round a meter's arc.
fn meter_labels(pr: &Pr, x: f32, y: f32, w: f32, h: f32, labels: &[(f32, &str)], red: Option<f32>) {
    let (px, py, r) = (x + w / 2.0, y + h * 1.18, h * 0.98);
    for &(fr, t) in labels {
        let a = (-47.0 + 94.0 * fr).to_radians();
        let (lx, ly) = (px + a.sin() * r * 0.97, py - a.cos() * r * 0.97);
        let c = if red.is_some_and(|rf| fr > rf + 1e-3) {
            0xc4271c
        } else {
            0x1d1a14
        };
        pr.t(
            t,
            lx,
            ly,
            Align2::CENTER_CENTER,
            h * 0.085,
            c,
            Lettering::Condensed,
            30.0,
        );
    }
}

// -- the tape echo -------------------------------------------------------------------------------------------------------------

const TW: f32 = 1140.0;
const LID: f32 = 34.0;
const TFH: f32 = 420.0;
const TH: f32 = LID + TFH;
const TPX: f32 = 46.0;
const TPY: f32 = LID + 18.0;
const TPW: f32 = TW - 92.0;
const TPH: f32 = TFH - 36.0;
const TINK: C = 0xf1efe6;

fn space_tape() -> Spec {
    let mut s = Spec::new("tape_echo", TW, TH, tape_body, tape_art);
    s.look = look(0x3b4a3c, TINK);
    s.radius = 14.0;
    s.wide = true;
    let o = |a: f32, b: f32| (TPX + a, TPY + b);
    for (j, i) in [0usize, 1, 2, 3].into_iter().enumerate() {
        let (x, y) = o(356.0 + 110.0 * j as f32, 236.0);
        s.knobs.push(kn(
            i,
            x,
            y,
            33.0,
            Ks::SSkirt,
            Lab::new(LabPos::Above, 11.0, TINK).gap(22.0),
        ));
    }
    // the head selector: which playback heads play (`heads`, 1 .. 1+2+3) over its printed scale
    let (hx, hy) = o(900.0, 196.0);
    s.knobs.push(kn(4, hx, hy, 60.0, Ks::SSkirt, Lab::none()));
    let (jx, jy) = o(640.0, 330.0);
    s.led = Some(Led {
        x: jx,
        y: jy,
        r: 8.0,
        c: 0xe2231a,
        jewel: true,
        bezel: true,
        slit: false,
    });
    s.switch = Sw::Area(jx - 16.0, jy - 16.0, 60.0, 32.0);
    s
}

fn tape_body(cv: &mut Cv, s: &Spec) {
    let (w, case) = (TW, s.look.c);
    // the lid seen from the front, and its handle slot
    if let Some(p) = kit::poly(&[
        (w * 0.022, 0.0),
        (w * 0.978, 0.0),
        (w, LID + 6.0),
        (0.0, LID + 6.0),
    ]) {
        cv.fill(
            &p,
            &kit::lin(
                0.0,
                0.0,
                0.0,
                LID + 6.0,
                &[(0.0, 0x56665a, 1.0), (0.6, 0x45554a, 1.0), (1.0, 0x3a483e, 1.0)],
            ),
        );
    }
    cv.rect(w * 0.03, 8.0, w * 0.94, 2.0, 0.0, &kit::col(0, 0.35));
    cv.rect(
        w / 2.0 - 120.0,
        14.0,
        240.0,
        12.0,
        6.0,
        &kit::lin(
            0.0,
            14.0,
            0.0,
            26.0,
            &[(0.0, 0x2a332c, 1.0), (1.0, 0x1a201b, 1.0)],
        ),
    );
    // the case
    if let Some(p) = kit::rrect4(0.0, LID, w, TFH, [6.0, 6.0, 16.0, 16.0]) {
        cv.fill(
            &p,
            &kit::lin(
                0.0,
                LID,
                0.0,
                TH,
                &[
                    (0.0, kit::lt(case, 0.1), 1.0),
                    (0.3, case, 1.0),
                    (1.0, kit::dk(case, 0.15), 1.0),
                ],
            ),
        );
        let m = cv.mask(&p);
        kit::cloth(cv, &m, (0.0, LID, w, TFH), 0x000000, 0.05, 4.0);
        cv.stroke(&p, &kit::col(0, 0.4), 1.0);
    }
    for sx in [0.0, w - 26.0] {
        cv.rect(
            sx,
            LID,
            26.0,
            TFH,
            6.0,
            &kit::lin(
                sx,
                0.0,
                sx + 26.0,
                0.0,
                &[(0.0, 0x1d241e, 1.0), (0.5, 0x2b352d, 1.0), (1.0, 0x1d241e, 1.0)],
            ),
        );
    }
    // the front panel
    cv.rect(
        TPX - 2.0,
        TPY - 2.0,
        TPW + 4.0,
        TPH + 4.0,
        7.0,
        &kit::col(0x0d0e0c, 1.0),
    );
    cv.rect(
        TPX,
        TPY,
        TPW,
        TPH,
        6.0,
        &kit::lin(
            0.0,
            TPY,
            0.0,
            TPY + TPH,
            &[(0.0, 0x25261f, 1.0), (0.4, 0x1e1f1c, 1.0), (1.0, 0x161714, 1.0)],
        ),
    );
    for (a, b) in [
        (14.0, 14.0),
        (TPW - 14.0, 14.0),
        (14.0, TPH - 14.0),
        (TPW - 14.0, TPH - 14.0),
    ] {
        kit::screw(cv, TPX + a, TPY + b, 5.0, 40.0, true);
    }
    let o = |a: f32, b: f32| (TPX + a, TPY + b);
    // the VU meter
    let (vx, vy) = o(34.0, 34.0);
    let marks: Vec<(f32, bool)> = [0.0, 0.18, 0.32, 0.45, 0.56, 0.66, 0.74, 0.82, 0.91, 1.0]
        .iter()
        .zip([true, true, true, false, true, false, false, true, false, true])
        .map(|(&a, b)| (a, b))
        .collect();
    meter_face(
        cv,
        vx,
        vy,
        236.0,
        132.0,
        &marks,
        Some(0.82),
        (0xf6e7a8, 0xd8bd64),
        0x0c0c0c,
    );
    // the tape window
    let (tx, ty) = o(34.0, 206.0);
    let (tw, th) = (236.0, 104.0);
    cv.rect(
        tx - 5.0,
        ty - 5.0,
        tw + 10.0,
        th + 10.0,
        8.0,
        &kit::lin(
            0.0,
            ty,
            0.0,
            ty + th,
            &[(0.0, 0x9ba29b, 1.0), (0.4, 0xdfe3df, 1.0), (1.0, 0x7c837c, 1.0)],
        ),
    );
    cv.rect(
        tx,
        ty,
        tw,
        th,
        5.0,
        &kit::rad(
            tx + tw / 2.0,
            ty + th * 0.4,
            tw * 0.6,
            th * 0.8,
            &[(0.0, 0x1d1a14, 1.0), (1.0, 0x070605, 1.0)],
        ),
    );
    for hx in [70.0f32, 110.0, 150.0] {
        cv.rect(
            tx + hx - 12.0,
            ty + 30.0,
            24.0,
            22.0,
            3.0,
            &kit::lin(
                0.0,
                ty + 30.0,
                0.0,
                ty + 52.0,
                &[(0.0, 0xe9ecee, 1.0), (1.0, 0x8d9399, 1.0)],
            ),
        );
    }
    // the tape
    let mut x = tx;
    let mut k = 0;
    while x < tx + tw {
        let c = [0x5a3418, 0x4a2a12, 0x6e4422][k % 3];
        cv.rect(
            x,
            ty + 52.0,
            7.0f32.min(tx + tw - x),
            13.0,
            0.0,
            &kit::col(c, 1.0),
        );
        x += 7.0;
        k += 1;
    }
    cv.circle(
        tx + 206.0,
        ty + 58.0,
        14.0,
        &kit::dome(tx + 206.0, ty + 58.0, 14.0),
    );
    cv.circle(tx + 36.0, ty + 58.0, 16.0, &kit::col(0x2a2a2a, 1.0));
    cv.circle(
        tx + 36.0,
        ty + 58.0,
        14.0,
        &kit::rad(
            tx + 33.0,
            ty + 55.0,
            14.0,
            14.0,
            &[(0.0, 0x3a3a3a, 1.0), (1.0, 0x0b0b0b, 1.0)],
        ),
    );
    cv.circle(tx + 36.0, ty + 58.0, 5.0, &kit::col(0x9aa0a6, 1.0));
    cv.rect(tx, ty, tw, th * 0.4, 5.0, &kit::col(0xffffff, 0.06));
    // the title's rules
    let (ttx, tty) = o(316.0, 30.0);
    cv.rect(
        ttx,
        tty + 76.0,
        440.0,
        2.0,
        0.0,
        &kit::lin(
            ttx,
            0.0,
            ttx + 440.0,
            0.0,
            &[(0.0, 0xc9ccc6, 1.0), (1.0, 0x7d817a, 1.0)],
        ),
    );
    cv.rect(ttx, tty + 81.0, 440.0, 1.0, 0.0, &kit::col(0x6d716a, 1.0));
    // the knobs' scales
    for j in 0..4 {
        let (kx, ky) = o(356.0 + 110.0 * j as f32, 236.0);
        for t in 0..11 {
            let a = -135.0 + 27.0 * t as f32;
            let (x0, y0) = kit::polar(kx, ky, 40.0, a);
            let (x1, y1) = kit::polar(kx, ky, 46.0, a);
            cv.line(x0, y0, x1, y1, &kit::col(0xd8d5c6, 1.0), 1.4);
        }
    }
    // the jacks
    for i in 0..2 {
        let (jx, jy) = o(350.0 + 120.0 * i as f32, 330.0);
        cv.circle(jx, jy, 10.0, &kit::chrome(jx - 10.0, jy - 10.0, 20.0, 20.0));
        cv.circle(jx, jy, 3.6, &kit::col(0x050505, 1.0));
    }
    // the head selector's scale (the knob itself is live: `heads`)
    let (hx, hy) = o(900.0, 196.0);
    cv.ring(hx, hy, 120.0, &kit::col(TINK, 0.14), 1.0);
    for t in 0..7 {
        let a = -135.0 + 45.0 * t as f32;
        let (x0, y0) = kit::polar(hx, hy, 68.0, a);
        let (x1, y1) = kit::polar(hx, hy, 76.0, a);
        cv.line(x0, y0, x1, y1, &kit::col(TINK, 1.0), 2.0);
    }
    // rubber feet
    for fx in [40.0, w - 90.0] {
        cv.rect(fx, TH - 4.0, 50.0, 10.0, 5.0, &kit::col(0x0b0b0b, 1.0));
    }
}

fn tape_art(pr: &Pr) {
    let o = |a: f32, b: f32| (TPX + a, TPY + b);
    let (vx, vy) = o(34.0, 34.0);
    let labels = [
        (0.0, "20"),
        (0.18, "10"),
        (0.32, "7"),
        (0.45, "5"),
        (0.56, "3"),
        (0.66, "2"),
        (0.74, "1"),
        (0.82, "0"),
        (0.91, "+1"),
        (1.0, "+3"),
    ];
    meter_labels(pr, vx, vy, 236.0, 132.0, &labels, Some(0.82));
    pr.t(
        "VU",
        vx + 118.0,
        vy + 132.0 * 0.62,
        Align2::CENTER_CENTER,
        20.0,
        0x1d1a14,
        Lettering::Condensed,
        60.0,
    );
    pr.t(
        "INPUT LEVEL",
        vx + 118.0,
        vy + 132.0 * 0.76,
        Align2::CENTER_CENTER,
        9.0,
        0x3a3220,
        Lettering::Condensed,
        100.0,
    );
    // the needle reads what goes in: up when it's on, with the mix
    let fr = if pr.on() { 0.45 + 0.25 * pr.u(2) } else { 0.0 };
    meter_needle(pr, vx, vy, 236.0, 132.0, fr);
    // the heads' lamps: the ones the selector plays
    let (tx, ty) = o(34.0, 206.0);
    let pick = pr.b.v[4].round().clamp(0.0, 6.0) as usize;
    let heads = HEAD_BITS[pick];
    for (i, hx) in [70.0f32, 110.0, 150.0].into_iter().enumerate() {
        let lit = heads & (1 << i) != 0 && pr.on();
        let c = pr.f.p(tx + hx, ty + 23.0);
        if lit {
            super::super::light::lamp_glow(pr.p, c, pr.f.s(3.8), [80, 240, 130], false);
        }
        pr.p.circle_filled(
            c,
            pr.f.s(3.0).max(1.0),
            if lit {
                Color32::from_rgb(93, 240, 138)
            } else {
                Color32::from_rgb(31, 58, 39)
            },
        );
        pr.t(
            &(i + 1).to_string(),
            tx + hx,
            ty + 84.0,
            Align2::CENTER_CENTER,
            9.0,
            0xc9c3a8,
            Lettering::Condensed,
            20.0,
        );
    }
    let playing = match heads.count_ones() {
        1 => format!("TAPE \u{b7} HEAD {} PLAYING", HEADS[pick]),
        _ => format!("TAPE \u{b7} HEADS {} PLAYING", HEADS[pick].replace('+', " + ")),
    };
    pr.t(
        &playing,
        tx,
        ty + 122.0,
        Align2::LEFT_CENTER,
        9.0,
        0xb9b6a2,
        Lettering::Condensed,
        240.0,
    );
    let (ttx, tty) = o(316.0, 30.0);
    pr.t(
        "SPACE TAPE",
        ttx,
        tty + 22.0,
        Align2::LEFT_CENTER,
        44.0,
        TINK,
        Lettering::Heavy,
        440.0,
    );
    pr.t(
        "TAPE ECHO \u{b7} THREE PLAYBACK HEADS \u{b7} WOW",
        ttx + 2.0,
        tty + 58.0,
        Align2::LEFT_CENTER,
        11.0,
        0xb9b6a2,
        Lettering::Condensed,
        440.0,
    );
    for j in 0..4 {
        let (kx, ky) = o(356.0 + 110.0 * j as f32, 236.0);
        for (t, a) in [("0", -135.0f32), ("5", 0.0), ("10", 135.0)] {
            if t == "5" {
                continue;
            }
            let (x, y) = kit::polar(kx, ky, 54.0, a);
            pr.t(
                t,
                x,
                y,
                Align2::CENTER_CENTER,
                8.0,
                0xb9b6a2,
                Lettering::Condensed,
                20.0,
            );
        }
    }
    for (i, t) in ["INPUT", "OUTPUT"].iter().enumerate() {
        let (jx, jy) = o(350.0 + 120.0 * i as f32, 330.0);
        pr.t(
            t,
            jx + 16.0,
            jy,
            Align2::LEFT_CENTER,
            9.0,
            0xb9b6a2,
            Lettering::Condensed,
            80.0,
        );
    }
    let (jx, jy) = o(640.0, 330.0);
    pr.t(
        "ON",
        jx + 18.0,
        jy,
        Align2::LEFT_CENTER,
        9.0,
        0xb9b6a2,
        Lettering::Condensed,
        30.0,
    );
    let (hx, hy) = o(900.0, 196.0);
    // (the name and the positions of a control: never left out)
    pr.key(
        "HEAD SELECT",
        hx,
        hy - 126.0,
        15.0,
        TINK,
        Lettering::Condensed,
        200.0,
    );
    for (t, lab) in HEADS.iter().enumerate() {
        let (x, y) = kit::polar(hx, hy, 96.0, -135.0 + 45.0 * t as f32);
        pr.key(lab, x, y, 13.5, TINK, Lettering::Condensed, 50.0);
    }
    pr.t(
        "REPEAT HEADS",
        hx,
        hy + 120.0,
        Align2::CENTER_CENTER,
        9.0,
        0xb9b6a2,
        Lettering::Condensed,
        200.0,
    );
}

// -- the vibe console --------------------------------------------------------------------------------------------------------------

const VW: f32 = 528.0;
const VH: f32 = 363.0;
const VINK: C = 0x1d1d1f;
/// The controls' middle and the line all their names stand on.
const VMID: f32 = 201.0;
const VLINE: f32 = 283.0;
/// The lamp: its middle across and its radius.
const LAMP: (f32, f32) = (103.0, 68.0);

fn machine_vibe() -> Spec {
    let mut s = Spec::new("vibe", VW, VH, vibe_body, vibe_art);
    s.look = look(0x2a2a2c, VINK);
    s.radius = 18.0;
    s.wide = true;
    // (every name on one line, VLINE)
    let lab = |x: f32| Lab::new(LabPos::At(x, VLINE), 10.0, VINK).style(Lettering::Wide);
    s.knobs = vec![
        kn(0, 224.0, VMID, 28.0, Ks::Chrome, lab(224.0)),
        kn(1, 437.0, VMID, 43.0, Ks::Chrome, lab(437.0)),
    ];
    s.choices = vec![Chs {
        i: 2,
        x: 274.0,
        y: VMID - 42.0,
        w: 90.0,
        h: 70.0,
        k: ChK::Toggle,
        lab: lab(319.0).text("MODE"),
        opts: &["CHORUS", "VIBRATO"],
        ink: VINK,
    }];
    s.led = Some(Led {
        x: VW - 40.0,
        y: 339.0,
        r: 7.0,
        c: 0xe2231a,
        jewel: true,
        bezel: true,
        slit: false,
    });
    s.switch = Sw::Area(VW - 56.0, 323.0, 32.0, 32.0);
    s
}

fn vibe_body(cv: &mut Cv, s: &Spec) {
    let (w, h, c) = (VW, VH, s.look.c);
    if let Some(p) = kit::rrect(0.0, 6.0, w, h, 18.0) {
        cv.fill(&p, &kit::col(kit::dk(c, 0.5), 1.0));
    }
    if let Some(p) = kit::rrect(0.0, 0.0, w, h, 18.0) {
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
        cv.stroke(&p, &kit::col(0, 0.35), 1.0);
    }
    // the panel, sandblasted
    let (px, py, pw, ph) = (18.0, 18.0, w - 36.0, 300.0);
    cv.rect(px, py + 2.0, pw, ph, 9.0, &kit::col(0, 0.5));
    if let Some(p) = kit::rrect(px, py, pw, ph, 9.0) {
        cv.fill(
            &p,
            &kit::lin(
                0.0,
                py,
                0.0,
                py + ph,
                &[(0.0, 0xd6d7d3, 1.0), (0.5, 0xb9bab6, 1.0), (1.0, 0xa2a39f, 1.0)],
            ),
        );
        metal::blasted(cv, &p, (px, py, pw, ph));
    }
    for (x, y) in [
        (32.0, 32.0),
        (w - 32.0, 32.0),
        (32.0, py + ph - 14.0),
        (w - 32.0, py + ph - 14.0),
    ] {
        kit::screw(cv, x, y, 4.5, 60.0, true);
    }
    cv.rect(
        px,
        104.0,
        pw,
        7.0,
        0.0,
        &kit::lin(
            0.0,
            104.0,
            0.0,
            111.0,
            &[(0.0, 0x7d3a46, 1.0), (0.6, 0x6b2f3a, 1.0), (1.0, 0x4e2029, 1.0)],
        ),
    );
    // the lamp's window
    let (lx, ly, lr) = (LAMP.0, VMID, LAMP.1);
    kit::kshadow(cv, lx, ly, lr + 6.0, 0.45);
    cv.circle(
        lx,
        ly,
        lr + 7.0,
        &kit::chrome(lx - lr, ly - lr, 2.0 * lr, 2.0 * lr),
    );
    cv.circle(
        lx,
        ly,
        lr,
        &kit::rad(
            lx,
            ly,
            lr,
            lr,
            &[(0.0, 0x8a5216, 1.0), (0.6, 0x54300b, 1.0), (1.0, 0x2a1704, 1.0)],
        ),
    );
    // the intensity scale
    for t in 0..11 {
        let a = -135.0 + 27.0 * t as f32;
        let (x0, y0) = kit::polar(437.0, VMID, 48.0, a);
        let (x1, y1) = kit::polar(437.0, VMID, 53.0, a);
        cv.line(x0, y0, x1, y1, &kit::col(0x2a2a2c, 1.0), 1.6);
    }
    for t in 0..11 {
        let a = -135.0 + 27.0 * t as f32;
        let (x0, y0) = kit::polar(224.0, VMID, 32.0, a);
        let (x1, y1) = kit::polar(224.0, VMID, 37.0, a);
        cv.line(x0, y0, x1, y1, &kit::col(0x2a2a2c, 1.0), 1.2);
    }
    // the jacks on the lower strip
    for jx in [60.0f32, 150.0, 395.0] {
        cv.circle(jx, 339.0, 9.0, &kit::chrome(jx - 9.0, 330.0, 18.0, 18.0));
        cv.circle(jx, 339.0, 3.2, &kit::col(0x050505, 1.0));
    }
}

fn vibe_art(pr: &Pr) {
    pr.t(
        "MACHINE VIBE",
        48.0,
        58.0,
        Align2::LEFT_CENTER,
        25.0,
        VINK,
        Lettering::Wide,
        420.0,
    );
    pr.t(
        "PHOTO-CELL VIBRATO \u{b7} CHORUS",
        50.0,
        86.0,
        Align2::LEFT_CENTER,
        8.5,
        0x3a3a3c,
        Lettering::Wide,
        420.0,
    );
    // (the names stay on the panel, over its screws)
    pr.keep(VW - 24.0, 111.0, 24.0, 252.0);
    pr.keep(0.0, 297.0, VW, 66.0);
    // the lamp glows while it's on, behind a wire guard
    let (lx, ly, lr) = (LAMP.0, VMID, LAMP.1);
    if pr.on() {
        let c = pr.f.p(lx, ly);
        use super::super::light::pool;
        pr.p.circle_filled(c, pr.f.s(lr), Color32::from_rgba_unmultiplied(160, 70, 0, 120));
        for (k, col) in [
            (1.0, Color32::from_rgb(242, 154, 29)),
            (0.8, Color32::from_rgb(255, 207, 94)),
            (0.42, Color32::from_rgb(255, 243, 200)),
        ] {
            pool(
                pr.p,
                Rect::from_center_size(c, Vec2::splat(2.0 * pr.f.s(lr * k))),
                col,
            );
        }
    }
    // a wire guard: chords both ways that end at the bezel, each with a thread of light on its upper edge
    let guard = Stroke::new(pr.f.s(2.6), Color32::from_rgba_unmultiplied(26, 15, 5, 225));
    let gleam = Stroke::new(pr.f.s(0.7), Color32::from_rgba_unmultiplied(255, 214, 150, 70));
    let (r, step) = (lr - 0.5, 11.0);
    for (ux, uy) in [(1.0f32, 1.0f32), (1.0, -1.0)] {
        let (ux, uy) = (ux * FRAC_1_SQRT_2, uy * FRAC_1_SQRT_2);
        for n in -6i32..=6 {
            let o = n as f32 * step;
            let h = (r * r - o * o).max(0.0).sqrt();
            // the chord's middle is off the centre by `o` along the normal (-uy, ux)
            let (mx, my) = (lx - uy * o, ly + ux * o);
            for (dy, st) in [(0.0, guard), (-1.0, gleam)] {
                pr.p.line_segment(
                    [
                        pr.f.p(mx - ux * h, my - uy * h + dy),
                        pr.f.p(mx + ux * h, my + uy * h + dy),
                    ],
                    st,
                );
            }
        }
    }
    // the bezel's lip covers the wires' ends and shades the glass under it
    pr.p.circle_stroke(
        pr.f.p(lx, ly),
        pr.f.s(lr - 0.5),
        Stroke::new(pr.f.s(3.0), Color32::from_rgb(28, 18, 9)),
    );
    pr.t(
        "LAMP",
        lx,
        VLINE,
        Align2::CENTER_CENTER,
        10.0,
        VINK,
        Lettering::Wide,
        80.0,
    );
    for t in 0..11 {
        let (x, y) = kit::polar(437.0, VMID, 62.0, -135.0 + 27.0 * t as f32);
        pr.t(
            &t.to_string(),
            x,
            y,
            Align2::CENTER_CENTER,
            9.0,
            0x2a2a2c,
            Lettering::Condensed,
            20.0,
        );
    }
    for (t, lab) in [(0, "INPUT"), (1, "OUTPUT"), (2, "PEDAL")] {
        let jx = [60.0f32, 150.0, 395.0][t];
        pr.t(
            lab,
            jx + 14.0,
            339.0,
            Align2::LEFT_CENTER,
            9.0,
            0x9a9b98,
            Lettering::Wide,
            90.0,
        );
    }
    pr.ta(
        "quickRS",
        252.0,
        339.0,
        Align2::LEFT_CENTER,
        9.0,
        0xc9a35b,
        Lettering::Heavy,
        120.0,
    );
}

// -- the rotary cabinet ----------------------------------------------------------------------------------------------------------------

const KW: f32 = 320.0;
/// (P61 R3: was 450, tall slats over nothing; shorter it stands larger on its stage)
const KH: f32 = 400.0;
const GOLD: C = 0xe8cf9a;

fn rotary() -> Spec {
    let mut s = Spec::new("rotary", KW, KH, rotary_body, rotary_art);
    s.look = look(0x5c3a22, GOLD);
    s.radius = 8.0;
    s.ext = [6.0, 0.0, 6.0, 6.0];
    for (i, x) in [(1usize, 176.0f32), (2, 229.0), (3, 276.0)] {
        let l = Lab::new(LabPos::At(x, 371.0), 10.0, GOLD);
        s.knobs.push(kn(i, x, 342.0, 15.0, Ks::Brass, l));
    }
    s.choices = vec![Chs {
        i: 0,
        x: 22.5,
        y: 317.0,
        w: 122.0,
        h: 52.0,
        k: ChK::HalfMoon,
        lab: Lab::new(LabPos::At(83.5, 373.0), 10.0, GOLD),
        opts: &["SLOW", "FAST"],
        ink: 0xf2d48a,
    }];
    s.led = Some(Led {
        x: KW / 2.0 + 78.0,
        y: 40.0,
        r: 4.5,
        c: 0xe2231a,
        jewel: true,
        bezel: true,
        slit: false,
    });
    s.switch = Sw::Area(KW / 2.0 - 64.0, 30.0, 156.0, 20.0);
    s
}

/// The upper louvre (the horn's) and the lower one (the drum's): x, y, width, height.
const HORN: (f32, f32, f32, f32) = (36.0, 65.0, 248.0, 92.0);
const DRUM: (f32, f32, f32, f32) = (36.0, 193.0, 248.0, 90.0);
/// The horn's hub, and how far its two mouths reach.
const HUB: (f32, f32) = (160.0, 111.0);

/// One arm of the horn, its mouth `s` of the way out (1 = across the cabinet, 0 = pointing at us; negative = the
/// left arm).
fn horn(s: f32) -> [(f32, f32); 4] {
    let (x0, x1) = (HUB.0 + 8.0 * s, HUB.0 + 100.0 * s);
    let near = 1.0 + 0.12 * (1.0 - s.abs());
    [
        (x0, HUB.1 - 8.0),
        (x1, HUB.1 - 34.0 * near),
        (x1, HUB.1 + 34.0 * near),
        (x0, HUB.1 + 8.0),
    ]
}

/// A louvre's slats: how far apart, how tall each.
const SLAT: (f32, f32) = (16.0, 7.5);

fn louvre(cv: &mut Cv, x: f32, y: f32, w: f32, h: f32) {
    cv.rect(
        x - 7.0,
        y - 7.0,
        w + 14.0,
        h + 14.0,
        6.0,
        &kit::lin(0.0, y, 0.0, y + h, &[(0.0, 0x3e2716, 1.0), (1.0, 0x2c1a0e, 1.0)]),
    );
    cv.rect(
        x,
        y,
        w,
        h,
        0.0,
        &kit::rad(
            x + w / 2.0,
            y + h / 2.0,
            w * 0.6,
            h * 0.6,
            &[(0.0, 0x24170d, 1.0), (1.0, 0x0b0705, 1.0)],
        ),
    );
}

fn slats(cv: &mut Cv, x: f32, y: f32, w: f32, h: f32) {
    let mut yy = y;
    while yy < y + h {
        let sh = SLAT.1.min(y + h - yy);
        cv.rect(
            x,
            yy,
            w,
            sh,
            0.0,
            &kit::lin(
                0.0,
                yy,
                0.0,
                yy + 9.0,
                &[(0.0, 0x7d5535, 1.0), (0.66, 0x5e3c23, 1.0), (1.0, 0x3e2716, 1.0)],
            ),
        );
        yy += SLAT.0;
    }
    cv.rect(x, y, w, 8.0, 0.0, &kit::col(0, 0.35));
}

fn rotary_body(cv: &mut Cv, _s: &Spec) {
    let (w, h) = (KW, KH);
    if let Some(p) = kit::rrect4(0.0, 0.0, w, h, [8.0, 8.0, 4.0, 4.0]) {
        cv.fill(
            &p,
            &kit::lin(
                0.0,
                0.0,
                0.0,
                h,
                &[(0.0, 0x6d4729, 1.0), (0.45, 0x5c3a22, 1.0), (1.0, 0x4a2e1a, 1.0)],
            ),
        );
        let m = cv.mask(&p);
        kit::wood(cv, &m, (0.0, 0.0, w, h), 0x1e0f05);
        cv.stroke(&p, &kit::col(0, 0.4), 1.0);
    }
    // the top
    cv.rect(
        -6.0,
        0.0,
        w + 12.0,
        22.0,
        6.0,
        &kit::lin(0.0, 0.0, 0.0, 22.0, &[(0.0, 0x7a5232, 1.0), (1.0, 0x4f311c, 1.0)]),
    );
    cv.rect(-6.0, 22.0, w + 12.0, 3.0, 0.0, &kit::col(0, 0.3));
    // the badge
    cv.rect(w / 2.0 - 64.0, 31.0, 128.0, 20.0, 3.0, &kit::col(0, 0.4));
    cv.rect(
        w / 2.0 - 64.0,
        30.0,
        128.0,
        20.0,
        3.0,
        &kit::lin(
            0.0,
            30.0,
            0.0,
            50.0,
            &[(0.0, 0xf0d28a, 1.0), (0.55, 0xc99a3e, 1.0), (1.0, 0x9c7225, 1.0)],
        ),
    );
    // the horn behind the upper louvre, the drum behind the lower one
    let (x, y, lw, lh) = HORN;
    louvre(cv, x, y, lw, lh);
    let shade = kit::lin(
        0.0,
        HUB.1 - 27.0,
        0.0,
        HUB.1 + 27.0,
        &[(0.0, 0xc9ad8b, 1.0), (0.5, 0x806750, 1.0), (1.0, 0x38291d, 1.0)],
    );
    for side in [1.0, -1.0] {
        if let Some(p) = kit::poly(&horn(side)) {
            cv.fill(&p, &shade);
        }
        cv.ellipse(HUB.0 + side * 100.0, HUB.1, 7.0, 33.0, &kit::col(0x1a120c, 1.0));
    }
    cv.circle(HUB.0, HUB.1, 14.0, &shade);
    slats(cv, x, y, lw, lh);
    let (x, y, lw, lh) = DRUM;
    louvre(cv, x, y, lw, lh);
    for i in 0..4 {
        let x = x + 20.0 + i as f32 * 64.0;
        cv.rect(
            x,
            y,
            30.0,
            lh,
            0.0,
            &kit::lin(
                x,
                0.0,
                x + 30.0,
                0.0,
                &[(0.0, 0x966e46, 0.0), (0.5, 0x966e46, 0.22), (1.0, 0x966e46, 0.0)],
            ),
        );
    }
    slats(cv, x, y, lw, lh);
    // the control plinth
    cv.rect(
        16.0,
        316.0,
        w - 32.0,
        72.0,
        6.0,
        &kit::lin(
            0.0,
            316.0,
            0.0,
            388.0,
            &[(0.0, 0x2e1d11, 1.0), (1.0, 0x1d120a, 1.0)],
        ),
    );
    if let Some(p) = kit::rrect(17.0, 317.0, w - 34.0, 70.0, 6.0) {
        cv.stroke(&p, &kit::col(0xb88a3a, 1.0), 1.5);
    }
    // feet
    for fx in [24.0, w - 44.0] {
        cv.rect(
            fx,
            h - 6.0,
            20.0,
            12.0,
            4.0,
            &kit::lin(
                0.0,
                h - 6.0,
                0.0,
                h + 6.0,
                &[(0.0, 0x2a2a2a, 1.0), (1.0, 0x0a0a0a, 1.0)],
            ),
        );
    }
}

fn rotary_art(pr: &Pr) {
    pr.key(
        "ROTARY 122",
        KW / 2.0,
        40.0,
        13.0,
        0x3a2410,
        Lettering::Condensed,
        120.0,
    );
    for (t, y) in [("HORN", 175.0), ("DRUM", 301.5)] {
        pr.key(t, KW / 2.0, y, 12.0, GOLD, Lettering::Condensed, 60.0);
    }
    // (the names stay on the plinth, over its brass line)
    pr.keep(0.0, 385.0, KW, 15.0);
    pr.keep(0.0, 300.0, 19.0, 90.0);
    pr.keep(KW - 19.0, 300.0, 19.0, 90.0);
    if pr.on() {
        behind_slats(pr, pr.b.v[0] >= 0.5);
    }
}

/// A fast horn: one smooth blur, brightest along its middle and where the mouths turn back.
fn horn_blur(pr: &Pr) -> eframe::egui::Mesh {
    let mut m = eframe::egui::Mesh::default();
    // (how far out, how solid)
    let cols = [
        (0.0, 0.75),
        (20.0, 0.6),
        (50.0, 0.55),
        (75.0, 0.65),
        (90.0, 0.8),
        (98.0, 0.6),
        (106.0, 0.0),
    ];
    for side in [1.0, -1.0] {
        let first = m.vertices.len() as u32;
        for (x, a) in cols {
            let flare = 8.0 + 26.0 * x / 100.0;
            for (y, c, k) in [
                (-flare - 7.0, 0xdcc09c, 0.0),
                (-flare * 0.6, 0xdcc09c, 0.8),
                (0.0, 0xb3946f, 1.0),
                (flare * 0.6, 0x5f4732, 0.9),
                (flare + 7.0, 0x5f4732, 0.0),
            ] {
                m.colored_vertex(pr.f.p(HUB.0 + side * x, HUB.1 + y), kit::c32a(c, a * k));
            }
        }
        for i in 0..cols.len() as u32 - 1 {
            for j in 0..4 {
                let q = first + i * 5 + j;
                m.add_triangle(q, q + 1, q + 5);
                m.add_triangle(q + 1, q + 5, q + 6);
            }
        }
    }
    m
}

/// What moves behind the louvres while it's on: the horn, blurred as far as it turns, and the valves' glow under the
/// drum. Drawn in the gaps between the slats only.
fn behind_slats(pr: &Pr, fast: bool) {
    let gaps = |(x, y, w, h): (f32, f32, f32, f32), draw: &dyn Fn(&eframe::egui::Painter)| {
        let mut top = y + SLAT.1;
        while top < y + h {
            let r = pr.f.rect(x, top, w, (SLAT.0 - SLAT.1).min(y + h - top));
            draw(&pr.p.with_clip_rect(r.intersect(pr.p.clip_rect())));
            top += SLAT.0;
        }
    };
    // (how far out each arm's mouth stands and how solid it is: a slow horn, its trail behind it)
    let ghosts = [(0.52, 0.12), (0.68, 0.16), (0.82, 0.22), (0.92, 1.0)];
    gaps(HORN, &|p| {
        p.rect_filled(
            pr.f.rect(HORN.0, HORN.1, HORN.2, HORN.3),
            0.0,
            Color32::from_rgb(19, 12, 7),
        );
        if fast {
            p.add(eframe::egui::Shape::mesh(horn_blur(pr)));
        }
        for &(s, a) in ghosts.iter().filter(|_| !fast) {
            for side in [s, -s] {
                let [a0, b0, b1, a1] = horn(side);
                let at = |(x, y): (f32, f32)| pr.f.p(x, y);
                let mid = |(x0, y0): (f32, f32), (x1, y1): (f32, f32), t: f32| {
                    (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t)
                };
                // lit along its top, dark under it
                for (t0, t1, c) in [(0.0, 1.0, 0x5f4732), (0.0, 0.66, 0x9c7f61), (0.0, 0.3, 0xdcc09c)] {
                    let pts = [mid(a0, a1, t0), mid(b0, b1, t0), mid(b0, b1, t1), mid(a0, a1, t1)];
                    p.add(eframe::egui::Shape::convex_polygon(
                        pts.map(at).to_vec(),
                        kit::c32a(c, a),
                        Stroke::NONE,
                    ));
                }
                if a >= 1.0 {
                    let c = at((b0.0, HUB.1));
                    let size = |k: f32| Vec2::new(pr.f.s(8.0 * k), pr.f.s(34.0 * k));
                    p.add(eframe::egui::Shape::ellipse_filled(
                        c,
                        size(1.03),
                        Color32::from_rgb(214, 186, 150),
                    ));
                    p.add(eframe::egui::Shape::ellipse_filled(
                        c,
                        size(0.9),
                        Color32::from_rgb(30, 20, 13),
                    ));
                }
            }
        }
        for (r, c) in [(14.0, 0x6d5239), (11.0, 0xb3946f)] {
            p.circle_filled(pr.f.p(HUB.0, HUB.1), pr.f.s(r), kit::c32(c));
        }
    });
    gaps(DRUM, &|p| {
        let (x, y, w, h) = DRUM;
        for (cx, a) in [(0.3, 120), (0.7, 120), (0.5, 90)] {
            let r = Rect::from_center_size(
                pr.f.p(x + w * cx, y + h * 0.86),
                Vec2::new(pr.f.s(130.0), pr.f.s(110.0)),
            );
            super::super::light::pool(p, r, Color32::from_rgba_unmultiplied(255, 132, 36, a));
        }
    });
}

// -- the spring reverb box -------------------------------------------------------------------------------------------------------------

const PW: f32 = 1034.0;
/// (P57.30: was 587 tall, about 80 % of it blank cloth; the box is now its control panel over a band of grille)
const PH: f32 = 392.0;
const PCREAM: C = 0xf0e3c2;

fn spring() -> Spec {
    let mut s = Spec::new("spring", PW, PH, spring_body, spring_art);
    s.look = look(0x6b4a2e, PCREAM);
    s.radius = 16.0;
    s.wide = true;
    s.ext = [0.0, 28.0, 0.0, 8.0];
    let lab = |x: f32| Lab::new(LabPos::At(x, 46.0), 13.0, PCREAM);
    s.knobs = vec![
        kn(
            0,
            560.0,
            108.0,
            40.0,
            Ks::Numbered(0x3b2314, PCREAM, 0x6a4128),
            lab(560.0),
        ),
        kn(
            2,
            690.0,
            108.0,
            40.0,
            Ks::Numbered(0x3b2314, PCREAM, 0x6a4128),
            lab(690.0).text("MIXER"),
        ),
        kn(
            1,
            820.0,
            108.0,
            40.0,
            Ks::Numbered(0x3b2314, PCREAM, 0x6a4128),
            lab(820.0),
        ),
    ];
    s.led = Some(Led {
        x: 954.0,
        y: 102.0,
        r: 12.0,
        c: 0xe2231a,
        jewel: true,
        bezel: true,
        slit: false,
    });
    s.switch = Sw::Area(932.0, 78.0, 44.0, 60.0);
    s
}

fn spring_body(cv: &mut Cv, _s: &Spec) {
    let (w, h) = (PW, PH);
    // the handle: a padded leather strap, light along its top, a row of stitches down each edge
    cv.rect(
        w / 2.0 - 120.0,
        -26.0,
        240.0,
        30.0,
        14.0,
        &kit::lin(
            0.0,
            -26.0,
            0.0,
            4.0,
            &[
                (0.0, 0x5c3d28, 1.0),
                (0.2, 0x8a6040, 1.0),
                (0.5, 0x553722, 1.0),
                (1.0, 0x22140b, 1.0),
            ],
        ),
    );
    for y in [-20.5, -4.5] {
        if let Some(l) = qrs_ui::raster::polyline(&[(w / 2.0 - 100.0, y), (w / 2.0 + 100.0, y)]) {
            cv.dashed(&l, &kit::col(0xd8bd8c, 0.6), 1.5, 6.0, 4.0);
        }
    }
    for x in [w / 2.0 - 132.0, w / 2.0 + 108.0] {
        cv.rect(x + 2.0, -5.0, 24.0, 14.0, 3.0, &kit::col(0, 0.4));
        cv.rect(
            x,
            -8.0,
            24.0,
            14.0,
            3.0,
            &kit::lin(0.0, -8.0, 0.0, 6.0, &[(0.0, 0xeef0f2, 1.0), (1.0, 0x8d9399, 1.0)]),
        );
    }
    // the box in brown tolex
    if let Some(p) = kit::rrect(0.0, 5.0, w, h, 16.0) {
        cv.fill(&p, &kit::col(0x3a2716, 1.0));
    }
    if let Some(p) = kit::rrect(0.0, 0.0, w, h, 16.0) {
        cv.fill(
            &p,
            &kit::lin(
                0.0,
                0.0,
                0.0,
                h,
                &[(0.0, 0x7a5634, 1.0), (0.4, 0x6b4a2e, 1.0), (1.0, 0x563a22, 1.0)],
            ),
        );
        let m = cv.mask(&p);
        kit::cloth(cv, &m, (0.0, 0.0, w, h), 0x000000, 0.07, 3.0);
        cv.stroke(&p, &kit::col(0, 0.25), 2.0);
    }
    // the control panel
    let (px, py, pw, ph) = (34.0, 28.0, w - 68.0, 140.0);
    cv.rect(px, py + 3.0, pw, ph, 5.0, &kit::col(0, 0.45));
    if let Some(p) = kit::rrect(px, py, pw, ph, 5.0) {
        cv.fill(
            &p,
            &kit::lin(
                0.0,
                py,
                0.0,
                py + ph,
                &[(0.0, 0x5a3d24, 1.0), (0.6, 0x46301c, 1.0), (1.0, 0x3a2716, 1.0)],
            ),
        );
        cv.stroke(&p, &kit::col(0xc9a86a, 1.0), 2.0);
    }
    // the grille in its cream welt: an oxblood cloth with a gold thread, a brass badge on it
    let (gx, gy, gw, gh) = (34.0, 196.0, w - 68.0, h - 228.0);
    cv.rect(
        gx - 6.0,
        gy - 6.0,
        gw + 12.0,
        gh + 12.0,
        10.0,
        &kit::lin(
            0.0,
            gy,
            0.0,
            gy + gh,
            &[(0.0, 0xefe2c0, 1.0), (1.0, 0xcdbb8f, 1.0)],
        ),
    );
    if let Some(p) = kit::rrect(gx, gy, gw, gh, 6.0) {
        cv.fill(
            &p,
            &kit::rad(
                gx + gw / 2.0,
                gy + gh * 0.4,
                gw * 0.6,
                gh * 0.9,
                &[(0.0, 0x6e2a24, 1.0), (0.6, 0x5a211c, 1.0), (1.0, 0x3e1612, 1.0)],
            ),
        );
        let m = cv.mask(&p);
        // (threads wide enough apart to be threads at every size: 4 units were a moire in a small window)
        kit::cloth(cv, &m, (gx + 2.0, gy + 2.0, gw, gh), 0x000000, 0.3, 9.0);
        kit::cloth(cv, &m, (gx, gy, gw, gh), 0xd9b46a, 0.3, 9.0);
        cv.rect(
            gx,
            gy,
            gw,
            14.0,
            6.0,
            &kit::lin(
                0.0,
                gy,
                0.0,
                gy + 14.0,
                &[(0.0, 0x140806, 0.55), (1.0, 0x140806, 0.0)],
            ),
        );
    }
    // the badge: a brass plate with a dark enamel field (its script is live)
    let (bx, by, bw, bh) = (w - 290.0, gy + gh / 2.0 - 26.0, 220.0, 52.0);
    cv.rect(bx + 2.0, by + 4.0, bw, bh, 8.0, &kit::col(0, 0.45));
    cv.rect(
        bx,
        by,
        bw,
        bh,
        8.0,
        &kit::lin(
            0.0,
            by,
            0.0,
            by + bh,
            &[(0.0, 0xf3dc9a, 1.0), (0.45, 0xc39a48, 1.0), (1.0, 0x8a6424, 1.0)],
        ),
    );
    cv.rect(
        bx + 5.0,
        by + 5.0,
        bw - 10.0,
        bh - 10.0,
        5.0,
        &kit::col(0x2a140e, 1.0),
    );
    // feet
    for fx in [60.0, w - 120.0] {
        cv.rect(fx, h - 2.0, 60.0, 10.0, 6.0, &kit::col(0x0d0d0d, 1.0));
    }
}

fn spring_art(pr: &Pr) {
    // (the control panel's top line)
    pr.keep(34.0, 26.0, PW - 68.0, 7.0);
    pr.t(
        "\u{2019}63 SPRING",
        64.0,
        84.0,
        Align2::LEFT_CENTER,
        36.0,
        PCREAM,
        Lettering::Condensed,
        420.0,
    );
    pr.t(
        "REVERBERATION UNIT \u{b7} ONE TANK, TWO SPRINGS",
        66.0,
        124.0,
        Align2::LEFT_CENTER,
        10.5,
        0xcbb68c,
        Lettering::Condensed,
        440.0,
    );
    // the badge's script
    pr.ta(
        "Reverb",
        PW - 180.0,
        196.0 + (PH - 228.0) / 2.0 - 2.0,
        Align2::CENTER_CENTER,
        34.0,
        0xf0d58c,
        Lettering::Script,
        190.0,
    );
    pr.t(
        "PILOT",
        954.0,
        146.0,
        Align2::CENTER_CENTER,
        8.5,
        0xcbb68c,
        Lettering::Condensed,
        60.0,
    );
}
