//! When the next frame is drawn (P54.39f, D632; paced to the screen in P61.26, D966). A frame comes:
//! - while something moves (the song playing, a count-in, a selection heard, a drag): on every refresh of the screen,
//!   or 144 a second by a timer on one faster than 185 Hz (`paced`, D1095);
//! - just after you did something (`AFTER_INPUT`): the same, so hover fades, scroll easing and toasts finish;
//! - while the guitar is heard (the tuner, note by note, the meters): `LIVE` (30 a second);
//! - otherwise `REST` (4 a second: a clock, a progress line, a background job finishing).
//!
//! It also says which moment a frame shows (`picture_ns`, D967).
//!
//! Anything that animates on its own still asks egui for its own frames as before.

use eframe::egui;
use qrs_audio::clock::now_ns;
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

/// The time between frames on a screen that doesn't say how fast it is: 144 a second.
pub const FRAME: Duration = Duration::from_micros(6_944);
/// After an input event, frames keep coming this long (animations a click or hover starts).
pub const AFTER_INPUT: Duration = Duration::from_millis(1_500);
/// The guitar heard while nothing else moves.
pub const LIVE: Duration = Duration::from_millis(33);
/// Nothing moving: a look now and then.
pub const REST: Duration = Duration::from_millis(250);
/// Which screen the window is on, how fast it is and where the power comes from are asked this often.
const LOOK: f64 = 0.5e9;

/// When the frame after one that began at `now` is due, `least` apart. A frame that came well before its turn (the
/// mouse moved, something eased) takes no turn: each used to move `due` on by one, so half a second of a drag on a
/// fast screen put the next frame a quarter of a second away, and the picture froze when the hand stopped (P62.3,
/// D1099).
fn next_due(due: f64, now: f64, least: f64) -> f64 {
    if due - now > least / 2.0 {
        due.min(now + least)
    } else {
        due.max(now - least) + least
    }
}

/// The screen's rate and when frames are due. Times are `now_ns` as f64 (exact to well under a microsecond
/// for years).
#[derive(Debug)]
struct Pacer {
    /// What the screen says it does (whole Hz on Windows: 239.76 reads 239).
    hz: Option<f64>,
    /// One refresh of it, or a turn of the timer.
    period: f64,
    /// When the next frame may begin.
    due: f64,
    /// The moment this frame shows, and what a refresh really is by the frames' own pace over `period`'s idea of it.
    picture: f64,
    trim: f64,
}

impl Pacer {
    const fn new() -> Pacer {
        Pacer {
            hz: None,
            period: 6.944e6,
            due: 0.0,
            picture: 0.0,
            trim: 0.0,
        }
    }

    /// The window is on a screen of `hz` (another one, or the same one set to another rate); None: the timer's.
    fn screen(&mut self, hz: Option<f64>) {
        let hz = hz.filter(|h| (20.0..=2000.0).contains(h));
        if hz != self.hz {
            self.hz = hz;
            self.period = hz.map_or(FRAME.as_nanos() as f64, |h| 1e9 / h);
            self.trim = 0.0;
        }
    }

    /// A frame begins at `now`. On every refresh presenting waits for the screen, which paces it: `due` only holds
    /// back a window whose presents don't wait (covered, off the screen), at a hair over the screen's rate.
    fn begin(&mut self, now: f64) {
        self.begin_picture(now);
        let least = match self.hz {
            Some(h) => 0.98e9 / (h + 1.0),
            None => self.period,
        };
        self.due = next_due(self.due, now, least);
    }

    /// `picture`: whole refreshes on from the last frame's, drawn gently towards the frames' real times.
    fn begin_picture(&mut self, now: f64) {
        let gap = now - self.picture;
        if self.hz.is_none() || gap.abs() > 100e6 {
            (self.picture, self.trim) = (now, 0.0);
            return;
        }
        let p = self.period * (1.0 + self.trim);
        // (each frame is shown for a refresh at least; not when frames come faster than any screen shows them)
        let k = (gap / p).round().max(if gap > -p / 2.0 { 1.0 } else { 0.0 });
        self.picture += k * p;
        let off = now - self.picture;
        // (0.12 ms a frame at most, too little to see; a stall's distance says little about the screen's rate)
        self.picture += (off * 0.05).clamp(-0.12e6, 0.12e6);
        self.trim = (self.trim + off.clamp(-1e6, 1e6) * 0.0006 / self.period).clamp(-0.02, 0.02);
    }
}

thread_local! {
    static PACER: RefCell<Pacer> = const { RefCell::new(Pacer::new()) };
    static FRAME_NR: Cell<u64> = const { Cell::new(u64::MAX) };
    static LOOKED: Cell<Option<f64>> = const { Cell::new(None) };
    static INPUT_AT: Cell<Option<Instant>> = const { Cell::new(None) };
    static LAST: Cell<LastFrame> = const {
        Cell::new(LastFrame { began: 0.0, ended: 0.0, own: 0.0, asked: None, said: 0 })
    };
}

