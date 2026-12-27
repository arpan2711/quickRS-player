//! Turbo in the first-time setup (P62.21, D1117, the owner's pick C of three mock-ups; new in quickRS): one box on the
//! "Your guitar" page that says what the extra gives and what it takes, side by side.
//!
//!     [TURBO]  OPTIONAL EXTRA
//!     Turbo shortens the wait between plucking a string and hearing it.
//!                 THE WAIT ON THIS PC                YOUR OTHER APPS
//!     (o) Standard  ==================  about 32 ms  keep their sound
//!     ( ) Turbo     =======             about 12 ms  go silent while it's on
//!     With Turbo on, music, videos, calls and games in other apps go silent.
//!     Not sure? Stay on Standard. Switch any time: ...
//!
//! A section, never a page: `Shown::of` is None where the computer has no use for it (a Mac, Linux, a sound that goes
//! out through ASIO, a device already as quick), and the page is whole without it. The page only gives it a place
//! and takes the answer; everything else about it is here and in `fastout.rs` (the switch itself, the figures).

use eframe::egui;
use egui::{Align2, Color32, Rect, Shape, Stroke, Ui, pos2, vec2};
use qrs_ui::paint;
use qrs_ui::raster::mix;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::{px, px_line};
use qrs_ui::widgets::interact;

use super::fastout::{self, Side};
use super::snap;

/// A usual PC's figures, shown (and said to be that) until this one's sound is running: the same two sides the guitar
/// setup's offer is drawn with.
fn typical() -> (f64, f64) {
    fastout::estimate(&fastout::STAGED_SIDES)
}

/// What the computer is doing now, as the box needs it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    pub windows: bool,
    /// The output is ASIO's: direct already.
    pub asio: bool,
    /// Turbo is switched on.
    pub on: bool,
    /// The guitar's way in and the sound's way out (`fastout::sides`), both of them, or nothing.
    pub sides: Vec<Side>,
    /// The wait before it was switched on here.
    pub before: Option<f64>,
    /// It has been switched here: the box stays put.
    pub touched: bool,
    /// The sound device wouldn't have it.
    pub refused: bool,
}

/// What the box shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub on: bool,
    pub refused: bool,
    /// The waits in ms (None: not known, "longer" / "shorter").
    pub standard: Option<f64>,
    pub turbo: Option<f64>,
    /// The turbo figure is measured, not worked out.
    pub measured: bool,
    /// The figures are a usual PC's.
    pub typical: bool,
}

impl Shown {
    /// None: this computer has no use for the box.
    pub fn of(n: &Now) -> Option<Shown> {
        if !n.windows || n.asio {
            return None;
        }
        let mut s = Shown {
            on: n.on,
            refused: n.refused,
            standard: None,
            turbo: None,
            measured: false,
            typical: false,
        };
        if n.sides.len() < 2 {
            let (a, b) = typical();
            (s.standard, s.turbo, s.typical) = (Some(a), Some(b), true);
            return Some(s);
        }
        let (now, turbo) = fastout::estimate(&n.sides);
        if n.on {
            s.standard = n.before.filter(|b| *b > now);
            s.turbo = Some(now);
            s.measured = true;
        } else {
            if now - turbo < fastout::MIN_SAVING_MS && !n.touched {
                return None;
            }
            (s.standard, s.turbo) = (Some(now), Some(turbo));
        }
        Some(s)
    }

    /// How much of its track each row's bar fills (standard, turbo).
    fn bars(&self) -> (f32, f32) {
        let turbo = match (self.standard, self.turbo) {
            (Some(a), Some(b)) if a > 0.0 => (b / a).clamp(0.05, 1.0) as f32,
            _ => 0.375,
        };
        (0.8, 0.8 * turbo)
    }

