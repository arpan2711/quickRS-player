//! When the next frame is drawn (P54.39f, D632). The player used to ask for a frame every frame, playing or paused,
//! so a 280 Hz screen drew 280 frames a second of a paused song. Now a frame comes:
//! - while something moves (the song playing, a count-in, a selection heard, a drag): every frame, but no faster
//!   than `FRAME` (144 a second; vsync rounds it to the screen's rate below that);
//! - just after you did something (`AFTER_INPUT`): the same, so hover fades, scroll easing and toasts finish;
//! - while the guitar is heard (the tuner, note by note, the meters): `LIVE` (30 a second);
//! - otherwise `REST` (4 a second: a clock, a progress line, a background job finishing).
//!
//! Anything that animates on its own still asks egui for its own frames as before.

use eframe::egui;
use std::cell::Cell;
use std::time::{Duration, Instant};

/// The fastest the app draws while something moves: 144 frames a second.
pub const FRAME: Duration = Duration::from_micros(6_944);
/// After an input event, frames keep coming this long (animations a click or hover starts).
pub const AFTER_INPUT: Duration = Duration::from_millis(1_500);
/// The guitar heard while nothing else moves.
pub const LIVE: Duration = Duration::from_millis(33);
/// Nothing moving: a look now and then.
pub const REST: Duration = Duration::from_millis(250);
/// What drawing a frame costs after the UI (tessellation, the GPU, presenting), taken off the wait so the frame
/// rate lands near `FRAME` rather than `FRAME` plus that.
const PAINT: Duration = Duration::from_micros(500);

thread_local! {
    static FRAME_AT: Cell<Option<Instant>> = const { Cell::new(None) };
    static INPUT_AT: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// At the start of every frame (`App::ui`): when it began, and whether the user did anything in it.
pub fn begin_frame(ctx: &egui::Context) {
    let now = Instant::now();
    FRAME_AT.set(Some(now));
    let active = ctx.input(|i| {
        !i.events.is_empty()
            || i.pointer.any_down()
            || i.pointer.is_moving()
            || i.smooth_scroll_delta != egui::Vec2::ZERO
    });
    if active {
        INPUT_AT.set(Some(now));
    }
}

/// How long since the user last did something (forever when never).
pub fn since_input() -> Duration {
    INPUT_AT.get().map_or(Duration::MAX, |t| t.elapsed())
}

/// What the screen shows, for `wait`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Motion {
    /// The song (or a count-in, a selection heard, a drag) moves every frame.
    pub moving: bool,
    /// The guitar is heard (meters, the tuner, note by note).
    pub live: bool,
}

/// How long until the next frame, for what is on screen and how long ago the user did something.
pub fn wait(m: Motion, since_input: Duration) -> Duration {
    if m.moving || since_input < AFTER_INPUT {
        Duration::ZERO
    } else if m.live {
        LIVE
    } else {
        REST
    }
}

/// Ask for the next frame by `wait`. A frame "now" is held to `FRAME` after this frame began, so a fast screen
/// isn't drawn faster than 144 times a second.
pub fn request(ctx: &egui::Context, m: Motion) {
    let w = wait(m, since_input());
    if w.is_zero() {
        request_moving(ctx);
    } else {
        request_after(ctx, w);
    }
}

/// The next frame as soon as `FRAME` allows (for anything that moves every frame).
pub fn request_moving(ctx: &egui::Context) {
    let spent = FRAME_AT.get().map_or(Duration::ZERO, |t| t.elapsed());
    let wait = FRAME.saturating_sub(spent + PAINT);
    if wait.is_zero() {
        ctx.request_repaint();
    } else {
        request_after(ctx, wait);
    }
}

/// The next frame in `wait`, as asked. (egui takes its predicted frame time, 1/60 s, off every delay so as not to
/// overshoot: put back here, or anything under 17 ms means "now" and the 144 cap and the 30 a second do nothing.)
pub fn request_after(ctx: &egui::Context, wait: Duration) {
    let predicted = ctx.input(|i| i.predicted_dt).clamp(0.0, 0.05);
    ctx.request_repaint_after(wait + Duration::from_secs_f32(predicted));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P54.39f (D632): a paused song with nothing happening is drawn 4 times a second, not every frame; playing or
    /// just touched, every frame; the guitar heard, 30 a second.
    #[test]
    fn frames_come_only_while_something_moves() {
        let idle = Duration::from_secs(10);
        let still = Motion::default();
        assert_eq!(wait(still, idle), REST);
        assert_eq!(wait(Motion { live: true, ..still }, idle), LIVE);
        assert_eq!(
            wait(
                Motion {
                    moving: true,
                    ..still
                },
                idle
            ),
            Duration::ZERO
        );
        assert_eq!(wait(still, Duration::from_millis(200)), Duration::ZERO);
        assert_eq!(wait(still, Duration::MAX), REST);
        // the cap: 144 frames a second at most
        assert!((1.0 / FRAME.as_secs_f64() - 144.0).abs() < 0.1);
    }
}
