//! The door the amp room was opened by (PLAN.md P63.7): Back says where it goes, and goes there. New code (no Python
//! source).
//!
//! The page behind the room isn't touched while the room is open, so a list is still where it was left; what the door
//! has to know is its name, and, for a page that was closed to come here (Settings), which one to open again.

use std::time::{Duration, Instant};

use eframe::egui::{Painter, Rect};

use super::look;

/// Where the room was opened from.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Door {
    #[default]
    Home,
    /// A list of the library, by its name ("All songs").
    Library(String),
    /// A song, held at a bar (None: before its first, or it has none).
    Song { title: String, bar: Option<i32> },
    /// A page of Settings, over whatever was under it.
    Settings(&'static str),
}

impl Door {
    /// What Back says.
    pub fn back(&self) -> String {
        match self {
            Door::Home => "Back to Home".into(),
            Door::Library(list) => format!("Back to {list}"),
            Door::Song { title, bar: Some(n) } => format!("Back to {title}, bar {n}"),
            Door::Song { title, bar: None } => format!("Back to {title}"),
            Door::Settings(_) => "Back to Settings".into(),
        }
    }
}

/// The dark between two pages: the one you leave goes down into it, the next comes up out of it (journey.md: 320 ms in,
/// 200 ms out; with less motion 90 ms). Nothing slides.
#[derive(Clone, Copy, Debug)]
pub struct Dim {
    since: Instant,
    secs: f32,
    from: f32,
    to: f32,
    /// The old page, going dim before the room is there.
    pub arriving: bool,
    /// The room, going dark.
    pub leaving: bool,
}

impl Dim {
    fn new(calm: bool, secs: f32, from: f32, to: f32) -> Dim {
        Dim {
            since: Instant::now(),
            secs: if calm { 0.5 * look::CALM } else { secs },
            from,
            to,
            arriving: false,
            leaving: false,
        }
    }

    /// The page the room is opened from.
    pub fn arriving(calm: bool) -> Dim {
        Dim {
            arriving: true,
            ..Dim::new(calm, 0.1, 0.0, 0.65)
        }
    }

    /// The room, once it's there. (Its lamps come up by themselves: `Light::arrive`.)
    pub fn shown(calm: bool) -> Dim {
        Dim::new(calm, 0.22, 0.65, 0.0)
    }

    pub fn leaving(calm: bool) -> Dim {
        Dim {
            leaving: true,
            ..Dim::new(calm, 0.1, 0.0, 0.8)
        }
    }

    /// The page that's back.
    pub fn returning(calm: bool) -> Dim {
        Dim::new(calm, 0.1, 0.8, 0.0)
    }

    pub fn over(&self) -> bool {
        self.left().is_zero()
    }

    pub fn left(&self) -> Duration {
        Duration::from_secs_f32(self.secs).saturating_sub(self.since.elapsed())
    }

    /// How dark it is `at` seconds on.
    fn dark(&self, at: f32) -> f32 {
        let k = (at / self.secs.max(1e-3)).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * k
    }

    /// Over the page in `r`; and a frame more is asked for.
    pub fn draw(&self, p: &Painter, r: Rect) {
        let k = self.dark(self.since.elapsed().as_secs_f32());
        p.rect_filled(r, 0.0, look::PAGE.gamma_multiply(k));
        p.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn back_says_where_it_goes() {
        let song = |bar| Door::Song {
            title: "Reptilia".into(),
            bar,
        };
        let says = [
            (Door::default(), "Back to Home"),
            (Door::Library("All songs".into()), "Back to All songs"),
            (song(Some(18)), "Back to Reptilia, bar 18"),
            (song(None), "Back to Reptilia"),
            (Door::Settings("tone"), "Back to Settings"),
        ];
        for (d, s) in says {
            assert_eq!(d.back(), s);
        }
    }

    /// 320 ms in and 200 ms out, one dark going into the other; with less motion no longer than 90 ms each way.
    #[test]
    fn the_light_between_the_pages_is_short_and_has_no_step() {
        let ways = |calm| {
            [
                (Dim::arriving(calm), Dim::shown(calm)),
                (Dim::leaving(calm), Dim::returning(calm)),
            ]
        };
        for ((a, b), secs) in ways(false).into_iter().zip([0.32, 0.2]) {
            assert!((a.secs + b.secs - secs).abs() < 1e-3);
            assert_eq!((a.dark(0.0), a.dark(9.0), b.dark(9.0)), (0.0, b.dark(0.0), 0.0));
        }
        for (a, b) in ways(true) {
            assert!(a.secs + b.secs <= 0.0901);
        }
    }
}
