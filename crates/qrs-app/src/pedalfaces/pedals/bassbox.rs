//! Three faces that were the generic capture box (P57.30): the opto compressor with its lit meter, the bass grind with
//! its EQ row and four mini toggles, the bass fuzz. Each after the kind of unit it models, none a copy of one (no
//! maker's names, logos or panels).

use eframe::egui::{Align2, Color32, Stroke};

use super::super::Lettering;
use super::face::{ChK, Chs, Lab, LabPos, Led, Look, Pr, Spec, Sw, kn};
use super::kit::{self, C, Cv, Finish, Ks};

pub fn of(id: &str) -> Option<Spec> {
    Some(match id {
        "opto_comp" => glow_opto(),
        "bass_grind" => glass_grinder(),
        "bass_muff" => low_wool(),
        _ => return None,
    })
}

fn look(c: C, ink: C, finish: Finish) -> Look {
    Look {
        c,
        ink,
        finish,
        ..Default::default()
    }
}

/// A box with its jacks, a vertical shade of its colour and its finish, a light inner edge.
fn shell(cv: &mut Cv, s: &Spec, jack_y: f32) {
    let (w, h, c) = (s.w, s.h, s.look.c);
    if jack_y > 0.0 {
        kit::jacks(cv, w, jack_y * h, 16.0);
    }
    let Some(p) = kit::rrect(0.0, 0.0, w, h, s.radius) else {
        return;
    };
    if let Some(d) = kit::rrect(0.0, 4.0, w, h, s.radius) {
        cv.fill(&d, &kit::col(kit::dk(c, 0.55), 1.0));
    }
    cv.fill(
        &p,
        &kit::lin(
            0.0,
            0.0,
            0.0,
            h,
            &[
                (0.0, kit::lt(c, 0.12), 1.0),
                (0.22, c, 1.0),
                (0.75, c, 1.0),
                (1.0, kit::dk(c, 0.16), 1.0),
            ],
        ),
    );
    let m = cv.mask(&p);
    s.look.finish.apply(cv, &m, (0.0, 0.0, w, h), &p);
    cv.stroke(&p, &kit::col(0, 0.4), 1.0);
    if let Some(p) = kit::rrect(1.2, 1.2, w - 2.4, h - 2.4, (s.radius - 1.0).max(0.0)) {
        cv.stroke(&p, &kit::col(0xffffff, 0.22), 1.0);
    }
}

fn screws(cv: &mut Cv, w: f32, h: f32, inset: f32) {
    for (i, (x, y)) in [
        (inset, inset),
        (w - inset, inset),
        (inset, h - inset),
        (w - inset, h - inset),
    ]
    .into_iter()
    .enumerate()
    {
        kit::screw(cv, x, y, 4.2, 25.0 + 35.0 * i as f32, true);
    }
}

// -- the opto compressor --------------------------------------------------------------------------------------------------

const OW: f32 = 300.0;
const OH: f32 = 330.0;
/// Its enamel and print: warm grey-cream, a dark brown-black ink, a soft amber for the meter's light.
const O_ENAMEL: C = 0xcfc6b2;
const O_INK: C = 0x231d16;
const O_SUB: C = 0x5a4e3e;
/// The meter window (mockup units).
const OM: (f32, f32, f32, f32) = (62.0, 30.0, 176.0, 86.0);

fn glow_opto() -> Spec {
    let mut s = Spec::new("opto_comp", OW, OH, opto_body, opto_art);
    s.look = look(O_ENAMEL, O_INK, Finish::Satin);
    s.radius = 12.0;
    s.ext = [8.0, 0.0, 8.0, 0.0];
    let lab = |x: f32, t: &'static str| Lab::new(LabPos::At(x, 140.0), 10.0, O_INK).text(t);
    s.knobs = vec![
        kn(1, 64.0, 182.0, 30.0, Ks::SSkirt, lab(64.0, "GAIN")),
        kn(0, 236.0, 182.0, 30.0, Ks::SSkirt, lab(236.0, "PEAK REDUCTION")),
        kn(
            3,
            150.0,
            212.0,
            11.0,
            Ks::Mxr,
            Lab::new(LabPos::Right, 9.0, O_INK).gap(8.0),
        ),
    ];
    s.choices = vec![Chs {
        i: 2,
        x: 116.0,
        y: 150.0,
        w: 68.0,
        h: 46.0,
        k: ChK::Toggle,
        lab: Lab::new(LabPos::At(150.0, 140.0), 9.0, O_INK),
        opts: &["COMP", "LIMIT"],
        ink: O_INK,
    }];
    s.led = Some(Led {
        x: 262.0,
        y: 46.0,
        r: 5.5,
        c: 0xff5a2a,
        jewel: true,
        bezel: false,
        slit: false,
    });
    s.switch = Sw::Stomp(OW / 2.0, 296.0, 19.0);
    s
}

