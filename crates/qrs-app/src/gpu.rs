//! Which graphics API the window draws with: new in quickRS (the Python app drew with pygame).
//!
//! wgpu's own choice on Windows is Vulkan first. Some Intel integrated-graphics drivers crash inside their Vulkan
//! driver (igvk64.dll) before the first frame, so the window flashes and the process is gone (a 0.1.0 user's report,
//! 2026-10-16). Windows draws with DirectX 12 instead, as RS and most games do. A start that dies before its
//! first frame leaves a marker behind, and the next start falls back to OpenGL. `QUICKRS_GPU` (or wgpu's own
//! `WGPU_BACKEND`): `dx12`, `vulkan`, `gl` or a comma list picks it by hand. Other systems keep wgpu's choice.
//!
//! A GPU lost while quickRS runs (a driver update or reset, D968) sets `lost`; `crash` saves and starts again. Each
//! loss is noted in the cache: a second within a minute starts on the next backend, a third stops.

use eframe::egui;
use eframe::egui_wgpu::{WgpuSetup, wgpu};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

static LOST: AtomicBool = AtomicBool::new(false);
/// The window is closing: dropping the device calls the lost callback too.
static CLOSING: AtomicBool = AtomicBool::new(false);
/// The backend (bits of `wgpu::Backends`) this run draws with.
static IN_USE: AtomicU32 = AtomicU32::new(0);

/// Two losses no further apart than this are one streak.
const STREAK_SECS: u64 = 60;

/// The marker a start writes before the window opens and removes once it has drawn, in the data folder's cache (in
/// %TEMP% every copy of quickRS read every other's, P61): the backends it used and its process id.
fn marker() -> PathBuf {
    qrs_library::paths::DataDir::locate().cache().join("gpu-starting")
}

/// What a marker says failed: nothing while the start that wrote it is still running (it may yet draw).
fn failed_start(marker: &str, alive: impl Fn(u32) -> bool) -> Option<wgpu::Backends> {
    let mut words = marker.split_whitespace();
    let bits = words.next().and_then(|s| s.parse::<u32>().ok());
    if words.next().and_then(|s| s.parse().ok()).is_some_and(&alive) {
        return None;
    }
    Some(bits.map_or(wgpu::Backends::DX12, wgpu::Backends::from_bits_truncate))
}

/// Another process with this id is running (asked on Windows only: the one place the marker is used).
fn running(pid: u32) -> bool {
    if pid == std::process::id() {
        return false;
    }
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let running = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
            let _ = CloseHandle(h);
            return running;
        }
    }
    false
}

/// The order Windows tries them in, one further on after each start that closed before drawing.
const WINDOWS_ORDER: [wgpu::Backends; 3] = [wgpu::Backends::DX12, wgpu::Backends::GL, wgpu::Backends::VULKAN];

/// The backends to try: by hand, else the one after the backend (`failed`) of a start that never drew, else this
/// system's default.
pub fn backends(env: Option<&str>, failed: Option<wgpu::Backends>) -> Option<wgpu::Backends> {
    if let Some(v) = env.map(str::trim).filter(|v| !v.is_empty()) {
        let b = wgpu::Backends::from_comma_list(&v.replace("opengl", "gl"));
        return (!b.is_empty()).then_some(b);
    }
    if !cfg!(windows) {
        return None;
    }
    let next = failed
        .and_then(|f| WINDOWS_ORDER.iter().position(|&b| b == f))
        .map_or(0, |i| (i + 1) % WINDOWS_ORDER.len());
    Some(WINDOWS_ORDER[next])
}

/// Sets the window's backends before it opens; call `drawn` every frame.
pub fn choose(opts: &mut eframe::NativeOptions) {
    let env = std::env::var("QUICKRS_GPU")
        .or_else(|_| std::env::var("WGPU_BACKEND"))
        .ok();
    let failed = std::fs::read_to_string(marker())
        .ok()
        .and_then(|s| failed_start(&s, running));
    // (two losses in a row: the backend they were on is left for the next one)
    let cache = qrs_library::paths::DataDir::locate().cache();
    let failed = failed.or_else(|| {
        std::fs::read_to_string(losses(&cache))
            .ok()
            .and_then(|s| lost_twice(&s, now()))
    });
    let Some(b) = backends(env.as_deref(), failed) else {
        return;
    };
    IN_USE.store(b.bits(), SeqCst);
    let _ = std::fs::create_dir_all(&cache);
    let _ = std::fs::write(marker(), format!("{} {}", b.bits(), std::process::id()));
    if let Some(f) = failed.filter(|_| env.is_none()) {
        crate::applog::write(&format!("graphics: trying {b:?} ({f:?} failed last time)"));
    }
    if let WgpuSetup::CreateNew(c) = &mut opts.wgpu_options.wgpu_setup {
        c.instance_descriptor.backends = b;
    }
}

/// The window is up: the adapter in the log, and the device watched for loss.
pub fn watch(cc: &eframe::CreationContext<'_>) {
    let Some(rs) = &cc.wgpu_render_state else {
        return;
    };
    let i = rs.adapter.get_info();
    IN_USE.store(wgpu::Backends::from(i.backend).bits(), SeqCst);
    crate::applog::write(&format!(
        "graphics: {:?} on {} ({:?}), driver {} {}",
        i.backend, i.name, i.device_type, i.driver, i.driver_info
    ));
    let ctx = cc.egui_ctx.clone();
    rs.device.set_device_lost_callback(move |reason, message| {
        if !CLOSING.load(SeqCst) {
            crate::applog::write(&format!("graphics: device lost ({reason:?}) {message}"));
            LOST.store(true, SeqCst);
            ctx.request_repaint();
        }
    });
    let ctx = cc.egui_ctx.clone();
    rs.device
        .on_uncaptured_error(std::sync::Arc::new(move |e: wgpu::Error| {
            crate::applog::write(&format!("graphics: wgpu error: {e}"));
            // (a validation error is a bug of ours: a crash, as wgpu's own handler makes it)
            if matches!(e, wgpu::Error::Validation { .. }) {
                panic!("wgpu error: {e}");
            }
            LOST.store(true, SeqCst);
            ctx.request_repaint();
        }));
}

