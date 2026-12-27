//! The room's controls (P63.3): each a paint that takes where it goes and what state it's in, and nothing else: no
//! pointer, no words of its own, no theme. The page works out the state (`St::of` a response) and what a press does.
//! Every colour and size is `look`'s. At most one amber key is on the page (`Key::Amber`).

use eframe::egui::{
    Align2, Color32, Context, CornerRadius, Mesh, Painter, Pos2, Rect, Response, Shape, Stroke, StrokeKind,
    TextureId, pos2, vec2,
};
use qrs_ui::icons::{self, Icon};
use qrs_ui::paint::{self, Store};
use qrs_ui::raster::Image;
use qrs_ui::text;

use super::look::{self, Type, px, white};

/// The state a control is drawn in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct St {
    pub hover: bool,
    pub down: bool,
    /// Chosen, or switched on.
    pub on: bool,
    /// Can't be used now.
    pub off: bool,
    /// The keyboard is on it.
    pub focus: bool,
}

impl St {
    pub fn of(r: &Response) -> St {
        St {
            hover: r.hovered(),
            down: r.is_pointer_button_down_on(),
            on: false,
            off: !r.enabled(),
            focus: r.has_focus(),
        }
    }

    pub fn on(self, on: bool) -> St {
        St { on, ..self }
    }
}

// -- pictures -----------------------------------------------------------------------------------------------------------

/// The controls' own pictures (`assets/room`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Art {
    Knob,
    KnobScale,
    Jack,
    Window,
    Fader,
    Panel,
}

impl Art {
    #[cfg(test)]
    const ALL: [Art; 6] = [
        Art::Knob,
        Art::KnobScale,
        Art::Jack,
        Art::Window,
        Art::Fader,
        Art::Panel,
    ];

    fn bytes(self) -> &'static [u8] {
        match self {
            Art::Knob => include_bytes!("../../../../assets/room/knob.webp"),
            Art::KnobScale => include_bytes!("../../../../assets/room/knob-scale.webp"),
            Art::Jack => include_bytes!("../../../../assets/room/jack.webp"),
            Art::Window => include_bytes!("../../../../assets/room/window.webp"),
            Art::Fader => include_bytes!("../../../../assets/room/fader.webp"),
            Art::Panel => include_bytes!("../../../../assets/room/panel.webp"),
        }
    }

    /// The picture at `w` x `h` physical pixels (its own size with none), made once.
    fn tex(self, ctx: &Context, size: Option<[u32; 2]>) -> (TextureId, [usize; 2]) {
        paint::texture(ctx, Store::Body, paint::key_of(("room-art", self, size)), || {
            self.at(size)
        })
    }

    fn at(self, size: Option<[u32; 2]>) -> Image {
        let Ok(im) = image::load_from_memory(self.bytes()) else {
            return Image::new(1, 1);
        };
        let im = im.to_rgba8();
        let im = match size {
            Some([w, h]) if (w, h) != im.dimensions() => {
                // (in premultiplied colours: no dark or light rim where it's cut out)
                let mut pre = image::Rgba32FImage::new(im.width(), im.height());
                for (o, i) in pre.pixels_mut().zip(im.pixels()) {
                    let a = i.0[3] as f32 / 255.0;
                    let c = |v: u8| v as f32 / 255.0 * a;
                    o.0 = [c(i.0[0]), c(i.0[1]), c(i.0[2]), a];
                }
                let r =
                    image::imageops::resize(&pre, w.max(1), h.max(1), image::imageops::FilterType::Lanczos3);
                let mut out = image::RgbaImage::new(r.width(), r.height());
                for (o, i) in out.pixels_mut().zip(r.pixels()) {
                    let a = i.0[3].clamp(0.0, 1.0);
                    let c = |v: f32| {
                        if a > 0.0 {
                            (v / a * 255.0).round().clamp(0.0, 255.0) as u8
                        } else {
                            0
                        }
                    };
                    o.0 = [c(i.0[0]), c(i.0[1]), c(i.0[2]), (a * 255.0).round() as u8];
                }
                out
            }
            _ => im,
        };
        Image {
            w: im.width() as usize,
            h: im.height() as usize,
            rgba: im.into_raw(),
        }
    }
}

fn unit() -> Rect {
    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0))
}

/// `r` on whole physical pixels.
fn snap(p: &Painter, r: Rect) -> Rect {
    let s = p.pixels_per_point();
    let f = |v: f32| (v * s).round() / s;
    Rect::from_min_max(pos2(f(r.min.x), f(r.min.y)), pos2(f(r.max.x), f(r.max.y)))
}

