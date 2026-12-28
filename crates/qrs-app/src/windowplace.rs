//! The main window opens as you left it: its place, its size, and whether it was maximized or full screen. Kept in the
//! cache folder beside the note widget's place, not in the config: it says something about this screen, not about how
//! you play. A place that would leave the window out of reach (a monitor that's gone, a size the screen can't hold) is
//! passed over, and the window opens as it does the first time.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{Context, Pos2, Rect, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::window::{Fullscreen, Window};

/// It's kept once it has stood still this long: not every step of a drag, nor halfway into full screen.
const STILL: Duration = Duration::from_millis(400);
/// How far down its title bar is taken hold of, and what a taskbar may cover at the screen's bottom (at 100% scaling).
const GRIP: f32 = 16.0;
const TASKBAR: f32 = 60.0;

/// The window when it's neither maximized nor full screen, in the screen's pixels: monitors scaled differently share
/// no other unit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Spot {
    /// The frame's top left corner.
    at: [f32; 2],
    /// The size inside the frame.
    size: [f32; 2],
}

impl Spot {
    /// The middle of its title bar: what you'd drag it by.
    fn grip(&self) -> Pos2 {
        pos2(self.at[0] + self.size[0] / 2.0, self.at[1] + GRIP)
    }

    /// You can take hold of it there and make it bigger or smaller: its title bar is on one of the `screens` (each with
    /// its scale), that screen holds all of its size, and it isn't a sliver.
    fn usable(&self, screens: &[(Rect, f32)]) -> bool {
        let [w, h] = self.size;
        let [min_w, min_h] = crate::app::MIN_WINDOW;
        self.at.iter().chain(&self.size).all(|v| v.is_finite())
            && w >= min_w
            && h >= min_h
            && screens.iter().any(|(s, scale)| {
                let mut free = *s;
                free.max.y -= TASKBAR * scale;
                free.contains(self.grip()) && w <= s.width() && h <= s.height()
            })
    }
}

/// How the window was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Kept {
    /// None: not known (Wayland doesn't say).
    #[serde(default)]
    spot: Option<Spot>,
    #[serde(default)]
    maximized: bool,
    /// (over `maximized`: what it goes back to)
    #[serde(default)]
    fullscreen: bool,
}

fn load(file: &Path) -> Option<Kept> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

/// The window's place followed, and kept in `file`.
pub struct WindowPlace {
    file: PathBuf,
    kept: Kept,
    seen: Option<(Kept, Instant)>,
}

impl WindowPlace {
    /// `restore`: the window put as it was (not yet shown); else only followed, a restart having placed it.
    pub fn open(cache: &Path, window: Option<&Window>, restore: bool) -> WindowPlace {
        let file = cache.join("window.json");
        let mut kept = load(&file).unwrap_or_default();
        if let (Some(w), Some(spot)) = (window, kept.spot) {
            let screens: Vec<_> = w
                .available_monitors()
                .map(|m| {
                    let (p, s) = (m.position(), m.size());
                    let min = pos2(p.x as f32, p.y as f32);
                    let size = vec2(s.width as f32, s.height as f32);
                    (Rect::from_min_size(min, size), m.scale_factor() as f32)
                })
                .collect();
            if !spot.usable(&screens) {
                crate::applog::write(&format!(
                    "startup: the window's last place ({:?}, {:?}) is out of reach on {screens:?}: not used",
                    spot.at, spot.size
                ));
                kept.spot = None;
            }
        }
        if let Some(w) = window.filter(|_| restore) {
            if let Some(Spot { at, size }) = kept.spot {
                w.set_outer_position(PhysicalPosition::new(at[0], at[1]));
                // (after the move: a monitor with another scaling resizes it on the way)
                let _ = w.request_inner_size(PhysicalSize::new(size[0], size[1]));
            }
            if kept.maximized {
                w.set_maximized(true);
            }
            if kept.fullscreen {
                w.set_fullscreen(Some(Fullscreen::Borderless(None)));
            }
        }
        WindowPlace {
            file,
            kept,
            seen: None,
        }
    }

    /// A place to open at was found (else the window opens as it does the first time).
    pub fn known(&self) -> bool {
        self.kept.spot.is_some()
    }

    /// Every frame: how the window is, kept once it's still.
    pub fn follow(&mut self, ctx: &Context) {
        let k = ctx.pixels_per_point();
        let now = ctx.input(|i| {
            let v = i.viewport();
            let spot = v.outer_rect.zip(v.inner_rect).map(|(o, i)| Spot {
                at: (o.min * k).round().into(),
                size: (i.size() * k).round().into(),
            });
            (v.minimized != Some(true)).then_some(Kept {
                spot,
                maximized: v.maximized == Some(true),
                fullscreen: v.fullscreen == Some(true),
            })
        });
        if let Some(kept) = self.step(now, Instant::now())
            && let Ok(text) = serde_json::to_string(&kept)
        {
            let _ = std::fs::write(&self.file, text);
        }
        if self.seen.is_some_and(|(s, _)| s != self.kept) {
            ctx.request_repaint_after(STILL);
        }
    }

    /// The window as it is `now` (None: minimised); what to keep, when that's new.
    fn step(&mut self, now: Option<Kept>, at: Instant) -> Option<Kept> {
        let Some(mut now) = now else {
            self.seen = None;
            return None;
        };
        if now.fullscreen {
            // what leaving full screen goes back to
            now = Kept {
                fullscreen: true,
                ..self.kept
            };
        } else if now.maximized {
            now.spot = before_maximized(self.kept.spot, now.spot);
        }
        match self.seen {
            Some((s, since)) if s == now => {
                if self.kept != now && at.duration_since(since) >= STILL {
                    self.kept = now;
                    return Some(now);
                }
            }
            _ => self.seen = Some((now, at)),
        }
        None
    }
}

