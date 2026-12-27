//! What a frame took, for tools/perfcheck.py (QUICKRS_FRAMES=mem): beside the time on the clock, the CPU the window's
//! thread itself used, which other programs on a busy PC can't inflate, and the pieces of the frame that took long.
//! A piece that waited (a lock, the disk) shows as much more clock than CPU.

use std::cell::RefCell;
use std::time::Instant;

/// Pieces shorter than this (ms) aren't kept.
const SHORT: f64 = 1.0;

/// The CPU time this thread has used (ms). (`GetThreadTimes` only counts in 15.6 ms steps.)
#[cfg(windows)]
pub fn own_ms() -> f64 {
    unsafe extern "system" {
        fn GetCurrentThread() -> isize;
        fn QueryThreadCycleTime(thread: isize, cycles: *mut u64) -> i32;
    }
    fn cycles() -> u64 {
        let mut c = 0;
        // SAFETY: this thread's own pseudo handle, and a place for the answer
        unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut c) };
        c
    }
    /// Cycles a millisecond: the most seen over a few short spins (one that lost the CPU counts too few).
    static PER_MS: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    let per = PER_MS.get_or_init(|| {
        let one = |_| {
            let (t, c) = (Instant::now(), cycles());
            while t.elapsed().as_micros() < 1500 {
                std::hint::spin_loop();
            }
            (cycles() - c) as f64 / (t.elapsed().as_secs_f64() * 1000.0)
        };
        (0..6).map(one).fold(1.0, f64::max)
    });
    cycles() as f64 / per
}

#[cfg(not(windows))]
pub fn own_ms() -> f64 {
    0.0
}

thread_local! {
    static PIECES: RefCell<Vec<(&'static str, f64, f64)>> = const { RefCell::new(Vec::new()) };
}

/// A piece of the frame, from here until it's dropped (nothing at all outside QUICKRS_FRAMES=mem).
#[must_use]
pub struct Piece(Option<(&'static str, Instant, f64)>);

pub fn piece(what: &'static str) -> Piece {
    Piece(crate::app::frames_mem().then(|| (what, Instant::now(), own_ms())))
}

impl Drop for Piece {
    fn drop(&mut self) {
        let Some((what, t, own)) = self.0 else { return };
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        if ms >= SHORT {
            PIECES.with_borrow_mut(|p| p.push((what, ms, own_ms() - own)));
        }
    }
}

/// The frame's long pieces, "what clock/CPU" each, inner ones first.
#[cfg(feature = "shots")]
pub fn take_pieces() -> String {
    let p = PIECES.take();
    let each: Vec<String> = p
        .iter()
        .map(|(w, ms, own)| format!("{w} {ms:.1}/{own:.1}"))
        .collect();
    each.join("; ")
}

/// Whether a song plays, for drive mode's `perf NAME` (a walk that meant to pause it and started it measured the
/// wrong thing for months).
#[cfg(feature = "shots")]
pub static PLAYING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Asked for by drive mode's `tally NAME`: what the next frame draws.
#[cfg(feature = "shots")]
static TALLY: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

#[cfg(feature = "shots")]
pub fn ask_tally(to: std::path::PathBuf) {
    *TALLY.lock().unwrap_or_else(|e| e.into_inner()) = Some(to);
}

/// At the end of a frame's UI, if asked for: its shapes by kind and by where they are (a grid of 4 x 4), their
/// vertices once tessellated and the CPU that took, and the draw calls.
#[cfg(feature = "shots")]
pub fn tally(ctx: &eframe::egui::Context) {
    use eframe::egui::{self, Shape};
    let Some(to) = TALLY.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    let layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let shapes: Vec<egui::epaint::ClippedShape> = ctx.graphics(|g| {
        let each = layers.iter().filter_map(|l| g.get(*l));
        each.flat_map(|l| l.all_entries().cloned()).collect()
    });
    let (screen, ppp) = (ctx.content_rect(), ctx.pixels_per_point());
    let mut by = std::collections::BTreeMap::<String, (usize, usize, f64)>::new();
    for s in &shapes {
        let kind = match &s.shape {
            Shape::Vec(_) => "group",
            Shape::Circle(_) => "circle",
            Shape::Path(_) => "path",
            Shape::Rect(r) if r.blur_width > 0.0 => "soft rect",
            Shape::Rect(_) => "rect",
            Shape::Text(_) => "text",
            Shape::Mesh(_) => "mesh",
            _ => "other",
        };
        let c = s.shape.visual_bounding_rect().intersect(s.clip_rect).center();
        let cell = |v: f32| (v * 4.0).clamp(0.0, 3.0) as u32;
        let at = (cell(c.x / screen.width()), cell(c.y / screen.height()));
        let own = own_ms();
        let made = ctx.tessellate(vec![s.clone()], ppp);
        let took = own_ms() - own;
        let n: usize = made
            .iter()
            .map(|m| match &m.primitive {
                egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                _ => 0,
            })
            .sum();
        for k in [kind.to_string(), format!("at {} {}", at.0, at.1)] {
            let e = by.entry(k).or_default();
            (e.0, e.1, e.2) = (e.0 + 1, e.1 + n, e.2 + took);
        }
    }
    let own = own_ms();
    let n = shapes.len();
    let calls = ctx.tessellate(shapes, ppp).len();
    let mut out = format!(
        "{n} shapes, {calls} draw calls, tessellated in {:.2} ms\n",
        own_ms() - own
    );
    for (k, (n, v, ms)) in by {
        out += &format!("{k}\t{n}\t{v} vertices\t{ms:.2} ms\n");
    }
    let _ = std::fs::write(to, out);
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn waiting_isnt_the_threads_own_time() {
        let own = own_ms();
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert!(own_ms() - own < 20.0);
        let own = own_ms();
        let t = Instant::now();
        while own_ms() - own < 10.0 {
            assert!(t.elapsed().as_secs() < 20, "it never counts");
        }
        assert!(t.elapsed().as_millis() >= 6);
    }
}
