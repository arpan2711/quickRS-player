//! quickRS's own compact (P61 R4, D1085; it began as the common hinged box with a lamp marked CHECK, a black band and a
//! ribbed pad): knobs along the top with their names above, one slim light let into the box over them, and below, the
//! whole foot of the box is a big guitar pick, the switch, its face raised in dots as a grip pick's is and the
//! effect's name across it. Also the slider version (the graphic EQs).

use eframe::egui::{Align2, vec2};

use qrs_audio::board::picture::{self, Picture};

use super::super::Lettering;
use super::face::{Fd, Lab, LabPos, Led, Look, Pr, Spec, Sw, kn};
use super::kit::{self, C, Cv, Finish, Ks};

pub const W: f32 = 160.6;
pub const H: f32 = 283.8;

/// A compact: its look, and its knobs as (knob index, x as a fraction of the width, label).
pub fn spec(id: &'static str, look: Look, knobs: &[(usize, f32, &'static str)]) -> Spec {
    let mut s = Spec::new(id, W, H, body, art);
    s.look = look;
    s.ext = [8.0, 0.0, 8.0, 0.0];
    s.radius = W * 0.06;
    let n = knobs.len();
    let r = if n >= 5 {
        W * 0.074
    } else if n == 4 {
        W * 0.085
    } else {
        W * 0.1
    };
    for &(i, x, text) in knobs {
        s.knobs.push(kn(
            i,
            x * W,
            0.185 * H,
            r,
            Ks::Boss,
            Lab::new(LabPos::At(x * W, 0.095 * H), 6.4, look.ink).text(text),
        ));
    }
    s.led = Some(Led {
        x: W / 2.0,
        y: 9.0,
        r: 1.5,
        c: LAMP,
        jewel: false,
        bezel: false,
        slit: true,
    });
    let (x, y, w, h) = pick_box(id, false);
    s.switch = Sw::Area(x, y, w, h);
    s
}

/// The slider version: (knob index, label) left to right, the last the level.
pub fn sliders(id: &'static str, look: Look, bands: &[(usize, &'static str)]) -> Spec {
    let mut s = spec(id, look, &[]);
    let (x, y, w, h) = pick_box(id, true);
    s.switch = Sw::Area(x, y, w, h);
    let n = bands.len();
    let (x0, x1) = (24.0, W - 12.0);
    let (top, bot) = TRAVEL;
    let ink = deck(id).map_or(look.ink, |d| d.1);
    let step = (x1 - x0) / (n.max(2) - 1) as f32;
    for (j, &(i, text)) in bands.iter().enumerate() {
        s.faders.push(Fd {
            i,
            x: x0 + step * j as f32,
            y0: top,
            y1: bot,
            // (P57.30: caps as wide as the spacing allows; at 11 they were slivers in the room)
            cap: vec2(13.5, 10.0),
            chrome: false,
            // (by turns on two rows: nine names on one had room for every other one in a small window, P61 R3 D1081)
            lab: Lab::new(LabPos::At(x0 + step * j as f32, ROWS[j % 2]), 6.2, ink).text(text),
        });
    }
    s
}

/// The sliders' travel, top to bottom, and the two rows their names stand on.
const TRAVEL: (f32, f32) = (0.085 * H, 0.33 * H);
const ROWS: [f32; 2] = [102.5, 115.5];

/// A slider deck in its own colour, and its print's.
fn deck(id: &str) -> Option<(C, C)> {
    (id == "eq8").then_some((0x343a42, 0xf3f1ea))
}

/// Is this the slider version?
fn has_sliders(s: &Spec) -> bool {
    !s.faders.is_empty()
}

/// The compacts' lamp: a warm amber.
const LAMP: C = 0xffb43a;