    /// The lines at its foot: a bold start and the rest.
    fn foot(&self) -> [(&'static str, &'static str); 2] {
        const WHERE: &str = "Settings, beside any song, or the note widget.";
        if self.refused {
            [
                (
                    "Your sound device didn't allow Turbo, so nothing has changed.",
                    "",
                ),
                ("Try again any time:", WHERE),
            ]
        } else if self.on {
            [
                (
                    "",
                    "Music, videos, calls and games are silent until you switch back.",
                ),
                (
                    "Crackles, or miss your music? Switch back any time:",
                    "here or in Settings.",
                ),
            ]
        } else {
            [
                (
                    "",
                    "With Turbo on, music, videos, calls and games in other apps go silent.",
                ),
                ("Not sure? Stay on Standard. Switch any time:", WHERE),
            ]
        }
    }
}

pub const HEADING: &str = "Turbo shortens the wait between plucking a string and hearing it.";
const TAG: &str = "OPTIONAL EXTRA";
const APPS: &str = "YOUR OTHER APPS";
const NAMES: [&str; 2] = ["Standard", "Turbo"];
const KEEP: [&str; 2] = ["keep their sound", "go silent while it's on"];

fn wait_words(typical: bool) -> &'static str {
    if typical {
        "THE WAIT ON A TYPICAL PC"
    } else {
        "THE WAIT ON THIS PC"
    }
}

/// A row's figure: "about 32 ms", "12 ms" once it's measured, or a word where there's no figure.
fn figure(ms: Option<f64>, about: bool, word: &str) -> (&'static str, String) {
    match ms {
        Some(v) => (if about { "about" } else { "" }, format!("{v:.0} ms")),
        None => ("", word.to_string()),
    }
}

/// Where everything in the box goes, for a box `w` wide with its top left at 0, 0.
#[derive(Clone, Debug)]
struct Layout {
    h: f32,
    heading: (f32, Vec<String>),
    captions_y: f32,
    rows: [Rect; 2],
    /// From a row's left: its track (None: no room for bars), its figure's right edge, its other apps' words.
    track: Option<(f32, f32)>,
    figure_x: f32,
    apps_x: f32,
    /// The foot's lines (bold start, rest) and their tops.
    foot: Vec<(String, String, f32)>,
}

fn heading_style() -> Style {
    Style::new(15.0, 700, t().text)
}

fn name_style() -> Style {
    Style::new(14.0, 700, t().text)
}

fn apps_style() -> Style {
    Style::new(12.5, 600, t().text_2)
}

fn foot_style(bold: bool) -> Style {
    if bold {
        Style::new(12.0, 700, t().text_2)
    } else {
        Style::new(12.0, 500, t().caption)
    }
}

fn caps_style() -> Style {
    Style::caps(9.5, t().caption)
}

