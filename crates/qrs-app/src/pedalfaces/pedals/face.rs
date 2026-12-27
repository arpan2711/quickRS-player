//! A face from its spec (PLAN.md P21.3): where every control sits on the real unit (in the mockups' units,
//! 2.2 px a millimetre), how its body and print are drawn. `layout`, `body` and `controls` here serve every pedal,
//! console, rack unit and graphic EQ; each model only says what's where and paints its own art.

use std::cell::RefCell;

use eframe::egui::{Align, Align2, Color32, Painter, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use qrs_audio::board::{Block, KnobDef, ModelDef, Unit};
use qrs_ui::raster::Image;
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;

use super::super::names::{self, Block as Keep, Grow, Name};
use super::super::{Detail, Hot, Layout, Lettering, abbrev};
use super::kit::{self, C, Cv, Fit, Ks, c32, c32a};

/// Where a control's label goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LabPos {
    Above,
    Below,
    Right,
    /// At a point (mockup units), centred.
    At(f32, f32),
    None,
}

/// A control's printed label.
#[derive(Clone, Copy, Debug)]
pub struct Lab {
    pub pos: LabPos,
    /// Mockup units.
    pub size: f32,
    pub col: C,
    pub style: Lettering,
    /// The text, when not the knob's own label.
    pub text: &'static str,
    /// The gap between the control and its label (mockup units).
    pub gap: f32,
}

impl Lab {
    pub fn new(pos: LabPos, size: f32, col: C) -> Lab {
        Lab {
            pos,
            size,
            col,
            style: Lettering::Condensed,
            text: "",
            gap: 4.0,
        }
    }

    pub fn none() -> Lab {
        Lab::new(LabPos::None, 0.0, 0)
    }

    pub fn text(mut self, s: &'static str) -> Lab {
        self.text = s;
        self
    }

    pub fn style(mut self, s: Lettering) -> Lab {
        self.style = s;
        self
    }

    pub fn gap(mut self, g: f32) -> Lab {
        self.gap = g;
        self
    }
}

/// A knob on the face: the model's knob `i`.
#[derive(Clone, Copy, Debug)]
pub struct Kn {
    pub i: usize,
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub s: Ks,
    pub lab: Lab,
    /// A printed scale round it: (ticks, colour); 0 = none.
    pub ticks: (u32, C),
}

pub fn kn(i: usize, x: f32, y: f32, r: f32, s: Ks, lab: Lab) -> Kn {
    Kn {
        i,
        x,
        y,
        r,
        s,
        lab,
        ticks: (0, 0),
    }
}

/// How a switch with a few positions looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChK {
    /// A bat-handle toggle leaning towards the chosen side; the options printed either side.
    Toggle,
    /// A knob whose positions spread left to right round its top.
    Rotary(Ks),
    /// The half-moon lever of an organ speaker's speed switch.
    HalfMoon,
    /// Drawn by the model's own art (a radio's tuning dial).
    Art,
}

/// A switch: the model's knob `i`, in a box (mockup units) split left to right among its options.
#[derive(Clone, Copy, Debug)]
pub struct Chs {
    pub i: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub k: ChK,
    pub lab: Lab,
    /// The options' print (short), when not the knob's own.
    pub opts: &'static [&'static str],
    pub ink: C,
}

/// A slider: the model's knob `i`, its slot from y0 (top) to y1.
#[derive(Clone, Copy, Debug)]
pub struct Fd {
    pub i: usize,
    pub x: f32,
    pub y0: f32,
    pub y1: f32,
    /// The cap's size (mockup units).
    pub cap: Vec2,
    /// A chrome ribbed cap (else a small black one with a white line).
    pub chrome: bool,
    pub lab: Lab,
}

/// The light that's lit when the block is on.
#[derive(Clone, Copy, Debug)]
pub struct Led {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub c: C,
    /// A faceted jewel lamp (else an LED).
    pub jewel: bool,
    /// A chrome bezel round an LED.
    pub bezel: bool,
    /// A slim lit slot, twelve times as wide as it is high (`r` its half height): the compacts'.
    pub slit: bool,
}

pub const RED: C = 0xff3b30;
/// A slit lamp's width in its `r`.
pub const SLIT: f32 = 20.0;

pub fn led(x: f32, y: f32, r: f32) -> Option<Led> {
    Some(Led {
        x,
        y,
        r,
        c: RED,
        jewel: false,
        bezel: true,
        slit: false,
    })
}

/// What turns the block on and off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sw {
    None,
    /// A chrome footswitch.
    Stomp(f32, f32, f32),
    /// An area drawn by the body (a hinged pedal plate, a bar switch).
    Area(f32, f32, f32, f32),
    /// A bat toggle, up when on (x, y, r).
    Toggle(f32, f32, f32),
    /// An on/off slide switch (x, y, w, h).
    Slide(f32, f32, f32, f32),
    /// A lit push key (x, y, w, h) with its print.
    Key(f32, f32, f32, f32, &'static str),
}

/// A model's colours and print, for its template's painters.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// The enclosure's colour.
    pub c: C,
    /// The print's colour.
    pub ink: C,
    /// The name as printed.
    pub name: &'static str,
    /// The name's colour.
    pub accent: C,
    /// The name's lettering.
    pub style: Lettering,
    pub finish: kit::Finish,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            c: 0x808080,
            ink: 0x111111,
            name: "",
            accent: 0xffffff,
            style: Lettering::Condensed,
            finish: kit::Finish::Gloss,
        }
    }
}

/// Everything about one model's face.
pub struct Spec {
    pub id: &'static str,
    pub look: Look,
    /// The enclosure's size (mockup units).
    pub w: f32,
    pub h: f32,
    /// What sticks out (jacks, fins, a cable): left, top, right, bottom.
    pub ext: [f32; 4],
    /// The corner radius of its shadow (mockup units).
    pub radius: f32,
    /// A console or rack: wider on the board.
    pub wide: bool,
    /// Labels that would be drawn smaller than the print's floor are left off, not blown up to it (the studio racks
    /// at the Rig tile's size, P57.30: their print merged into blobs there).
    pub drop_small: bool,
    pub knobs: Vec<Kn>,
    pub choices: Vec<Chs>,
    pub faders: Vec<Fd>,
    pub led: Option<Led>,
    pub switch: Sw,
    /// The static art: the enclosure and everything printed into it that isn't text.
    pub body: fn(&mut Cv, &Spec),
    /// The live art: the print, and anything that moves with a value or the on state.
    pub art: fn(&Pr),
}