/// Where the pick lies: x, y, width, height. Under what stands between it and the knobs, if anything does.
fn pick_box(id: &str, sliders: bool) -> (f32, f32, f32, f32) {
    let top = match id {
        _ if sliders => 132.0,
        "digital_delay" | "acoustic" => 124.0,
        _ => 90.0,
    };
    let w = 138.0;
    ((W - w) / 2.0, top, w, H - 9.0 - top)
}

/// A pick's outline, `d` in from its edge.
fn pick(b: (f32, f32, f32, f32), d: f32) -> Option<tiny_skia::Path> {
    let (cx, y, hw, h) = (W / 2.0, b.1 + d, b.2 / 2.0 - d, b.3 - 2.2 * d);
    let mut p = tiny_skia::PathBuilder::new();
    p.move_to(cx, y);
    p.cubic_to(cx + 0.62 * hw, y, cx + hw, y + 0.03 * h, cx + hw, y + 0.2 * h);
    p.cubic_to(cx + hw, y + 0.47 * h, cx + 0.5 * hw, y + h, cx, y + h);
    p.cubic_to(cx - 0.5 * hw, y + h, cx - hw, y + 0.47 * h, cx - hw, y + 0.2 * h);
    p.cubic_to(cx - hw, y + 0.03 * h, cx - 0.62 * hw, y, cx, y);
    p.close();
    p.finish()
}

/// Where the effect's name stands on the pick, and quickRS's under the dots.
fn words(b: (f32, f32, f32, f32)) -> (f32, f32) {
    (b.1 + 0.2 * b.3, b.1 + 0.77 * b.3)
}

