//! The app: one window, its scale (egui zoomed so one point is one of the Python app's scale-1 pixels, D15), the
//! theme, F11, the title bar colours, and the page being shown (Home, the library pages, the gallery).

use std::path::PathBuf;

use eframe::egui;
use egui::{Event, Key, ViewportCommand};
use qrs_ui::theme::{self, ThemeName, t};

use crate::backdrop::Backdrop;
use crate::chrome;
use crate::devstatus::DevStatus;
use crate::home::HomeView;
use crate::library::{LibView, Part, Req, View};
use crate::loading::Loading;
use crate::notewidget::NoteWidget;
use crate::player::{PlayerReq, PlayerView};
use crate::settings::SettingsView;
use crate::state::{AppState, AudioMode};
#[cfg(feature = "shots")]
use crate::{gallery, shots};

// the screenshot mode's part of the app (P54.13, D445: builds without the `shots` feature leave it out)
#[cfg(feature = "shots")]
#[path = "app_shots.rs"]
mod app_shots;
// `--selftest` (0.6.0 QA, D697): in every build, as the release check runs the downloads
#[path = "app_selftest.rs"]
mod app_selftest;
pub use app_selftest::exit_code as selftest_exit_code;

#[derive(Clone, Debug, Default)]
pub struct Args {
    #[cfg_attr(not(feature = "shots"), allow(dead_code))]
    pub gallery: bool,
    pub screenshots: Option<PathBuf>,
    /// Physical pixels.
    pub size: Option<(u32, u32)>,
    /// A screen of this many pixels, simulated (D697): the window opens at it and its first frames fit it to the
    /// screen as a first start does (D693, at 100% scaling), on every platform and in drive and screenshot mode too.
    pub screen: Option<(u32, u32)>,
    /// `--selftest`: a first start (setup, then a song in the player) on a fresh data folder, checked for text drawn
    /// blank; exits 0 when it passed (D697).
    pub selftest: bool,
    /// `--songs DIR`: the folder the self-test adds in the setup and plays a song from.
    pub songs: Option<PathBuf>,
    pub theme: Option<String>,
    /// The knob style (amp, pedal, chrome, vintage), as Settings > Display sets it.
    pub knobs: Option<String>,
    /// Run the engine on no sound devices (nothing is heard).
    pub silent: bool,
    /// Open the first song whose title has this in it and play it (tests, measurements).
    pub play: Option<String>,
    /// Started by the updater (P20.1): the old app's process id, waited for.
    pub after_update: Option<u32>,
    /// A new dev build swapped in (D67): the file saying where the old one was, and what it said (main reads it).
    #[cfg(feature = "shots")]
    pub resume: Option<PathBuf>,
    #[cfg(feature = "shots")]
    pub resumed: Option<crate::devswap::Resume>,
}

impl Args {
    pub fn parse(mut it: impl Iterator<Item = String>) -> anyhow::Result<Args> {
        let mut a = Args::default();
        while let Some(arg) = it.next() {
            match arg.as_str() {
                #[cfg(not(feature = "shots"))]
                "--gallery" | "--screenshots" => {
                    anyhow::bail!("{arg}: this build has no screenshot mode (the `shots` feature)")
                }
                #[cfg(feature = "shots")]
                "--gallery" => a.gallery = true,
                #[cfg(feature = "shots")]
                "--screenshots" => {
                    a.screenshots = Some(
                        it.next()
                            .ok_or_else(|| anyhow::anyhow!("--screenshots needs a folder"))?
                            .into(),
                    )
                }
                "--size" => a.size = Some(parse_wxh(&it.next().unwrap_or_default(), "--size")?),
                "--screen" => a.screen = Some(parse_wxh(&it.next().unwrap_or_default(), "--screen")?),
                "--selftest" => a.selftest = true,
                "--songs" => a.songs = it.next().map(PathBuf::from),
                "-V" | "--version" => {
                    println!("quickRS {}", env!("CARGO_PKG_VERSION"));
                    std::process::exit(0);
                }
                "--theme" => a.theme = it.next(),
                "--knobs" => a.knobs = it.next(),
                "--silent" => a.silent = true,
                "--play" => a.play = it.next(),
                "--after-update" => a.after_update = it.next().and_then(|p| p.parse().ok()),
                #[cfg(feature = "shots")]
                "--resume" => a.resume = it.next().map(PathBuf::from),
                "-h" | "--help" => {
                    println!(
                        "quickrs [--silent] [--play TITLE] [--gallery] [--screenshots DIR [--size WxH]] [--theme midnight|graphite|daylight] [--knobs amp|pedal|chrome|vintage] [--version]
        [--selftest [--screen WxH] [--songs DIR]]   a first start on a fresh data folder, checked; exit 0 = passed
        [--screen WxH]                             a screen of WxH pixels, simulated: the first window fits to it"
                    );
                    std::process::exit(0);
                }
                other => anyhow::bail!("unknown argument {other:?}"),
            }
        }
        if a.selftest && a.screen.is_none() {
            a.screen = Some((1366, 768));
        }
        Ok(a)
    }
}

/// "1366x768" as (1366, 768).
fn parse_wxh(v: &str, flag: &str) -> anyhow::Result<(u32, u32)> {
    let (w, h) = v.split_once('x').ok_or_else(|| anyhow::anyhow!("{flag} WxH"))?;
    let (w, h): (u32, u32) = (w.trim().parse()?, h.trim().parse()?);
    anyhow::ensure!(
        w >= 320 && h >= 240 && w <= 16384 && h <= 16384,
        "{flag} {w}x{h}: too small or too big"
    );
    Ok((w, h))
}

/// The Python app's scale: the window's physical size against a 1400 x 820 layout.
/// QUICKRS_FRAMES=1: frames over 12 ms written to the log, with whether the scale changed in them (a probe for
/// how resizing feels). QUICKRS_FRAMES=all: every frame's UI time and the time since the last frame began (a frame
/// time probe, P54.17).
struct FrameTimer {
    at: std::time::Instant,
    zoom: f32,
    ctx: egui::Context,
}

impl FrameTimer {
    fn new(ctx: &egui::Context) -> Option<FrameTimer> {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        ON.get_or_init(|| std::env::var("QUICKRS_FRAMES").is_ok_and(|v| v == "1" || v == "all"))
            .then(|| FrameTimer {
                at: std::time::Instant::now(),
                zoom: ctx.zoom_factor(),
                ctx: ctx.clone(),
            })
    }
}

impl Drop for FrameTimer {
    fn drop(&mut self) {
        let ms = self.at.elapsed().as_secs_f64() * 1000.0;
        let (made, made_ms) = qrs_ui::paint::take_made();
        static ALL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
        if *ALL.get_or_init(|| std::env::var("QUICKRS_FRAMES").is_ok_and(|v| v == "all")) {
            let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
            let gap = last.map_or(0.0, |l| (self.at - l).as_secs_f64() * 1000.0);
            *last = Some(self.at);
            crate::applog::write(&format!("frame-all: ui {ms:.2} ms, gap {gap:.2} ms"));
            return;
        }
        if ms > 12.0 {
            let z = self.ctx.zoom_factor();
            let px = self.ctx.content_rect().size() * self.ctx.pixels_per_point();
            crate::applog::write(&format!(
                "frame: {ms:.1} ms, {:.0} x {:.0}, {made} textures made in {made_ms:.1} ms{}",
                px.x,
                px.y,
                if (z - self.zoom).abs() > 1e-4 {
                    ", scale changed"
                } else {
                    ""
                }
            ));
        }
    }
}

/// The window's inside, in pixels (Windows: its client rect; elsewhere unknown here).
#[cfg(windows)]
fn client_pixels(hwnd: isize) -> Option<egui::Vec2> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
    let mut r = RECT::default();
    unsafe { GetClientRect(HWND(hwnd as *mut _), &mut r) }.ok()?;
    Some(egui::vec2((r.right - r.left) as f32, (r.bottom - r.top) as f32))
}