/// A picture made for exactly this rect.
fn art(p: &Painter, a: Art, r: Rect, tint: Color32) {
    let r = snap(p, r);
    let s = p.pixels_per_point();
    let size = [(r.width() * s).round() as u32, (r.height() * s).round() as u32];
    let (tex, _) = a.tex(p.ctx(), Some(size));
    p.image(tex, r, unit(), tint);
}

/// A nine-slice frame: `cut` of its picture's pixels to a corner, drawn `edge` wide.
fn frame9(p: &Painter, a: Art, r: Rect, cut: f32, edge: f32) {
    let (tex, size) = a.tex(p.ctx(), None);
    let r = snap(p, r);
    let edge = edge.min(0.5 * r.height()).min(0.5 * r.width());
    let xs = [r.min.x, r.min.x + edge, r.max.x - edge, r.max.x];
    let ys = [r.min.y, r.min.y + edge, r.max.y - edge, r.max.y];
    let u = |n: usize| {
        let k = cut / size[n] as f32;
        [0.0, k, 1.0 - k, 1.0]
    };
    let (us, vs) = (u(0), u(1));
    let mut m = Mesh::with_texture(tex);
    for j in 0..3 {
        for i in 0..3 {
            m.add_rect_with_uv(
                Rect::from_min_max(pos2(xs[i], ys[j]), pos2(xs[i + 1], ys[j + 1])),
                Rect::from_min_max(pos2(us[i], vs[j]), pos2(us[i + 1], vs[j + 1])),
                Color32::WHITE,
            );
        }
    }
    p.add(Shape::mesh(m));
}

// -- plain shapes ------------------------------------------------------------------------------------------------------

/// One physical pixel.
fn hair(p: &Painter) -> f32 {
    1.0 / p.pixels_per_point()
}

/// The width of a control's hairline: a pixel, two on a large window.
fn line_w() -> f32 {
    px(1.0)
}

fn rad(n: f32) -> CornerRadius {
    CornerRadius::same(px(n).round().clamp(0.0, 200.0) as u8)
}

fn fill(p: &Painter, r: Rect, n: f32, c: Color32) {
    p.rect_filled(snap(p, r), rad(n), c);
}

fn outline(p: &Painter, r: Rect, n: f32, w: f32, c: Color32) {
    p.rect_stroke(snap(p, r), rad(n), Stroke::new(w, c), StrokeKind::Inside);
}

/// A level hairline across `r`'s top, `inset` in from its sides.
fn top_light(p: &Painter, r: Rect, inset: f32, c: Color32) {
    let r = snap(p, r);
    let h = hair(p);
    p.rect_filled(
        Rect::from_min_max(
            pos2(r.min.x + inset, r.min.y + h),
            pos2(r.max.x - inset, r.min.y + 2.0 * h),
        ),
        0.0,
        c,
    );
}

/// The ring round what the keyboard is on.
pub fn focus(p: &Painter, r: Rect) {
    outline(p, r.expand(px(3.0)), look::RADIUS_KEY + 3.0, px(1.5), look::FOCUS);
}

/// A dividing line, upright or level by its shape.
pub fn rule(p: &Painter, a: Pos2, b: Pos2) {
    let h = hair(p);
    let r = snap(p, Rect::from_two_pos(a, b));
    let r = if r.width() < r.height() {
        Rect::from_min_size(r.min, vec2(h, r.height()))
    } else {
        Rect::from_min_size(r.min, vec2(r.width(), h))
    };
    p.rect_filled(r, 0.0, look::LINE);
}

// -- panels ------------------------------------------------------------------------------------------------------------

/// A panel of the page: `rig list`, `tools`, a menu.
pub fn panel(p: &Painter, r: Rect) {
    fill(p, r, look::RADIUS, look::PANEL);
    tooth(p, r.shrink(px(2.0)));
    outline(p, r, look::RADIUS, hair(p), look::LINE);
    top_light(p, r, px(look::RADIUS), white(0x0d));
}

/// The strip under the stage that the easy knobs stand on. Its lower corners are the panel's round it.
pub fn deck(p: &Painter, r: Rect) {
    let n = px(look::RADIUS).round() as u8;
    let round = CornerRadius {
        nw: 0,
        ne: 0,
        sw: n,
        se: n,
    };
    p.rect_filled(snap(p, r), round, look::DECK);
    tooth(p, r.shrink(px(2.0)));
    top_light(p, r, 0.0, white(0x12));
    let top = snap(p, r);
    p.rect_filled(
        Rect::from_min_size(top.min, vec2(top.width(), hair(p))),
        0.0,
        Color32::BLACK,
    );
}