impl Spec {
    pub fn new(id: &'static str, w: f32, h: f32, body: fn(&mut Cv, &Spec), art: fn(&Pr)) -> Spec {
        Spec {
            id,
            look: Look::default(),
            w,
            h,
            ext: [0.0; 4],
            radius: 8.0,
            wide: false,
            drop_small: false,
            knobs: Vec::new(),
            choices: Vec::new(),
            faders: Vec::new(),
            led: None,
            switch: Sw::None,
            body,
            art,
        }
    }

    pub fn fit(&self, r: Rect) -> Fit {
        Fit::new(r, self.w, self.h, self.ext)
    }
}

/// What the live art gets.
pub struct Pr<'a> {
    pub p: &'a Painter,
    pub f: Fit,
    pub b: &'a Block,
    pub detail: Detail,
    pub spec: &'a Spec,
    /// Where the art has printed (points): the controls' names keep clear of it.
    pub printed: RefCell<Vec<Rect>>,
    /// Its controls' names are printed: on a small picture all of them, or none (P63.6).
    names: bool,
}

/// How far below the smallest print a line of a small picture may be drawn and still be printed at that size.
const GROWN: f32 = 0.6;

impl Pr<'_> {
    /// The smallest print worth drawing (points): labels on the board are tiny, open, readable.
    pub fn min(&self) -> f32 {
        if self.detail == Detail::Board { 4.0 } else { 6.5 }
    }

    /// The size (points) print of `size` mockup units comes out at in `max_w`; None for print too small to read on an
    /// open unit, which is left out (P61 R3: subtitles and scales were smudges in a small window).
    fn print_size(&self, s: &str, size: f32, style: Lettering, max_w: f32) -> Option<f32> {
        let z = self.f.s(size);
        let ppp = self.p.pixels_per_point();
        // (a big name is measured by its lettering alone)
        // (a heavy face reads a little smaller)
        let k = if style == Lettering::Heavy { 1.25 } else { 1.0 };
        if self.detail == Detail::Board {
            // (small print is left off a small picture: grown to be read, it ran into the lines round it; P63.6)
            return (z >= self.min() * GROWN).then_some(z.max(self.min()));
        }
        if names::reads(z * 0.5, ppp) {
            return Some(z.max(self.min()));
        }
        let w = names::breadth(self.p.ctx(), s, style);
        let z = z.min(self.f.s(max_w) / w.max(0.1));
        names::reads(z * k, ppp).then_some(z)
    }

    /// Part of the body the controls' names keep clear of (mockup units).
    pub fn keep(&self, x: f32, y: f32, w: f32, h: f32) {
        self.printed.borrow_mut().push(self.f.rect(x, y, w, h));
    }

    /// Notes print the names keep clear of.
    fn note(&self, line: Rect) -> Rect {
        if line.is_positive() {
            let caps = Rect::from_center_size(line.center(), vec2(line.width(), line.height() * 0.6));
            self.printed.borrow_mut().push(caps);
        }
        line
    }

    /// Print at mockup coordinates.
    #[allow(clippy::too_many_arguments)]
    pub fn t(
        &self,
        s: &str,
        x: f32,
        y: f32,
        anchor: Align2,
        size: f32,
        c: C,
        style: Lettering,
        max_w: f32,
    ) -> Rect {
        let Some(z) = self.print_size(s, size, style, max_w) else {
            return Rect::NOTHING;
        };
        let f = &self.f;
        self.note(kit::print(
            self.p,
            f,
            s,
            x,
            y,
            anchor,
            z / f.k,
            c,
            style,
            max_w,
            0.0,
        ))
    }

    /// Print that says what a control does (a key's number): never left out, 8 px capitals where `max_w` lets it.
    #[allow(clippy::too_many_arguments)]
    pub fn key(&self, s: &str, x: f32, y: f32, size: f32, c: C, style: Lettering, max_w: f32) -> Rect {
        let least = if self.detail == Detail::Board {
            self.min()
        } else {
            8.0 / names::CAP / self.p.pixels_per_point()
        };
        let al = Align2::CENTER_CENTER;
        self.note(kit::print(
            self.p, &self.f, s, x, y, al, size, c, style, max_w, least,
        ))
    }

    /// Print keeping its case (scripts, lowercase logos).
    #[allow(clippy::too_many_arguments)]
    pub fn ta(
        &self,
        s: &str,
        x: f32,
        y: f32,
        anchor: Align2,
        size: f32,
        c: C,
        style: Lettering,
        max_w: f32,
    ) -> Rect {
        let Some(z) = self.print_size(s, size, style, max_w) else {
            return Rect::NOTHING;
        };
        let f = &self.f;
        self.note(kit::print_as(
            self.p,
            f,
            s,
            x,
            y,
            anchor,
            z / f.k,
            c,
            style,
            max_w,
            0.0,
        ))
    }

    /// Print rotated `deg` degrees about its centre.
    #[allow(clippy::too_many_arguments)]
    pub fn rot(&self, s: &str, x: f32, y: f32, size: f32, c: C, style: Lettering, deg: f32) {
        let Some(z) = self.print_size(s, size, style, f32::INFINITY) else {
            return;
        };
        kit::text_rot(self.p, s, self.f.p(x, y), z, c32(c), style, deg.to_radians());
    }

    /// Plain print in the app's own face (lowercase small print), size in mockup units.
    #[allow(clippy::too_many_arguments)]
    pub fn plain(&self, s: &str, x: f32, y: f32, anchor: Align2, size: f32, c: C, weight: u16) -> Rect {
        // (small print is left off, as `t`'s)
        let px = self.f.s(size) * self.p.pixels_per_point();
        if px < if self.detail == Detail::Board { 8.0 } else { 9.0 } {
            return Rect::NOTHING;
        }
        text::draw(
            self.p,
            s,
            self.f.p(x, y),
            anchor,
            Style::new(self.f.s(size).max(self.min()), weight, c32(c)),
            None,
        )
    }

    pub fn on(&self) -> bool {
        self.b.on
    }

    /// The turn (0..1) of the model's knob `i`.
    pub fn u(&self, i: usize) -> f32 {
        let def = self.b.def();
        def.knobs.get(i).map(|k| k.to_u(self.b.v[i])).unwrap_or(0.0)
    }
}

