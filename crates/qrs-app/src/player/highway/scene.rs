//! One frame of the highway, back to front in RS's layer order (research/spec/00 C3): background, floor
//! (unlit lane lines, the anchor zones as lit humps with cyan lines, beat and measure lines, zone-start bars with
//! their floor numbers), the board and inlays, then notes and chords far to near (notes.rs), then the strings over
//! them, the fret posts, the hit flashes, the neck's numbers and the words.

use eframe::egui::{Align2, Color32, Painter};
use qrs_analysis::Judgement;

use super::Cache;
use super::gfx::*;
use super::notes;
use super::skin;
use super::stage;
use super::view::{FLOOR, V3, View, fret_w, slot, v3, wire};

const INLAYS: [i32; 10] = [3, 5, 7, 9, 12, 15, 17, 19, 21, 24];

// (the palette, 05 §5, is `gfx::DARK_FLOOR`; a light stage draws `LIGHT_FLOOR`, P54.29)
/// The game's near fades (00 C1, in its units: `View::units`): anchor zones and beat lines over the last 50.
const ZONE_NEAR: f32 = 50.0;

/// The skin's images and lights for this frame (skin.rs).
pub(super) struct Skin<'a> {
    pub tex: &'a skin::Tex,
    /// The last hit on the speakers' valves (`skin::hit_lift`).
    pub hit: f32,
    pub clock: f64,
    /// The background (the setting).
    pub backdrop: skin::Backdrop,
    /// The note colours (P43.2) and the note boxes' size (P43.3), the settings.
    pub colours: skin::NoteColours,
    pub gem: f32,
    /// The quiet looks (P54.21): the notes' brightness, the background's shade, the glow.
    pub tune: skin::Tune,
    /// RS's stage data shown (P54.29).
    pub stage: stage::StageOpts,
}

pub(super) fn draw(p: &Painter, v: &View, c: &Cache, marks: &[Option<(Judgement, f32)>], sk: &Skin) {
    // QUICKRS_HW_PLAIN: no skin at all (the game's colours, for side-by-sides); the Plain setting keeps the notes'
    // material and drops only the stage
    let bare = skin::plain();
    let backdrop = if bare { skin::Backdrop::Plain } else { sk.backdrop };
    let live = backdrop == skin::Backdrop::Live;
    let light = backdrop.is_light();
    let base = if bare { &GAME } else { c.look.pal(sk.colours) };
    let tuned = (sk.tune.sat != 1.0 || sk.tune.val != 1.0).then(|| sk.tune.pal(base));
    let pen = Pen {
        p,
        v,
        pal: tuned.as_ref().unwrap_or(base),
        gems: if bare {
            None
        } else {
            c.look.gems(sk.colours).map(|m| sk.tex.gems(m))
        },
        gem: sk.gem * v.row_fit(sk.gem),
        glow: sk.tune.glow,
        gem_k: sk.tune.val.min(1.0),
        ink: light,
        floor: if light { &LIGHT_FLOOR } else { &DARK_FLOOR },
    };
    skin::background(p, v.well, sk.tex, &c.look, backdrop);
    sk.tune.veil(p, v.well, light);
    if !backdrop.bare() {
        let dim = c.look.dim() * sk.tune.speaker_dim();
        skin::speakers(p, v.well, sk.tex, &c.look, sk.hit, sk.tune.glow, dim);
    }
    // RS's light show and crowd over the stage, under the floor (P54.29)
    if sk.stage.lights {
        stage::lights(p, v.well, &c.stage, v.now, light);
    }
    if sk.stage.crowd {
        stage::crowd(p, v.well, &c.stage, v.now, light);
    }
    // the frets whose wires show at the strings (plus one each side)
    let on = |f: i32| {
        v.pt(v3(wire(f as f32), 0.0, 0.0)).is_some_and(|q| {
            q.x > v.well.min.x - v.well.width() * 0.3 && q.x < v.well.max.x + v.well.width() * 0.3
        })
    };
    let frets: Vec<i32> = (0..=24).filter(|&f| on(f)).collect();
    let win = c.window_now(v.now);
    floor(&pen, c, &frets);
    if sk.stage.sections {
        stage::sections(&pen, c, &c.stage);
    }
    if sk.stage.tones {
        stage::tones(&pen, c, &c.stage);
    }
    if sk.stage.beats {
        stage::beats(&pen, c);
    }
    board(&pen, &frets, win);
    let out = notes::draw(&pen, c, marks);
    strings(&pen, c);
    posts(&pen, &frets, win);
    capo(&pen, c.capo, &frets);
    notes::flashes(&pen, &out);
    neck_numbers(&pen, &frets, win);
    notes::overlays(&pen, c, &out);
    if live {
        skin::embers(
            p,
            v.well,
            sk.clock,
            (c.look.heat - 2.0).clamp(0.0, 1.0) * sk.tune.glow,
        );
    }
}

