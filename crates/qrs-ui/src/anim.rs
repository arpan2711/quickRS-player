//! Small animation helpers for subtle motion (port of rsplay/anim.py). `smooth` eases a named value toward a
//! target every frame (frame-rate independent exponential approach): hover fades, expanding rows, tiles sliding,
//! a segmented control's key gliding across. Asks egui for another frame while anything is still moving.
//! With Windows' animation effects off (Settings > Accessibility > Visual effects) nothing eases: fades are cuts and
//! slides jump (D936). Meters, the playhead and the highway are data, don't come through here, and keep moving.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::Hash;

/// Hover / press feedback (seconds).
pub const FAST: f32 = 0.09;
/// Expand / collapse, tiles settling after a drag.
pub const MEDIUM: f32 = 0.16;

/// Every time constant is this much shorter. On a fast screen things used to move about 2.4 times too fast (egui took
/// each frame for a 60th of a second, until D966); at their written times they'd now feel slow to anyone used to that.
/// A slide of 0.05 is 95% there in about 0.1 s, on every screen.
const PACE: f32 = 0.65;

thread_local! {
    static VALUES: RefCell<HashMap<u64, f32>> = RefCell::new(HashMap::new());
    /// (animations are on, the window had focus): read at start and each time the window gets focus back.
    static MOTION: Cell<Option<(bool, bool)>> = const { Cell::new(None) };
}

/// Whether values ease to their targets now.
fn animates(focused: bool) -> bool {
    let (on, was) = match MOTION.get() {
        Some((on, was)) if was || !focused => (on, was),
        _ => (system_animates(), true),
    };
    MOTION.set(Some((on, focused && was || focused)));
    on
}

/// Windows' "animation effects" (`SPI_GETCLIENTAREAANIMATION`); on when it can't be read, elsewhere, and in tests (so
/// they don't depend on the PC's setting).
fn system_animates() -> bool {
    #[cfg(all(windows, not(test)))]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn SystemParametersInfoW(action: u32, param: u32, data: *mut std::ffi::c_void, ini: u32) -> i32;
        }
        let mut on: i32 = 1;
        // SAFETY: the action writes one BOOL through `data`, which points at one.
        let ok = unsafe { SystemParametersInfoW(0x1042, 0, (&raw mut on).cast(), 0) };
        ok == 0 || on != 0
    }
    #[cfg(not(all(windows, not(test))))]
    true
}

/// Move `key` toward `target` with time constant `tau` (times `PACE`: about 95% of the way in 2 tau). The first call starts at
/// `start` (or the target, so nothing animates on first sight).
pub fn smooth(ctx: &egui::Context, key: impl Hash, target: f32, tau: f32, start: Option<f32>) -> f32 {
    let k = crate::paint::key_of(key);
    let (dt, focused) = ctx.input(|i| (i.stable_dt.min(0.1), i.focused));
    let moves = animates(focused);
    VALUES.with(|m| {
        let mut m = m.borrow_mut();
        let v = m.entry(k).or_insert(start.unwrap_or(target));
        let f = if dt > 0.0 {
            1.0 - (-dt / (tau * PACE).max(1e-4)).exp()
        } else {
            0.0
        };
        *v += (target - *v) * f;
        if !moves || (target - *v).abs() < 0.25 / 255.0 {
            *v = target;
        } else {
            ctx.request_repaint();
        }
        *v
    })
}

/// Forget a value (it starts afresh next time).
pub fn forget(key: impl Hash) {
    let k = crate::paint::key_of(key);
    VALUES.with(|m| m.borrow_mut().remove(&k));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// D936: with animation effects off every step is the whole way.
    #[test]
    fn reduced_motion_jumps() {
        let ctx = egui::Context::default();
        let step = |name: &str, target: f32| {
            let mut got = 0.0;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                got = smooth(ui.ctx(), name, target, 0.05, Some(0.0));
            });
            out.textures_delta.clear();
            got
        };
        MOTION.set(Some((true, true)));
        assert!(step("eases", 1.0) < 1.0);
        MOTION.set(Some((false, true)));
        assert_eq!(step("jumps", 1.0), 1.0);
        assert_eq!(step("jumps", -3.0), -3.0);
        assert_eq!(step("eases", 1.0), 1.0);
        MOTION.set(None);
    }
}