// -- layout -------------------------------------------------------------------------------------------------------------

pub fn layout(s: &Spec, r: Rect) -> Layout {
    let f = s.fit(r);
    let mut l = Layout {
        radius: f.s(s.radius),
        panel: f.rect(0.0, 0.0, s.w, s.h),
        ..Default::default()
    };
    for k in &s.knobs {
        l.knobs.push((k.i, f.p(k.x, k.y), f.s(k.r * 2.0)));
    }
    for c in &s.choices {
        l.choices.push((c.i, f.rect(c.x, c.y, c.w, c.h)));
    }
    for fd in &s.faders {
        l.faders.push((
            fd.i,
            Rect::from_min_max(f.p(fd.x - 3.0, fd.y0), f.p(fd.x + 3.0, fd.y1)),
        ));
    }
    if let Some(led) = s.led {
        l.led = f.p(led.x, led.y);
    }
    l.switch = match s.switch {
        Sw::None => Rect::NOTHING,
        Sw::Stomp(x, y, rr) => Rect::from_center_size(f.p(x, y), Vec2::splat(f.s(rr * 2.0))),
        Sw::Toggle(x, y, rr) => {
            Rect::from_center_size(f.p(x, y - rr * 0.6), vec2(f.s(rr * 2.4), f.s(rr * 3.6)))
        }
        Sw::Area(x, y, w, h) | Sw::Slide(x, y, w, h) | Sw::Key(x, y, w, h, _) => f.rect(x, y, w, h),
    };
    l.name = l.panel;
    l
}

/// The size on the board: the real unit's proportions at about 1.47 points a millimetre, no taller than 200
/// points, no wider than 260 (a console or rack 300).
pub fn board_size(s: &Spec) -> Vec2 {
    let w = (s.w + s.ext[0] + s.ext[2]) * 0.668;
    let h = (s.h + s.ext[1] + s.ext[3]) * 0.668;
    let max_w = if s.wide { 300.0 } else { 260.0 };
    let k = (200.0 / h).min(max_w / w).min(1.0);
    vec2(w * k, h * k)
}

// -- body ---------------------------------------------------------------------------------------------------------------

pub fn body(s: &Spec, r: Rect, ppp: f32) -> Image {
    body_as(s, r, ppp, true)
}

/// The body without its knobs (their caps and printed scales): a miniature's, where each knob is a dot (P37.12).
pub fn body_bare(s: &Spec, r: Rect, ppp: f32) -> Image {
    body_as(s, r, ppp, false)
}

fn body_as(s: &Spec, r: Rect, ppp: f32, knobs: bool) -> Image {
    let f = s.fit(r);
    let Some(mut cv) = Cv::new(r, &f, ppp) else {
        return Image::new(1, 1);
    };
    (s.body)(&mut cv, s);
    for k in s.knobs.iter().filter(|_| knobs) {
        if k.ticks.0 > 1 {
            let n = k.ticks.0;
            for j in 0..n {
                let a = -135.0 + 270.0 * j as f32 / (n - 1) as f32;
                let major = j == 0 || j == n - 1 || (n == 11 && j == 5);
                let (x0, y0) = kit::polar(k.x, k.y, k.r + 3.0, a);
                let (x1, y1) = kit::polar(k.x, k.y, k.r + if major { 7.5 } else { 5.5 }, a);
                cv.line(
                    x0,
                    y0,
                    x1,
                    y1,
                    &kit::col(k.ticks.1, 0.9),
                    if major { 1.2 } else { 0.8 },
                );
            }
        }
        kit::knob_body(&mut cv, k.s, k.x, k.y, k.r);
    }
    for c in &s.choices {
        match c.k {
            ChK::Rotary(_) if !knobs => {}
            ChK::Rotary(ks) => {
                let rr = c.w.min(c.h) * 0.36;
                let (cx, cy) = (c.x + c.w / 2.0, c.y + c.h * 0.58);
                kit::knob_body(&mut cv, ks, cx, cy, rr);
            }
            ChK::Toggle => {
                let (cx, cy) = (c.x + c.w / 2.0, c.y + c.h * 0.6);
                toggle_nut(&mut cv, cx, cy, c.h * 0.2);
            }
            ChK::HalfMoon => {
                half_moon(&mut cv, c);
            }
            ChK::Art => {}
        }
    }
    if let Some(led) = s.led {
        if led.slit {
            let (w, h) = (led.r * SLIT + 2.4, led.r * 2.0 + 2.4);
            cv.rect(
                led.x - w / 2.0,
                led.y - h / 2.0,
                w,
                h,
                h / 2.0,
                &kit::col(0x0b0b0d, 1.0),
            );
            cv.rect(
                led.x - w / 2.0 + 1.5,
                led.y + h / 2.0,
                w - 3.0,
                0.6,
                0.3,
                &kit::col(0xffffff, 0.35),
            );
        } else if led.jewel {
            kit::jewel_bezel(&mut cv, led.x, led.y, led.r);
        } else if led.bezel {
            kit::led_bezel(&mut cv, led.x, led.y, led.r);
        }
    }
    match s.switch {
        Sw::Stomp(x, y, rr) => kit::stomp(&mut cv, x, y, rr),
        Sw::Toggle(x, y, rr) => toggle_nut(&mut cv, x, y, rr),
        Sw::Slide(x, y, w, h) => {
            cv.rect(x, y + h * 0.2, w, h * 0.6, h * 0.3, &kit::col(0x0d0e10, 1.0));
        }
        _ => {}
    }
    cv.image()
}

/// The half-moon switch's middle (on its flat side) and radius.
fn moon(c: &Chs) -> (f32, f32, f32) {
    (c.x + c.w / 2.0, c.y + c.h * 0.8, c.h * 0.42)
}