/// Depth samples from z0 to z1, denser near.
fn depths(z0: f32, z1: f32, n: usize) -> Vec<f32> {
    (0..=n)
        .map(|i| {
            let u = i as f32 / n as f32;
            z0 + (z1 - z0) * u * u.sqrt()
        })
        .collect()
}

fn floor(pen: &Pen, c: &Cache, frets: &[i32]) {
    let v = pen.v;
    let far = v.far();
    let near_fade = |z: f32| (z / v.units(ZONE_NEAR)).clamp(0.0, 1.0);
    // unlit lane lines: every fret boundary, the whole depth
    let zs = depths(0.0, far, 10);
    for &f in frets {
        let x = wire(f as f32);
        let w = 0.025 * fret_w(f.max(1) as f32);
        for k in 0..zs.len() - 1 {
            let (a, b) = (zs[k], zs[k + 1]);
            pen.line(
                v3(x, FLOOR, a),
                v3(x, FLOOR, b),
                w,
                0.0,
                alpha(pen.floor.lane_unlit, v.fade(a)),
                alpha(pen.floor.lane_unlit, v.fade(b)),
                1.0,
            );
        }
    }
    // the anchor zones: one segment per anchor, scrolling in with the notes
    let t_far = v.now + v.look();
    for a in c.anchors.iter().filter(|a| a.1 > v.now - 1.0 && a.0 < t_far) {
        let (z0, z1) = (v.z(a.0).max(0.0), v.z(a.1).min(far));
        if z1 <= z0 {
            continue;
        }
        let zs = depths(z0, z1, ((z1 - z0) / 12.0).ceil().clamp(2.0, 16.0) as usize);
        // humps across each lane
        let mut xs: Vec<(f32, Color32)> = Vec::new();
        for f in a.2..a.2 + a.3 {
            let (l, r) = (wire((f - 1) as f32), wire(f as f32));
            let hump = &pen.floor.hump;
            let stops = hump
                .iter()
                .copied()
                .chain(hump.iter().rev().map(|&(u, c)| (1.0 - u, c)));
            for (u, col) in stops {
                if f > a.2 && u == 0.0 {
                    continue;
                }
                xs.push((l + (r - l) * u, col));
            }
        }
        let rows: Vec<Vec<V3>> = zs
            .iter()
            .map(|&z| xs.iter().map(|&(x, _)| v3(x, FLOOR, z)).collect())
            .collect();
        let cols: Vec<Vec<Color32>> = zs
            .iter()
            .map(|&z| {
                let k = pen.floor.hump_a * v.fade(z) * near_fade(z);
                xs.iter().map(|&(_, col)| alpha(col, k)).collect()
            })
            .collect();
        pen.grid(&rows, &cols);
        // lit lane lines on its boundaries (additive)
        for f in (a.2 - 1)..=(a.2 - 1 + a.3) {
            let x = wire(f as f32);
            let w = 0.04 * fret_w(f.max(1) as f32);
            for k in 0..zs.len() - 1 {
                let (za, zb) = (zs[k], zs[k + 1]);
                pen.line(
                    v3(x, FLOOR, za),
                    v3(x, FLOOR, zb),
                    w,
                    w,
                    pen.light(pen.floor.lane_lit, v.fade(za) * near_fade(za).max(0.25)),
                    pen.light(pen.floor.lane_lit, v.fade(zb) * near_fade(zb).max(0.25)),
                    1.0,
                );
            }
        }
        // the zone-start bar and its numbers
        let zb = v.z(a.0);
        if zb > -8.0 && zb < far {
            // (they pass under the neck in the game; our board is lighter, so they fade before reaching it)
            let fa = v.fade(zb) * smooth((zb - 4.0) / 12.0);
            let (l, r) = (wire((a.2 - 1) as f32), wire((a.2 - 1 + a.3) as f32));
            let d = 0.06 * fret_w(a.2 as f32);
            if zb > 0.0 {
                pen.poly(
                    &[
                        v3(l, FLOOR + 0.12, zb),
                        v3(r, FLOOR + 0.12, zb),
                        v3(r, FLOOR, zb),
                        v3(l, FLOOR, zb),
                    ],
                    alpha(pen.floor.bar_body, fa),
                );
                pen.poly(
                    &[
                        v3(l, FLOOR + 0.12, zb),
                        v3(r, FLOOR + 0.12, zb),
                        v3(r, FLOOR + 0.12, zb + d * 4.0),
                        v3(l, FLOOR + 0.12, zb + d * 4.0),
                    ],
                    alpha(pen.floor.bar_top, fa),
                );
            }
            for f in INLAYS {
                if !frets.contains(&f) || (f - (a.2 + a.3 / 2)).abs() > 7 {
                    continue;
                }
                let inside = f >= a.2 && f < a.2 + a.3;
                let dist = if f < a.2 { a.2 - f } else { f - (a.2 + a.3 - 1) };
                let col = if inside {
                    pen.floor.floor_num[0]
                } else if dist <= 3 {
                    pen.floor.floor_num[1]
                } else {
                    pen.floor.floor_num[2]
                };
                pen.text(
                    &f.to_string(),
                    v3(slot(f), FLOOR + 0.1, zb.max(-8.0)),
                    1.6,
                    Align2::CENTER_BOTTOM,
                    800,
                    alpha(col, fa),
                );
            }
        }
    }
    // beat and measure lines across the zone's lanes
    let bi = c.beats.partition_point(|b| b.0 < v.now);
    for b in c.beats[bi..].iter().take_while(|b| b.0 <= t_far) {
        let Some((wf, ww)) = super::window_at(c, b.0) else {
            continue;
        };
        let z = v.z(b.0);
        let k = v.fade(z) * near_fade(z);
        let (l, r) = (wire((wf - 1) as f32), wire((wf - 1 + ww) as f32));
        let fw = fret_w(wf as f32);
        let (th, a) = if b.1 { (0.03 * fw, 0.6) } else { (0.02 * fw, 0.25) };
        let col = alpha(pen.floor.beat, a * k);
        pen.line(v3(l, FLOOR, z), v3(r, FLOOR, z), th * 3.0, 0.0, col, col, 1.0);
    }
}