#[cfg(not(windows))]
fn client_pixels(_hwnd: isize) -> Option<egui::Vec2> {
    None
}

pub fn scale_for(physical: egui::Vec2) -> f32 {
    (physical.x / 1400.0).min(physical.y / 820.0).clamp(0.7, 2.2)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// The component gallery (`--gallery`, a debug screen; builds with shots only).
    #[cfg(feature = "shots")]
    Gallery,
    /// Home and the library pages (which one is `LibView::view`).
    Pages,
}

pub struct QuickRs {
    hwnd: Option<isize>,
    /// A dialog's frosted backdrop wasn't captured in time: the dialog goes over the page as it is until it closes.
    dlg_gave_up: bool,
    /// The song being loaded opens paused (a double-click in the library).
    open_paused: bool,
    /// ...with its last review up (Home's Carry on card).
    open_review: bool,
    styled: Option<ThemeName>,
    pub screen: Screen,
    #[cfg(feature = "shots")]
    gallery: gallery::Gallery,
    #[cfg(feature = "shots")]
    shots: Option<shots::Shots>,
    /// drive mode (QUICKRS_DRIVE): scripted input, D180
    #[cfg(feature = "shots")]
    driver: Option<crate::drive::Driver>,
    pub state: AppState,
    pub lib: LibView,
    pub home: HomeView,
    pub scales: crate::scales::ScalesView,
    pub strum: crate::strum::StrumView,
    pub loading: Option<Loading>,
    pub player: Option<PlayerView>,
    /// The settings panel, floating over the page it was opened from.
    pub settings: Option<SettingsView>,
    /// The amp room (P22.2), over Home.
    pub room: Option<crate::room::RoomView>,
    backdrop: Backdrop,
    /// The library page under its dialogs, for glass dialogs (dark themes, round 3 look).
    dlg_backdrop: Backdrop,
    devstatus: DevStatus,
    /// The guitar input last seen and its tone (each input keeps its own tone, D26).
    board_input: Option<(String, String)>,
    notewidget: NoteWidget,
    #[cfg(feature = "shots")]
    shot_applied: Option<usize>,
    /// Screenshot mode: the pointer's button is held down (a pressed control's shot).
    #[cfg(feature = "shots")]
    shot_pressed: bool,
    /// Screenshot mode: settings a shot changed, as they were (put back before the next shot).
    #[cfg(feature = "shots")]
    shot_saved: Vec<(&'static str, Option<serde_json::Value>)>,
    /// Startup timings logged: the first frame, the library ready.
    timed: (bool, bool),
    /// Frames left to size the first window to its screen once egui knows the screen (off Windows, where
    /// `main::first_size` can't ask before the window is up; 0 = done or not wanted). Release 0.6.0.
    fit_window: u8,
    /// `--screen`: the simulated screen, in pixels (D697).
    sim_screen: Option<(u32, u32)>,
    /// `--selftest`'s run (D697).
    selftest: Option<app_selftest::SelfTest>,
    /// The audio glitches last written to the log, and when (P54.39f, D638).
    glitches_logged: (std::time::Instant, u32),
    /// --play: the song to open once the library is read, then start (`play_pending` until it's open).
    play: Option<String>,
    play_pending: bool,
    /// Dev builds (D67): the watch for a new build at the exe's path, whether its "waiting for a pause" notice was
    /// given; after a swap, the song to open again and then where to seek to (and play on or not).
    #[cfg(feature = "shots")]
    devswap: Option<crate::devswap::DevSwap>,
    /// The screen kept on while a song plays or a recording runs (P51.3).
    awake: crate::awake::Awake,
    /// Output timestamp jumps last logged, and when (P51.4).
    lag_jumps_logged: (u64, std::time::Instant),
    #[cfg(feature = "shots")]
    swap_said: bool,
    /// When this app, a new build started, began closing for it.
    #[cfg(feature = "shots")]
    swap_closing: Option<std::time::Instant>,
    #[cfg(feature = "shots")]
    resume_song: Option<crate::devswap::ResumeSong>,
    #[cfg(feature = "shots")]
    resume_at: Option<(f64, bool)>,
    /// A saved lick being opened: its loop (start, end) and name, set on the player once the song is open.
    lick: Option<(f64, f64, String)>,
    /// A lesson's riff being opened (the lesson and the riff's id), handed to the player once the song is open.
    #[cfg(feature = "lessons")]
    lesson: Option<(std::sync::Arc<qrs_library::Lesson>, String)>,
    /// The first-time setup over the page (P23.14), and whether the first-run check has been made.
    pub setup: Option<crate::settings::FirstSetup>,
    setup_checked: bool,
    /// Captures dropped on the window being added on a thread (P54.13): its report when done.
    cap_drop: Option<std::sync::mpsc::Receiver<crate::captures::AddReport>>,
}

impl QuickRs {
    /// New audio glitches written to quickrs.log, at most once a minute, with the worst callback's time against the
    /// device's buffer (the engine counts them; nothing showed them: round-3 speed review, D638).
    fn log_glitches(&mut self) {
        let (at, logged) = self.glitches_logged;
        if at.elapsed() < std::time::Duration::from_secs(60) {
            return;
        }
        let Some(a) = self.state.audio.as_ref() else {
            return;
        };
        let s = a.engine.stats();
        self.glitches_logged = (std::time::Instant::now(), s.glitches());
        if s.glitches() != logged {
            let buf = a
                .engine
                .status()
                .output
                .as_ref()
                .map_or(0.0, |o| o.block as f64 * 1e3 / o.rate.max(1) as f64);
            crate::applog::write(&format!(
                "audio: {} glitches so far ({} dropouts, {} late callbacks), worst callback {:.2} ms (buffer {buf:.1} ms)",
                s.glitches(),
                s.dropouts,
                s.late,
                s.max_work_ns as f64 / 1e6,
            ));
        }
    }