fn opto_body(cv: &mut Cv, s: &Spec) {
    shell(cv, s, 0.3);
    screws(cv, OW, OH, 13.0);
    let (x, y, w, h) = OM;
    // the meter: a dark bezel, the card lit warm from behind, the hood over the pivot
    cv.rect(x - 9.0, y - 7.0, w + 18.0, h + 16.0, 9.0, &kit::col(0, 0.3));
    cv.rect(
        x - 8.0,
        y - 8.0,
        w + 16.0,
        h + 16.0,
        8.0,
        &kit::lin(
            0.0,
            y - 8.0,
            0.0,
            y + h + 8.0,
            &[(0.0, 0x4a4540, 1.0), (0.5, 0x1d1b19, 1.0), (1.0, 0x2c2926, 1.0)],
        ),
    );
    cv.rect(
        x,
        y,
        w,
        h,
        4.0,
        &kit::rad(
            x + w / 2.0,
            y + h * 0.55,
            w * 0.62,
            h * 0.9,
            &[(0.0, 0xfbe7b4, 1.0), (0.7, 0xf0cf8a, 1.0), (1.0, 0xc99a55, 1.0)],
        ),
    );
    let (px, py, r) = (x + w / 2.0, y + h * 1.2, h * 1.02);
    let pt = |fr: f32, rr: f32| {
        let a = (-45.0 + 90.0 * fr).to_radians();
        (px + a.sin() * rr, py - a.cos() * rr)
    };
    let arc: Vec<(f32, f32)> = (0..=24).map(|i| pt(i as f32 / 24.0, r * 0.78)).collect();
    if let Some(p) = qrs_ui::raster::polyline(&arc) {
        cv.stroke(&p, &kit::col(O_INK, 1.0), 1.3);
    }
    for i in 0..=10 {
        let fr = i as f32 / 10.0;
        let (xa, ya) = pt(fr, r * 0.78);
        let (xb, yb) = pt(fr, r * if i % 5 == 0 { 0.88 } else { 0.84 });
        cv.line(xa, ya, xb, yb, &kit::col(O_INK, 1.0), 1.1);
    }
    cv.rect(x, y + h * 0.8, w, h * 0.2, 3.0, &kit::col(0x14110e, 1.0));
    cv.rect(x, y, w, h * 0.35, 4.0, &kit::col(0xffffff, 0.12));
    // a rule over the name's band
    cv.rect(34.0, 228.0, OW - 68.0, 1.2, 0.0, &kit::col(O_INK, 0.5));
}

fn opto_art(pr: &Pr) {
    let (x, y, w, h) = OM;
    let (px, py, r) = (x + w / 2.0, y + h * 1.2, h * 1.02);
    for (fr, t) in [(0.0, "-20"), (0.5, "-10"), (1.0, "0")] {
        let a = (-45.0f32 + 90.0 * fr).to_radians();
        pr.t(
            t,
            px + a.sin() * r * 0.96,
            py - a.cos() * r * 0.96,
            Align2::CENTER_CENTER,
            8.0,
            O_INK,
            Lettering::Condensed,
            24.0,
        );
    }
    pr.t(
        "GAIN REDUCTION",
        x + 8.0,
        y + h * 0.7,
        Align2::LEFT_CENTER,
        7.5,
        O_INK,
        Lettering::Condensed,
        w * 0.45,
    );
    // the needle: the more peak reduction, the further it falls (a limiter's harder)
    let peak = pr.u(0);
    let limit = pr.b.v[2] >= 0.5;
    let gr = peak * if limit { 0.95 } else { 0.7 };
    let fr = if pr.on() { 1.0 - gr } else { 1.0 };
    let a = (-45.0 + 90.0 * fr).to_radians();
    let t0 = (py - (y + h * 0.8)) / a.cos().max(0.2);
    let p0 = pr.f.p(px + a.sin() * t0, py - a.cos() * t0);
    let p1 = pr.f.p(px + a.sin() * r * 0.92, py - a.cos() * r * 0.92);
    pr.p.line_segment(
        [p0, p1],
        Stroke::new(pr.f.s(1.6).max(1.0), Color32::from_rgb(28, 22, 16)),
    );
    if pr.on() {
        kit::vgrad(
            pr.p,
            pr.f.rect(x, y, w, h * 0.8),
            Color32::from_rgba_unmultiplied(255, 190, 90, 28),
            Color32::from_rgba_unmultiplied(255, 190, 90, 0),
        );
    }
    pr.t(
        "GLOW OPTO",
        OW / 2.0,
        244.0,
        Align2::CENTER_CENTER,
        17.0,
        O_INK,
        Lettering::Wide,
        OW * 0.5,
    );
    pr.t(
        "OPTICAL LEVELLING AMPLIFIER",
        OW / 2.0,
        261.0,
        Align2::CENTER_CENTER,
        8.0,
        O_SUB,
        Lettering::Condensed,
        OW * 0.7,
    );
}

