//! The PC's sleep and waking (D970; new in quickRS): Windows says so on a thread of its own, the app's frame acts
//! (`app_recover`): the song pauses with its takes saved, and on waking the sound devices are opened again after a
//! moment (they come back late).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::time::Duration;

use eframe::egui;

/// How long after waking the devices are opened.
const SETTLE_MS: u64 = 1000;

static SUSPEND: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
/// When the PC woke (ms since the app started; 0: nothing to do).
static WOKE: AtomicU64 = AtomicU64::new(0);
static CTX: OnceLock<egui::Context> = OnceLock::new();

fn now_ms() -> u64 {
    (crate::applog::since_start_ms() as u64).max(1)
}

#[cfg_attr(not(windows), allow(dead_code))] // (only Windows says so, and drive mode)
fn repaint() {
    if let Some(c) = CTX.get() {
        c.request_repaint();
    }
}

/// The PC is going to sleep (Windows, or drive mode's `sleep`).
#[cfg_attr(not(windows), allow(dead_code))] // (only Windows says so, and drive mode)
pub fn suspend() {
    PAUSED.store(false, SeqCst);
    SUSPEND.store(true, SeqCst);
    repaint();
}

/// It woke (Windows, or drive mode's `wake`).
#[cfg_attr(not(windows), allow(dead_code))] // (only Windows says so, and drive mode)
pub fn resume() {
    WOKE.store(now_ms(), SeqCst);
    repaint();
}

/// Once after `suspend`.
pub fn suspending() -> bool {
    SUSPEND.swap(false, SeqCst)
}

/// The app has paused and saved.
pub fn paused() {
    PAUSED.store(true, SeqCst);
}

/// Once, `SETTLE_MS` after waking.
pub fn woke(ctx: &egui::Context) -> bool {
    let at = WOKE.load(SeqCst);
    if at == 0 {
        return false;
    }
    let left = (at + SETTLE_MS).saturating_sub(now_ms());
    if left > 0 {
        ctx.request_repaint_after(Duration::from_millis(left));
        return false;
    }
    WOKE.compare_exchange(at, 0, SeqCst, SeqCst).is_ok()
}

#[cfg(windows)]
unsafe extern "system" fn on_power(
    _context: *const core::ffi::c_void,
    kind: u32,
    _setting: *const core::ffi::c_void,
) -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND};
    if kind == PBT_APMSUSPEND {
        suspend();
        // (Windows allows about 2 s: give the frame time to save)
        for _ in 0..150 {
            if PAUSED.load(SeqCst) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    } else if kind == PBT_APMRESUMEAUTOMATIC {
        resume();
    }
    0
}

/// Ask to be told (Windows; elsewhere the devices' own watchdog carries on).
pub fn watch(ctx: &egui::Context) {
    let _ = CTX.set(ctx.clone());
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Power::{
            DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PowerRegisterSuspendResumeNotification,
        };
        use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;
        // (kept for the life of the process, as the registration is)
        let p = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(on_power),
            Context: std::ptr::null_mut(),
        }));
        let mut handle = std::ptr::null_mut();
        let r = PowerRegisterSuspendResumeNotification(
            DEVICE_NOTIFY_CALLBACK,
            HANDLE(std::ptr::from_mut(p).cast()),
            &mut handle,
        );
        if r.0 != 0 {
            crate::applog::write(&format!("sleep: not told of sleep (error {})", r.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waking_is_acted_on_once_and_after_a_moment() {
        let ctx = egui::Context::default();
        assert!(!woke(&ctx));
        resume();
        assert!(!woke(&ctx), "not at once");
        WOKE.store(1, SeqCst);
        crate::applog::mark_start();
        std::thread::sleep(Duration::from_millis(SETTLE_MS + 50));
        assert!(woke(&ctx));
        assert!(!woke(&ctx), "once");
        suspend();
        assert!(suspending() && !suspending());
    }
}