pub fn body(cv: &mut Cv, s: &Spec) {
    let l = &s.look;
    kit::jacks(cv, W, 0.2 * H, 13.0);
    let Some(shell) = kit::rrect(0.0, 0.0, W, H, W * 0.06) else {
        return;
    };
    kit::enclosure(
        cv,
        &shell,
        (0.0, 0.0, W, H),
        &kit::body_grad(l.c, 0.0, 0.0, W, H),
        l.finish,
    );
    if let Some(p) = kit::rrect(1.0, 1.0, W - 2.0, H - 2.0, W * 0.06 - 1.0) {
        cv.stroke(&p, &kit::col(0xffffff, 0.2), 0.9);
    }
    if has_sliders(s) {
        let (top, bot) = TRAVEL;
        let ink = deck(s.id).map_or(l.ink, |d| d.1);
        if let Some((c, _)) = deck(s.id) {
            let (y0, y1) = (18.0, 129.0);
            cv.rect(
                0.8,
                y0,
                W - 1.6,
                y1 - y0,
                0.0,
                &kit::lin(
                    0.0,
                    y0,
                    0.0,
                    y1,
                    &[(0.0, kit::lt(c, 0.08), 1.0), (1.0, kit::dk(c, 0.2), 1.0)],
                ),
            );
            cv.rect(0.8, y0, W - 1.6, 1.0, 0.0, &kit::col(0, 0.45));
            cv.rect(0.8, y1, W - 1.6, 1.0, 0.0, &kit::col(0xffffff, 0.45));
        }
        // a line from each slider of the lower row down to its name
        for fd in s.faders.iter().skip(1).step_by(2) {
            cv.line(fd.x, fd.y1 + 5.0, fd.x, ROWS[1] - 5.5, &kit::col(ink, 0.45), 0.8);
        }
        // the dB grid behind the sliders
        for k in 0..7 {
            let y = top + (bot - top) * k as f32 / 6.0;
            cv.line(
                19.0,
                y,
                W - 7.0,
                y,
                &kit::col(ink, if k == 3 { 0.35 } else { 0.14 }),
                0.8,
            );
        }
        for fd in &s.faders {
            cv.rect(
                fd.x - 2.0,
                fd.y0 - 3.0,
                4.0,
                fd.y1 - fd.y0 + 6.0,
                2.0,
                &kit::col(0x050505, 1.0),
            );
            cv.line(
                fd.x - 2.0,
                fd.y1 + 3.6,
                fd.x + 2.0,
                fd.y1 + 3.6,
                &kit::col(0xffffff, 0.4),
                0.6,
            );
        }
    }
    if s.id == "metal" {
        // a plain black panel behind the names and the knobs, its lower edge glowing hot: on the speckle the five
        // names were lost (P61 R3, D1081)
        let (x, y, w, h) = (1.6, 16.5, W - 3.2, 62.5);
        cv.rect(
            x,
            y,
            w,
            h,
            4.0,
            &kit::lin(
                0.0,
                y,
                0.0,
                y + h,
                &[(0.0, 0x0d0d0f, 1.0), (0.72, 0x120e0d, 1.0), (1.0, 0x5a1c08, 1.0)],
            ),
        );
        cv.rect(
            x + 3.0,
            y + h - 1.6,
            w - 6.0,
            1.6,
            0.8,
            &kit::lin(
                x,
                0.0,
                x + w,
                0.0,
                &[(0.0, 0xf2601e, 0.2), (0.5, 0xffb45a, 1.0), (1.0, 0xf2601e, 0.2)],
            ),
        );
    }
    if s.id == "acoustic" {
        // the soundhole's rosette
        let (cx, cy) = (W / 2.0, 103.0);
        cv.ring(cx, cy, 15.5, &kit::col(0x2a1606, 0.55), 1.2);
        cv.circle(cx, cy, 13.0, &kit::col(0xf5e2c0, 0.3));
        cv.ring(cx, cy, 10.6, &kit::col(0x2a1606, 0.55), 0.9);
        cv.circle(cx, cy, 9.2, &kit::col(0x1a0e05, 0.75));
    }
    if s.id == "digital_delay" {
        // the window its echoes show in
        let (x, y, w, h) = ECHOES;
        cv.rect(x - 1.4, y - 1.4, w + 2.8, h + 2.8, 5.0, &kit::col(0x8d9096, 1.0));
        cv.rect(
            x,
            y,
            w,
            h,
            4.0,
            &kit::lin(0.0, y, 0.0, y + h, &[(0.0, 0x05080d, 1.0), (1.0, 0x101a26, 1.0)]),
        );
    }
    // the pick
    let b = pick_box(s.id, has_sliders(s));
    let (x, y, w, h) = b;
    let (Some(edge), Some(face)) = (pick(b, 0.0), pick(b, 3.2)) else {
        return;
    };
    for (dy, a, wide) in [(3.0, 0.22, 6.0), (2.0, 0.3, 3.0)] {
        if let Some(q) = edge
            .clone()
            .transform(tiny_skia::Transform::from_translate(1.0, dy))
        {
            cv.stroke(&q, &kit::col(0, a), wide);
        }
    }
    let c = kit::dk(l.c, 0.5);
    cv.fill(
        &edge,
        &kit::lin(
            0.0,
            y,
            0.0,
            y + h,
            &[(0.0, kit::lt(c, 0.38), 1.0), (1.0, kit::dk(c, 0.3), 1.0)],
        ),
    );
    cv.stroke(&edge, &kit::col(0, 0.7), 1.2);
    cv.fill(
        &face,
        &kit::lin(
            x,
            y,
            x + w * 0.6,
            y + h,
            &[(0.0, kit::lt(c, 0.12), 1.0), (1.0, kit::dk(c, 0.22), 1.0)],
        ),
    );
    // its raised dots, in the rows a grip pick has, clear of the words
    let (name, maker) = words(b);
    let (from, to) = (name + 0.13 * h, y + 0.95 * h);
    let pitch = 7.6;
    if let Some(m) = pick(b, 11.0).map(|q| cv.mask(&q)) {
        for j in 0..((to - from) / (pitch * 0.87)) as usize {
            let gy = from + pitch * 0.87 * j as f32;
            if (gy - maker).abs() < 9.0 {
                continue;
            }
            for i in -10..=10i32 {
                let gx = W / 2.0 + (i as f32 + 0.5 * (j % 2) as f32) * pitch;
                for (dx, dy, r, k, a) in [
                    (0.6, 0.8, 1.9, 0x000000, 0.45),
                    (0.0, 0.0, 1.7, kit::lt(c, 0.2), 1.0),
                    (-0.5, -0.5, 0.7, kit::lt(c, 0.62), 0.9),
                ] {
                    if let Some(q) = kit::circle(gx + dx, gy + dy, r) {
                        cv.fill_in(&q, &kit::col(k, a), &m);
                    }
                }
            }
        }
    }
}