    pub fn new(cc: &eframe::CreationContext<'_>, args: Args) -> QuickRs {
        // (where startup goes: the window and the GPU before this, the state after; round-3 speed review, D641)
        let t_new = crate::applog::since_start_ms();
        qrs_ui::text::install(&cc.egui_ctx);
        cc.egui_ctx.options_mut(|o| {
            o.zoom_with_keyboard = false; // Ctrl +/- are the app's keys
        });
        let hwnd = chrome::hwnd_of(cc);
        #[cfg(feature = "shots")]
        let shots = args.screenshots.clone().map(|dir| {
            // --theme: every shot in that theme (else each in its own, mostly Midnight)
            let theme = args.theme.as_deref().map(ThemeName::parse);
            let fitted = args
                .screen
                .and_then(|(w, h)| first_window_size(egui::vec2(w as f32, h as f32)))
                .map(|v| (v.x as u32, v.y as u32));
            shots::Shots::new(dir, args.size.or(fitted).unwrap_or((1440, 900)), theme)
        });
        let shooting = args.screenshots.is_some();
        // the first window fitted to its screen off Windows (not for --size, drive mode or a dev build's resume)
        let fit = !cfg!(windows) && args.size.is_none() && !crate::drive::on();
        #[cfg(feature = "shots")]
        let fit = fit && args.resumed.is_none();
        // (a simulated screen fits always: drive mode, screenshot mode and the self-test see a first start, D697)
        let fit = fit || args.screen.is_some();
        // screenshots never open a sound device (D13: nothing audible at night, and nothing of the owner's moves):
        // their guitar is the stand-in on the no-device backend
        // (nor does drive mode, D180: a test copy beside the owner's quickRS mustn't take the owner's interface;
        // QUICKRS_DRIVE_AUDIO=1 does, on a machine handed over for tests: the real output's timing, P51.4)
        let drive_audio = std::env::var("QUICKRS_DRIVE_AUDIO").is_ok_and(|v| v == "1");
        let mode = if shooting || (crate::drive::on() && !drive_audio) {
            AudioMode::Shots
        } else if args.silent {
            AudioMode::Silent
        } else {
            AudioMode::Devices
        };
        let mut state = AppState::new(&cc.egui_ctx, mode);
        crate::captures::init(&state.data.root, &state.config);
        crate::applog::write(&format!(
            "startup: window and GPU ready at {t_new} ms, state at {} ms",
            crate::applog::since_start_ms()
        ));
        if !shooting {
            // a recording a crash left in the airlock goes to the recordings folder (P23.13)
            crate::recording::recover_on_start(&mut state);
        }
        if let Some(name) = &args.theme {
            theme::set_theme(ThemeName::parse(name));
        }
        if let Some(k) = &args.knobs {
            qrs_ui::knobs::set_style(qrs_ui::knobs::KnobStyle::parse(k));
        }
        QuickRs {
            cap_drop: None,
            hwnd,
            dlg_gave_up: false,
            open_paused: false,
            open_review: false,
            styled: None,
            #[cfg(feature = "shots")]
            screen: if args.gallery {
                Screen::Gallery
            } else {
                Screen::Pages
            },
            #[cfg(not(feature = "shots"))]
            screen: Screen::Pages,
            #[cfg(feature = "shots")]
            gallery: gallery::Gallery::default(),
            #[cfg(feature = "shots")]
            shots,
            #[cfg(feature = "shots")]
            driver: crate::drive::Driver::new(),
            state,
            lib: LibView::default(),
            home: HomeView::default(),
            scales: Default::default(),
            strum: Default::default(),
            loading: None,
            player: None,
            settings: None,
            room: None,
            backdrop: Backdrop::default(),
            dlg_backdrop: Backdrop::default(),
            devstatus: DevStatus::default(),
            awake: Default::default(),
            lag_jumps_logged: (0, std::time::Instant::now()),
            board_input: None,
            notewidget: NoteWidget::default(),
            #[cfg(feature = "shots")]
            shot_applied: None,
            #[cfg(feature = "shots")]
            shot_pressed: false,
            #[cfg(feature = "shots")]
            shot_saved: Vec::new(),
            timed: (false, false),
            fit_window: if fit { 120 } else { 0 },
            glitches_logged: (std::time::Instant::now(), 0),
            // (the self-test opens its song itself, when it's ready for it)
            play: args.play.clone().filter(|_| !args.selftest),
            play_pending: false,
            #[cfg(feature = "shots")]
            devswap: (args.screenshots.is_none() && !args.gallery)
                .then(crate::devswap::DevSwap::this)
                .flatten(),
            #[cfg(feature = "shots")]
            swap_said: false,
            #[cfg(feature = "shots")]
            swap_closing: None,
            #[cfg(feature = "shots")]
            resume_song: args.resumed.as_ref().and_then(|r| r.song.clone()),
            #[cfg(feature = "shots")]
            resume_at: None,
            lick: None,
            #[cfg(feature = "lessons")]
            lesson: None,
            setup: None,
            setup_checked: false,
            sim_screen: args.screen,
            selftest: args.selftest.then(|| {
                app_selftest::SelfTest::new(
                    args.screen.unwrap_or((1366, 768)),
                    args.songs.clone(),
                    args.play.clone(),
                )
            }),
        }
    }

    /// The first window sized to its screen (`first_window_size`), once egui has the screen's size: off Windows the
    /// window opens at 1440 x 900 points whatever the screen (a small laptop's window manager had to shrink it). A
    /// window that ran off the screen is brought back onto it.
    fn fit_to_screen(&mut self, ctx: &egui::Context) {
        if self.fit_window == 0 {
            return;
        }
        self.fit_window -= 1;
        let (monitor, outer) = ctx.input(|i| (i.viewport().monitor_size, i.viewport().outer_rect));
        // (a simulated screen, D697: pixels at 100% scaling, so the window gets 80% of them in pixels)
        let simulated = self.sim_screen.map(|(w, h)| {
            let native = ctx.native_pixels_per_point().unwrap_or(1.0);
            let px = egui::vec2(w as f32, h as f32);
            (px / native, first_window_size(px).map(|s| s / native))
        });
        let found = match simulated {
            Some((m, s)) => s.map(|s| (m, s)),
            None => monitor.and_then(|m| Some((m, first_window_size(m)?))),
        };
        let Some((monitor, size)) = found else {
            return;
        };
        self.fit_window = 0;
        let now = ctx.content_rect().size();
        crate::applog::write(&format!(
            "startup: screen {:.0} x {:.0} points{}, window {:.0} x {:.0} -> {:.0} x {:.0}",
            monitor.x,
            monitor.y,
            if simulated.is_some() {
                " (simulated, --screen)"
            } else {
                ""
            },
            now.x,
            now.y,
            size.x,
            size.y
        ));
        if (now - size).abs().max_elem() < 2.0 {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        // (only a window on the screen at the origin, over its edge: on another monitor the origin isn't known)
        if let Some(r) = outer
            && r.min.x >= 0.0
            && r.min.y >= 0.0
            && r.min.x < monitor.x
            && r.min.y < monitor.y
            && (r.min.x + size.x + (r.width() - now.x) > monitor.x
                || r.min.y + size.y + (r.height() - now.y) > monitor.y)
        {
            let frame = r.size() - now;
            let pos = ((monitor - size - frame) / 2.0).max(egui::Vec2::ZERO);
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos.to_pos2()));
        }
    }

    fn update_scale(&self, ctx: &egui::Context) {
        // (the window's pixels as `raw_input_hook` reads them, where it can: it sets the zoom, D70)
        let own = self
            .hwnd
            .and_then(client_pixels)
            .filter(|p| p.x >= 1.0 && p.y >= 1.0);
        let physical = own.unwrap_or_else(|| ctx.content_rect().size() * ctx.pixels_per_point());
        // text sizes round as the Python app's do, from its scale of the window's whole-pixel size
        let (w, h) = (physical.x.round() as f64, physical.y.round() as f64);
        qrs_ui::units::set_scale((w / 1400.0).min(h / 820.0).clamp(0.7, 2.2));
        let native = ctx.native_pixels_per_point().unwrap_or(1.0);
        let zoom = scale_for(physical) / native;
        if (ctx.zoom_factor() - zoom).abs() > 1e-3 {
            ctx.set_zoom_factor(zoom);
            qrs_ui::material::warm(scale_for(physical));
        }
    }

    fn requests(&mut self, ctx: &egui::Context) {
        let mut reqs: Vec<Req> = std::mem::take(&mut self.lib.reqs);
        reqs.append(&mut self.home.reqs);
        for r in reqs {
            match r {
                Req::Fullscreen => toggle_fullscreen(ctx),
                Req::Play { g, part } => self.open_song(g, &part),
                Req::Open { g, part } => {
                    self.open_song(g, &part);
                    self.open_paused = true;
                }
                Req::Review { g, part } => {
                    self.open_song(g, &part);
                    self.open_paused = true;
                    self.open_review = true;
                }
                Req::Lick {
                    g,
                    part,
                    start,
                    end,
                    name,
                } => {
                    self.open_song(g, &part);
                    self.lick = Some((start, end, name));
                }
                #[cfg(feature = "lessons")]
                Req::Lesson {
                    g,
                    part,
                    lesson,
                    riff,
                } => {
                    if let Some(l) = self.state.lesson(&lesson) {
                        self.open_song(g, &part);
                        self.lesson = Some((l, riff));
                    }
                }
                Req::Settings(section) => self.open_settings(section),
                Req::AddFolder => {
                    let from = self.state.dirs.first().cloned();
                    if let Some(dir) = crate::dialogs::pick_folder(from.as_deref()) {
                        match self.state.add_folder(&dir) {
                            Ok(msg) => self.state.say(msg),
                            Err(e) => self.state.say_error(e),
                        }
                    } else if crate::dialogs::unavailable() {
                        self.state.say(crate::dialogs::NO_PICKER);
                    }
                }
                Req::Setup => self.open_setup(),
                Req::Room => self.open_room(),
            }
        }
    }