/// `compact`: the heading beside the stamp's place and lower rows, for a short window.
fn layout(ctx: &egui::Context, w: f32, s: &Shown, compact: bool) -> Layout {
    let (inset, pad) = (px(12.0), px(18.0));
    let width = |s: &str, st| text::width(ctx, s, st);
    let head = text::wrap(ctx, HEADING, heading_style(), w - 2.0 * pad);
    let mut y = px(if compact { 38.0 } else { 41.0 });
    let heading = (y, head.clone());
    y += head.len() as f32 * text::line_height(ctx, heading_style());
    y += px(if compact { 5.0 } else { 7.0 });
    let captions_y = y;
    y += text::line_height(ctx, caps_style()) + px(4.0);
    let row_h = snap(px(if compact { 34.0 } else { 40.0 }));
    let gap = px(4.0);
    let row = |k: usize| {
        Rect::from_min_size(
            pos2(inset, snap(y + k as f32 * (row_h + gap))),
            vec2(w - 2.0 * inset, row_h),
        )
    };
    let rows = [row(0), row(1)];
    // the columns: the words take what they need, the bars the rest
    let name_w = NAMES.iter().map(|n| width(n, name_style())).fold(0.0, f32::max);
    let apps_w = KEEP
        .iter()
        .map(|a| width(a, apps_style()))
        .fold(width(APPS, caps_style()) - px(22.0), f32::max);
    let fig_w = [(s.standard, "longer"), (s.turbo, "shorter")]
        .iter()
        .map(|(v, word)| {
            let (about, f) = figure(*v, true, word);
            width(about, Style::new(11.5, 600, t().caption)) + px(4.0) + width(&f, name_style())
        })
        .fold(0.0, f32::max);
    let rw = rows[0].width();
    let apps_x = (rw - px(12.0) - apps_w - px(22.0)).min(px(420.0));
    let figure_x = apps_x - px(18.0);
    let track_x = (px(38.0) + name_w + px(14.0)).max(px(112.0).min(rw * 0.2));
    let track_w = figure_x - fig_w - px(14.0) - track_x;
    let track = (track_w >= px(48.0)).then_some((track_x, track_w));
    // the foot
    let mut fy = rows[1].max.y + px(if compact { 5.0 } else { 9.0 });
    let lh = text::line_height(ctx, foot_style(false)) + px(1.0);
    let mut foot = Vec::new();
    for (bold, rest) in s.foot() {
        let bw = width(bold, foot_style(true)) + if bold.is_empty() { 0.0 } else { px(5.0) };
        if bw + width(rest, foot_style(false)) <= w - 2.0 * pad {
            foot.push((bold.to_string(), rest.to_string(), fy));
            fy += lh;
            continue;
        }
        let whole = [bold, rest].join(" ");
        for l in text::wrap(ctx, whole.trim(), foot_style(false), w - 2.0 * pad) {
            foot.push((String::new(), l, fy));
            fy += lh;
        }
    }
    Layout {
        h: snap(fy + px(if compact { 7.0 } else { 11.0 })),
        heading,
        captions_y,
        rows,
        track,
        figure_x,
        apps_x,
        foot,
    }
}

/// How tall the box is, `w` wide.
pub fn height(ctx: &egui::Context, w: f32, s: &Shown, compact: bool) -> f32 {
    layout(ctx, w, s, compact).h
}

/// A small loudspeaker in a 15 x 14 box at `at`: waves out of it, or crossed out. (Not snapped to the pixels point by
/// point, as the lamp isn't: that bends a small drawing in a small window.)
fn speaker(p: &egui::Painter, at: egui::Pos2, silent: bool, col: Color32) {
    let q = |x: f32, y: f32| at + vec2(x, y);
    p.add(Shape::convex_polygon(
        vec![q(1.0, 5.0), q(4.2, 5.0), q(4.2, 9.0), q(1.0, 9.0)],
        col,
        Stroke::NONE,
    ));
    p.add(Shape::convex_polygon(
        vec![q(3.8, 5.0), q(8.0, 1.5), q(8.0, 12.5), q(3.8, 9.0)],
        col,
        Stroke::NONE,
    ));
    let st = Stroke::new(px_line(1.4), col);
    if silent {
        p.line_segment([q(10.4, 4.8), q(14.0, 9.2)], st);
        p.line_segment([q(14.0, 4.8), q(10.4, 9.2)], st);
        return;
    }
    for (r, a) in [(3.4_f32, 0.78_f32), (6.2, 0.78)] {
        let arc = (0..=10)
            .map(|k| {
                let v = -a + 2.0 * a * k as f32 / 10.0;
                q(7.6 + r * v.cos(), 7.0 + r * v.sin())
            })
            .collect();
        p.add(Shape::line(arc, st));
    }
}

/// A see-through outline of a rounded box, inside its edge or round it (`paint::ring`'s colours are solid).
fn frame(p: &egui::Painter, r: Rect, radius: f32, width: f32, col: Color32, outside: bool) {
    let kind = if outside {
        egui::StrokeKind::Outside
    } else {
        egui::StrokeKind::Inside
    };
    p.rect_stroke(r, px(radius), Stroke::new(px_line(width), col), kind);
}

/// A strip lit left to right (a hairline): `cols` at their shares of its width.
fn strip(p: &egui::Painter, r: Rect, cols: &[(f32, Color32)]) {
    let mut m = egui::Mesh::default();
    for (k, (at, col)) in cols.iter().enumerate() {
        let x = r.min.x + r.width() * at;
        m.colored_vertex(pos2(x, r.min.y), *col);
        m.colored_vertex(pos2(x, r.max.y), *col);
        if k > 0 {
            let i = 2 * k as u32;
            m.add_triangle(i - 2, i - 1, i);
            m.add_triangle(i - 1, i, i + 1);
        }
    }
    p.add(m);
}