/// The panels' fine tooth, a texel to a pixel.
fn tooth(p: &Painter, r: Rect) {
    let (tex, size) = Art::Panel.tex(p.ctx(), None);
    let s = p.pixels_per_point();
    let (tw, th) = (size[0] as f32 / s, size[1] as f32 / s);
    let r = snap(p, r);
    let mut m = Mesh::with_texture(tex);
    // (tiles, as the shared textures don't repeat)
    let mut y = r.min.y;
    while y < r.max.y {
        let h = th.min(r.max.y - y);
        let mut x = r.min.x;
        while x < r.max.x {
            let w = tw.min(r.max.x - x);
            m.add_rect_with_uv(
                Rect::from_min_size(pos2(x, y), vec2(w, h)),
                Rect::from_min_max(Pos2::ZERO, pos2(w / tw, h / th)),
                Color32::WHITE,
            );
            x += tw;
        }
        y += th;
    }
    p.add(Shape::mesh(m));
}

/// A sunken field: a search box, a tab strip's bed, a gear card.
pub fn well(p: &Painter, r: Rect) {
    fill(p, r, look::RADIUS_KEY, look::WELL);
    outline(p, r, look::RADIUS_KEY, hair(p), white(0x14));
}

/// What's scrolled in `r` goes on past its top or its foot: that edge is soft, into the colour `c` it lies on (P63.6).
pub fn soft_edges(p: &Painter, r: Rect, up: bool, down: bool, c: Color32) {
    let edge = |a: f32, b: f32| {
        let mut m = Mesh::default();
        for (y, c) in [(a, c), (b, Color32::TRANSPARENT)] {
            m.colored_vertex(pos2(r.min.x, y), c);
            m.colored_vertex(pos2(r.max.x, y), c);
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(1, 2, 3);
        p.add(Shape::mesh(m));
    };
    if up {
        edge(r.min.y, r.min.y + px(18.0));
    }
    if down {
        edge(r.max.y, r.max.y - px(26.0));
    }
}

/// A list row under the pointer, or the chosen one.
pub fn row(p: &Painter, r: Rect, st: St) {
    if st.on {
        fill(p, r, look::RADIUS_KEY, white(0x0d));
        outline(p, r, look::RADIUS_KEY, line_w(), look::LINE_3);
    } else if st.hover {
        fill(p, r, look::RADIUS_KEY, white(0x0a));
    }
    if st.focus {
        focus(p, r.shrink(px(3.0)));
    }
}

/// The thin frame round a piece of gear: under the pointer, or chosen.
pub fn around(p: &Painter, r: Rect, st: St) {
    if st.on {
        fill(p, r, 3.0, white(0x0a));
        outline(p, r, 3.0, line_w(), look::LINE_3);
    } else if st.hover {
        outline(p, r, 3.0, line_w(), white(0x40));
    }
    if st.focus {
        focus(p, r.shrink(px(2.0)));
    }
}

// -- keys --------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Filled: Record, On, the page's plain keys.
    Main,
    /// Outlined: what is used less.
    Quiet,
    /// The one key that commits. One on a page.
    Amber,
}

/// What stands before a key's words.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    None,
    Icon(Icon),
    /// A round lamp: red to record, green for on.
    Lamp(Color32),
}

const KEY_PAD: f32 = 13.0;

/// How wide a key with these words is.
pub fn key_w(ctx: &Context, words: &str, mark: Mark) -> f32 {
    let w = if words.is_empty() {
        0.0
    } else {
        text::width(ctx, words, Type::Key.style(look::TEXT))
    };
    let m = if mark == Mark::None {
        0.0
    } else {
        px(16.0) + if words.is_empty() { 0.0 } else { px(5.0) }
    };
    (w + m + 2.0 * px(KEY_PAD)).ceil()
}

/// How tall a key is (it grows with the text size asked for).
pub fn key_h() -> f32 {
    px(33.0 * look::text_room().max(1.0))
}

