//! quickRS desktop app.
//!
//!   quickrs                      the app
//!   quickrs --silent             the app on no sound devices (nothing is heard)
//!   quickrs --gallery            the component gallery (a debug screen; builds with the `shots` feature)
//!   quickrs --screenshots DIR    render the screens in every theme to PNGs in DIR, then quit (`shots` builds)
//!   quickrs --pdf SONG OUT.pdf   a song's tab as a PDF ([--part NAME] [--score tab|both|staff] [--png DIR])
//!           [--size 1440x900]    (physical pixels)
//!   quickrs --after-update PID   (the updater's restart: waits for the old app to close, P20.1)
//!   quickrs --resume FILE        (a new dev build swapped in: opens where the old one was, D67; dev builds only)
//!   quickrs --version
//!   quickrs --selftest [--screen 1366x768] [--songs DIR]   a first start on a fresh data folder (setup, then a song
//!                                in the player) at a simulated screen, checked for text drawn blank; exit 0 = passed
//!                                (0.6.0 QA, D697; tools/release-check.py runs it on the downloads)
//!   quickrs --screen WxH         a screen of WxH pixels, simulated: the first window opens at it and fits to it (D697)

// release builds are a windowed app (no console window); messages for the command line reach the terminal it
// was started from (see `attach_console`)
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ampbutton;
mod app;
mod applog;
mod awake;
mod backdrop;
mod calibrate;
mod captures;
mod chrome;
mod convert;
mod covers;
mod devstatus;
// (dev builds only: the shared builds have no `shots`, so a user's exe never swaps itself; round-3 E7, D622)
#[cfg(feature = "shots")]
mod devswap;
mod dialogs;
mod downloads;
#[cfg(feature = "shots")]
mod drive;
#[cfg(feature = "shots")]
mod gallery;
mod gearindex;
mod gpu;
mod guitar_setup;
mod home;
mod instance;
mod keyfile;
#[cfg(feature = "shots")]
mod layoutcheck;
mod library;
mod listen;
mod loading;
mod namcheck;
mod notewidget;
mod pdf;
mod pedalboard;
mod pedalfaces;
mod picks;
mod playcheck;
mod player;
mod preview;
mod recording;
mod repaint;
mod room;
mod settings;
mod setup;
mod shortcut;
#[cfg(feature = "shots")]
mod shotclock;
#[cfg(feature = "shots")]
mod shots;
#[cfg(feature = "shots")]
mod songtones;
mod state;
mod timing_cal;
mod tones;
mod transport;
mod update;
mod whatsnew;
// (without the `shots` feature: the harness's few calls from ordinary code, as nothing; D445)
#[cfg(not(feature = "shots"))]
mod shots_off;
#[cfg(not(feature = "shots"))]
use shots_off::{drive, layoutcheck, shotclock};

/// The window's icon, 256 px (also Linux's app-menu entry's, shortcut.rs).
pub const ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/rsplay-256.png");

fn icon() -> egui::IconData {
    match image::load_from_memory(ICON_PNG) {
        Ok(img) => {
            let img = img.to_rgba8();
            egui::IconData {
                width: img.width(),
                height: img.height(),
                rgba: img.into_raw(),
            }
        }
        Err(_) => egui::IconData::default(),
    }
}

use eframe::egui;

/// The window's first size, as the Python app opens it: 80% of the primary desktop, in whole pixels
/// (`int(desk * 0.8)`), given to eframe as points (with Windows at 125%, 2560 x 1440 pixels open a 2048 x 1152
/// pixel window, which is 1638.4 x 921.6 points). Elsewhere the window opens at 1440 x 900 points and its first
/// frames fit it to the screen once egui knows it (`QuickRs::fit_to_screen`, the same 80%).
fn first_size() -> [f32; 2] {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Graphics::Gdi::{
            DESKTOPHORZRES, DESKTOPVERTRES, GetDC, GetDeviceCaps, ReleaseDC,
        };
        use windows::Win32::UI::HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
        };
        // (winit makes the process DPI-aware too, later; until then the system DPI would read as 96)
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let dc = GetDC(None);
        let (w, h) = (
            GetDeviceCaps(Some(dc), DESKTOPHORZRES),
            GetDeviceCaps(Some(dc), DESKTOPVERTRES),
        );
        ReleaseDC(None, dc);
        let scale = GetDpiForSystem() as f32 / 96.0;
        if w > 0 && h > 0 && scale > 0.0 {
            let (pw, ph) = ((w as f32 * 0.8).floor(), (h as f32 * 0.8).floor());
            return [pw / scale, ph / scale];
        }
    }
    [1440.0, 900.0]
}