/// The board behind the strings and its inlays (gold in the hand's window, teal outside).
fn board(pen: &Pen, frets: &[i32], win: Option<(i32, i32)>) {
    let (l, r) = (wire(NECK_FROM), wire(44.0));
    pen.grad(
        [
            v3(l, 5.6, 0.0),
            v3(r, 5.6, 0.0),
            v3(r, -0.6, 0.0),
            v3(l, -0.6, 0.0),
        ],
        [
            alpha(pen.floor.board, 0.35),
            alpha(pen.floor.board, 0.35),
            alpha(pen.floor.board, 0.55),
            alpha(pen.floor.board, 0.55),
        ],
    );
    let in_win = |f: i32| win.is_some_and(|(a, w)| f >= a && f < a + w);
    for &f in frets {
        if !INLAYS.contains(&f) {
            continue;
        }
        let col = if in_win(f) {
            pen.floor.inlay_in
        } else {
            pen.floor.inlay_out
        };
        let ys: &[f32] = if f % 12 == 0 { &[1.5, 3.5] } else { &[2.5] };
        for &y in ys {
            let at = v3(slot(f), y, 0.0);
            if let Some(q) = pen.v.pt(at) {
                let rad = 0.35 * pen.v.scale(at);
                pen.p.circle_filled(q, rad * 1.25, alpha(col, 0.25));
                pen.p.circle_filled(q, rad, alpha(col, 0.7));
            }
        }
    }
}