pub fn key(p: &Painter, r: Rect, words: &str, mark: Mark, look_: Key, st: St) {
    let r = snap(p, r);
    let ink = match (look_, st) {
        (_, St { off: true, .. }) => look::FAINT,
        (Key::Amber, _) => look::AMBER_INK,
        (
            Key::Quiet,
            St {
                hover: false,
                on: false,
                ..
            },
        ) => look::TEXT_2,
        _ => look::TEXT,
    };
    let n = look::RADIUS_KEY;
    if st.off {
        outline(p, r, n, hair(p), white(0x14));
    } else {
        match look_ {
            Key::Main => {
                let c = if st.down {
                    look::KEY_DOWN
                } else if st.hover || st.on {
                    look::KEY_HOT
                } else {
                    look::KEY
                };
                fill(
                    p,
                    r.translate(vec2(0.0, hair(p))),
                    n,
                    Color32::from_black_alpha(160),
                );
                fill(p, r, n, c);
                let edge = if st.on {
                    look::LINE_3
                } else if st.hover {
                    white(0x47)
                } else {
                    white(0x1c)
                };
                outline(p, r, n, hair(p), edge);
                if !st.down {
                    top_light(p, r, px(n), white(0x1a));
                }
            }
            Key::Quiet => {
                let (c, e) = if st.down {
                    (white(0x04), white(0x40))
                } else if st.hover {
                    (white(0x12), white(0x59))
                } else {
                    (white(0x08), white(0x26))
                };
                fill(p, r, n, c);
                outline(p, r, n, hair(p), if st.on { look::LINE_3 } else { e });
            }
            Key::Amber => {
                let (a, b) = if st.down {
                    (look::AMBER_FOOT, look::AMBER_FOOT)
                } else if st.hover {
                    (Color32::from_rgb(0xff, 0xd0, 0x6a), look::AMBER)
                } else {
                    (look::AMBER_TOP, look::AMBER_FOOT)
                };
                fill(
                    p,
                    r.translate(vec2(0.0, hair(p))),
                    n,
                    Color32::from_black_alpha(160),
                );
                paint::rrect_shade(p, r, px(n), a, b);
                top_light(p, r, px(n), white(0x59));
            }
        }
    }
    let style = Type::Key.style(ink);
    let shift = if st.down && !st.off { hair(p) } else { 0.0 };
    let c = r.center() + vec2(0.0, shift);
    let tw = if words.is_empty() {
        0.0
    } else {
        text::width(p.ctx(), words, style)
    };
    let mw = if mark == Mark::None { 0.0 } else { px(16.0) };
    let between = if tw > 0.0 && mw > 0.0 { px(5.0) } else { 0.0 };
    let x = c.x - 0.5 * (tw + mw + between);
    let at = pos2(x + 0.5 * mw, c.y);
    match mark {
        Mark::None => {}
        Mark::Icon(i) => {
            icons::icon(p, i, at, px(15.0), ink);
        }
        Mark::Lamp(l) => led(
            p,
            at,
            px(if l == look::RED { 9.0 } else { 7.0 }),
            if st.off { look::FAINT } else { l },
        ),
    }
    if tw > 0.0 {
        text::draw(
            p,
            words,
            pos2(x + mw + between, c.y),
            Align2::LEFT_CENTER,
            style,
            None,
        );
    }
    if st.focus {
        focus(p, r);
    }
}

/// A small round lamp that's lit.
pub fn led(p: &Painter, at: Pos2, d: f32, c: Color32) {
    if c != look::FAINT {
        p.circle_filled(at, d * 0.95, c.gamma_multiply(0.16));
    }
    p.circle_filled(at, d * 0.5, c);
}

/// A star: a favourite, or could be one.
pub fn star(p: &Painter, at: Pos2, st: St) {
    let c = if st.on || st.hover { look::TEXT } else { look::STAR };
    let i = if st.on { Icon::Star } else { Icon::StarOff };
    icons::icon(p, i, at, px(15.0), c);
    if st.focus {
        focus(p, Rect::from_center_size(at, vec2(px(20.0), px(20.0))));
    }
}

/// Where each tab of a strip in `r` is: as wide as its words, and an even share of what's left.
pub fn tab_rects(ctx: &Context, r: Rect, words: &[&str]) -> Vec<Rect> {
    let r = r.shrink(px(2.0));
    let st = Type::Key.style(look::TEXT);
    let ws: Vec<f32> = words.iter().map(|w| text::width(ctx, w, st)).collect();
    let share = (r.width() - ws.iter().sum::<f32>()) / words.len().max(1) as f32;
    let mut x = r.min.x;
    ws.into_iter()
        .map(|w| {
            let t = Rect::from_min_size(pos2(x, r.min.y), vec2(w + share, r.height()));
            x = t.max.x;
            t
        })
        .collect()
}

/// A strip of tabs: `chosen` is on, `st(i)` says what the pointer and the keyboard do to the rest.
pub fn tabs(p: &Painter, r: Rect, words: &[&str], chosen: usize, st: impl Fn(usize) -> St) {
    well(p, r);
    for (i, (w, r)) in words.iter().zip(tab_rects(p.ctx(), r, words)).enumerate() {
        let s = st(i);
        let on = i == chosen;
        if on {
            fill(p, r, 3.0, look::KEY_HOT);
            outline(p, r, 3.0, hair(p), white(0x2b));
            top_light(p, r, px(3.0), white(0x1a));
        } else if s.hover {
            fill(p, r, 3.0, white(0x0a));
        }
        let ink = if on || s.hover { look::TEXT } else { look::CAPTION };
        text::draw(
            p,
            w,
            r.center(),
            Align2::CENTER_CENTER,
            Type::Key.style(ink),
            Some(r.width() - px(2.0)),
        );
        if s.focus {
            focus(p, r.shrink(px(3.0)));
        }
    }
}

