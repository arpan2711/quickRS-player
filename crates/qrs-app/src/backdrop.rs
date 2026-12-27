//! The page under a floating panel (settings, the results card), softened and dimmed (port of neu.backdrop and
//! app.py `draw_backdrop`). The page is drawn once without the panel and captured (eframe's screenshot command),
//! shrunk to a quarter with a light blur, and drawn stretched back over the window under the panel from then on,
//! until the window size or the theme changes. eframe captures the frame after the one that asks, so the page is
//! drawn alone until the capture is in (two frames); drawn dimmed meanwhile, it was dimmed twice.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{
    Color32, ColorImage, Event, Painter, Rect, TextureHandle, TextureOptions, UserData, ViewportCommand,
};
use qrs_ui::{paint, theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    w: u32,
    h: u32,
    theme: usize,
}

/// The screenshot's tag (screenshot mode saves only its own captures).
#[derive(Clone, Copy, Debug)]
pub struct BackdropTag;

/// The frames a capture may take to come and be softened, however slowly they are drawn.
const GIVEN_UP: u32 = 12;

#[derive(Default)]
pub struct Backdrop {
    tex: Option<TextureHandle>,
    /// The page blurred much more (a sixteenth of the size, softened twice), seen through glass panels.
    frost: Option<TextureHandle>,
    key: Option<Key>,
    /// The capture asked for, and when (one that never comes back is given up after a second and some frames).
    pending: Option<(Key, Instant)>,
    /// Frames drawn since it was asked for: at a few a second it takes longer than a second to come (P63), and a panel
    /// whose page was given up each time never opened.
    waited: u32,
    /// The capture being softened on a thread (8 ms at 1080p, 30 at 4K: a frame or two dropped as a panel opened).
    soft: Option<Receiver<(ColorImage, ColorImage)>>,
}

/// `img` for under a panel and for seen through its glass, made on a thread of their own.
fn soften_apart(ctx: &egui::Context, img: Arc<ColorImage>) -> Option<Receiver<(ColorImage, ColorImage)>> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    // (the words on the glass over it keep their contrast, R2 H1; the theme's, so read here)
    let bounds = paint::frost_bounds();
    std::thread::Builder::new()
        .name("qrs-backdrop".into())
        .spawn(move || {
            let small = soften(&img);
            let mut frost = vibrant(&soften(&small), VIBRANCY);
            for c in &mut frost.pixels {
                *c = paint::legible_frost_in(*c, bounds);
            }
            let _ = tx.send((small, frost));
            ctx.request_repaint();
        })
        .ok()?;
    Some(rx)
}

impl Backdrop {
    fn key_now(ctx: &egui::Context) -> Key {
        let s = ctx.content_rect().size() * ctx.pixels_per_point();
        Key {
            w: s.x.round() as u32,
            h: s.y.round() as u32,
            theme: theme::generation(),
        }
    }