/// A light falling in from a box's top left corner (radius `r`), `size` across, fading to nothing.
fn corner_light(p: &egui::Painter, b: Rect, r: f32, size: egui::Vec2, col: Color32) {
    use std::f32::consts::FRAC_PI_2;
    let mut m = egui::Mesh::default();
    let o = b.min + vec2(r, r);
    let round = |k: usize, n: usize| {
        let a = 3.0 * FRAC_PI_2 - FRAC_PI_2 * k as f32 / n as f32;
        o + r * vec2(a.cos(), a.sin())
    };
    // rings of a quarter ellipse, from the corner's round outward, fainter each step
    let (rings, spokes) = (8usize, 16usize);
    for j in 0..=rings {
        let f = j as f32 / rings as f32;
        let c = col.gamma_multiply((1.0 - f) * (1.0 - f));
        for k in 0..=spokes {
            let a = FRAC_PI_2 * k as f32 / spokes as f32;
            let far = b.min + vec2(size.x * a.cos(), size.y * a.sin());
            // (the first ring lies on the corner's round, from its top end to its left end)
            let start = round(k, spokes);
            m.colored_vertex(start + (far - start) * f, c);
            if j > 0 && k > 0 {
                let w = spokes as u32 + 1;
                let i = j as u32 * w + k as u32;
                m.add_triangle(i - w - 1, i - w, i - 1);
                m.add_triangle(i - w, i - 1, i);
            }
        }
    }
    p.add(m);
}

/// A disc shaded from its lit point outward: `inner`, `mid`, `outer`.
fn bead(p: &egui::Painter, c: egui::Pos2, r: f32, cols: [Color32; 3]) {
    let mut m = egui::Mesh::default();
    let n = 32u32;
    let light = c + vec2(-0.16, -0.28) * r;
    m.colored_vertex(light, cols[0]);
    for (f, col) in [(0.55_f32, cols[1]), (1.0, cols[2])] {
        for k in 0..n {
            let a = std::f32::consts::TAU * k as f32 / n as f32;
            let rim = c + r * vec2(a.cos(), a.sin());
            m.colored_vertex(light + (rim - light) * f, col);
        }
    }
    for k in 0..n {
        let (a, b) = (1 + k, 1 + (k + 1) % n);
        m.add_triangle(0, a, b);
        m.add_triangle(a, b, a + n);
        m.add_triangle(b, a + n, b + n);
    }
    p.add(m);
    // (the mesh's own edge isn't smoothed)
    p.circle_stroke(c, r, Stroke::new(px_line(0.8), cols[2]));
}

/// The box's jewel lamp: amber glass in a steel ring, unlit or lit. An object, the same in every theme.
fn lamp(p: &egui::Painter, c: egui::Pos2, lit: bool) {
    let rgb = Color32::from_rgb;
    if lit {
        let g = Rect::from_center_size(c, vec2(16.0, 16.0));
        paint::glow(p, g, rgb(245, 182, 66), 9.0, Some(0.6), Some(8.0));
    }
    bead(p, c, 9.0, [rgb(138, 157, 177), rgb(74, 94, 114), rgb(43, 60, 78)]);
    p.circle_filled(c, 7.3, rgb(7, 12, 18));
    let glass = if lit {
        [rgb(255, 243, 207), rgb(255, 192, 74), rgb(212, 131, 14)]
    } else {
        [rgb(196, 142, 60), rgb(119, 80, 28), rgb(59, 37, 10)]
    };
    bead(p, c, 6.3, glass);
    let glint = c + vec2(-1.8, -3.1);
    let a = -24f32.to_radians();
    let pts = (0..16)
        .map(|k| {
            let v = std::f32::consts::TAU * k as f32 / 16.0;
            let (x, y) = (3.0 * v.cos(), 1.3 * v.sin());
            glint + vec2(x * a.cos() - y * a.sin(), x * a.sin() + y * a.cos())
        })
        .collect();
    let white = Color32::from_white_alpha(if lit { 150 } else { 90 });
    p.add(Shape::convex_polygon(pts, white, Stroke::NONE));
}