/// A text field's box with its icon; returns where its text goes. `hint` is shown while it's empty.
pub fn field(p: &Painter, r: Rect, icon: Option<Icon>, hint: Option<&str>, st: St) -> Rect {
    well(p, r);
    if st.focus {
        outline(p, r, look::RADIUS_KEY, line_w(), look::LINE_3);
    } else if st.hover {
        outline(p, r, look::RADIUS_KEY, hair(p), look::LINE_2);
    }
    let mut x = r.min.x + px(12.0);
    if let Some(i) = icon {
        icons::icon(p, i, pos2(x + px(6.0), r.center().y), px(13.0), look::CAPTION);
        x += px(21.0);
    }
    let t = Rect::from_min_max(pos2(x, r.min.y), pos2(r.max.x - px(10.0), r.max.y));
    if let Some(h) = hint {
        let at = pos2(t.min.x, t.center().y);
        text::draw(
            p,
            h,
            at,
            Align2::LEFT_CENTER,
            Type::Key.style(look::CAPTION),
            Some(t.width()),
        );
    }
    t
}

/// Small engraved capitals over or beside a control. Returns its box.
pub fn caps(p: &Painter, words: &str, at: Pos2, anchor: Align2) -> Rect {
    text::draw(p, words, at, anchor, Type::Caps.style(look::CAPTION), None)
}

/// One word on a dark plate: what a card is ("Yours", "In the rig"). `at`: its right top corner.
pub fn tag(p: &Painter, words: &str, at: Pos2, ink: Color32) -> Rect {
    let st = Type::Tiny.style(ink);
    let w = text::width(p.ctx(), words, st) + px(14.0);
    let h = text::line_height(p.ctx(), st) + px(6.0);
    let r = Rect::from_min_size(pos2(at.x - w, at.y), vec2(w, h));
    fill(p, r, 3.0, look::WELL.gamma_multiply(0.92));
    outline(p, r, 3.0, hair(p), white(0x1c));
    text::draw(p, words, r.center(), Align2::CENTER_CENTER, st, None);
    r
}

// -- windows -----------------------------------------------------------------------------------------------------------

/// The milled window a meter or the tuner is in; returns the glass.
pub fn window(p: &Painter, r: Rect) -> Rect {
    frame9(p, Art::Window, r, 28.0, px(14.0));
    r.shrink2(vec2(px(8.0), px(6.0)))
}

/// The quietest a meter shows (dB); 0 is its other end.
pub const METER_LOW: f32 = -60.0;

/// Where `db` is on a meter, 0 to 1.
pub fn meter_at(db: f32) -> f32 {
    ((db - METER_LOW) / -METER_LOW).clamp(0.0, 1.0)
}

/// A level meter in its window: `db` now, `peak` the highest of late. `scale`: the numbers under it.
pub fn meter(p: &Painter, r: Rect, db: f32, peak: Option<f32>, narrow: bool, scale: bool) {
    let glass = window(p, r);
    let n = if narrow { 22 } else { 32 };
    let step = glass.width() / n as f32;
    let w = (step * 0.62).max(hair(p));
    let lit = (meter_at(db) * n as f32).round() as usize;
    let top = peak
        .map(|d| ((meter_at(d) * n as f32).round() as usize).clamp(1, n) - 1)
        .filter(|i| *i >= lit && lit > 0);
    let mut m = Mesh::default();
    let s = p.pixels_per_point();
    let f = |v: f32| (v * s).round() / s;
    for i in 0..n {
        let at = METER_LOW * (1.0 - (i as f32 + 0.5) / n as f32);
        let zone = if at > -3.5 {
            2
        } else if at > -10.0 {
            1
        } else {
            0
        };
        let c = if i < lit || Some(i) == top {
            look::METER_LIT[zone]
        } else {
            look::METER_DARK[zone]
        };
        let x = glass.min.x + step * i as f32;
        m.add_colored_rect(
            Rect::from_min_max(pos2(f(x), f(glass.min.y)), pos2(f(x + w), f(glass.max.y))),
            c,
        );
    }
    p.add(Shape::mesh(m));
    if scale {
        for db in [-48.0f32, -36.0, -24.0, -12.0, 0.0]
            .into_iter()
            .step_by(if narrow { 2 } else { 1 })
        {
            let x = glass.min.x + glass.width() * meter_at(db);
            let a = if db == 0.0 {
                Align2::RIGHT_TOP
            } else {
                Align2::CENTER_TOP
            };
            let s = format!("{}", -db as i32);
            text::draw(
                p,
                &s,
                pos2(x, r.max.y + px(3.0)),
                a,
                Type::Scale.style(look::CAPTION),
                None,
            );
        }
    }
}