/// What a window that now fills a screen (`full`) goes back to: the place it had `before`, moved to the middle of this
/// screen if it was maximized on another one.
fn before_maximized(before: Option<Spot>, full: Option<Spot>) -> Option<Spot> {
    let (Some(b), Some(f)) = (before, full) else {
        return before;
    };
    let screen = Rect::from_min_size(Pos2::from(f.at), Vec2::from(f.size)).expand(GRIP);
    if screen.contains(b.grip()) {
        return Some(b);
    }
    let size = Vec2::from(b.size).min(Vec2::from(f.size));
    let at = Pos2::from(f.at) + ((Vec2::from(f.size) - size) / 2.0).round();
    Some(Spot {
        at: at.into(),
        size: size.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(x: f32, y: f32, w: f32, h: f32) -> Spot {
        Spot {
            at: [x, y],
            size: [w, h],
        }
    }

    fn normal(s: Spot) -> Kept {
        Kept {
            spot: Some(s),
            ..Default::default()
        }
    }

    fn screen(x: f32, y: f32, w: f32, h: f32) -> (Rect, f32) {
        (Rect::from_min_size(pos2(x, y), vec2(w, h)), 1.0)
    }

    #[test]
    fn a_place_out_of_reach_is_not_used() {
        let main = screen(0.0, 0.0, 1920.0, 1080.0);
        let left = screen(-2560.0, 0.0, 2560.0, 1440.0);
        let ok = |s: Spot| s.usable(&[main]);
        assert!(ok(spot(300.0, 100.0, 1200.0, 700.0)));
        // half over an edge, or snapped to one (Windows' frame reaches 8 pixels past it)
        assert!(ok(spot(-400.0, 100.0, 1200.0, 700.0)));
        assert!(ok(spot(-8.0, 0.0, 1920.0, 1040.0)));
        // the title bar off the screen: above it, beside it, behind the taskbar
        assert!(!ok(spot(300.0, -40.0, 1200.0, 700.0)));
        assert!(!ok(spot(1900.0, 100.0, 1200.0, 700.0)));
        assert!(!ok(spot(300.0, 1050.0, 1200.0, 700.0)));
        // where Windows puts a minimised window
        assert!(!ok(spot(-32000.0, -32000.0, 1200.0, 700.0)));
        // bigger than the screen, a sliver, nonsense
        assert!(!ok(spot(0.0, 0.0, 3000.0, 700.0)));
        assert!(!ok(spot(0.0, 0.0, 1200.0, 1400.0)));
        assert!(!ok(spot(300.0, 100.0, 160.0, 28.0)));
        assert!(!ok(spot(f32::NAN, 100.0, 1200.0, 700.0)));
        // on a second monitor: only while it's there
        let there = spot(-2000.0, 200.0, 1800.0, 1100.0);
        assert!(there.usable(&[main, left]) && !ok(there));
        assert!(!there.usable(&[]));
    }

    #[test]
    fn it_keeps_what_maximized_and_full_screen_go_back_to() {
        let t0 = Instant::now();
        let mut p = WindowPlace {
            file: PathBuf::new(),
            kept: Kept::default(),
            seen: None,
        };
        let mut still = |k: Option<Kept>, ms: u64| {
            assert_eq!(p.step(k, t0 + Duration::from_millis(ms)), None, "not at once");
            p.step(k, t0 + Duration::from_millis(ms + 500))
        };
        let own = normal(spot(300.0, 100.0, 1200.0, 700.0));
        assert_eq!(still(Some(own), 0), Some(own));
        assert_eq!(still(Some(own), 1000), None, "nothing new");
        let max = Kept {
            spot: Some(spot(-8.0, -8.0, 1920.0, 1017.0)),
            maximized: true,
            fullscreen: false,
        };
        let max_kept = Kept {
            maximized: true,
            ..own
        };
        assert_eq!(still(Some(max), 2000), Some(max_kept));
        // full screen from maximized: both are kept
        let full = Kept {
            spot: Some(spot(0.0, 0.0, 1920.0, 1080.0)),
            maximized: false,
            fullscreen: true,
        };
        let full_kept = Kept {
            fullscreen: true,
            ..max_kept
        };
        assert_eq!(still(Some(full), 3000), Some(full_kept));
        // minimised: as it was
        assert_eq!(still(None, 4000), None);
        assert_eq!(still(Some(max), 5000), Some(max_kept));
        assert_eq!(still(Some(own), 6000), Some(own));
    }

    #[test]
    fn maximized_on_another_monitor_it_opens_on_that_one() {
        let before = spot(300.0, 100.0, 1200.0, 700.0);
        let there = spot(1912.0, -8.0, 2560.0, 1377.0);
        let s = before_maximized(Some(before), Some(there)).unwrap();
        assert_eq!(s, spot(2592.0, 331.0, 1200.0, 700.0));
        assert_eq!(before_maximized(Some(s), Some(there)), Some(s));
    }

    #[test]
    fn the_file_is_read_back_and_a_broken_one_ignored() {
        let dir = std::env::temp_dir().join(format!("qrs-windowplace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("window.json");
        let k = Kept {
            spot: Some(spot(300.0, 100.0, 1200.0, 700.0)),
            maximized: true,
            fullscreen: true,
        };
        std::fs::write(&file, serde_json::to_string(&k).unwrap()).unwrap();
        assert_eq!(load(&file), Some(k));
        std::fs::write(&file, "{\"spot\":").unwrap();
        assert_eq!(load(&file), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