/// At the start of every frame (`App::ui`): when it began, and whether the user did anything in it.
pub fn begin_frame(ctx: &egui::Context, frame: &eframe::Frame) {
    let active = ctx.input(|i| {
        !i.events.is_empty()
            || i.pointer.any_down()
            || i.pointer.is_moving()
            || i.smooth_scroll_delta != egui::Vec2::ZERO
    });
    if active {
        INPUT_AT.set(Some(Instant::now()));
    }
    // (a frame laid out twice is still one frame)
    let nr = ctx.cumulative_frame_nr();
    if FRAME_NR.replace(nr) == nr {
        return;
    }
    let now = now_ns() as f64;
    stalls(now, frame.info().cpu_usage.map(|s| s as f64 * 1e9));
    PACER.with_borrow_mut(|p| {
        if LOOKED.get().is_none_or(|t| now - t > LOOK) {
            LOOKED.set(Some(now));
            if let Some(w) = frame.winit_window() {
                let hz = w.current_monitor().and_then(|m| m.refresh_rate_millihertz());
                let battery = on_battery();
                p.screen(paced(hz.map(|h| h as f64 / 1000.0), battery));
            }
        }
        p.begin(now);
    });
}

/// The rate frames are paced to: a screen too fast to draw on every refresh (over 185 Hz; on battery over 151, no more
/// than the old cap of 144 drew) goes by the plain 144 a second timer instead (D1095). Placing frames between its
/// refreshes was right in simulation, but on the owner's 280 Hz screen quickRS flickered in the dark themes and
/// stuttered; that code went in P62.13 (D1109).
fn paced(hz: Option<f64>, battery: bool) -> Option<f64> {
    hz.filter(|&h| h <= if battery { 151.0 } else { 185.0 })
}

fn on_battery() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut s = SYSTEM_POWER_STATUS::default();
        // SAFETY: fills the struct it's given
        unsafe { GetSystemPowerStatus(&mut s) }.is_ok() && s.ACLineStatus == 0
    }
    #[cfg(not(windows))]
    false
}

/// The time between two frames while something moves (egui's guess of the next frame's length, so what eases by it
/// takes as long on every screen).
pub fn frame_secs() -> f32 {
    PACER.with_borrow(|p| p.period as f32 / 1e9)
}

/// The moment this frame shows (`now_ns`): a whole number of refreshes after the last frame's, so what moves by it
/// moves as evenly as the screen does, a late frame included. Everything in one picture that moves with the song goes
/// by this.
pub fn picture_ns() -> f64 {
    let picture = PACER.with_borrow(|p| p.picture);
    // (no frame has begun: a test drawing a page on its own)
    if picture > 0.0 { picture } else { now_ns() as f64 }
}

/// The last frame, for `stalls`: when it began and ended (ns), this thread's own CPU then, what the next was asked to
/// wait (ns; None: no page asked), and how many stalls the log has.
#[derive(Clone, Copy, Default)]
struct LastFrame {
    began: f64,
    ended: f64,
    own: f64,
    asked: Option<f64>,
    said: u32,
}

/// A frame this much later than it was asked for goes in the log.
const STALL: f64 = 40e6;
const STALLS_SAID: u32 = 300;

/// What a stall was, in words: working, the frame's own drawing and presenting, or not woken.
fn stall_words(gap: f64, ui: f64, paint: f64, own: f64) -> &'static str {
    if own > gap * 0.6 {
        "this thread was busy"
    } else if ui > gap * 0.5 {
        "waiting inside the page"
    } else if paint > gap * 0.5 {
        "waiting while drawing it"
    } else {
        "idle: not woken, or waiting for the screen"
    }
}

/// At the start of a frame at `now`: a late one is written down (moving or paused) with where the time went (P62.3: the owner's freezes
/// of 0.1 to 0.7 s left no trace, slow frames being logged only with QUICKRS_FRAMES).
fn stalls(now: f64, cpu: Option<f64>) {
    let mut l = LAST.get();
    if let Some(asked) = l.asked.take()
        && now - l.ended - asked > STALL
        && l.said < STALLS_SAID
    {
        l.said += 1;
        let (gap, ui) = (now - l.began, l.ended - l.began);
        let paint = (cpu.unwrap_or(0.0) - ui).max(0.0);
        let own = (crate::perf::own_ms() - l.own) * 1e6;
        crate::applog::write(&format!(
            "stall: {:.0} ms between two frames ({}): the page {:.1}, drawing {:.1}, own CPU {:.1}, asked to wait {:.1}, last touched {} ms ago",
            gap / 1e6,
            stall_words(gap, ui, paint, own),
            ui / 1e6,
            paint / 1e6,
            own / 1e6,
            asked / 1e6,
            since_input().as_millis().min(99_999),
        ));
    }
    l.began = now;
    l.ended = now;
    l.own = crate::perf::own_ms();
    LAST.set(l);
}