/// The tuner's window: `heard` the note and how many cents off (nothing while it hears none).
pub fn tuner(p: &Painter, r: Rect, heard: Option<(&str, f32)>) {
    let g = window(p, r);
    let y = g.center().y;
    let (note_w, cents_w) = (px(32.0), px(36.0));
    let (x0, x1) = (g.min.x + note_w + px(4.0), g.max.x - cents_w - px(4.0));
    let mid = 0.5 * (x0 + x1);
    let ok = heard.is_some_and(|h| h.1.abs() <= 5.0);
    let s = p.pixels_per_point();
    let f = |v: f32| (v * s).round() / s;
    let w = px(1.0);
    for i in -10..=10i32 {
        let x = f(mid + (x1 - x0) * 0.5 * i as f32 / 10.0);
        let h = px(if i % 5 == 0 { 14.0 } else { 7.0 }) * 0.5;
        let c = if i == 0 {
            white(0x90)
        } else {
            white(if i % 5 == 0 { 0x60 } else { 0x38 })
        };
        p.rect_filled(
            Rect::from_min_max(pos2(x, f(y - h)), pos2(x + w, f(y + h))),
            0.0,
            c,
        );
    }
    let Some((note, cents)) = heard else {
        let at = pos2(g.min.x + 0.5 * note_w, y);
        text::draw(
            p,
            "\u{2013}",
            at,
            Align2::CENTER_CENTER,
            Type::Note.style(look::FAINT),
            None,
        );
        return;
    };
    let c = if ok { look::GREEN } else { look::SIGNAL };
    let x = f(mid + (x1 - x0) * 0.5 * (cents / 50.0).clamp(-1.0, 1.0));
    let h = px(12.0);
    p.rect_filled(
        Rect::from_min_max(pos2(x - px(3.0), y - h), pos2(x + px(4.0), y + h)),
        px(2.0),
        c.gamma_multiply(0.14),
    );
    p.rect_filled(
        Rect::from_min_max(pos2(x - px(0.5), y - h), pos2(x + px(1.5), y + h)),
        0.0,
        c,
    );
    text::draw(
        p,
        note,
        pos2(g.min.x + 0.5 * note_w, y),
        Align2::CENTER_CENTER,
        Type::Note.style(look::TEXT),
        None,
    );
    let s = format!("{:+}", cents.round() as i32);
    let s = if s == "+0" { "0".to_string() } else { s };
    text::draw(
        p,
        &s,
        pos2(g.max.x - px(4.0), y),
        Align2::RIGHT_CENTER,
        Type::Number.style(c),
        None,
    );
}

// -- things you turn and slide ----------------------------------------------------------------------------------------

/// A knob `d` across its cap at `at`, turned `u` (0 to 1) of its way. The cap doesn't turn (its light stays where it
/// is); its pointer does. With its ticks it takes twice `d`.
pub fn knob(p: &Painter, at: Pos2, d: f32, u: f32, st: St) {
    let tint = |v: u8| {
        if st.off {
            Color32::from_rgba_premultiplied(v / 2, v / 2, v / 2, 255 / 2)
        } else {
            Color32::from_gray(v)
        }
    };
    let r = Rect::from_center_size(at, vec2(2.0 * d, 2.0 * d));
    art(
        p,
        Art::KnobScale,
        r,
        if st.hover || st.down {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(200)
        },
    );
    art(p, Art::Knob, r, tint(if st.hover || st.down { 255 } else { 232 }));
    let a = (-135.0 + 270.0 * u.clamp(0.0, 1.0)).to_radians();
    let dir = vec2(a.sin(), -a.cos());
    let ink = if st.off {
        look::FAINT
    } else {
        Color32::from_rgb(0xf4, 0xf2, 0xec)
    };
    let (from, to) = (at + dir * d * 0.142, at + dir * d * 0.424);
    let w = (d * 0.055).max(1.5 * hair(p));
    p.line_segment(
        [from, to],
        Stroke::new(w + 1.4 * hair(p), Color32::from_black_alpha(170)),
    );
    p.line_segment([from, to], Stroke::new(w, ink));
    if st.focus {
        p.circle_stroke(at, d * 0.72, Stroke::new(px(1.5), look::FOCUS));
    }
}