    /// What the downloads card asked for: Open in the amp room shows the room's catalogue on the new capture.
    fn download_act(&mut self, act: crate::downloads::Act) {
        let crate::downloads::Act::OpenRoom(it) = act;
        if self.settings.is_some() {
            self.close_settings();
        }
        if self.room.is_none() {
            if self.player.is_some() {
                self.open_room_song();
            } else {
                self.open_room();
            }
        }
        if let Some(r) = &mut self.room {
            r.show_capture(&mut self.state, &it.name);
        }
    }

    /// The amp room (from Home's AMP ROOM button or A).
    fn open_room(&mut self) {
        if self.room.is_none() && self.player.is_none() && self.loading.is_none() {
            self.state.previewer.stop();
            self.room = Some(crate::room::RoomView::open(&mut self.state));
        }
    }

    /// The amp room over the player, in the song's context (its Pedalboard tile's expand key, D102): the song
    /// pauses; leaving goes back to it with the tone the room left playing.
    fn open_room_song(&mut self) {
        if self.room.is_some() || self.loading.is_some() {
            return;
        }
        let Some(p) = &mut self.player else { return };
        p.hold();
        let song = p.rack.song.clone();
        let (pick, tone) = (p.rack.board.pick, p.rack.board.song_tone);
        self.room = Some(crate::room::RoomView::open_song(
            &mut self.state,
            song,
            pick,
            tone,
        ));
    }

    fn close_room(&mut self) {
        crate::recording::leaving(&mut self.state, crate::recording::Page::Room);
        if let Some(mut r) = self.room.take() {
            r.leave(&mut self.state);
            if r.song
                && let Some(p) = &mut self.player
            {
                p.rack.reload_song(&self.state, r.rack.board.pick);
                return;
            }
        }
        self.lib.view = View::Home;
    }

    /// A frame of the room: its keys, then it; Esc or Home leaves it.
    fn room_frame(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let ctx = ui.ctx().clone();
        let events = ctx.input(|i| i.events.clone());
        if let Some(r) = &mut self.room {
            for ev in &events {
                r.handle(&mut self.state, ev);
            }
            r.ui(ui, &mut self.state, rect);
            let want = r.want_settings.take();
            if let Some(sec) = want {
                self.open_settings(sec);
                return;
            }
            let Some(r) = &mut self.room else { return };
            if r.closed {
                self.close_room();
                ctx.request_repaint();
            }
        }
    }