    /// Call each frame a panel is up, before drawing: takes in a capture that arrived. True when the backdrop can
    /// be drawn; otherwise draw the page and, if `capturing()` is false, call `capture` (without the panel).
    pub fn ready(&mut self, ctx: &egui::Context) -> bool {
        let got = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                Event::Screenshot { user_data, image, .. }
                    if user_data
                        .data
                        .as_ref()
                        .is_some_and(|d| d.downcast_ref::<BackdropTag>().is_some()) =>
                {
                    Some(image.clone())
                }
                _ => None,
            })
        });
        let now = Self::key_now(ctx);
        self.waited = self.waited.saturating_add(1);
        if self.waited > GIVEN_UP
            && self
                .pending
                .is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(1))
        {
            self.pending = None;
            self.soft = None;
        }
        if let Some(img) = got {
            if self.pending.is_some_and(|(k, _)| k == now) {
                self.soft = soften_apart(ctx, img); // (the page goes on being drawn, as while it was captured)
            } else {
                self.pending = None;
            }
        }
        if let Some((small, frost)) = self.soft.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.soft = None;
            if self.pending.take().is_some_and(|(k, _)| k == now) {
                for (tex, img, name) in [
                    (&mut self.tex, small, "backdrop"),
                    (&mut self.frost, frost, "backdrop-frost"),
                ] {
                    match tex {
                        Some(t) => t.set(img, TextureOptions::LINEAR),
                        None => *tex = Some(ctx.load_texture(name, img, TextureOptions::LINEAR)),
                    }
                }
                self.key = Some(now);
            }
        }
        if self.pending.is_some() {
            ctx.request_repaint();
        }
        self.key == Some(now) && self.tex.is_some()
    }

    /// A capture was asked for and hasn't come back yet.
    pub fn capturing(&self) -> bool {
        self.pending.is_some()
    }

    /// How long the capture asked for has been awaited.
    pub fn waiting(&self) -> Option<Duration> {
        self.pending.map(|(_, at)| at.elapsed())
    }

    /// Capture this frame (draw the page, not the panel).
    pub fn capture(&mut self, ctx: &egui::Context) {
        self.pending = Some((Self::key_now(ctx), Instant::now()));
        self.waited = 0;
        self.soft = None;
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::new(BackdropTag)));
        ctx.request_repaint();
    }

    pub fn draw(&self, p: &Painter, rect: Rect) {
        self.draw_page(p, rect);
        paint::dim(p, rect, None);
    }

    /// The page alone, not dimmed (a dialog that dims it itself goes over it); glass panels this pass see it.
    pub fn draw_page(&self, p: &Painter, rect: Rect) {
        if let Some(t) = &self.tex {
            paint::image(p, t.id(), rect, Color32::WHITE);
        }
        if let Some(f) = &self.frost {
            paint::set_frost(p.ctx(), f.id(), rect);
        }
    }

    pub fn clear(&mut self) {
        self.key = None;
        self.pending = None;
        self.soft = None;
    }
}

/// How much more saturated the page seen through liquid glass is (Apple's vibrancy; Kyant's `vibrancy()` is 1.5).
const VIBRANCY: f32 = 1.4;

/// `img` with its saturation times `k` (Rec. 709 luma kept): the colour behind liquid glass (P54.17, D292).
pub fn vibrant(img: &ColorImage, k: f32) -> ColorImage {
    let px = img
        .pixels
        .iter()
        .map(|c| {
            let (r, g, b) = (c.r() as f32, c.g() as f32, c.b() as f32);
            let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let f = |v: f32| (l + (v - l) * k).round().clamp(0.0, 255.0) as u8;
            Color32::from_rgb(f(r), f(g), f(b))
        })
        .collect();
    ColorImage::new(img.size, px)
}