/// The volume slider: a groove, its lit part, and the cap at `u` (0 to 1).
pub fn fader(p: &Painter, r: Rect, u: f32, st: St) {
    let s = p.pixels_per_point();
    let f = |v: f32| (v * s).round() / s;
    let y = f(r.center().y);
    let g = Rect::from_min_max(pos2(r.min.x, y - px(2.0)), pos2(r.max.x, y + px(2.0)));
    let x = f(r.min.x + r.width() * u.clamp(0.0, 1.0));
    fill(p, g, 2.0, Color32::from_rgb(4, 4, 5));
    outline(p, g, 2.0, hair(p), white(0x1c));
    let lit = Rect::from_min_max(
        pos2(g.min.x + hair(p), g.min.y + hair(p)),
        pos2(x, g.max.y - hair(p)),
    );
    if lit.is_positive() {
        p.rect_filled(lit, 0.0, if st.off { look::FAINT } else { look::TEXT_2 });
    }
    for i in 0..=8 {
        let tx = f(r.min.x + r.width() * i as f32 / 8.0);
        let h = px(if i % 4 == 0 { 5.0 } else { 3.5 });
        let t = Rect::from_min_size(pos2(tx, y + px(9.0)), vec2(hair(p), h));
        p.rect_filled(t, 0.0, white(0x48));
    }
    let cap = Rect::from_center_size(pos2(x, y), vec2(px(11.0), px(26.0)));
    let v = if st.off {
        120
    } else if st.hover || st.down {
        255
    } else {
        228
    };
    art(p, Art::Fader, cap, Color32::from_gray(v));
    if st.focus {
        focus(p, cap);
    }
}

/// The socket at either end of the signal line, `d` across.
pub fn jack(p: &Painter, at: Pos2, d: f32) {
    art(
        p,
        Art::Jack,
        Rect::from_center_size(at, vec2(d, d)),
        Color32::WHITE,
    );
}

/// Where a piece can go in: a small ring on the line. `st.on`: a piece is being dragged over it.
pub fn plus(p: &Painter, at: Pos2, st: St) {
    let r = 0.5 * px(look::RING);
    let hot = st.hover || st.on || st.down;
    p.circle_filled(
        at,
        r,
        if hot {
            look::KEY
        } else {
            Color32::from_rgb(0x10, 0x10, 0x11)
        },
    );
    p.circle_stroke(
        at,
        r - 0.5 * hair(p),
        Stroke::new(line_w(), if hot { look::TEXT } else { white(0x48) }),
    );
    let (c, a, w) = (if hot { look::TEXT } else { white(0xa8) }, px(3.5), line_w());
    let s = p.pixels_per_point();
    let f = |v: f32| (v * s).round() / s;
    let (x, y) = (f(at.x - 0.5 * w), f(at.y - 0.5 * w));
    p.rect_filled(Rect::from_min_max(pos2(x - a, y), pos2(x + w + a, y + w)), 0.0, c);
    p.rect_filled(Rect::from_min_max(pos2(x, y - a), pos2(x + w, y + w + a)), 0.0, c);
    if st.focus {
        p.circle_stroke(at, r + px(3.0), Stroke::new(px(1.5), look::FOCUS));
    }
}