/// The Digital Delay's window: x, y, width, height.
const ECHOES: (f32, f32, f32, f32) = (0.1 * W, 82.0, 0.8 * W, 31.0);

/// The note and its echoes as bars across the window, where Time, Repeats and Mix put them.
fn echoes(pr: &Pr) {
    let Picture::Echoes(taps, _) = picture::picture(pr.b) else {
        return;
    };
    let (x, y, w, h) = ECHOES;
    // (two seconds across, whatever the Time: a longer one stands further apart)
    let span = 2.0;
    for (i, &(t, a)) in taps.iter().filter(|q| q.0 < span).enumerate() {
        let bx = x + 6.0 + (w - 14.0) * t / span;
        let bh = ((h - 9.0) * a.sqrt()).max(2.0);
        let q = pr.f.rect(bx, y + h - 4.5 - bh, 3.6, bh);
        let c = if i == 0 { 0xffffff } else { 0x5cc8ff };
        let lit = if pr.on() { 0.35 + 0.65 * a.sqrt() } else { 0.16 };
        if pr.on() {
            pr.p.rect_filled(q.expand(pr.f.s(1.6)), pr.f.s(2.2), kit::c32a(c, lit * 0.22));
        }
        pr.p.rect_filled(q, pr.f.s(1.0), kit::c32a(c, lit));
    }
}

pub fn art(pr: &Pr) {
    let s = pr.spec;
    if s.id == "digital_delay" {
        echoes(pr);
    }
    let l = &s.look;
    let b = pick_box(s.id, has_sliders(s));
    let (name, maker) = words(b);
    // (the names over it stay off the pick)
    pr.keep(b.0, b.1, b.2, b.3);
    let big = match l.style {
        Lettering::Condensed => 25.0,
        _ => 21.0,
    };
    pr.ta(
        l.name,
        W / 2.0,
        name,
        Align2::CENTER_CENTER,
        big,
        l.accent,
        l.style,
        b.2 - 26.0,
    );
    pr.ta(
        "quickRS",
        W / 2.0,
        maker,
        Align2::CENTER_CENTER,
        10.0,
        kit::lt(kit::dk(l.c, 0.5), 0.72),
        Lettering::Heavy,
        52.0,
    );
    if has_sliders(s) {
        let ink = deck(s.id).map_or(l.ink, |d| d.1);
        pr.t(
            "+15",
            4.0,
            TRAVEL.0,
            Align2::LEFT_CENTER,
            5.0,
            ink,
            Lettering::Condensed,
            20.0,
        );
        pr.t(
            "0",
            8.0,
            (TRAVEL.0 + TRAVEL.1) / 2.0,
            Align2::LEFT_CENTER,
            5.0,
            ink,
            Lettering::Condensed,
            20.0,
        );
        pr.t(
            "-15",
            4.0,
            TRAVEL.1,
            Align2::LEFT_CENTER,
            5.0,
            ink,
            Lettering::Condensed,
            20.0,
        );
        // the faint line through the caps: the curve
        let def = pr.b.def();
        let pts: Vec<_> = s
            .faders
            .iter()
            .take(s.faders.len().saturating_sub(1))
            .map(|fd| {
                let u = def.knobs[fd.i].to_u(pr.b.v[fd.i]);
                pr.f.p(fd.x, fd.y1 - (fd.y1 - fd.y0) * u)
            })
            .collect();
        if pts.len() > 1 {
            pr.p.add(eframe::egui::Shape::line(
                pts,
                eframe::egui::Stroke::new(pr.f.s(1.4).max(0.8), kit::c32a(ink, 0.35)),
            ));
        }
    }
}