/// Dropped at the end of the page (`App::ui`).
pub struct EndFrame;

impl Drop for EndFrame {
    fn drop(&mut self) {
        let mut l = LAST.get();
        l.ended = now_ns() as f64;
        LAST.set(l);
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

/// Ask for the next frame by `wait`. A frame "now" waits for its place on the screen's beat.
#[track_caller]
pub fn request(ctx: &egui::Context, m: Motion) {
    let w = wait(m, since_input());
    if w.is_zero() {
        request_moving(ctx);
    } else {
        asked(w.as_nanos() as f64);
        request_after(ctx, w);
    }
}

/// The next frame was asked for in `wait` (ns): the soonest asked counts.
fn asked(wait: f64) {
    let mut l = LAST.get();
    l.asked = Some(l.asked.map_or(wait, |a| a.min(wait)));
    LAST.set(l);
}

/// The next frame at its place on the screen's beat (for anything that moves every frame).
#[track_caller]
pub fn request_moving(ctx: &egui::Context) {
    let due = PACER.with_borrow(|p| p.due);
    let wait = (due - now_ns() as f64).max(0.0);
    asked(wait);
    request_after(ctx, Duration::from_nanos(wait as u64));
}

/// The next frame in `wait`, as asked. (egui takes its predicted frame time off every delay so as not to overshoot:
/// put back here, or a short delay means "now" and the pacing and the 30 a second do nothing.)
#[track_caller]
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
    }

    /// D1099: frames that something else asks for (a mouse on a 280 Hz screen) don't push the next one away, and
    /// the timer alone still gives 144 a second.
    #[test]
    fn extra_frames_dont_put_the_next_one_off() {
        for hz in [None, Some(144.0), Some(60.0)] {
            let mut p = Pacer::new();
            p.screen(hz);
            let mut now = 1e9;
            for _ in 0..1400 {
                p.begin(now);
                assert!(
                    p.due - now <= 1.5 * p.period,
                    "{hz:?}: next in {} ms",
                    (p.due - now) / 1e6
                );
                now += 1e9 / 280.0;
            }
        }
        let mut p = Pacer::new();
        let (mut now, start) = (1e9, 1e9);
        for k in 0..1440 {
            p.begin(now);
            // (woken a little late each time, as Windows does)
            now = p.due.max(now) + [0.0, 0.4e6, 0.9e6][k % 3];
        }
        let rate = 1440.0 / ((now - start) / 1e9);
        assert!((rate - 144.0).abs() < 1.0, "{rate}");
    }

    #[test]
    fn a_stall_says_where_the_time_went() {
        assert_eq!(stall_words(100.0, 90.0, 0.0, 88.0), "this thread was busy");
        assert_eq!(stall_words(100.0, 90.0, 0.0, 3.0), "waiting inside the page");
        assert_eq!(stall_words(100.0, 2.0, 95.0, 3.0), "waiting while drawing it");
        assert!(stall_words(100.0, 2.0, 1.0, 3.0).starts_with("idle"));
    }

    /// D1095: a fast screen is drawn by the timer, 144 a second, and the moment shown is the real one.
    #[test]
    fn a_fast_screen_goes_by_the_timer() {
        for hz in [200.0, 239.0, 280.0, 360.0] {
            assert_eq!(paced(Some(hz), false), None, "{hz} Hz");
            let mut p = Pacer::new();
            p.screen(paced(Some(hz), false));
            let (start, mut now) = (5e9, 5e9);
            for i in 0..1440 {
                p.begin(now);
                assert_eq!(p.picture, now);
                now = p.due.max(now + 2e6) + (i % 3) as f64 * 0.1e6;
            }
            let fps = 1440.0 / ((now - start) / 1e9);
            assert!((140.0..=144.5).contains(&fps), "{hz} Hz: {fps}");
        }
        for hz in [59.0, 60.0, 144.0, 165.0] {
            assert_eq!(paced(Some(hz), false), Some(hz));
        }
        // (on battery a little slower a screen is too fast)
        assert_eq!(paced(Some(144.0), true), Some(144.0));
        assert_eq!(paced(Some(165.0), true), None);
        assert_eq!(paced(None, false), None);
    }