/// An empty place on the floor for a piece: a dashed outline with a solid foot over a dark veil (its words are read
/// on the lit wall). `st.on`: the one to fill first.
pub fn place(p: &Painter, r: Rect, head: &str, more: &str, st: St) {
    let r = snap(p, r);
    let hot = st.hover || st.down;
    // (a pane of pale glass, as in the owner's picture, art/D/empty.png: the wall shows through)
    p.rect_filled(
        r,
        rad(3.0),
        white(if hot {
            0x26
        } else if st.on {
            0x1c
        } else {
            0x14
        }),
    );
    let c = if hot {
        look::TEXT
    } else if st.on {
        white(0xcc)
    } else {
        white(0x5c)
    };
    let stroke = Stroke::new(line_w(), c);
    let path = [r.left_bottom(), r.left_top(), r.right_top(), r.right_bottom()];
    p.extend(Shape::dashed_line(&path, stroke, px(4.0), px(4.0)));
    p.line_segment([r.left_bottom(), r.right_bottom()], stroke);
    // (the brightest ink for both: the glass is on the lit wall)
    let (a, b) = (Type::Name.style(look::TEXT), Type::Small.style(look::TEXT));
    let w = r.width() - px(16.0);
    let head = text::wrap(p.ctx(), head, a, w);
    let more: Vec<String> = more.lines().flat_map(|l| text::wrap(p.ctx(), l, b, w)).collect();
    let step = [
        px(18.0) * look::text_room().max(1.0),
        px(16.0) * look::text_room().max(1.0),
    ];
    let tall = step[0] * head.len() as f32 + step[1] * more.len() as f32 + px(3.0);
    let mut y = r.center().y - 0.5 * tall;
    for (lines, st, step) in [(head, a, step[0]), (more, b, step[1])] {
        for l in lines {
            text::draw(p, &l, pos2(r.center().x, y), Align2::CENTER_TOP, st, None);
            y += step;
        }
        y += px(3.0);
    }
    if st.focus {
        focus(p, r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;
    use qrs_ui::units;

    #[test]
    fn every_control_has_its_picture() {
        for a in Art::ALL {
            assert!(image::load_from_memory(a.bytes()).is_ok(), "{a:?}");
        }
        // (and is still there made smaller: it's worked on in 0 to 1)
        let ctx = Context::default();
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        assert_eq!(Art::Knob.tex(&ctx, Some([60, 60])).1, [60, 60]);
        let im = Art::Knob.at(Some([60, 60]));
        assert!(im.rgba[(30 * 60 + 30) * 4 + 3] == 255 && im.rgba[(30 * 60 + 30) * 4] > 10);
    }

    #[test]
    fn a_meter_reads_from_minus_sixty_to_nought() {
        assert_eq!(
            (meter_at(-90.0), meter_at(-60.0), meter_at(-30.0), meter_at(3.0)),
            (0.0, 0.0, 0.5, 1.0)
        );
    }

    /// Every control in every state draws at every size, and nothing it draws depends on the app's theme.
    #[test]
    fn the_controls_are_the_same_in_every_theme() {
        use qrs_ui::theme::{self, ThemeName};
        let was = theme::theme();
        let mut seen: Vec<String> = Vec::new();
        for th in [ThemeName::ALL[0], ThemeName::ALL[ThemeName::ALL.len() - 1]] {
            theme::set_theme(th);
            for (w, h) in [(980.0f64, 574.0), (2560.0, 1440.0)] {
                let s = (w / 1400.0).min(h / 820.0).clamp(0.7, 2.2);
                units::with_scale(s, || {
                    let ctx = Context::default();
                    text::install(&ctx);
                    ctx.set_pixels_per_point(s as f32);
                    ctx.run_ui(egui::RawInput::default(), |_| {})
                        .textures_delta
                        .clear();
                    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                        let p = ui.painter().clone();
                        for bits in 0..32u8 {
                            let b = |i: u8| bits & (1 << i) != 0;
                            let st = St {
                                hover: b(0),
                                down: b(1),
                                on: b(2),
                                off: b(3),
                                focus: b(4),
                            };
                            let r = Rect::from_min_size(pos2(20.0, 20.0), vec2(190.0, 40.0));
                            for k in [Key::Main, Key::Quiet, Key::Amber] {
                                key(&p, r, "Record", Mark::Lamp(look::RED), k, st);
                            }
                            tabs(&p, r, &["Songs", "Ready-made", "Mine"], 1, |_| st);
                            field(&p, r, Some(Icon::Search), Some("Find a rig"), st);
                            knob(&p, r.center(), 40.0, 0.3, st);
                            fader(&p, r, 0.6, st);
                            plus(&p, r.center(), st);
                            place(&p, r.expand(40.0), "Amp", "Start here", st);
                            row(&p, r, st);
                            around(&p, r, st);
                            star(&p, r.center(), st);
                        }
                        let r = Rect::from_min_size(pos2(20.0, 20.0), vec2(190.0, 34.0));
                        panel(&p, r);
                        deck(&p, r);
                        meter(&p, r, -17.0, Some(-9.0), false, true);
                        tuner(&p, r, Some(("A", 4.0)));
                        tuner(&p, r, None);
                        tag(&p, "Yours", r.right_top(), look::TEXT_2);
                        jack(&p, r.center(), 40.0);
                    });
                    out.textures_delta.clear();
                    let mut s = String::new();
                    for c in &out.shapes {
                        if let Shape::Text(t) = &c.shape {
                            s += &format!(
                                "{} {:?};",
                                t.galley.text(),
                                t.galley.job.sections.first().map(|x| x.format.color)
                            );
                        } else if let Shape::Rect(r) = &c.shape {
                            s += &format!("{:?} {:?};", r.fill, r.stroke.color);
                        }
                    }
                    seen.push(s);
                });
            }
        }
        theme::set_theme(was);
        assert!(!seen[0].is_empty());
        assert_eq!((&seen[0], &seen[1]), (&seen[2], &seen[3]));
    }
}