/// A string's state: 1 lit (it carries the next note, is sounding or just was), 0.8 active (used in the phrase),
/// 0.3 inactive (04 §1.2, §3).
fn string_levels(c: &Cache, now: f64) -> [(f32, bool); super::MAX_STRINGS] {
    let mut out = [(0.3f32, false); super::MAX_STRINGS];
    // used in the current phrase
    let k = c.phrase_masks.partition_point(|p| p.0 <= now + 1e-3);
    let mask = if k > 0 { c.phrase_masks[k - 1].1 } else { 0x7f };
    for (s, o) in out.iter_mut().enumerate() {
        if mask & (1 << s) != 0 {
            o.0 = 0.8;
        }
    }
    let i0 = c.notes.partition_point(|n| n.t < now - 12.0);
    let mut next: Option<f64> = None;
    for n in &c.notes[i0..] {
        let s = n.string.clamp(0, super::MAX_STRINGS as i32 - 1) as usize;
        let end = n.t + n.sus;
        if n.t <= now && now <= end + 0.28 {
            out[s] = (1.0, true);
        }
        if n.t > now - 0.03 {
            match next {
                None => next = Some(n.t),
                Some(t) if n.t > t + 3e-3 => break,
                _ => {}
            }
            out[s] = (1.0, true);
        }
    }
    out
}

/// Where the board and strings start, in frets below the nut: far enough that a 21:9 window's left edge never
/// shows their ends (P53.4; was -6).
const NECK_FROM: f32 = -20.0;

fn strings(pen: &Pen, c: &Cache) {
    let v = pen.v;
    let levels = string_levels(c, v.now);
    let xs: Vec<f32> = (0..=72)
        .map(|i| wire(NECK_FROM + (44.0 - NECK_FROM) * i as f32 / 72.0))
        .collect();
    for s in 0..v.n_str as i32 {
        let k = pen.si(s);
        let (level, lit) = levels[(s as usize).min(super::MAX_STRINGS - 1)];
        let core = pen.pal.str_lit[k];
        // (a touch wider than the 4K deconvolved cores and halos: the footage at 1080-1440 reads thicker)
        let (sg, tau) = (STR_SIGMA[k] * 1.5, STR_TAU[k] * 1.2);
        let y = v.sy(s);
        let pts: Vec<V3> = xs.iter().map(|&x| v3(x, y, 0.0)).collect();
        // (the Glow setting scales the halo and bloom; the lit core keeps its brightness either way)
        let halo = if lit { pen.glow } else { 0.0 };
        let i = |u: f32| {
            let g = (-0.5 * (u / sg).powi(2)).exp();
            g * level * (1.0 - 0.55 * halo) + halo * 0.55 * (-u / tau).exp()
        };
        let mut us = vec![0.0, sg, 2.0 * sg, 3.0 * sg];
        if lit {
            us.extend([tau, 2.0 * tau, 3.0 * tau]);
            us.sort_by(f32::total_cmp);
        }
        let stops: Vec<(f32, Color32)> = us
            .iter()
            .enumerate()
            .map(|(j, &u)| {
                let last = j == us.len() - 1;
                (
                    u,
                    if last {
                        Color32::TRANSPARENT
                    } else {
                        pen.light(core, i(u))
                    },
                )
            })
            .collect();
        pen.band(&pts, &stops);
        if lit && pen.glow > 0.0 {
            // the bloom around a lit string (05 §4.2: bright emissives bloom ≈1-2% of the screen)
            pen.band(
                &pts,
                &[
                    (0.0, pen.light(core, 0.14 * pen.glow)),
                    (0.25, pen.light(core, 0.07 * pen.glow)),
                    (0.6, Color32::TRANSPARENT),
                ],
            );
        }
    }
}