    /// A song file dropped on the window: its part picker (like the Python app's drag and drop).
    fn open_dropped(&mut self, path: std::path::PathBuf) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if self.player.is_some() {
            self.close_player();
        }
        if self.room.is_some() {
            self.close_room();
        }
        if self.settings.is_some() {
            self.close_settings();
        }
        // a folder (not a folder-form song): its songs join the library for good
        if path.is_dir() && !path.join("manifest.yaml").is_file() {
            match self.state.add_folder(&path) {
                Ok(msg) => self.state.say(msg),
                Err(e) => self.state.say_error(format!("{name}: {e}")),
            }
            return;
        }
        match self.state.add_dropped(&path) {
            Ok(g) => {
                if self.lib.view == View::Home {
                    self.lib.view = View::All;
                }
                self.lib.refresh(&self.state);
                self.lib.open_picker(&self.state, g);
            }
            Err(e) => self.state.say_error(format!("{name}: {e}")),
        }
    }

    pub fn open_song(&mut self, g: usize, part: &str) {
        self.state.previewer.stop();
        let e = self.state.song(g).clone();
        let rate = self.state.audio.as_ref().map(|a| a.engine.rate());
        self.lick = None;
        #[cfg(feature = "lessons")]
        {
            self.lesson = None;
        }
        self.open_paused = false;
        self.open_review = false;
        self.loading = Some(Loading::start(g, &e, part, &self.state.keys, rate));
    }

    /// A new dev build at the exe's path (D67): swap it in, unless a song is playing or a recording running; then
    /// close for it.
    #[cfg(feature = "shots")]
    fn devswap_step(&mut self, ctx: &egui::Context) {
        if let Some(ds) = &mut self.devswap
            && ds.poll()
        {
            let playing = self.player.as_ref().is_some_and(|p| p.transport.playing());
            if playing || self.state.rec.status().is_some() {
                if !self.swap_said {
                    self.swap_said = true;
                    self.state.say(if playing {
                        "New build ready: it comes in when you pause"
                    } else {
                        "New build ready: it comes in when the recording stops"
                    });
                }
            } else {
                let z = ctx.zoom_factor();
                let (outer, inner, maximized, fullscreen) = ctx.input(|i| {
                    let v = i.viewport();
                    (v.outer_rect, v.inner_rect, v.maximized, v.fullscreen)
                });
                let resume = crate::devswap::Resume {
                    song: self.player.as_ref().map(|p| crate::devswap::ResumeSong {
                        path: p.entry.path.clone(),
                        part: p.part_key.clone(),
                        at: p.transport.position(),
                        playing: false,
                    }),
                    window: outer
                        .zip(inner)
                        .map(|(o, i)| [o.min.x * z, o.min.y * z, i.width() * z, i.height() * z]),
                    maximized: maximized.unwrap_or(false),
                    fullscreen: fullscreen.unwrap_or(false),
                };
                let file = crate::devswap::resume_file(&self.state.data.cache());
                let exe = ds.exe().to_path_buf();
                self.devswap = None; // (once)
                match crate::devswap::write_resume(&file, &resume)
                    .and_then(|()| crate::devswap::relaunch(&exe, &file))
                {
                    Ok(()) => {
                        crate::applog::write("devswap: new build started, closing this one");
                        self.swap_closing = Some(std::time::Instant::now());
                    }
                    Err(e) => self
                        .state
                        .say_error(format!("New build ready, but it couldn't start ({e})")),
                }
            }
        }
        // the new build is starting and waits for this one to go: ask to close every frame (one request was once
        // lost, 2026-11-02: the old window stayed and the new one gave up), and after 3 s save what closing saves
        // and exit
        if let Some(since) = self.swap_closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            ctx.request_repaint();
            if since.elapsed() > std::time::Duration::from_secs(3) {
                crate::applog::write("devswap: still open 3 s after closing; saving and exiting");
                eframe::App::on_exit(self);
                std::process::exit(0);
            }
        }
    }

    /// A new dev build swapped in (D67): the song that was open, then the time it was at.
    #[cfg(feature = "shots")]
    fn resume_step(&mut self) {
        if let Some(song) = self.resume_song.clone()
            && !self.state.scanning()
            && !self.state.groups.is_empty()
        {
            self.resume_song = None;
            let songs = self.state.songs.clone();
            match (0..self.state.groups.len()).find(|&g| {
                self.state.groups[g]
                    .members
                    .iter()
                    .any(|&i| songs[i].path == song.path)
            }) {
                Some(g) => {
                    self.open_song(g, &song.part);
                    self.resume_at = Some((song.at, song.playing));
                }
                None => self
                    .state
                    .say("New build in: couldn't find the song you had open"),
            }
        }
        if let Some((at, playing)) = self.resume_at
            && let Some(p) = &mut self.player
        {
            self.resume_at = None;
            p.seek(at);
            if playing {
                p.start_now();
            }
        }
    }

    fn close_player(&mut self) {
        crate::recording::leaving(&mut self.state, crate::recording::Page::Player);
        if let Some(mut p) = self.player.take() {
            p.board_leave(&mut self.state);
            #[cfg(feature = "lessons")]
            let riff = p.coach.as_ref().map(|c| (c.lesson.id.clone(), c.riff.id.clone()));
            #[cfg(feature = "lessons")]
            p.coach_close(&mut self.state);
            #[cfg(not(feature = "lessons"))]
            let riff: Option<(String, String)> = None;
            p.close();
            if let Some((lesson, riff)) = riff {
                // a lesson's riff: back on the Lessons page, with that riff selected
                self.lib.select_riff(&mut self.state, &lesson, &riff);
            } else {
                // back on the library with the song you played selected (its row now: the library may have been
                // read again while it played)
                self.lib.refresh(&self.state);
                let g = self.state.row_of(&p.entry).unwrap_or(p.g);
                if let Some(i) = self.lib.items.iter().position(|&x| x == g) {
                    self.lib.sel = i;
                    self.lib.top = i.saturating_sub(2);
                }
            }
        }
        self.state.save_config();
        self.state.version += 1; // the scores may have changed
    }

    /// Open a lesson's riff: its song on the riff's part, then the coach (as the Lessons page does).
    #[cfg(feature = "lessons")]
    fn open_riff(&mut self, lesson: &str, riff: &str) {
        let Some(l) = self.state.lesson(lesson) else {
            return;
        };
        let Some(r) = l.riff(riff).cloned() else {
            return;
        };
        self.lib.select_riff(&mut self.state, lesson, riff);
        let Some(g) = self.state.riff_row(&r) else {
            self.state
                .say(format!("{} by {} isn't in your library", r.title, r.artist));
            return;
        };
        let e = self.state.song(g);
        if e.needs_keys {
            self.state.say(format!(
                "{} needs RS's keys: add them in Settings > Library",
                r.title
            ));
            return;
        }
        let part = r
            .part_of(&e.arrangements)
            .map(|i| &e.arrangements[i])
            .or_else(|| crate::library::last_part(&self.state, e))
            .map(|a| a.key.clone());
        let Some(part) = part else { return };
        self.open_song(g, &part);
        self.lesson = Some((l, r.id));
    }

    fn player_requests(&mut self) {
        let reqs = self
            .player
            .as_mut()
            .map(|p| std::mem::take(&mut p.reqs))
            .unwrap_or_default();
        for r in reqs {
            match r {
                PlayerReq::Library => self.close_player(),
                #[cfg(feature = "lessons")]
                PlayerReq::Lessons => self.close_player(),
                PlayerReq::Settings(section) => self.open_settings(section),
                PlayerReq::Room => self.open_room_song(),
                #[cfg(feature = "lessons")]
                PlayerReq::Riff { lesson, riff } => {
                    self.close_player();
                    self.open_riff(&lesson, &riff);
                }
                PlayerReq::Song { id } => {
                    // (a song from the pedalboard editor's "in your library")
                    let row = self
                        .state
                        .songs
                        .iter()
                        .position(|e| e.id() == id)
                        .and_then(|i| self.state.groups.iter().position(|g| g.members.contains(&i)));
                    if let Some(g) = row {
                        let e = self.state.song(g).clone();
                        if let Some(part) = crate::library::last_part(&self.state, &e).map(|a| a.key.clone())
                        {
                            self.close_player();
                            self.open_song(g, &part);
                        }
                    }
                }
            }
        }
    }

    pub fn open_settings(&mut self, section: &str) {
        if self.loading.is_some() {
            return;
        }
        if let Some(p) = &mut self.player {
            p.hold(); // (a drag's button-up would go to the panel)
        }
        self.backdrop.clear();
        self.settings = Some(SettingsView::new(section));
    }

    fn close_settings(&mut self) {
        self.settings = None;
        self.backdrop.clear();
        self.state.save_config();
        if let Some(p) = &mut self.player {
            p.reload_settings(&self.state);
        }
    }

    /// The settings panel over the page it was opened from: the page is drawn alone until a capture of it is in
    /// (the capture is of the frame after the request, so two frames), then shown blurred under the panel (the song
    /// is paused, so nothing on it moves; the player keeps updating).
    fn settings_frame(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let ctx = ui.ctx().clone();
        let events = ctx.input(|i| i.events.clone());
        if let Some(s) = &mut self.settings {
            for ev in &events {
                if matches!(
                    ev,
                    Event::Key {
                        key: Key::F2 | Key::F11,
                        ..
                    }
                ) {
                    continue;
                }
                s.handle(&mut self.state, ev);
            }
        }
        let draw_panel = if self.backdrop.ready(&ctx) {
            self.backdrop.draw(ui.painter(), rect);
            if let Some(p) = &mut self.player {
                p.update(&mut self.state);
            }
            true
        } else {
            if let Some(p) = &mut self.player {
                p.ui_behind(ui, &mut self.state, rect);
            } else {
                self.pages(ui, rect, false);
            }
            if !self.backdrop.capturing() {
                self.backdrop.capture(&ctx); // the next frame, the page alone like this one, is captured
            }
            false
        };
        if let Some(s) = &mut self.settings {
            s.ui(ui, &mut self.state, self.player.as_mut(), rect, draw_panel);
            if s.closed {
                let setup = s.first_setup;
                let at = s.first_setup_at.take();
                let room = s.open_room;
                self.close_settings();
                if room {
                    // (Settings › Tone's "Edit in the amp room": over the song when one is open)
                    if self.player.is_some() {
                        self.open_room_song();
                    } else {
                        self.open_room();
                    }
                }
                if setup {
                    self.open_setup();
                    if let Some(page) = at
                        && self.setup.is_some()
                    {
                        self.setup = Some(crate::settings::FirstSetup::at(&page));
                    }
                }
            }
        }
    }

    /// Screenshot mode is on (never in a build without the `shots` feature).
    fn shooting(&self) -> bool {
        #[cfg(feature = "shots")]
        {
            self.shots.is_some()
        }
        #[cfg(not(feature = "shots"))]
        false
    }

    /// The first-time setup opens by itself on a first run, or for a config with nothing of a user's in it (not
    /// in screenshots, once a start).
    fn check_setup(&mut self) {
        if self.setup_checked || self.shooting() {
            return;
        }
        self.setup_checked = true;
        let st = &mut self.state;
        let keys = matches!(st.key_state, crate::keyfile::KeyState::Found { .. });
        let due = crate::setup::due(&st.config, st.first_run, keys);
        // an update: Home asks whether to run the setup again (P37.15); this version is the last run from now on
        st.whats_new = crate::whatsnew::on_start(
            &mut st.config,
            st.first_run,
            due,
            &crate::update::Version::current(),
        );
        st.save_config();
        if due {
            self.open_setup();
        }
    }

    /// The first-time setup over the page that's up (a first run, Settings' button, Home's Getting started).
    pub fn open_setup(&mut self) {
        if self.loading.is_some() {
            return;
        }
        if let Some(p) = &mut self.player {
            p.hold();
        }
        self.settings = None;
        self.backdrop.clear();
        self.setup = Some(crate::settings::FirstSetup::new());
    }

    fn close_setup(&mut self) {
        let room = self.setup.take().is_some_and(|s| s.room);
        self.backdrop.clear();
        self.state.save_config();
        if let Some(p) = &mut self.player {
            p.reload_settings(&self.state);
        }
        if room {
            if self.player.is_some() {
                self.close_player();
            }
            self.open_room();
        }
    }

    /// The setup over the page it was opened on, as the settings panel is (the page captured, then blurred under it).
    fn setup_frame(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let ctx = ui.ctx().clone();
        let events = ctx.input(|i| i.events.clone());
        if let Some(s) = &mut self.setup {
            for ev in &events {
                if matches!(
                    ev,
                    Event::Key {
                        key: Key::F2 | Key::F11,
                        ..
                    }
                ) {
                    continue;
                }
                s.handle(&mut self.state, ev);
            }
        }
        let draw_panel = if self.backdrop.ready(&ctx) {
            self.backdrop.draw(ui.painter(), rect);
            if let Some(p) = &mut self.player {
                p.update(&mut self.state);
            }
            true
        } else {
            if let Some(p) = &mut self.player {
                p.ui_behind(ui, &mut self.state, rect);
            } else {
                self.pages(ui, rect, false);
            }
            if !self.backdrop.capturing() {
                self.backdrop.capture(&ctx);
            }
            false
        };
        if let Some(s) = &mut self.setup {
            s.ui(ui, &mut self.state, self.player.as_mut(), rect, draw_panel);
            if s.closed {
                self.close_setup();
            }
        }
    }

    fn pages(&mut self, ui: &mut egui::Ui, area: egui::Rect, input: bool) {
        let ctx = ui.ctx().clone();
        let events = if input {
            ctx.input(|i| i.events.clone())
        } else {
            Vec::new()
        };
        for ev in &events {
            let at_home = self.lib.view == View::Home
                && self.lib.picker.is_none()
                && self.lib.menu.is_none()
                && self.lib.text_box.is_none();
            let at_scales = self.lib.view == View::Scales && !self.lib.has_dialog();
            if at_home {
                self.home.handle(&mut self.lib, &mut self.state, ev);
            } else if at_scales {
                self.scales.handle(&mut self.lib, &mut self.state, ev);
            } else if self.lib.view == View::Strum && !self.lib.has_dialog() {
                self.strum.handle(&mut self.lib, &mut self.state, ev);
            } else {
                self.lib.handle(&mut self.state, area, ev);
            }
        }
        if self.lib.view == View::Strum && !self.lib.has_dialog() {
            self.strum.ui(ui, &mut self.lib, &mut self.state, area);
            if self.lib.view != View::Strum {
                ctx.request_repaint(); // the sidebar went somewhere else: draw it next frame
            }
            self.requests(&ctx);
            return;
        }
        if self.lib.view == View::Scales && !self.lib.has_dialog() {
            self.scales.ui(ui, &mut self.lib, &mut self.state, area);
            if self.lib.view != View::Scales {
                ctx.request_repaint(); // the sidebar went somewhere else: draw it next frame
            }
            self.requests(&ctx);
            return;
        }
        // Home with a song's picker (or a name box) open over it (owner request, 2026-11-02: a click on a song
        // there opens its picker where you are)
        let home = self.lib.view == View::Home;
        if home && self.lib.picker.is_none() && self.lib.text_box.is_none() {
            self.home.ui(ui, &mut self.lib, &mut self.state, area);
            if self.lib.view != View::Home || self.lib.picker.is_some() || self.lib.text_box.is_some() {
                ctx.request_repaint(); // the sidebar went to the library or a card opened a picker: draw it next frame
            }
        } else {
            // glass dialogs: the page drawn alone until a capture of it is in (two frames), then its frosted copy
            // under them (as the settings panel's backdrop). A capture that hasn't come in 250 ms isn't waited for:
            // the dialog goes over the page as it is (it once never came, and the page sat there without its picker)
            let frost = input && self.lib.has_dialog();
            self.dlg_gave_up |= self
                .dlg_backdrop
                .waiting()
                .is_some_and(|w| w > std::time::Duration::from_millis(250));
            let waited = frost && self.dlg_gave_up;
            if !frost || waited {
                if !frost {
                    self.dlg_backdrop.clear();
                    self.dlg_gave_up = false;
                }
                if home {
                    self.home.ui(ui, &mut self.lib, &mut self.state, area);
                    self.lib.ui_part(ui, &mut self.state, area, Part::Dialogs);
                } else {
                    self.lib.ui(ui, &mut self.state, area);
                }
                if waited && self.dlg_backdrop.ready(&ctx) {
                    self.dlg_gave_up = false;
                    ctx.request_repaint(); // (it came after all: frosted from the next frame)
                }
            } else if self.dlg_backdrop.ready(&ctx) {
                self.dlg_backdrop.draw_page(ui.painter(), ctx.content_rect());
                self.lib.ui_part(ui, &mut self.state, area, Part::Dialogs);
            } else {
                if home {
                    self.home.ui(ui, &mut self.lib, &mut self.state, area);
                } else {
                    self.lib.ui_part(ui, &mut self.state, area, Part::Page);
                }
                if !self.dlg_backdrop.capturing() {
                    self.dlg_backdrop.capture(&ctx);
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(30)); // (until it's in, or given up)
            }
        }
        self.requests(&ctx);
    }
}