/// A quarter of the size (each pixel the mean of 4 x 4), then a 3 x 3 box blur (pygame's smoothscale down and
/// box_blur(1)); the GPU scales it back up with linear filtering.
pub fn soften(img: &ColorImage) -> ColorImage {
    let [w, h] = img.size;
    let (sw, sh) = ((w / 4).max(1), (h / 4).max(1));
    let mut small = vec![[0f32; 3]; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let mut acc = [0f32; 3];
            let mut n = 0.0;
            for yy in y * 4..((y + 1) * 4).min(h) {
                for xx in x * 4..((x + 1) * 4).min(w) {
                    let c = img.pixels[yy * w + xx];
                    acc[0] += c.r() as f32;
                    acc[1] += c.g() as f32;
                    acc[2] += c.b() as f32;
                    n += 1.0;
                }
            }
            if n > 0.0 {
                small[y * sw + x] = [acc[0] / n, acc[1] / n, acc[2] / n];
            }
        }
    }
    let mut out = Vec::with_capacity(sw * sh);
    for y in 0..sh {
        for x in 0..sw {
            let mut acc = [0f32; 3];
            let mut n = 0.0;
            for yy in y.saturating_sub(1)..(y + 2).min(sh) {
                for xx in x.saturating_sub(1)..(x + 2).min(sw) {
                    let c = small[yy * sw + xx];
                    acc[0] += c[0];
                    acc[1] += c[1];
                    acc[2] += c[2];
                    n += 1.0;
                }
            }
            out.push(Color32::from_rgb(
                (acc[0] / n).round() as u8,
                (acc[1] / n).round() as u8,
                (acc[2] / n).round() as u8,
            ));
        }
    }
    ColorImage::new([sw, sh], out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frame a capture comes in only hands it over; the panel comes up when it's softened, not a frame of the
    /// window lost to it (P61 F5).
    #[test]
    fn a_capture_is_softened_on_another_thread() {
        let ctx = egui::Context::default();
        let mut b = Backdrop::default();
        let size = egui::vec2(3840.0, 2160.0);
        let frame = |b: &mut Backdrop, events: Vec<Event>| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            };
            let mut ready = false;
            let mut out = ctx.run_ui(input, |ui| ready = b.ready(ui.ctx()));
            out.textures_delta.clear();
            ready
        };
        frame(&mut b, vec![]);
        b.capture(&ctx);
        let shot = Event::Screenshot {
            viewport_id: egui::ViewportId::ROOT,
            user_data: UserData::new(BackdropTag),
            image: Arc::new(ColorImage::filled([3840, 2160], Color32::from_rgb(90, 60, 30))),
        };
        assert!(!frame(&mut b, vec![shot]), "softened in the frame it came in");
        assert!(b.capturing());
        let t = Instant::now();
        while !frame(&mut b, vec![]) {
            assert!(t.elapsed().as_secs() < 30);
            b.pending = b.pending.map(|(k, _)| (k, Instant::now())); // (a debug build on a busy PC)
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(b.tex.is_some() && b.frost.is_some() && !b.capturing());
    }

    /// At a few frames a second a capture takes longer than a second: given up by the clock alone, a panel never opened.
    #[test]
    fn a_slow_screen_waits_for_its_capture_by_frames() {
        let ctx = egui::Context::default();
        let mut b = Backdrop::default();
        let frame = |b: &mut Backdrop| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                if b.waited == 0 && !b.capturing() {
                    b.capture(ui.ctx());
                }
                let old = Instant::now().checked_sub(Duration::from_secs(3)).unwrap();
                b.pending = b.pending.map(|(k, _)| (k, old));
                b.ready(ui.ctx());
            });
            out.textures_delta.clear();
            b.capturing()
        };
        assert!((0..GIVEN_UP).all(|_| frame(&mut b)), "given up too soon");
        assert!(!frame(&mut b), "one that never comes is given up");
    }

    #[test]
    fn soften_averages_and_shrinks() {
        let (w, h) = (16, 8);
        let mut px = vec![Color32::BLACK; w * h];
        for y in 0..h {
            for x in 8..w {
                px[y * w + x] = Color32::WHITE;
            }
        }
        let s = soften(&ColorImage::new([w, h], px));
        assert_eq!(s.size, [4, 2]);
        // the edge between black and white is blurred, the far columns keep their colour
        assert_eq!(s.pixels[0], Color32::BLACK);
        assert_eq!(s.pixels[3], Color32::WHITE);
        assert!(s.pixels[1].r() > 0 && s.pixels[2].r() < 255);
    }

    #[test]
    fn vibrancy_keeps_greys_and_deepens_colours() {
        let img = ColorImage::new(
            [2, 1],
            vec![Color32::from_gray(90), Color32::from_rgb(120, 100, 80)],
        );
        let v = vibrant(&img, 1.4);
        assert_eq!(v.pixels[0], Color32::from_gray(90));
        assert!(v.pixels[1].r() > 120 && v.pixels[1].b() < 80);
    }
}