fn posts(pen: &Pen, frets: &[i32], win: Option<(i32, i32)>) {
    for &f in frets {
        let inside = win.is_some_and(|(a, w)| f >= a - 1 && f <= a - 1 + w);
        let col = if inside {
            pen.floor.post_in
        } else {
            pen.floor.post_out
        };
        let x = wire(f as f32);
        pen.line(v3(x, -0.45, 0.0), v3(x, 5.45, 0.0), 0.07, 0.02, col, col, 1.0);
        // a warm highlight down the posts of the hand's window, and a small pointed cap
        if inside {
            let hl = alpha(rgb(200, 170, 120), 0.7);
            pen.line(
                v3(x - 0.012, -0.4, -0.01),
                v3(x - 0.012, 5.4, -0.01),
                0.025,
                0.0,
                hl,
                hl,
                0.7,
            );
        }
        pen.poly(
            &[v3(x - 0.05, 5.45, 0.0), v3(x + 0.05, 5.45, 0.0), v3(x, 5.65, 0.0)],
            col,
        );
    }
}

/// A capo song's capo (P54.14): a dark bar across the strings just behind its fret's wire, a pale edge on its top, as
/// RS shows it; the open strings' notes sound there.
fn capo(pen: &Pen, capo: i32, frets: &[i32]) {
    if capo <= 0 || !frets.contains(&capo) {
        return;
    }
    let x = wire(capo as f32) - 0.32 * fret_w(capo as f32);
    // (a rubber-dark body with a pale steel rim on each side: quiet, but read at a glance over the strings)
    let rim = alpha(rgb(176, 178, 188), 0.75);
    pen.line(v3(x, -0.55, 0.0), v3(x, 5.55, 0.0), 0.5, 0.03, rim, rim, 4.0);
    let body = rgb(34, 34, 40);
    pen.line(v3(x, -0.5, -0.01), v3(x, 5.5, -0.01), 0.4, 0.03, body, body, 3.0);
    let shine = alpha(rgb(200, 202, 210), 0.35);
    pen.line(
        v3(x - 0.08, -0.45, -0.02),
        v3(x - 0.08, 5.45, -0.02),
        0.05,
        0.0,
        shine,
        shine,
        1.0,
    );
}

fn neck_numbers(pen: &Pen, frets: &[i32], win: Option<(i32, i32)>) {
    let v = pen.v;
    for &f in frets {
        if f < 1 {
            continue;
        }
        let inside = win.is_some_and(|(a, w)| f >= a && f < a + w);
        if !inside && !INLAYS.contains(&f) {
            continue;
        }
        let at = v3(slot(f), -0.75, 0.0);
        // (a number the well's bottom would cut in half is left out: a wide window's corners lie outside the frame
        // `keep_numbers` keeps; P53.4)
        // (and one its sides would cut: a tall window's narrow well, P54.15; a digit is about 0.6 of its height)
        let half = 0.6 * 1.35 * v.scale(at) * f.to_string().len() as f32 / 2.0;
        if v.pt(at).is_none_or(|q| {
            q.y + 1.2 * 1.35 * v.scale(at) > v.well.max.y
                || q.x - half < v.well.min.x
                || q.x + half > v.well.max.x
        }) {
            continue;
        }
        if inside {
            pen.text(
                &f.to_string(),
                at,
                1.35,
                Align2::CENTER_TOP,
                800,
                pen.floor.neck_num_in,
            );
        } else {
            pen.text(
                &f.to_string(),
                at,
                1.35,
                Align2::CENTER_TOP,
                800,
                pen.floor.neck_num_out,
            );
        }
    }
}