/// The compacts' looks.
pub fn look(c: C, ink: C, name: &'static str) -> Look {
    Look {
        c,
        ink,
        name,
        accent: 0xffffff,
        style: Lettering::Condensed,
        finish: Finish::Gloss,
    }
}

/// Every compact on the board.
pub fn of(id: &str) -> Option<Spec> {
    Some(match id {
        // (a grey-green box: the digital delay and the graphic EQ are the white ones, P61 R3)
        "gate" => spec(
            "gate",
            look(0xaab6b4, 0x101414, "Shush"),
            &[(0, 0.25, "THRESHOLD"), (1, 0.75, "RELEASE")],
        ),
        "blues" => spec(
            "blues",
            look(0x3a5f8f, 0x0c1118, "Delta Blue"),
            &[(2, 0.2, "LEVEL"), (1, 0.5, "TONE"), (0, 0.8, "GAIN")],
        ),
        "orange" => spec(
            "orange",
            look(0xd2632b, 0x140a05, "Tangerine Dist"),
            &[(2, 0.2, "LEVEL"), (1, 0.5, "TONE"), (0, 0.8, "DIST")],
        ),
        "metal" => {
            let mut l = look(0x2d2826, 0xff8a45, "MOLTEN");
            l.accent = 0xf2601e;
            l.style = Lettering::Heavy;
            l.finish = Finish::Sparkle;
            // Level, High / Low, Mid, Gain as on the real one (High and Low side by side here)
            spec(
                "metal",
                l,
                &[
                    (4, 0.11, "LEVEL"),
                    (3, 0.31, "HIGH"),
                    (1, 0.5, "LOW"),
                    (2, 0.69, "MID"),
                    (0, 0.89, "GAIN"),
                ],
            )
        }
        "acoustic" => {
            let mut l = look(0x9a6a3c, 0x1b0f06, "Campfire");
            l.finish = Finish::Wood;
            spec(
                "acoustic",
                l,
                &[(2, 0.2, "LEVEL"), (1, 0.5, "TOP"), (0, 0.8, "BODY")],
            )
        }
        "chorus" => spec(
            "chorus",
            look(0x78b4c2, 0x0e1a1e, "Sky Chorus"),
            &[(0, 0.2, "RATE"), (1, 0.5, "DEPTH"), (2, 0.8, "MIX")],
        ),
        "tremolo" => {
            let mut s = spec(
                "tremolo",
                look(0x3f8f7a, 0x08201a, "Tremolo"),
                &[(0, 0.2, "SPEED"), (1, 0.8, "DEPTH")],
            );
            // the wave: a knob with three positions
            s.choices.push(super::face::Chs {
                i: 2,
                x: 0.5 * W - 20.0,
                y: 0.185 * H - 26.0,
                w: 40.0,
                h: 40.0,
                k: super::face::ChK::Rotary(Ks::Boss),
                lab: Lab::new(LabPos::At(0.5 * W, 0.185 * H + 21.0), 6.4, 0x08201a).text("WAVE"),
                opts: &["SIN", "TRI", "SQR"],
                ink: 0x08201a,
            });
            s
        }
        "octaver" => spec(
            "octaver",
            look(0x5a559f, 0x0d0b22, "Sub Octaver"),
            &[(0, 0.2, "SUB"), (1, 0.5, "UP"), (2, 0.8, "DRY")],
        ),
        "digital_delay" => spec(
            "digital_delay",
            look(0xe9e1cf, 0x2a2622, "Digital Delay"),
            &[
                (2, 0.15, "MIX"),
                (1, 0.383, "REPEATS"),
                (0, 0.617, "TIME"),
                (3, 0.85, "TONE"),
            ],
        ),
        _ => return None,
    })
}