/// The device is gone: quickRS saves and starts again.
pub fn lost() -> bool {
    LOST.load(SeqCst)
}

/// The window is closing: a lost device from here on is only the device being dropped.
pub fn closing() {
    CLOSING.store(true, SeqCst);
}

fn losses(cache: &Path) -> PathBuf {
    cache.join("gpu-lost")
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The loss file: when, how many in a row, and the backend's bits.
fn last_loss(text: &str) -> Option<(u64, u32, u32)> {
    let mut w = text.split_whitespace();
    Some((
        w.next()?.parse().ok()?,
        w.next()?.parse().ok()?,
        w.next()?.parse().ok()?,
    ))
}

/// The backend to leave: two or more losses in a row, the last one just now.
fn lost_twice(text: &str, now: u64) -> Option<wgpu::Backends> {
    let (at, streak, bits) = last_loss(text)?;
    (streak >= 2 && now.saturating_sub(at) <= STREAK_SECS).then(|| wgpu::Backends::from_bits_truncate(bits))
}

/// A loss noted at `now`: how many in a row it makes (a third means stop).
pub fn note_loss(cache: &Path) -> u32 {
    note_loss_at(cache, now())
}

fn note_loss_at(cache: &Path, now: u64) -> u32 {
    let last = std::fs::read_to_string(losses(cache))
        .ok()
        .and_then(|s| last_loss(&s));
    let streak = match last {
        Some((at, n, _)) if now.saturating_sub(at) <= STREAK_SECS => n.saturating_add(1),
        _ => 1,
    };
    let _ = std::fs::create_dir_all(cache);
    let _ = std::fs::write(losses(cache), format!("{now} {streak} {}", IN_USE.load(SeqCst)));
    // (this start drew, or its failure is what was just noted: the marker would only move on once more)
    let _ = std::fs::remove_file(cache.join("gpu-starting"));
    streak
}

/// Every frame: the second one means the first reached the screen, so this backend works and the next start uses
/// the usual one again.
pub fn drawn(ctx: &egui::Context) {
    static FRAMES: AtomicU32 = AtomicU32::new(0);
    match FRAMES.load(SeqCst) {
        0 => ctx.request_repaint(),
        1 => {
            let _ = std::fs::remove_file(marker());
        }
        _ => return,
    }
    FRAMES.fetch_add(1, SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::Backends as B;

    #[test]
    fn by_hand_wins() {
        assert_eq!(backends(Some("vulkan"), Some(B::DX12)), Some(B::VULKAN));
        assert_eq!(backends(Some("opengl"), None), Some(B::GL));
        assert_eq!(backends(Some("dx12,gl"), None), Some(B::DX12 | B::GL));
    }

    #[test]
    fn a_start_still_running_has_not_failed() {
        let gl = format!("{} 7", B::GL.bits());
        assert_eq!(failed_start(&gl, |_| false), Some(B::GL));
        assert_eq!(failed_start(&gl, |p| p == 7), None);
        // (a marker from before the process id, or a broken one)
        assert_eq!(failed_start(&B::GL.bits().to_string(), |_| true), Some(B::GL));
        assert_eq!(failed_start("", |_| true), Some(B::DX12));
        assert!(!running(std::process::id()));
    }

    #[test]
    fn moves_on_after_a_start_that_never_drew() {
        if cfg!(windows) {
            assert_eq!(backends(None, None), Some(B::DX12));
            assert_eq!(backends(None, Some(B::DX12)), Some(B::GL));
            assert_eq!(backends(None, Some(B::GL)), Some(B::VULKAN));
            assert_eq!(backends(None, Some(B::VULKAN)), Some(B::DX12));
            assert_eq!(backends(Some(" "), Some(B::DX12 | B::GL)), Some(B::DX12));
        } else {
            assert_eq!(backends(None, Some(B::DX12)), None);
        }
    }

    #[test]
    fn losses_in_a_row_switch_and_then_stop() {
        let d = tempfile::tempdir().unwrap();
        IN_USE.store(B::DX12.bits(), SeqCst);
        std::fs::write(d.path().join("gpu-starting"), "x").unwrap();
        assert_eq!(note_loss_at(d.path(), 1000), 1);
        assert!(!d.path().join("gpu-starting").exists());
        let read = || std::fs::read_to_string(losses(d.path())).unwrap();
        assert_eq!(
            lost_twice(&read(), 1002),
            None,
            "one loss: the same backend again"
        );
        assert_eq!(note_loss_at(d.path(), 1030), 2);
        assert_eq!(lost_twice(&read(), 1032), Some(B::DX12), "two: the next one");
        assert_eq!(lost_twice(&read(), 1200), None, "long ago: the usual one");
        // (each within a minute of the one before: the third stops, however far from the first)
        assert_eq!(note_loss_at(d.path(), 1085), 3);
        assert_eq!(note_loss_at(d.path(), 1200), 1, "a quiet minute starts again");
    }
}