/// An organ speaker's half-moon switch: a cream half disc on a brass plate, a curved slot for its stem (drawn live).
fn half_moon(cv: &mut Cv, c: &Chs) {
    let (cx, cy, r) = moon(c);
    let half = |r: f32, dy: f32| kit::poly(&kit::arc_pts(cx, cy + dy, r, 180.0, 360.0, 40));
    if let Some(p) = half(r + 4.5, 2.6) {
        cv.fill(&p, &kit::col(0, 0.5));
    }
    if let Some(p) = half(r + 3.2, 1.6) {
        cv.fill(
            &p,
            &kit::lin(
                cx - r,
                cy - r,
                cx + r,
                cy,
                &[(0.0, 0xf6dc9a, 1.0), (0.5, 0xb98a37, 1.0), (1.0, 0x7d5a1e, 1.0)],
            ),
        );
    }
    if let Some(p) = half(r, 0.0) {
        cv.fill(
            &p,
            &kit::rad(
                cx - r * 0.35,
                cy - r * 0.75,
                r * 1.5,
                r * 1.4,
                &[(0.0, 0xfffaf0, 1.0), (0.5, 0xeee2c4, 1.0), (1.0, 0xbfab7e, 1.0)],
            ),
        );
        cv.stroke(&p, &kit::col(0x6b5630, 0.9), 0.8);
    }
    for (dy, a, col, w) in [(0.9, 0.7, 0xffffff, 0.15), (0.0, 1.0, 0x1d120a, 0.15)] {
        let pts = kit::arc_pts(cx, cy + dy, r * 0.68, 212.0, 328.0, 30);
        if let Some(p) = qrs_ui::raster::polyline(&pts) {
            cv.stroke(&p, &kit::col(col, a), r * w);
        }
    }
}