// -- the bass grind -------------------------------------------------------------------------------------------------------

const GW: f32 = 300.0;
const GH: f32 = 330.0;
const G_BODY: C = 0x2f3236;
const G_INK: C = 0xe9e6df;
const G_SUB: C = 0xa9a59c;
const G_HOT: C = 0xf08a24;

fn glass_grinder() -> Spec {
    let mut s = Spec::new("bass_grind", GW, GH, grind_body, grind_art);
    s.look = look(G_BODY, G_INK, Finish::Satin);
    s.radius = 10.0;
    s.ext = [8.0, 0.0, 8.0, 0.0];
    let top = |t: &'static str| Lab::new(LabPos::Above, 9.0, G_INK).gap(6.0).text(t);
    let eq = |t: &'static str| Lab::new(LabPos::Below, 8.0, G_SUB).gap(3.0).text(t);
    s.knobs = vec![
        kn(0, 0.2 * GW, 70.0, 20.0, Ks::Modern(G_HOT), top("DRIVE")),
        kn(1, 0.5 * GW, 70.0, 20.0, Ks::Modern(G_HOT), top("BLEND")),
        kn(2, 0.8 * GW, 70.0, 20.0, Ks::Modern(G_HOT), top("LEVEL")),
        kn(3, 0.14 * GW, 138.0, 14.0, Ks::Modern(0xffffff), eq("BASS")),
        kn(4, 0.38 * GW, 138.0, 14.0, Ks::Modern(0xffffff), eq("LO-MID")),
        kn(5, 0.62 * GW, 138.0, 14.0, Ks::Modern(0xffffff), eq("HI-MID")),
        kn(6, 0.86 * GW, 138.0, 14.0, Ks::Modern(0xffffff), eq("TREBLE")),
    ];
    let tg = |i: usize, x: f32, opts: &'static [&'static str], t: &'static str| Chs {
        i,
        x: x - 28.0,
        y: 186.0,
        w: 56.0,
        h: 38.0,
        k: ChK::Toggle,
        lab: Lab::new(LabPos::At(x, 182.0), 8.0, G_INK).text(t),
        opts,
        ink: G_INK,
    };
    s.choices = vec![
        tg(7, 0.14 * GW, &["FAT", "FLAT", "RAW"], "GRUNT"),
        tg(9, 0.38 * GW, &["250", "500", "1K"], "LO FREQ"),
        tg(10, 0.62 * GW, &["750", "1.5K", "3K"], "HI FREQ"),
        tg(8, 0.86 * GW, &["CUT", "FLAT", "BST"], "ATTACK"),
    ];
    s.led = Some(Led {
        x: GW / 2.0,
        y: 18.0,
        r: 3.0,
        c: G_HOT,
        jewel: false,
        bezel: true,
        slit: false,
    });
    s.switch = Sw::Stomp(GW / 2.0, 296.0, 19.0);
    s
}

fn grind_body(cv: &mut Cv, s: &Spec) {
    shell(cv, s, 0.22);
    // the EQ section: a recessed graphite panel with an orange rule over it
    let (px, py, pw, ph) = (12.0, 108.0, GW - 24.0, 128.0);
    cv.rect(px, py + 1.5, pw, ph, 7.0, &kit::col(0xffffff, 0.08));
    cv.rect(px, py, pw, ph, 7.0, &kit::col(0x1b1d20, 1.0));
    cv.rect(px, py, pw, ph, 7.0, &kit::satin(px, py, pw, ph));
    if let Some(p) = kit::rrect(px, py, pw, ph, 7.0) {
        cv.stroke(&p, &kit::col(0, 0.8), 1.0);
    }
    cv.rect(px + 10.0, py + 4.0, pw - 20.0, 2.0, 1.0, &kit::col(G_HOT, 0.9));
    // the tick ring round the three big knobs
    for x in [0.2 * GW, 0.5 * GW, 0.8 * GW] {
        for j in 0..11 {
            let a = -135.0 + 27.0 * j as f32;
            let (x0, y0) = kit::polar(x, 70.0, 24.0, a);
            let (x1, y1) = kit::polar(x, 70.0, if j % 5 == 0 { 29.0 } else { 27.0 }, a);
            cv.line(x0, y0, x1, y1, &kit::col(G_SUB, 0.9), 1.0);
        }
    }
}