/// The box's own surface, which sets it apart from the page's other rows (the art's "lit glass"): a raised pane in a
/// thin amber frame, seated in a dark ring, with light falling in from the stamp's corner. On, the same parts brighten.
fn surface(p: &egui::Painter, r: Rect, on: bool) {
    let th = t();
    let amber = |a: f32| th.accent.gamma_multiply(a);
    let (dark, seat) = if th.dark { (0.36, 0.42) } else { (0.14, 0.10) };
    let shade = Color32::from_rgb(3, 8, 13);
    paint::glow(
        p,
        r.translate(vec2(0.0, px(8.0))),
        shade,
        20.0,
        Some(dark),
        Some(16.0),
    );
    if on {
        paint::glow(p, r, th.accent, 20.0, Some(0.16), Some(16.0));
    }
    frame(p, r, 16.0, 3.0, shade.gamma_multiply(seat), true);
    let (top, foot) = if th.dark {
        (mix(th.card, th.text_2, 0.07), mix(th.card, th.base_lo, 0.85))
    } else {
        (th.base_hi, th.card)
    };
    paint::rrect_shade(p, r, 16.0, top, foot);
    corner_light(
        p,
        r,
        px(16.0),
        vec2(px(360.0).min(r.width()), px(120.0)),
        amber(if on { 0.24 } else { 0.16 }),
    );
    frame(p, r, 16.0, 1.0, amber(if on { 0.72 } else { 0.42 }), false);
    // the top edge catches the light
    let one = px_line(1.0);
    let line = |y: f32| {
        Rect::from_min_size(
            pos2(r.min.x + px(14.0), r.min.y + y),
            vec2(r.width() - px(28.0), one),
        )
    };
    let hot = mix(th.accent, Color32::WHITE, 0.35);
    let cols = if on {
        [(0.0, hot), (0.4, amber(0.85)), (1.0, amber(0.5))]
    } else {
        [
            (0.0, hot.gamma_multiply(0.9)),
            (0.35, amber(0.55)),
            (1.0, amber(0.22)),
        ]
    };
    strip(p, line(0.0), &cols);
    strip(
        p,
        line(one),
        &[
            (0.0, Color32::from_white_alpha(23)),
            (1.0, Color32::from_white_alpha(23)),
        ],
    );
}