/// A windowed exe started from a terminal with arguments: print to that terminal.
fn attach_console() {
    #[cfg(all(windows, not(debug_assertions)))]
    unsafe {
        use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// The dev-only commands that run with no window (builds with the `shots` feature): `--nam-check DIR [N]`,
/// `--song-tones DIR`, `--nam-calibrate`. None when the arguments ask for none of them.
#[cfg(feature = "shots")]
fn dev_command() -> Option<anyhow::Result<()>> {
    // (P33.7: the NAM picker checked on the library, no window)
    let argv: Vec<String> = std::env::args().collect();
    if let Some(i) = argv.iter().position(|a| a == "--nam-check") {
        let out = argv.get(i + 1).map(String::as_str).unwrap_or("nam-check");
        let n = argv.get(i + 2).and_then(|s| s.parse().ok()).unwrap_or(60);
        return Some(namcheck::run(std::path::Path::new(out), n));
    }
    // (P38.2: every song tone in the library on our models and with NAM, no window)
    if let Some(i) = argv.iter().position(|a| a == "--song-tones") {
        let out = argv.get(i + 1).map(String::as_str).unwrap_or("song-tones");
        return Some(songtones::run(std::path::Path::new(out)));
    }
    if argv.iter().any(|a| a == "--nam-calibrate") {
        let data = qrs_library::paths::DataDir::locate();
        captures::init_quiet(&data.root, &qrs_library::Config::load(data.config()));
        let n = namcheck::calibrate(true);
        println!("nam-calibrate: {n} trims measured");
        return Some(Ok(()));
    }
    None
}

fn main() -> anyhow::Result<()> {
    // (the ASIO helper, run by quickRS itself, exits here; issue #1, D186)
    qrs_audio::backend::asio_helper();
    applog::mark_start();
    // the self-test never touches the owner's data: a fresh folder unless QUICKRS_DATA names one (D697)
    if std::env::args().any(|a| a == "--selftest") && std::env::var_os("QUICKRS_DATA").is_none() {
        let dir = std::env::temp_dir().join(format!("quickrs-selftest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        // SAFETY: nothing else runs yet (no threads started), so nothing reads the environment meanwhile
        unsafe { std::env::set_var("QUICKRS_DATA", &dir) };
    }
    // the log from the start, so a window that never opens still leaves a reason (P28.3)
    applog::init(qrs_library::paths::DataDir::locate().cache());
    if std::env::args().len() > 1 {
        attach_console();
    }
    #[cfg(feature = "shots")]
    if let Some(r) = dev_command() {
        return r;
    }
    // (P54.22: a song's part as a PDF of its tab, no window)
    let argv: Vec<String> = std::env::args().collect();
    if argv.iter().any(|a| a == "--pdf") {
        return player::tab_pdf_cli(&argv);
    }
    let args = app::Args::parse(std::env::args().skip(1))?;
    // a new dev build swapped in (D67): where the old one was
    #[cfg(feature = "shots")]
    let args = app::Args {
        resumed: args.resume.as_deref().and_then(devswap::take_resume),
        ..args
    };
    // started again by the updater: once the old app has closed, its leftovers go (P20.1)
    if let Some(pid) = args.after_update {
        update::wait_for_exit(pid);
    }
    update::cleanup_this();
    // one quickRS per data folder (P54.39c, D595): a second start brings the first forward and exits. A restart
    // (update, dev build, restore) waits a little for the old one to let go
    let _guard = if instance::guarded(args.screenshots.is_some(), args.gallery, drive::on()) {
        let data = qrs_library::paths::DataDir::locate();
        let wait = std::time::Duration::from_secs(if args.after_update.is_some() { 5 } else { 0 });
        match instance::acquire(
            &instance::name_for(&data.root),
            &data.cache().join("instance.lock"),
            wait,
        ) {
            Some(g) => {
                instance::note_pid(&data.cache());
                Some(g)
            }
            None => {
                // (the log said "brought it forward" before trying; on Linux it never can, P54.43)
                let forward = instance::bring_forward(&data.cache());
                applog::write(if forward {
                    "another quickRS is running on this data folder: brought it forward, not started"
                } else {
                    "another quickRS is running on this data folder: said so, not started"
                });
                if !forward {
                    instance::say_running();
                }
                return Ok(());
            }
        }
    } else {
        None
    };
    // --size (screenshots): that many pixels, which the screenshot mode makes exact once the window is up
    // --screen (D697): the window opens as big as the simulated screen (as a window manager shrinks the 1440 x 900 one
    // to fit), at 100% scaling, so its pixels are the screen's; its first frames fit it (`QuickRs::fit_to_screen`)
    let size = match (args.size, args.screen) {
        (Some((w, h)), _) => [w as f32, h as f32],
        (None, Some((w, h))) => [w as f32 / system_scale(), h as f32 / system_scale()],
        (None, None) => first_size(),
    };
    let min = if args.screen.is_some() {
        [320.0, 240.0]
    } else {
        app::MIN_WINDOW
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("quickRS Bristol 2026")
        // (Linux: the desktop matches the window to quickrs.desktop, its name and icon, by this)
        .with_app_id("quickrs")
        .with_inner_size(size)
        .with_min_inner_size(min)
        .with_icon(icon());
    #[cfg(feature = "shots")]
    if let Some(r) = &args.resumed {
        if let Some([x, y, w, h]) = r.window {
            viewport = viewport.with_position([x, y]).with_inner_size([w, h]);
        }
        viewport = viewport.with_maximized(r.maximized).with_fullscreen(r.fullscreen);
    }
    // drive mode (D180): off-screen and not taking focus, so the owner's screen and typing are left alone
    // (QUICKRS_DRIVE_SHOW=1: on screen, for timing a machine handed over for tests: a Mac throttles a window it can't
    // see, P51.4)
    drive::check()?;
    // (the self-test too, except on Linux: X11 draws no frames for a window off every screen, and it runs on a
    // virtual screen there anyway, Xvfb)
    let hidden_selftest = args.selftest && !cfg!(target_os = "linux");
    if (drive::on() || hidden_selftest) && std::env::var("QUICKRS_DRIVE_SHOW").is_err() {
        viewport = viewport
            .with_position([-30000.0, -30000.0])
            .with_active(false)
            .with_taskbar(false);
    }
    let mut opts = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    gpu::choose(&mut opts);
    if args.screenshots.is_some() {
        // (frames mustn't wait on a display that's gone to sleep)
        opts.wgpu_options.surface.present_mode = eframe::egui_wgpu::wgpu::PresentMode::AutoNoVsync;
    }
    // (with `QuickRs::new`'s "window and GPU ready", where startup goes: ours before this, eframe's window and the
    // GPU device after; D641)
    applog::write(&format!(
        "startup: opening the window at {} ms",
        applog::since_start_ms()
    ));
    let selftest = args.selftest;
    eframe::run_native(
        "quickRS",
        opts,
        Box::new(move |cc| Ok(Box::new(app::QuickRs::new(cc, args)))),
    )
    .map_err(|e| {
        // (no window: started from a desktop, the log is the only place this shows. P28.3)
        applog::write(&format!("couldn't open the window: {e}"));
        anyhow::anyhow!("{e}")
    })?;
    if selftest {
        std::process::exit(app::selftest_exit_code());
    }
    Ok(())
}

/// The desktop's scale (Windows' display scaling: 1.5 at 150%); 1 elsewhere, where the window's scale isn't known
/// before it opens.
fn system_scale() -> f32 {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
        };
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let s = GetDpiForSystem() as f32 / 96.0;
        if s > 0.0 {
            return s;
        }
    }
    1.0
}