fn grind_art(pr: &Pr) {
    pr.t(
        "GLASS GRINDER",
        GW / 2.0,
        250.0,
        Align2::CENTER_CENTER,
        16.0,
        G_INK,
        Lettering::Wide,
        GW * 0.8,
    );
    pr.t(
        "BASS GRIND \u{b7} FOUR-BAND EQ",
        GW / 2.0,
        266.0,
        Align2::CENTER_CENTER,
        7.5,
        G_SUB,
        Lettering::Condensed,
        GW * 0.7,
    );
}

// -- the bass fuzz --------------------------------------------------------------------------------------------------------

const BW: f32 = 363.0;
const BH: f32 = 286.0;
const B_BODY: C = 0x26282e;
const B_INK: C = 0xece6d6;
const B_RED: C = 0xd8343c;

fn low_wool() -> Spec {
    let mut s = Spec::new("bass_muff", BW, BH, wool_body, wool_art);
    s.look = look(B_BODY, B_INK, Finish::Grain);
    s.radius = BW * 0.025;
    s.ext = [8.0, 0.0, 8.0, 0.0];
    let lab = Lab::new(LabPos::Below, 7.5, B_INK)
        .style(Lettering::Heavy)
        .gap(3.0);
    s.knobs = vec![
        kn(2, 0.2 * BW, 0.155 * BH, 21.0, Ks::SilverCap, lab),
        kn(1, 0.5 * BW, 0.155 * BH, 21.0, Ks::SilverCap, lab),
        kn(0, 0.8 * BW, 0.155 * BH, 21.0, Ks::SilverCap, lab),
    ];
    s.choices = vec![Chs {
        i: 4,
        x: 0.8 * BW - 34.0,
        y: 0.44 * BH,
        w: 68.0,
        h: 44.0,
        k: ChK::Toggle,
        lab: Lab::new(LabPos::At(0.8 * BW, 0.44 * BH - 6.0), 7.5, B_INK).text("BASS BOOST"),
        opts: &["OFF", "ON"],
        ink: B_INK,
    }];
    s.led = Some(Led {
        x: 0.5 * BW,
        y: 0.72 * BH,
        r: 2.8,
        c: 0xff3b30,
        jewel: false,
        bezel: true,
        slit: false,
    });
    s.switch = Sw::Stomp(0.5 * BW, 0.85 * BH, 25.0);
    s
}

fn wool_body(cv: &mut Cv, s: &Spec) {
    shell(cv, s, 0.22);
    // the ball of wool, cream on the dark box, a red strand trailing off
    let (bx, by, br) = (0.17 * BW, 0.62 * BH, 24.0);
    cv.circle(bx + 1.0, by + 2.0, br, &kit::col(0, 0.35));
    cv.circle(bx, by, br, &kit::col(B_INK, 1.0));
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
            cv.stroke(&path, &kit::col(B_BODY, 1.0), 1.5);
        }
    }
    let mut b = tiny_skia::PathBuilder::new();
    b.move_to(bx + br * 0.7, by + br * 0.7);
    b.cubic_to(
        bx + br * 1.4,
        by + br * 1.5,
        bx + br * 2.4,
        by + br * 0.9,
        bx + br * 2.8,
        by + br * 1.2,
    );
    if let Some(path) = b.finish() {
        cv.stroke(&path, &kit::col(B_RED, 1.0), 2.2);
    }
}

fn wool_art(pr: &Pr) {
    pr.t(
        "LOW WOOL",
        0.42 * BW,
        0.4 * BH,
        Align2::CENTER_CENTER,
        34.0,
        B_INK,
        Lettering::Heavy,
        0.5 * BW,
    );
    pr.t(
        "BASS FUZZ \u{b7} WOOL \u{b7} SUSTAINER",
        0.42 * BW,
        0.49 * BH,
        Align2::CENTER_CENTER,
        8.5,
        B_RED,
        Lettering::Condensed,
        0.5 * BW,
    );
}