/// Draws the box in `r` (as tall as `height`). Returns what was picked: Turbo (true) or Standard.
pub fn draw(ui: &Ui, r: Rect, s: &Shown, compact: bool) -> Option<bool> {
    let th = t();
    let p = ui.painter().clone();
    let ctx = ui.ctx().clone();
    let l = layout(&ctx, r.width(), s, compact);
    let at = |x: f32, y: f32| r.min + vec2(x, y);
    let pad = px(18.0);
    surface(&p, r, s.on);
    // the name, and that it's an extra
    let cy = r.min.y + px(if compact { 21.0 } else { 24.0 });
    let stamp = fastout::stamp(&p, pos2(r.min.x + pad + fastout::stamp_w(&ctx), cy), s.on);
    text::caps(
        &p,
        TAG,
        pos2(stamp.max.x + px(10.0), cy),
        10.5,
        th.caption,
        Align2::LEFT_CENTER,
        None,
    );
    lamp(&p, pos2(r.max.x - px(27.0), cy), s.on);
    for (k, line) in l.heading.1.iter().enumerate() {
        let y = l.heading.0 + k as f32 * text::line_height(&ctx, heading_style());
        text::draw(&p, line, at(pad, y), Align2::LEFT_TOP, heading_style(), None);
    }
    // the columns' names, over what they name
    let inset = l.rows[0].min.x;
    let cap_x = l.track.map_or(px(38.0), |tr| tr.0);
    for (x, words) in [(cap_x, wait_words(s.typical)), (l.apps_x, APPS)] {
        text::draw(
            &p,
            words,
            at(inset + x, l.captions_y),
            Align2::LEFT_TOP,
            caps_style(),
            None,
        );
    }
    let bars = s.bars();
    let mut picked = None;
    for k in 0..2 {
        let turbo = k == 1;
        let row = l.rows[k].translate(r.min.to_vec2());
        let sel = turbo == s.on;
        let resp = interact(ui, row, ("turbo-box", k), egui::Sense::click());
        if resp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            picked = Some(turbo);
        }
        let mid = row.center().y;
        // the row: sunk, or lit when it's the one in use
        p.rect_filled(
            row,
            px(10.0),
            Color32::from_black_alpha(if th.dark { 72 } else { 14 }),
        );
        let mark = if turbo { th.accent } else { th.text_2 };
        if sel {
            let (fill, edge) = if turbo {
                (th.accent.gamma_multiply(0.13), th.accent.gamma_multiply(0.60))
            } else {
                (th.text_2.gamma_multiply(0.16), th.text_2.gamma_multiply(0.34))
            };
            p.rect_filled(row, px(10.0), fill);
            frame(&p, row, 10.0, 1.0, edge, false);
        } else if resp.hovered() {
            frame(&p, row, 10.0, 1.0, th.text_2.gamma_multiply(0.22), false);
        }
        let dot = pos2(row.min.x + px(20.0), mid);
        p.circle_stroke(
            dot,
            px(6.4),
            Stroke::new(px_line(1.5), if sel { mark } else { th.caption }),
        );
        if sel {
            p.circle_filled(dot, px(3.5), mark);
        }
        let ink = if sel { th.text } else { th.text_2 };
        let mut st = name_style();
        st.color = ink;
        text::draw(
            &p,
            NAMES[k],
            pos2(row.min.x + px(38.0), mid),
            Align2::LEFT_CENTER,
            st,
            None,
        );
        // the wait, as long as it is
        if let Some((x, w)) = l.track {
            let h = px(8.0);
            let bar = |w: f32| {
                Rect::from_min_size(pos2(row.min.x + x, snap(mid - h / 2.0)), vec2(snap(w), snap(h)))
            };
            paint::pill(&p, bar(w), mix(th.card, th.text_2, 0.16));
            let full = bar(w * if turbo { bars.1 } else { bars.0 });
            let col = match (turbo, sel) {
                (true, true) => th.accent,
                (true, false) => mix(th.card, th.accent, 0.62),
                (false, true) => th.text_2,
                (false, false) => mix(th.card, th.text_2, 0.55),
            };
            if turbo && sel {
                paint::glow(&p, full, th.accent, 8.0, Some(0.45), Some(4.0));
            }
            paint::pill(&p, full, col);
        }
        let (about, fig) = if turbo {
            figure(s.turbo, !s.measured, "shorter")
        } else {
            figure(s.standard, true, "longer")
        };
        if turbo && sel {
            st.color = th.accent_ink;
        }
        let fr = text::draw(
            &p,
            &fig,
            pos2(row.min.x + l.figure_x, mid),
            Align2::RIGHT_CENTER,
            st,
            None,
        );
        if !about.is_empty() {
            text::draw(
                &p,
                about,
                pos2(fr.min.x - px(4.0), mid),
                Align2::RIGHT_CENTER,
                Style::new(11.5, 600, th.caption),
                None,
            );
        }
        // what it does to everything else
        let mut ast = apps_style();
        ast.color = ink;
        let ax = row.min.x + l.apps_x;
        speaker(&p, pos2(ax, mid - px(7.0)), turbo, ink);
        text::draw(
            &p,
            KEEP[k],
            pos2(ax + px(22.0), mid),
            Align2::LEFT_CENTER,
            ast,
            None,
        );
    }
    for (bold, rest, y) in &l.foot {
        let mut x = pad;
        if !bold.is_empty() {
            let br = text::draw(&p, bold, at(x, *y), Align2::LEFT_TOP, foot_style(true), None);
            x = br.max.x - r.min.x + px(5.0);
        }
        text::draw(&p, rest, at(x, *y), Align2::LEFT_TOP, foot_style(false), None);
    }
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(ms: f64, shared: bool) -> Side {
        Side { ms, shared }
    }

    fn pc() -> Now {
        Now {
            windows: true,
            sides: vec![side(10.7, true), side(21.3, true)],
            ..Now::default()
        }
    }

    /// The box is only where it's of use: Windows, not on ASIO, and something to gain; once used it stays.
    #[test]
    fn it_is_there_only_where_the_computer_needs_it() {
        assert!(Shown::of(&pc()).is_some());
        assert!(
            Shown::of(&Now {
                windows: false,
                ..pc()
            })
            .is_none()
        );
        assert!(Shown::of(&Now { asio: true, ..pc() }).is_none());
        let quick = Now {
            sides: vec![side(5.0, false), side(7.0, true)],
            ..pc()
        };
        assert!(Shown::of(&quick).is_none());
        assert!(
            Shown::of(&Now {
                touched: true,
                ..quick
            })
            .is_some()
        );
    }

    /// The figures: this PC's (turbo's an estimate until it's on), a usual PC's while its sound isn't running, and none
    /// made up for what isn't known.
    #[test]
    fn its_figures_are_said_for_what_they_are() {
        let off = Shown::of(&pc()).unwrap();
        assert!(!off.typical && !off.measured && !off.on);
        assert_eq!(off.standard.map(f64::round), Some(32.0));
        assert_eq!(off.turbo.map(f64::round), Some(12.0));
        assert_eq!(
            figure(off.turbo, !off.measured, "shorter"),
            ("about", "12 ms".into())
        );
        let none = Shown::of(&Now {
            sides: vec![side(10.0, true)],
            ..pc()
        })
        .unwrap();
        assert!(none.typical && wait_words(none.typical).contains("TYPICAL"));
        let on = Now {
            on: true,
            before: Some(32.0),
            touched: true,
            sides: vec![side(4.0, true), side(5.2, false)],
            ..pc()
        };
        let s = Shown::of(&on).unwrap();
        assert_eq!((s.standard, s.measured), (Some(32.0), true));
        assert_eq!(figure(s.turbo, !s.measured, "shorter"), ("", "9 ms".into()));
        let unknown = Shown::of(&Now { before: None, ..on }).unwrap();
        assert_eq!(figure(unknown.standard, true, "longer"), ("", "longer".into()));
    }

    /// Both rows, their words and the foot stay inside the box at every width and text size the setup has, whole.
    #[test]
    fn everything_fits_in_the_box() {
        let ctx = egui::Context::default();
        text::install(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let ctx = ui.ctx().clone();
            for (on, refused) in [(false, false), (true, false), (false, true)] {
                let s = Shown {
                    on,
                    refused,
                    ..Shown::of(&pc()).unwrap()
                };
                for w in [430.0, 520.0, 628.0, 760.0] {
                    for compact in [false, true] {
                        let l = layout(&ctx, px(w), &s, compact);
                        let foot = l.foot.last().unwrap().2 + text::line_height(&ctx, foot_style(false));
                        assert!(foot <= l.h, "{w}");
                        assert!(l.captions_y < l.rows[0].min.y && l.rows[1].max.y < l.foot[0].2);
                        let words = KEEP
                            .iter()
                            .map(|k| text::width(&ctx, k, apps_style()))
                            .fold(0.0, f32::max);
                        assert!(l.apps_x + px(22.0) + words <= l.rows[0].width(), "{w}");
                        // (narrower than the setup ever is, the bars give way to the figures and words)
                        assert!(l.track.is_some() || w < 520.0, "{w}: no bars");
                        assert!(l.track.is_none_or(|(x, tw)| x + tw < l.figure_x));
                    }
                    assert!(layout(&ctx, px(w), &s, true).h < layout(&ctx, px(w), &s, false).h);
                }
            }
        });
        out.textures_delta.clear();
    }
}