    /// Even numbers from 0 to 1 (xorshift).
    struct Dice(u64);
    impl Dice {
        fn roll(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// `n` frames on a screen that says it does `said` Hz and does `real`: a timer up to 0.3 ms late, work of
    /// 2.6 to 3.4 ms (and `late(i)` more), two frames queued at most, each shown at the first free refresh after it's
    /// ready. Which refresh showed each frame, when each began, and `picture`.
    fn play(said: f64, real: f64, n: usize, late: impl Fn(usize) -> f64) -> Vec<(i64, f64, f64)> {
        let (r, mut dice) = (1e9 / real, Dice(7));
        // (the screen's beat has nothing to do with the clock's zero)
        let phase = 0.37 * r;
        let mut p = Pacer::new();
        p.screen(Some(said));
        let mut now = 5e9;
        let mut out: Vec<(i64, f64, f64)> = Vec::new();
        for i in 0..n {
            p.begin(now);
            let ready = now + 2.6e6 + dice.roll() * 0.8e6 + late(i);
            let last = out.last().map_or(0, |o| o.0);
            let v = (((ready - phase) / r).floor() as i64 + 1).max(last + 1);
            // (no buffer free until the frame before the last is on screen)
            let free = out.last().map_or(0.0, |o| o.0 as f64 * r + phase);
            out.push((v, now, p.picture));
            now = ready.max(free).max(p.due) + 0.02e6 + dice.roll() * 0.28e6;
        }
        out
    }

    /// How many frames weren't up for exactly one refresh.
    fn odd(frames: &[(i64, f64, f64)]) -> usize {
        frames.windows(2).filter(|w| w[1].0 - w[0].0 != 1).count()
    }

    /// D966: no frame stays up longer or shorter than the others, for a minute, on any screen drawn at every
    /// refresh, also when it isn't quite the rate it says (Windows says 59 for 59.94).
    #[test]
    fn frames_last_equally_long() {
        for (said, real) in [
            (60.0, 60.0),
            (59.0, 59.94),
            (75.0, 74.97),
            (120.0, 119.88),
            (144.0, 143.98),
            (165.0, 164.96),
        ] {
            let f = play(said, real, (60.0 * real) as usize, |_| 0.0);
            let warm = f.len() / 60;
            assert_eq!(odd(&f[warm..]), 0, "{said} Hz ({real})");
        }
    }

    /// One late frame costs its own delay and no more: the beat goes on where it was.
    #[test]
    fn a_late_frame_leaves_the_beat() {
        let f = play(144.0, 144.0, 2000, |i| if i == 1000 { 12e6 } else { 0.0 });
        assert_eq!(odd(&f[500..1000]), 0);
        assert!(odd(&f[1000..]) <= 4, "{}", odd(&f[1000..]));
        assert_eq!(odd(&f[1005..]), 0);
    }

    /// A window whose presents don't wait (covered, off the screen) isn't drawn faster than its screen.
    #[test]
    fn a_window_that_never_waits_is_held_to_the_screens_rate() {
        for (hz, most) in [(Some(60.0), 63.0), (Some(165.0), 170.0), (None, 144.5)] {
            let mut p = Pacer::new();
            p.screen(hz);
            let mut now = 5e9;
            for _ in 0..1000 {
                p.begin(now);
                now = p.due.max(now + 1e6);
            }
            let fps = 1000.0 / ((now - 5e9) / 1e9);
            assert!(fps < most, "{hz:?}: {fps}");
        }
    }

    /// Another screen: its rate at once.
    #[test]
    fn a_move_to_another_screen() {
        let mut p = Pacer::new();
        p.screen(Some(144.0));
        p.begin(1e9);
        p.screen(Some(60.0));
        assert!((p.period - 1e9 / 60.0).abs() < 1.0);
        p.screen(None);
        assert!((p.period - FRAME.as_nanos() as f64).abs() < 1.0);
    }

    /// D967: the moment shown moves on by whole refreshes however unevenly the frames began, late ones included,
    /// and stays with the real time.
    #[test]
    fn the_moment_shown_moves_by_whole_refreshes() {
        for (said, real) in [(60.0, 60.0), (59.0, 59.94), (144.0, 143.98)] {
            let r = 1e9 / real;
            let f = play(said, real, 3000, |i| if i % 500 == 499 { 9e6 } else { 0.0 });
            for w in f[600..].windows(2) {
                let step = w[1].2 - w[0].2;
                let off = step - (step / r).round() * r;
                assert!(off.abs() < 0.2e6, "{said} Hz: a step of {} ms", step / 1e6);
                assert!(step > r / 2.0);
                // (after a stall frames begin in a rush and queue: each is still shown a refresh after the last)
                let ahead = (w[1].2 - w[1].1) / r;
                assert!(
                    ahead > -0.6 && ahead < 1.6,
                    "{said} Hz: {ahead} refreshes from the clock"
                );
            }
        }
    }
}