/// A toggle's hex nut (the lever is drawn live).
pub fn toggle_nut(cv: &mut Cv, cx: f32, cy: f32, r: f32) {
    kit::kshadow(cv, cx, cy, r, 0.45);
    let hex: Vec<(f32, f32)> = (0..6)
        .map(|i| {
            let a = (60.0 * i as f32).to_radians();
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect();
    if let Some(p) = kit::poly(&hex) {
        cv.fill(&p, &kit::chrome(cx - r, cy - r, 2.0 * r, 2.0 * r));
        cv.stroke(&p, &kit::col(0x43484e, 1.0), 0.6);
    }
    cv.circle(cx, cy, r * 0.55, &kit::col(0x4d5258, 1.0));
    cv.circle(cx, cy, r * 0.4, &kit::col(0x1d1f22, 1.0));
}

/// A toggle's chrome lever, leaning by `lean` (-1 left .. 1 right; up is lean 0 with `up`).
pub fn lever(p: &Painter, f: &Fit, cx: f32, cy: f32, r: f32, deg: f32) {
    let (tx, ty) = kit::polar(cx, cy, r * 1.6, deg);
    let shadow = vec2(f.s(r * 0.25), f.s(r * 0.3));
    p.line_segment(
        [f.p(cx, cy) + shadow, f.p(tx, ty) + shadow],
        Stroke::new(f.s(r * 0.5).max(1.2), Color32::from_black_alpha(80)),
    );
    p.line_segment(
        [f.p(cx, cy), f.p(tx, ty)],
        Stroke::new(f.s(r * 0.48).max(1.4), Color32::from_rgb(70, 75, 82)),
    );
    p.line_segment(
        [f.p(cx, cy), f.p(tx, ty)],
        Stroke::new(f.s(r * 0.26).max(0.8), Color32::from_rgb(236, 238, 242)),
    );
    p.circle_filled(
        f.p(tx, ty),
        f.s(r * 0.34).max(1.2),
        Color32::from_rgb(214, 218, 223),
    );
    p.circle_filled(
        f.p(tx - r * 0.1, ty - r * 0.1),
        f.s(r * 0.16).max(0.6),
        Color32::WHITE,
    );
}

// -- controls -------------------------------------------------------------------------------------------------------------

fn label_text(lab: &Lab, kd: &KnobDef) -> String {
    if lab.text.is_empty() {
        kd.label.to_string()
    } else {
        lab.text.to_string()
    }
}

/// What's printed for knob `k`, if anything is.
#[cfg(test)]
pub fn printed(s: &Spec, b: &Block, k: usize) -> Option<String> {
    let n = s.knobs.iter().find(|n| n.i == k && n.lab.pos != LabPos::None)?;
    Some(label_text(&n.lab, &b.def().knobs[k]))
}

/// Where a label goes for a control at (x, y) of radius `r`.
fn label_at(lab: &Lab, x: f32, y: f32, r: f32) -> Option<(f32, f32, Align2)> {
    let g = lab.gap;
    Some(match lab.pos {
        LabPos::Above => (x, y - r - g, Align2::CENTER_BOTTOM),
        LabPos::Below => (x, y + r + g, Align2::CENTER_TOP),
        LabPos::Right => (x + r + g, y, Align2::LEFT_CENTER),
        LabPos::At(ax, ay) => (ax, ay, Align2::CENTER_CENTER),
        LabPos::None => return None,
    })
}

/// A value shown while it's turned: a dark bubble.
fn bubble(p: &Painter, at: Pos2, s: &str, detail: Detail) {
    let size = if detail == Detail::Board { 9.0 } else { 11.0 };
    let w = text::width(p.ctx(), s, Style::new(size, 800, Color32::WHITE));
    let r = Rect::from_center_size(at, vec2(w + 10.0, size + 7.0));
    p.rect_filled(
        r.translate(vec2(0.0, 1.0)),
        r.height() * 0.5,
        Color32::from_black_alpha(90),
    );
    p.rect_filled(
        r,
        r.height() * 0.5,
        Color32::from_rgba_unmultiplied(16, 17, 19, 235),
    );
    p.rect_stroke(
        r,
        r.height() * 0.5,
        Stroke::new(1.0, t().accent),
        eframe::egui::StrokeKind::Inside,
    );
    text::draw(
        p,
        s,
        r.center(),
        Align2::CENTER_CENTER,
        Style::new(size, 800, Color32::WHITE),
        None,
    );
}

/// How wide a knob's name may be on the board (mockup units): up to its neighbours in the row.
fn name_room(s: &Spec, k: &Kn) -> f32 {
    if k.lab.pos == LabPos::Right {
        return 80.0;
    }
    let gap = s
        .knobs
        .iter()
        .filter(|o| (o.y - k.y).abs() < k.r && (o.x - k.x).abs() > 0.5)
        .map(|o| (o.x - k.x).abs())
        .fold(f32::INFINITY, f32::min);
    (k.r * 2.0 + 30.0).min(gap - 3.0).max(10.0)
}

/// Every control's name has room to be read on this small picture. (With some of them left out it looked broken: P63.6.)
fn all_named(s: &Spec, p: &Painter, f: &Fit, def: &ModelDef, min: f32) -> bool {
    let reads = |lab: &Lab, i: usize, w: f32| {
        let Some(kd) = def.knobs.get(i).filter(|_| lab.pos != LabPos::None) else {
            return true;
        };
        if f.s(lab.size) < min * GROWN {
            return false;
        }
        let wide = names::breadth(p.ctx(), &label_text(lab, kd), lab.style).max(0.1);
        let z = f.s(lab.size).max(min).min(f.s(w).max(4.0) / wide);
        // (`lettering` comes down to it in steps)
        z * p.pixels_per_point() >= super::super::SMUDGE_PX + 0.5
    };
    s.knobs.iter().all(|k| reads(&k.lab, k.i, name_room(s, k)))
        && s.faders.iter().all(|d| reads(&d.lab, d.i, 40.0))
        && s.choices.iter().all(|c| reads(&c.lab, c.i, c.w + 20.0))
}

pub fn controls(s: &Spec, p: &Painter, r: Rect, b: &Block, detail: Detail, hot: Hot) {
    let f = s.fit(r);
    let def = b.def();
    let th = t();
    let mut pr = Pr {
        p,
        f,
        b,
        detail,
        spec: s,
        printed: RefCell::new(Vec::new()),
        names: true,
    };
    pr.names = all_named(s, p, &pr.f, def, pr.min());
    (s.art)(&pr);
    // (an open unit's names are sized by their room, `print_names`; on the board they're the picture's)
    let full = detail == Detail::Full;
    let min = pr.min();
    let mut bubbles: Vec<(Pos2, String)> = Vec::new();
    for k in &s.knobs {
        let Some(kd) = def.knobs.get(k.i) else { continue };
        let u = kd.to_u(b.v[k.i]);
        kit::pointer(p, &f, k.s, k.x, k.y, k.r, u);
        if let Some((lx, ly, anchor)) = label_at(&k.lab, k.x, k.y, k.r)
            && !full
            && pr.names
            && !(s.drop_small && f.s(k.lab.size) < min * 0.75)
        {
            let w = name_room(s, k);
            kit::print(
                p,
                &f,
                &label_text(&k.lab, kd),
                lx,
                ly,
                anchor,
                k.lab.size,
                k.lab.col,
                k.lab.style,
                w,
                min,
            );
        }
        if hot.hover == Some(k.i) && hot.active != Some(k.i) && k.s != Ks::Hidden {
            p.circle_stroke(
                f.p(k.x, k.y),
                f.s(k.r) + 2.5,
                Stroke::new(1.3, th.accent.gamma_multiply(0.8)),
            );
        }
        if hot.active == Some(k.i) || hot.hover == Some(k.i) {
            let at = f.p(k.x, k.y + k.r) + vec2(0.0, 12.0);
            bubbles.push((at, kd.text(b.v[k.i])));
        }
    }
    for c in &s.choices {
        let Some(kd) = def.knobs.get(c.i) else { continue };
        choice(&pr, c, kd, b.v[c.i], hot.hover == Some(c.i));
    }
    for fd in &s.faders {
        let Some(kd) = def.knobs.get(fd.i) else { continue };
        let u = kd.to_u(b.v[fd.i]);
        let y = fd.y1 - (fd.y1 - fd.y0) * u;
        fader_cap(p, &f, fd, y);
        if let Some((lx, ly, anchor)) = label_at(&fd.lab, fd.x, fd.y1, 0.0)
            && !full
            && pr.names
        {
            kit::print(
                p,
                &f,
                &label_text(&fd.lab, kd),
                lx,
                ly,
                anchor,
                fd.lab.size,
                fd.lab.col,
                fd.lab.style,
                40.0,
                min,
            );
        }
        let hov = hot.hover == Some(fd.i) || hot.active == Some(fd.i);
        if hov {
            let cap = Rect::from_center_size(f.p(fd.x, y), vec2(f.s(fd.cap.x), f.s(fd.cap.y)));
            p.rect_stroke(
                cap.expand(1.5),
                2.5,
                Stroke::new(1.3, th.accent),
                eframe::egui::StrokeKind::Outside,
            );
            bubbles.push((f.p(fd.x, fd.y0) - vec2(0.0, 12.0), kd.text(b.v[fd.i])));
        }
    }
    if full {
        print_names(&pr);
    }
    if let Some(led) = s.led {
        // (dark print: a light face)
        let light = kit::rgb(s.look.ink)[1] < 100;
        if led.slit {
            let q = f.rect(
                led.x - led.r * SLIT / 2.0,
                led.y - led.r,
                led.r * SLIT,
                led.r * 2.0,
            );
            let round = q.height() / 2.0;
            if b.on {
                for (grow, a) in [(4.0, 0.10), (2.4, 0.16), (1.1, 0.28)] {
                    let g = f.s(grow);
                    p.rect_filled(q.expand(g), round + g, kit::c32a(led.c, a));
                }
                p.rect_filled(q, round, kit::c32(led.c));
                p.rect_filled(
                    q.shrink2(vec2(q.width() * 0.12, q.height() * 0.28)),
                    round,
                    kit::c32a(kit::lt(led.c, 0.7), 0.95),
                );
            } else {
                p.rect_filled(q, round, kit::c32(kit::mix(led.c, 0, 0.7)));
            }
        } else if led.jewel {
            kit::jewel_lens(p, &f, led.x, led.y, led.r, led.c, b.on, light);
        } else {
            kit::led_lens(p, &f, led.x, led.y, led.r, led.c, b.on, light);
        }
    }
    match s.switch {
        Sw::Toggle(x, y, rr) => lever(p, &f, x, y, rr, if b.on { 0.0 } else { 180.0 }),
        Sw::Slide(x, y, w, h) => {
            let sw = h * 1.6;
            let sx = if b.on { x + w - sw } else { x };
            let rr = f.rect(sx, y - h * 0.1, sw, h * 1.2);
            kit::vgrad(
                p,
                rr,
                Color32::from_rgb(244, 246, 248),
                Color32::from_rgb(140, 146, 154),
            );
            for i in 0..4 {
                let xx = sx + sw * (0.22 + 0.19 * i as f32);
                p.line_segment(
                    [f.p(xx, y + h * 0.1), f.p(xx, y + h * 0.9)],
                    Stroke::new(f.s(0.8).max(0.5), Color32::from_rgb(75, 80, 86)),
                );
            }
        }
        Sw::Key(x, y, w, h, txt) => {
            // a dark key whose print lights when it's in (P57.30: the white key was the brightest thing on the rack,
            // the quiet-controls rule)
            let rr = f.rect(x, y, w, h);
            p.rect_filled(rr.translate(vec2(0.0, f.s(2.5))), 3.0, Color32::from_rgb(6, 6, 7));
            kit::vgrad(
                p,
                rr,
                Color32::from_rgb(64, 67, 72),
                Color32::from_rgb(30, 32, 35),
            );
            p.rect_stroke(
                rr,
                3.0,
                Stroke::new(1.0, Color32::from_white_alpha(28)),
                eframe::egui::StrokeKind::Inside,
            );
            pr.key(
                txt,
                x + w / 2.0,
                y + h / 2.0,
                h * 0.42,
                if b.on { 0x7df0a0 } else { 0x9a9890 },
                Lettering::Condensed,
                w,
            );
        }
        _ => {}
    }
    if hot.switch {
        let sw = r_of_switch(s, &f);
        match s.switch {
            Sw::Stomp(..) => {
                p.circle_stroke(sw.center(), sw.width() * 0.5 + 3.0, Stroke::new(1.5, th.accent));
            }
            Sw::None => {}
            _ => {
                p.rect_stroke(
                    sw.expand(2.0),
                    4.0,
                    Stroke::new(1.5, th.accent),
                    eframe::egui::StrokeKind::Outside,
                );
            }
        }
    }
    for (at, s) in bubbles {
        bubble(p, at, &s, detail);
    }
}

/// A control's name as it goes to `names::settle`: `own` and `want` mockup units and points, `centre` its control's y.
fn name_of(
    pr: &Pr,
    text: String,
    lab: &Lab,
    at: (f32, f32, Align2),
    centre: f32,
    want: f32,
    group: u32,
) -> Name {
    let f = &pr.f;
    let (x, y, al) = at;
    // (the capitals' box in a line: 0.3 of a size over the foot of the line, 0.2 under its top)
    let z = lab.size;
    let (grow, dy) = match al.y() {
        Align::Max => (Grow::Up, -0.3 * z),
        Align::Min => (Grow::Down, 0.2 * z),
        Align::Center if al.x() != Align::Center => (Grow::Both, 0.0),
        Align::Center if y < centre => (Grow::Up, 0.3 * z),
        Align::Center => (Grow::Down, -0.4 * z),
    };
    let own = f.s(z);
    Name {
        short: abbrev(&text).to_string(),
        text,
        at: f.p(x, y + dy),
        side: al.x(),
        grow,
        own,
        want,
        color: c32(lab.col),
        style: lab.style,
        group,
    }
}

/// The open unit's names (knobs, sliders, switches and their positions), each as large as the face has room for
/// (P61 R3, D1039).
fn print_names(pr: &Pr) {
    let (s, f, p) = (pr.spec, &pr.f, pr.p);
    let def = pr.b.def();
    let ppp = p.pixels_per_point();
    let inside = f.rect(0.0, 0.0, s.w, s.h).shrink(f.s(s.w.min(s.h) * 0.012));
    let size = vec2(f.s(s.w), f.s(s.h));
    let want = |own: f32| names::wanted(size, f.s(own), ppp);
    // (labels printed alike are one size)
    let mut kinds: Vec<(u32, Lettering, u32)> = Vec::new();
    let mut kind = |size: f32, st: Lettering, what: u32| -> u32 {
        let k = ((size * 10.0).round() as u32, st, what);
        let i = kinds.iter().position(|o| *o == k).unwrap_or(kinds.len());
        if i == kinds.len() {
            kinds.push(k);
        }
        i as u32
    };
    let mut keep: Vec<Keep> = pr.printed.borrow().iter().map(|r| Keep::Box(*r)).collect();
    let mut all: Vec<Name> = Vec::new();
    let mut bands = None;
    for k in &s.knobs {
        let Some(kd) = def.knobs.get(k.i) else { continue };
        if k.s != Ks::Hidden {
            let r = k.r + if k.ticks.0 > 1 { 6.0 } else { 1.0 };
            keep.push(Keep::Disc(f.p(k.x, k.y), f.s(r)));
        }
        if let Some(at) = label_at(&k.lab, k.x, k.y, k.r) {
            let g = kind(k.lab.size, k.lab.style, 0);
            all.push(name_of(
                pr,
                label_text(&k.lab, kd),
                &k.lab,
                at,
                k.y,
                want(k.lab.size),
                g,
            ));
        }
    }
    for fd in &s.faders {
        let Some(kd) = def.knobs.get(fd.i) else { continue };
        keep.push(Keep::Box(f.rect(fd.x - 3.0, fd.y0, 6.0, fd.y1 - fd.y0)));
        if let Some(at) = label_at(&fd.lab, fd.x, fd.y1, 0.0) {
            let g = kind(fd.lab.size, fd.lab.style, 1);
            bands = Some(g);
            all.push(name_of(
                pr,
                label_text(&fd.lab, kd),
                &fd.lab,
                at,
                fd.y1,
                want(fd.lab.size),
                g,
            ));
        }
    }
    if let Some(l) = s.led {
        if l.slit {
            let (w, h) = (l.r * SLIT + 3.0, l.r * 2.0 + 3.0);
            keep.push(Keep::Box(f.rect(l.x - w / 2.0, l.y - h / 2.0, w, h)));
        } else {
            keep.push(Keep::Lamp(f.p(l.x, l.y), f.s(l.r * 1.4 + 1.0)));
        }
    }
    if let Sw::Stomp(x, y, r) = s.switch {
        keep.push(Keep::Disc(f.p(x, y), f.s(r)));
    }
    for c in &s.choices {
        let Some(kd) = def.knobs.get(c.i) else { continue };
        let mid = (c.x + c.w / 2.0, c.y + c.h * 0.6);
        match c.k {
            ChK::Toggle => keep.push(Keep::Disc(f.p(mid.0, mid.1), f.s(c.h * 0.3))),
            ChK::Rotary(_) => keep.push(Keep::Disc(
                f.p(mid.0, c.y + c.h * 0.58),
                f.s(c.w.min(c.h) * 0.36 + 3.0),
            )),
            ChK::HalfMoon => {
                let (x, y, r) = moon(c);
                keep.push(Keep::Box(f.rect(
                    x - r - 4.5,
                    y - r - 4.5,
                    r * 2.0 + 9.0,
                    r + 7.0,
                )));
            }
            ChK::Art => {}
        }
        if let Some(at) = label_at(&c.lab, mid.0, c.y + c.h / 2.0, c.h / 2.0) {
            let g = kind(c.lab.size, c.lab.style, 0);
            all.push(name_of(
                pr,
                label_text(&c.lab, kd),
                &c.lab,
                at,
                mid.1,
                want(c.lab.size),
                g,
            ));
        }
    }
    let gap = f.s(1.5).max(1.5 / ppp);
    let mut set = names::settle(p.ctx(), all, &keep, inside, gap);
    // a graphic EQ's frequencies: every other one where all of them would be too small to read
    let of_bands = |n: &names::Set| Some(n.name.group) == bands;
    if s.faders.len() > 6 && set.iter().any(|n| of_bands(n) && !names::reads(n.size, ppp)) {
        let mut j = 0;
        let some: Vec<Name> = set
            .iter()
            .filter(|n| {
                let odd = of_bands(n) && {
                    j += 1;
                    j % 2 == 0
                };
                !odd
            })
            .map(|n| n.name.clone())
            .collect();
        set = names::settle(p.ctx(), some, &keep, inside, gap);
    }
    // the switches' positions, round what's there: all of them where they read, else the one it's in
    let named: Vec<Keep> = keep
        .iter()
        .copied()
        .chain(set.iter().map(|n| Keep::Box(n.rect)))
        .collect();
    let all_opts: Vec<Name> = s
        .choices
        .iter()
        .flat_map(|c| positions(pr, c, false, &want))
        .collect();
    let mut opts = names::settle(p.ctx(), all_opts, &named, inside, gap);
    if opts.iter().any(|n| n.size * names::CAP * ppp < 7.0) {
        let one: Vec<Name> = s
            .choices
            .iter()
            .flat_map(|c| positions(pr, c, true, &want))
            .collect();
        opts = names::settle(p.ctx(), one, &named, inside, gap);
    }
    for n in set.iter().chain(&opts) {
        // (a rack in a small tile has no room for any name)
        if !(s.drop_small && n.size * ppp < 5.0) {
            names::print(p, n);
        }
    }
}

/// The options of a switch as printed, short where the face says so.
fn option_text(c: &Chs, names: &[&str], k: usize) -> String {
    c.opts
        .get(k)
        .map(|s| s.to_string())
        .unwrap_or_else(|| names[k].to_uppercase())
}

/// The names of a switch's positions round it (`one`: only the one it's in, under or over it).
fn positions(pr: &Pr, c: &Chs, one: bool, want: &impl Fn(f32) -> f32) -> Vec<Name> {
    let Unit::Choice(names) = pr.b.def().knobs[c.i].unit else {
        return Vec::new();
    };
    let n = names.len().max(1);
    let sel = (pr.b.v[c.i].round().max(0.0) as usize).min(n - 1);
    let size = (c.lab.size * 0.85).max(4.0);
    let mut out = Vec::new();
    for k in (0..n).filter(|&k| !one || k == sel) {
        let (x, y, side, grow, dim) = match c.k {
            ChK::Toggle => {
                let y = c.y + c.h * 0.95 - size * 0.4;
                let (x, side) = if one || (k > 0 && k < n - 1) || n == 1 {
                    (c.x + c.w / 2.0, Align::Center)
                } else if k == 0 {
                    (c.x, Align::Min)
                } else {
                    (c.x + c.w, Align::Max)
                };
                (x, y, side, Grow::Down, 0.5)
            }
            ChK::Rotary(_) => {
                let rr = c.w.min(c.h) * 0.36;
                let a = if one || n <= 1 {
                    0.0
                } else {
                    -50.0 + 100.0 * k as f32 / (n - 1) as f32
                };
                let (x, y) = kit::polar(c.x + c.w / 2.0, c.y + c.h * 0.58, rr + 6.5, a);
                let (side, grow) = if a < -20.0 {
                    (Align::Max, Grow::Both)
                } else if a > 20.0 {
                    (Align::Min, Grow::Both)
                } else {
                    (Align::Center, Grow::Up)
                };
                (x, y, side, grow, 0.45)
            }
            ChK::HalfMoon => {
                let (x, side) = if k == 0 {
                    (c.x, Align::Min)
                } else {
                    (c.x + c.w, Align::Max)
                };
                (x, c.y + c.h * 0.6 + size * 0.35, side, Grow::Both, 0.35)
            }
            ChK::Art => return Vec::new(),
        };
        let col = if k == sel {
            c.ink
        } else {
            kit::mix(c.ink, if c.k == ChK::HalfMoon { 0 } else { 0x808080 }, dim)
        };
        let text = option_text(c, names, k);
        out.push(Name {
            short: String::new(),
            text,
            at: pr.f.p(x, y),
            side,
            grow,
            own: pr.f.s(size),
            want: want(size) * 0.86,
            color: c32(col),
            style: c.lab.style,
            group: 0,
        });
    }
    out
}

fn r_of_switch(s: &Spec, f: &Fit) -> Rect {
    match s.switch {
        Sw::None => Rect::NOTHING,
        Sw::Stomp(x, y, rr) => Rect::from_center_size(f.p(x, y), Vec2::splat(f.s(rr * 2.0))),
        Sw::Toggle(x, y, rr) => {
            Rect::from_center_size(f.p(x, y - rr * 0.6), vec2(f.s(rr * 2.4), f.s(rr * 3.6)))
        }
        Sw::Area(x, y, w, h) | Sw::Slide(x, y, w, h) | Sw::Key(x, y, w, h, _) => f.rect(x, y, w, h),
    }
}

/// A slider's cap at `y`.
fn fader_cap(p: &Painter, f: &Fit, fd: &Fd, y: f32) {
    let cap = Rect::from_center_size(f.p(fd.x, y), vec2(f.s(fd.cap.x), f.s(fd.cap.y)));
    p.rect_filled(
        cap.translate(vec2(0.0, f.s(2.0))),
        2.0,
        Color32::from_black_alpha(130),
    );
    if fd.chrome {
        kit::vgrad(p, cap, Color32::WHITE, Color32::from_rgb(141, 147, 153));
        let n = 5;
        for i in 0..n {
            let yy = cap.min.y + cap.height() * (i as f32 + 0.5) / n as f32;
            p.line_segment(
                [pos2(cap.min.x + 1.0, yy), pos2(cap.max.x - 1.0, yy)],
                Stroke::new(0.7, Color32::from_rgb(154, 160, 166)),
            );
        }
    } else {
        kit::vgrad(
            p,
            cap,
            Color32::from_rgb(58, 58, 58),
            Color32::from_rgb(14, 14, 14),
        );
        p.line_segment(
            [
                pos2(cap.min.x + 1.0, cap.center().y),
                pos2(cap.max.x - 1.0, cap.center().y),
            ],
            Stroke::new(f.s(1.5).clamp(0.8, 1.6), Color32::from_rgb(233, 233, 233)),
        );
    }
}

/// A switch with a few positions.
fn choice(pr: &Pr, c: &Chs, kd: &KnobDef, v: f32, hot: bool) {
    let Unit::Choice(names) = kd.unit else { return };
    let (p, f) = (pr.p, &pr.f);
    let n = names.len().max(1);
    let sel = (v.round().max(0.0) as usize).min(n - 1);
    let opt = |k: usize| option_text(c, names, k);
    // (an open unit's print is `print_names`')
    let board = pr.detail == Detail::Board;
    let osize = (c.lab.size * 0.85).max(4.0);
    match c.k {
        ChK::Toggle => {
            let (cx, cy) = (c.x + c.w / 2.0, c.y + c.h * 0.6);
            let rr = c.h * 0.2;
            let deg = if n <= 1 {
                0.0
            } else {
                -40.0 + 80.0 * sel as f32 / (n - 1) as f32
            };
            lever(p, f, cx, cy, rr, deg);
            for k in (0..n).filter(|_| board) {
                let x = if n == 1 {
                    cx
                } else {
                    c.x + c.w * (k as f32 / (n - 1) as f32)
                };
                let anchor = if k == 0 {
                    Align2::LEFT_CENTER
                } else if k == n - 1 {
                    Align2::RIGHT_CENTER
                } else {
                    Align2::CENTER_CENTER
                };
                let col = if k == sel {
                    c.ink
                } else {
                    kit::mix(c.ink, 0x808080, 0.5)
                };
                pr.t(
                    &opt(k),
                    x,
                    c.y + c.h * 0.95,
                    anchor,
                    osize,
                    col,
                    c.lab.style,
                    c.w * 0.45,
                );
            }
        }
        ChK::Rotary(ks) => {
            let rr = c.w.min(c.h) * 0.36;
            let (cx, cy) = (c.x + c.w / 2.0, c.y + c.h * 0.58);
            let spread = if n <= 1 { 0.0 } else { 100.0 };
            let at = |k: usize| -spread / 2.0 + spread * k as f32 / (n - 1).max(1) as f32;
            for k in 0..n {
                let a = at(k);
                let (x0, y0) = kit::polar(cx, cy, rr + 2.0, a);
                let (x1, y1) = kit::polar(cx, cy, rr + 5.0, a);
                p.line_segment(
                    [f.p(x0, y0), f.p(x1, y1)],
                    Stroke::new(f.s(1.2).max(0.7), c32(c.ink)),
                );
                if !board {
                    continue;
                }
                let (lx, ly) = kit::polar(cx, cy, rr + 10.0, a);
                let col = if k == sel {
                    c.ink
                } else {
                    kit::mix(c.ink, 0x808080, 0.45)
                };
                pr.t(
                    &opt(k),
                    lx,
                    ly,
                    Align2::CENTER_CENTER,
                    osize,
                    col,
                    c.lab.style,
                    40.0,
                );
            }
            let u = (at(sel) + 135.0) / 270.0;
            kit::pointer(p, f, ks, cx, cy, rr, u);
        }
        ChK::HalfMoon => {
            // the stem out of the slot, leaning to the chosen speed, a black ball on its end
            let (cx, cy, rr) = moon(c);
            let deg = if sel == 0 { -40.0 } else { 40.0 };
            let (a, b) = (
                kit::polar(cx, cy, rr * 0.7, deg),
                kit::polar(cx, cy, rr * 1.38, deg),
            );
            let (a, b) = (f.p(a.0, a.1), f.p(b.0, b.1));
            let sh = vec2(f.s(1.6), f.s(2.6));
            let ball = f.s(rr * 0.2);
            p.line_segment(
                [a + sh, b + sh],
                Stroke::new(f.s(rr * 0.15), Color32::from_black_alpha(80)),
            );
            p.circle_filled(b + sh, ball, Color32::from_black_alpha(90));
            for (w, col) in [
                (0.17, Color32::from_rgb(78, 82, 88)),
                (0.08, Color32::from_rgb(238, 240, 243)),
            ] {
                p.line_segment([a, b], Stroke::new(f.s(rr * w).max(0.8), col));
            }
            p.circle_filled(b, ball, Color32::from_rgb(20, 18, 17));
            p.circle_stroke(
                b,
                ball,
                Stroke::new(f.s(0.6).max(0.4), Color32::from_rgb(92, 80, 66)),
            );
            p.circle_filled(
                b - vec2(ball, ball) * 0.32,
                ball * 0.32,
                Color32::from_white_alpha(170),
            );
            for k in (0..n).filter(|_| board) {
                let x = c.x + c.w * if k == 0 { 0.11 } else { 0.89 };
                let col = if k == sel {
                    c.ink
                } else {
                    kit::mix(c.ink, 0x000000, 0.35)
                };
                pr.t(
                    &opt(k),
                    x,
                    c.y + c.h * 0.6,
                    Align2::CENTER_CENTER,
                    osize,
                    col,
                    c.lab.style,
                    c.w * 0.5,
                );
            }
        }
        ChK::Art => {}
    }
    if let Some((lx, ly, anchor)) = label_at(&c.lab, c.x + c.w / 2.0, c.y + c.h / 2.0, c.h / 2.0)
        && board
        && pr.names
    {
        pr.t(
            &label_text(&c.lab, kd),
            lx,
            ly,
            anchor,
            c.lab.size,
            c.lab.col,
            c.lab.style,
            c.w + 20.0,
        );
    }
    if hot {
        p.rect_stroke(
            f.rect(c.x, c.y, c.w, c.h).expand(1.5),
            3.0,
            Stroke::new(1.2, t().accent),
            eframe::egui::StrokeKind::Outside,
        );
    }
    let _ = c32a;
}