/// The window's smallest size, in points.
pub const MIN_WINDOW: [f32; 2] = [980.0, 574.0];

/// The first window's size on a screen of `monitor` points: 80% of it, as on Windows (`main::first_size`, the
/// Python app's `int(desk * 0.8)`), never under the window's minimum. None for a screen egui hasn't measured.
pub fn first_window_size(monitor: egui::Vec2) -> Option<egui::Vec2> {
    if monitor.x < 1.0 || monitor.y < 1.0 || !monitor.is_finite() {
        return None;
    }
    Some((monitor * 0.8).floor().max(egui::Vec2::from(MIN_WINDOW)))
}

pub fn toggle_fullscreen(ctx: &egui::Context) {
    let fs = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!fs));
}

impl eframe::App for QuickRs {
    /// Screenshot mode: the real mouse and keyboard don't reach the app (a shot shows only what it stages, like the
    /// Python tool's off-screen window); the shots of something under the pointer get a pointer there.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        #[cfg(feature = "shots")]
        if let Some(d) = &mut self.driver {
            d.input(ctx, raw_input);
        }
        // the window's scale set before the frame starts, so a resize lays the page out once, at the new scale (it
        // took two frames, the first redrawing the panels at the old one: D70). The size is the window's own, in
        // pixels: egui's rect here is in points of the scale being replaced.
        // (not before the first frame: egui has no screen for it yet, and changing the scale there left it at its
        // 10000-point stand-in; `update_scale` sets the first frame's, from the same pixels)
        if let Some(physical) = self.hwnd.filter(|_| self.timed.0).and_then(client_pixels) {
            let native = raw_input
                .viewports
                .get(&raw_input.viewport_id)
                .and_then(|v| v.native_pixels_per_point)
                .or(ctx.native_pixels_per_point())
                .unwrap_or(1.0);
            let zoom = scale_for(physical) / native;
            if physical.x >= 1.0 && physical.y >= 1.0 && (ctx.zoom_factor() - zoom).abs() > 1e-3 {
                ctx.set_zoom_factor(zoom);
                qrs_ui::material::warm(scale_for(physical));
                // and the frame's screen in the new scale's points: egui's is in the old one's, and laid out on it
                // the frame came out 12500 pixels wide (the first frame of every start, and of each resize step)
                raw_input.screen_rect = Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    physical / (native * zoom),
                ));
            }
        }
        #[cfg(feature = "shots")]
        self.shot_input(ctx, raw_input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(target_os = "android")]
        if crate::android::mic_just_granted() {
            if let Some(a) = self.state.audio.as_ref() {
                a.reopen();
            }
        }
        let _timer = FrameTimer::new(&ctx);
        crate::repaint::begin_frame(&ctx);
        // a board set before the captures library opened gets its NAM blocks once it has (P37.2, AUDIT B11)
        if crate::captures::is_ready()
            && let Some(a) = self.state.audio.as_ref()
        {
            a.engine.refresh_files();
        }
        if !self.timed.0 {
            self.timed.0 = true;
            crate::gpu::drawn();
            let px = ctx.content_rect().size() * ctx.pixels_per_point();
            crate::applog::write(&format!(
                "startup: first frame at {} ms, window {:.0} x {:.0} pixels",
                crate::applog::since_start_ms(),
                px.x,
                px.y
            ));
        }
        if !self.timed.1 && !self.state.scanning() && !self.state.groups.is_empty() {
            self.timed.1 = true;
            crate::applog::write(&format!(
                "startup: library ready at {} ms ({} songs, {} rows)",
                crate::applog::since_start_ms(),
                self.state.songs.len(),
                self.state.groups.len()
            ));
        }
        #[cfg(feature = "shots")]
        self.apply_shot();
        self.fit_to_screen(&ctx);
        self.update_scale(&ctx);
        if self.timed.1 {
            crate::player::transport_art::warm(&ctx); // (the player's art made ahead, D634)
        }
        self.log_glitches();
        if self.styled != Some(theme::theme()) {
            if let Some(h) = self.hwnd {
                chrome::style_title_bar(h);
            }
            self.styled = Some(theme::theme());
        }
        if ctx.input(|i| i.key_pressed(Key::F11)) {
            toggle_fullscreen(&ctx);
        }
        // --play: open that song when the library is ready, and start it when it's open
        if let Some(q) = self.play.clone()
            && !self.state.scanning()
            && !self.state.groups.is_empty()
        {
            let ql = q.to_lowercase();
            if let Some(g) = (0..self.state.groups.len())
                .find(|&g| self.state.song(g).display_title().to_lowercase().contains(&ql))
            {
                let part = crate::library::last_part(&self.state, self.state.song(g))
                    .map(|a| a.key.clone())
                    .unwrap_or_default();
                self.open_song(g, &part);
                self.play_pending = true;
            } else {
                self.state.say(format!("No song called {q:?}"));
            }
            self.play = None;
        }
        if self.play_pending
            && let Some(p) = &mut self.player
        {
            self.play_pending = false;
            p.start_now();
        }
        // a new dev build swapped in (D67): the song that was open, at the time it was at
        #[cfg(feature = "shots")]
        self.resume_step();
        // captures dropped earlier, added on their thread: what happened
        if let Some(rx) = &self.cap_drop {
            match rx.try_recv() {
                Ok(rep) => {
                    self.cap_drop = None;
                    if rep.added.is_empty() && !rep.failed.is_empty() {
                        self.state.say_error(rep.words());
                    } else {
                        self.state
                            .say(format!("{} (Settings › Tone › NAM captures)", rep.words()));
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.cap_drop = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(200))
                }
            }
        }
        // a song file dropped on the window opens its part picker
        let dropped: Vec<std::path::PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        // (the first-time setup: a folder dropped joins its list, the way to add one on a desktop with no file
        // picker, P28.3)
        if !self.shooting() && self.setup.is_some() {
            for path in dropped.iter().filter(|p| p.is_dir()) {
                match self.state.add_folder(path) {
                    Ok(msg) => self.state.say(msg),
                    Err(e) => self.state.say_error(e),
                }
            }
        } else if !self.shooting() && self.loading.is_none() {
            // NAM captures and IRs dropped (files, or a folder of them with no songs): into your captures (P54.16,
            // D314)
            let (caps, dropped): (Vec<_>, Vec<_>) = dropped
                .into_iter()
                .partition(|p| crate::captures::ON && crate::captures::is_capture_drop(p));
            if !caps.is_empty() {
                // (read, hashed and checked on a thread: a folder of big files mustn't freeze the window, P54.13)
                if self.cap_drop.is_some() {
                    self.state
                        .say("Still adding the captures dropped before: drop these again after");
                } else {
                    self.state.say("Adding the dropped captures\u{2026}");
                    let (tx, rx) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(crate::captures::add_files(&caps, None));
                    });
                    self.cap_drop = Some(rx);
                }
            }
            for path in dropped {
                let ext = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                // a song (file or folder pack), or a folder of songs
                if matches!(ext.as_str(), "psarc" | "feedpak" | "sloppak") || path.is_dir() {
                    self.open_dropped(path);
                    break;
                }
            }
        }
        // Ctrl+Shift+W: the quickRS Widget locked (clicks go through it) or not; it can't be clicked to unlock (D407)
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::W)) {
            crate::notewidget::toggle_lock(&mut self.state);
        }
        // F2: the settings panel, over whatever page is showing (not while a song is loading, nor the first-time
        // setup)
        if ctx.input(|i| i.key_pressed(Key::F2))
            && self.loading.is_none()
            && self.screen == Screen::Pages
            && self.room.is_none()
            && self.setup.is_none()
        {
            if self.settings.is_some() {
                self.close_settings();
            } else {
                self.open_settings("audio");
            }
        }
        self.state.refresh();
        self.check_setup();
        // the screen stays on while a song plays or a recording runs (issue #7: it went dark mid-song)
        let busy =
            self.player.as_ref().is_some_and(|p| p.transport.playing()) || self.state.rec.status().is_some();
        self.awake.set(busy && !self.shooting());
        // output timestamps the song clock ignored (P51.4): logged, at most every 10 s
        let jumps = qrs_audio::clock::LAG_JUMPS.load(std::sync::atomic::Ordering::Relaxed);
        if jumps != self.lag_jumps_logged.0 && self.lag_jumps_logged.1.elapsed().as_secs() >= 10 {
            let max = qrs_audio::clock::LAG_JUMP_MAX_NS.load(std::sync::atomic::Ordering::Relaxed);
            crate::applog::write(&format!(
                "audio: {} output timestamp(s) jumped and were ignored so far (largest {:.0} ms)",
                jumps,
                max as f64 / 1e6
            ));
            self.lag_jumps_logged = (jumps, std::time::Instant::now());
        }
        // a new dev build at the exe's path (D67): swapped in (dev builds only, round-3 E7)
        #[cfg(feature = "shots")]
        self.devswap_step(&ctx);
        // an update is in place: start it, and close this one
        if self.state.updater.take_restart() {
            match crate::update::relaunch() {
                Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => self.state.say_error(format!(
                    "Updated; couldn't start it again ({e}): please open quickRS"
                )),
            }
        }
        // each guitar input with its own tone: the pedalboard on a dry interface, "as is" on an amp modeller
        if let Some(t) = crate::pedalboard::follow_input(&mut self.state, &mut self.board_input)
            && let Some(p) = &mut self.player
        {
            p.say(
                format!("Tone: {}", crate::tones::label(&t)),
                "  \u{b7}  this input's tone",
            );
        }
        // the sound devices: lost, back, switched, the channel found (told where you are)
        for (msg, tail) in self.devstatus.poll(&self.state) {
            if let Some(s) = &mut self.setup {
                s.say(format!("{msg}{tail}"));
            } else if let Some(s) = &mut self.settings {
                s.say(format!("{msg}{tail}"));
            } else if let Some(p) = &mut self.player {
                p.say_for(msg, tail, 4.0);
            } else if self.lib.view == View::Home {
                self.devstatus.notice(msg, tail);
            } else {
                self.state.say(format!("{msg}{tail}"));
            }
        }
        // Home has no toast of its own: the app's messages (the first start's "brought over") show as a notice
        if self.lib.view == View::Home
            && self.player.is_none()
            && self.loading.is_none()
            && let Some((msg, at)) = self.state.toast.take()
        {
            self.devstatus.notice_since(msg, at);
        }
        let rect = ctx.content_rect();
        ui.painter().rect_filled(rect, 0.0, t().base);
        if let Some(l) = &self.loading
            && let Some(res) = l.poll()
        {
            let title = l.title.clone();
            let took = l.started.elapsed();
            self.loading = None;
            // the library may have been read again while the song loaded: its row now, not the one it was opened from
            match res.and_then(|mut loaded| match self.state.row_of(&loaded.entry) {
                Some(g) => {
                    loaded.g = g;
                    Ok(loaded)
                }
                None => Err("it's no longer in the library".to_string()),
            }) {
                Ok(loaded) => {
                    // (one line a song: a crash in the log then says which song it was in, P54.41, D650)
                    crate::applog::write(&format!(
                        "opened {title} ({}) in {} ms",
                        loaded.part,
                        took.as_millis()
                    ));
                    let mut p = PlayerView::new(&mut self.state, loaded);
                    if std::mem::take(&mut self.open_paused) {
                        p.open_paused();
                    }
                    if std::mem::take(&mut self.open_review) {
                        p.show_review();
                    }
                    if let Some((a, b, name)) = self.lick.take() {
                        p.set_lick_loop(a, b, &name);
                    }
                    #[cfg(feature = "lessons")]
                    if let Some((lesson, riff)) = self.lesson.take() {
                        p.start_lesson(&mut self.state, lesson, &riff);
                    }
                    #[cfg(feature = "shots")]
                    let shot_page = self.shots.as_ref().and_then(|s| s.current()).map(|s| s.page);
                    #[cfg(feature = "shots")]
                    if let Some(page) = shot_page {
                        p.prepare_shot(&mut self.state, Some(page));
                    }
                    self.player = Some(p);
                    // (a settings shot taken first: its panel over the song just opened)
                    #[cfg(feature = "shots")]
                    if let Some(shots::Page::Settings(sec)) = shot_page {
                        self.open_settings(sec);
                    }
                }
                Err(e) => {
                    self.lick = None;
                    #[cfg(feature = "lessons")]
                    {
                        self.lesson = None;
                    }
                    self.open_review = false;
                    self.state.say_error(format!("Couldn't open {title}: {e}"))
                }
            }
        }
        match self.screen {
            #[cfg(feature = "shots")]
            Screen::Gallery => self.gallery.ui(ui, rect),
            Screen::Pages => {
                if let Some(l) = &self.loading {
                    l.draw(ui.painter(), rect);
                } else if self.setup.is_some() {
                    self.setup_frame(ui, rect);
                } else if self.settings.is_some() {
                    self.settings_frame(ui, rect);
                } else if self.room.as_ref().is_some_and(|r| r.song) {
                    // (the room over the song that opened it)
                    self.room_frame(ui, rect);
                } else if let Some(p) = &mut self.player {
                    #[cfg(feature = "shots")]
                    if let Some(t) = crate::shotclock::shot_now() {
                        p.shot_seq_frame(t); // (a screenshot sequence: the song at this frame's time)
                    }
                    p.ui(ui, &mut self.state, rect);
                    self.player_requests();
                } else if self.room.is_some() {
                    self.room_frame(ui, rect);
                } else {
                    self.pages(ui, rect, true);
                }
                if self.loading.is_none() && self.setup.is_none() {
                    self.devstatus.ui(ui, &mut self.state, rect);
                }
                // TONE3000 downloads (P38.3): a card over every page, a badge over a song and in the room
                if self.loading.is_none() {
                    let room = self.room.is_some();
                    let song = self.player.is_some() && self.settings.is_none() && self.setup.is_none();
                    let compact = (room || song) && self.settings.is_none() && self.setup.is_none();
                    let gap = if song && !room { 150.0 } else { 110.0 };
                    // (in the room, its drawer's header when it's shown)
                    let at = self
                        .room
                        .as_ref()
                        .and_then(|r| r.t3k_at)
                        .filter(|_| room && compact);
                    if let Some(act) = crate::downloads::ui(ui, rect, compact, self.setup.is_none(), gap, at)
                    {
                        self.download_act(act);
                    }
                }
                // a recording that stopped by itself; the "Saved" notice over whatever page is up (P23.9)
                if let Some((a, b)) = crate::recording::poll(&mut self.state) {
                    match &mut self.player {
                        Some(p) => p.say_for(a, b, 4.0),
                        None => self.state.say(format!("{a}{b}")),
                    }
                }
                // (above the player's transport, or the room's strip)
                let gap = if self.player.is_some() { 150.0 } else { 110.0 };
                // (over the song, centred on the tab and no wider: centred on the window it ran over the console)
                let area = match self.player.as_ref().and_then(|p| p.well_rect()) {
                    Some(w) => egui::Rect::from_min_max(
                        egui::pos2(w.min.x, rect.min.y),
                        egui::pos2(w.max.x, rect.max.y),
                    ),
                    None => rect,
                };
                crate::recording::saved_notice(ui, &mut self.state, area, gap);
                // a newer version (P20.1): its notice, not over a song
                if self.loading.is_none() && self.player.is_none() && !self.shooting() && self.setup.is_none()
                {
                    crate::update::notice(ui, &mut self.state, rect);
                }
            }
        }
        // the open song's tuning, for the guitar setup's open strings (P54.39d; set only when it changes)
        let tuning = self
            .player
            .as_ref()
            .map(|p| (&p.chart.arr.tuning, p.chart.arr.capo, p.chart.arr.is_bass));
        if tuning.map(|(t, c, b)| (t.as_slice(), c, b))
            != self
                .state
                .song_tuning
                .as_ref()
                .map(|(t, c, b)| (t.as_slice(), *c, *b))
        {
            self.state.song_tuning = tuning.map(|(t, c, b)| (t.clone(), c, b));
        }
        // the note widget: its own little window (in screenshot mode, drawn on its shot instead); not over the
        // first-time setup but on its own page there, to be seen
        let setup_hides = self
            .setup
            .as_ref()
            .is_some_and(|s| s.page() != crate::setup::Page::Widget);
        if !self.shooting() && !setup_hides {
            let song = self
                .player
                .as_ref()
                .map(|p| (&p.chart.arr, p.now(), p.transport.playing()));
            let key = self.player.as_ref().and_then(|p| p.chart.key);
            self.notewidget.ui(&ctx, &mut self.state, song, key);
        }
        #[cfg(feature = "shots")]
        self.notewidget_shot(ui, rect);
        #[cfg(feature = "shots")]
        self.shots_after_frame(&ctx);
        // (last: the self-test checks this frame's text against the font atlas before the next frame can renew it)
        self.selftest_step(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = t().base;
        [
            c.r() as f32 / 255.0,
            c.g() as f32 / 255.0,
            c.b() as f32 / 255.0,
            1.0,
        ]
    }

    fn on_exit(&mut self) {
        let _ = crate::recording::stop(&mut self.state); // (a recording running: saved)
        if let Some(p) = &mut self.player {
            p.log_practice(None); // (the time played, into practice.jsonl)
        }
        #[cfg(feature = "lessons")]
        if let Some(p) = &mut self.player {
            p.coach_close(&mut self.state); // a lesson's riff: where it got to
        }
        if let Some(mut r) = self.room.take() {
            r.leave(&mut self.state); // the room's rig and scenes kept
        }
        self.state.save_config();
        // progress.json's writes still queued (a run, dd levels: they're written off the frame, round-3 E8)
        crate::player::progress::flush(std::time::Duration::from_secs(3));
        // a save that failed this session: tried once more (P54.39c, D596); the reviews and practice log written
        if qrs_library::paths::save_failing(&self.state.userdata.path) {
            self.state.userdata.save();
        }
        crate::player::history::flush_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_window_fits_its_screen() {
        // a small laptop's screen gets a window that fits it, not 1440 x 900 (release 0.6.0, from the Linux build)
        let laptop = first_window_size(egui::vec2(1366.0, 768.0)).unwrap();
        assert_eq!(laptop, egui::vec2(1092.0, 614.0));
        // the MacBook Air's 1470 x 956 points, a 1080p screen, a 4K one at 150%
        for m in [
            egui::vec2(1470.0, 956.0),
            egui::vec2(1920.0, 1080.0),
            egui::vec2(2560.0, 1440.0),
        ] {
            let s = first_window_size(m).unwrap();
            assert!(s.x <= m.x && s.y <= m.y, "{s:?} on {m:?}");
            assert_eq!(s, (m * 0.8).floor());
        }
        // never under the minimum, even on a tiny screen
        let tiny = first_window_size(egui::vec2(1024.0, 600.0)).unwrap();
        assert_eq!(tiny, egui::Vec2::from(MIN_WINDOW));
        // a screen egui hasn't measured: nothing yet
        assert_eq!(first_window_size(egui::Vec2::ZERO), None);
        assert_eq!(first_window_size(egui::vec2(f32::INFINITY, 900.0)), None);
    }
}
