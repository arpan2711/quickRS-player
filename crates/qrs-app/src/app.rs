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
// saving, a restart where you were, sleep (D968-D970)
#[path = "app_recover.rs"]
mod app_recover;
// the amp room's doors (P63.7)
#[path = "app_doors.rs"]
pub(crate) mod app_doors;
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
    /// Run the engine on no sound devices (nothing is heard).
    pub silent: bool,
    /// Open the first song whose title has this in it and play it (tests, measurements).
    pub play: Option<String>,
    /// Started by the updater (P20.1): the old app's process id, waited for.
    pub after_update: Option<u32>,
    /// Started again (a new dev build swapped in, D67; a lost GPU, D968): the file saying where the old one was,
    /// and what it said (main reads it).
    pub resume: Option<PathBuf>,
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
                "--silent" => a.silent = true,
                "--play" => a.play = it.next(),
                "--after-update" => a.after_update = it.next().and_then(|p| p.parse().ok()),
                "--resume" => a.resume = it.next().map(PathBuf::from),
                "-h" | "--help" => {
                    println!(
                        "quickrs [--silent] [--play TITLE] [--gallery] [--screenshots DIR [--size WxH]] [--theme midnight|graphite|black|daylight] [--version]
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

/// How this run uses sound. `drive`: drive mode without its own audio. The self-test too is on no device: it opens a
/// song and plays it, and the release check ran it on the PC's own speakers and drivers (P61).
fn audio_mode(args: &Args, drive: bool) -> AudioMode {
    if args.screenshots.is_some() || args.selftest || drive {
        AudioMode::Shots
    } else if args.silent {
        AudioMode::Silent
    } else {
        AudioMode::Devices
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
    #[cfg_attr(not(feature = "shots"), allow(dead_code))]
    own: f64,
    zoom: f32,
    ctx: egui::Context,
}

impl FrameTimer {
    fn new(ctx: &egui::Context) -> Option<FrameTimer> {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        ON.get_or_init(|| std::env::var("QUICKRS_FRAMES").is_ok_and(|v| v == "1" || v == "all" || v == "mem"))
            .then(|| FrameTimer {
                at: std::time::Instant::now(),
                own: crate::perf::own_ms(),
                zoom: ctx.zoom_factor(),
                ctx: ctx.clone(),
            })
    }
}

impl Drop for FrameTimer {
    fn drop(&mut self) {
        let ms = self.at.elapsed().as_secs_f64() * 1000.0;
        let (made, made_ms) = qrs_ui::paint::take_made();
        #[cfg(feature = "shots")]
        crate::perf::tally(&self.ctx);
        #[cfg(feature = "shots")]
        if frames_mem() {
            keep_frame(self.at, self.own, ms, made, made_ms);
            return;
        }
        static ALL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
        if *ALL.get_or_init(|| std::env::var("QUICKRS_FRAMES").is_ok_and(|v| v == "all")) {
            let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
            let gap = last.map_or(0.0, |l| (self.at - l).as_secs_f64() * 1000.0);
            *last = Some(self.at);
            // (and what asked for the frame, P57.8: egui's own record of the calls)
            let why: Vec<String> = self
                .ctx
                .repaint_causes()
                .iter()
                .map(|c| {
                    format!(
                        "{}:{}",
                        c.file.rsplit(['/', '\\']).next().unwrap_or(c.file),
                        c.line
                    )
                })
                .collect();
            crate::applog::write(&format!(
                "frame-all: ui {ms:.2} ms, gap {gap:.2} ms, asked by {}",
                why.join(" ")
            ));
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

/// QUICKRS_FRAMES=mem: every frame kept in memory (logging one costs more than some frames), written by drive mode's
/// `perf NAME` (`take_frames`): tools/perfcheck.py.
pub fn frames_mem() -> bool {
    static MEM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MEM.get_or_init(|| cfg!(feature = "shots") && std::env::var("QUICKRS_FRAMES").is_ok_and(|v| v == "mem"))
}

/// What a one-off piece of UI-thread work took, in the log (QUICKRS_FRAMES=mem only).
pub fn perf_note(what: &str, since: std::time::Instant) {
    if frames_mem() {
        crate::applog::write(&format!(
            "perf: {what} {:.1} ms",
            since.elapsed().as_secs_f64() * 1000.0
        ));
    }
}

/// One frame: when it began (ms since the start), `App::ui`'s ms, textures made and their ms, and the whole frame's
/// ms (UI, tessellation, encoding; not the wait for vsync), which eframe only knows in the next frame. The `own` ones
/// are the CPU the thread itself used (`perf::own_ms`), the frame's up to the start of the next.
#[cfg(feature = "shots")]
struct FrameRec {
    at: f64,
    ui: f64,
    made: u64,
    made_ms: f64,
    cpu: f64,
    own_at: f64,
    ui_own: f64,
    own: f64,
    pieces: String,
}

#[cfg(feature = "shots")]
static FRAMES: std::sync::Mutex<Vec<FrameRec>> = std::sync::Mutex::new(Vec::new());

#[cfg(feature = "shots")]
fn keep_frame(at: std::time::Instant, own_at: f64, ui: f64, made: u64, made_ms: f64) {
    let ui_own = crate::perf::own_ms() - own_at;
    let pieces = crate::perf::take_pieces();
    let at = crate::applog::since_start_ms() as f64 - at.elapsed().as_secs_f64() * 1000.0;
    if let Ok(mut f) = FRAMES.lock() {
        f.push(FrameRec {
            at,
            ui,
            made,
            made_ms,
            cpu: f64::NAN,
            own_at,
            ui_own,
            own: f64::NAN,
            pieces,
        });
    }
}

/// The frames kept since the last call, as CSV.
#[cfg(feature = "shots")]
pub fn take_frames() -> String {
    let f = std::mem::take(&mut *FRAMES.lock().unwrap_or_else(|e| e.into_inner()));
    let mut out = String::from("at_ms,ui_ms,cpu_ms,made,made_ms,ui_own_ms,own_ms,pieces\n");
    for r in f {
        out += &format!(
            "{:.2},{:.3},{:.3},{},{:.3},{:.3},{:.3},{}\n",
            r.at, r.ui, r.cpu, r.made, r.made_ms, r.ui_own, r.own, r.pieces
        );
    }
    out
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
    /// The window opens as you left it (not in the test modes, nor for `--size` and `--screen`).
    place: Option<crate::windowplace::WindowPlace>,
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
    pub loading: Option<Loading>,
    pub player: Option<PlayerView>,
    /// The settings panel, floating over the page it was opened from.
    pub settings: Option<SettingsView>,
    /// The page Settings was on when last closed: where F2 and the gear open it (P61.12).
    settings_page: &'static str,
    /// The amp room (P22.2), over the page or the song it was opened from; the dark of its door while one goes through.
    pub room: Option<crate::room::RoomView>,
    dim: Option<crate::room::door::Dim>,
    /// A rig to try over the song being opened (the room's "In your songs").
    tryout: Option<app_doors::Tryout>,
    backdrop: Backdrop,
    /// The library page under its dialogs, for glass dialogs (dark themes, round 3 look).
    dlg_backdrop: Backdrop,
    devstatus: DevStatus,
    /// The guitar input last seen and its tone (each input keeps its own tone, D26).
    board_input: Option<(String, String)>,
    notewidget: std::sync::Arc<std::sync::Mutex<NoteWidget>>,
    /// The main window's screenshots that arrived in one of the note widget's passes, for its own next one.
    held_shots: Vec<egui::Event>,
    #[cfg(feature = "shots")]
    shot_applied: Option<usize>,
    /// Screenshot mode: the pointer's button is held down (a pressed control's shot).
    #[cfg(feature = "shots")]
    shot_pressed: bool,
    /// Screenshot mode: settings a shot changed, as they were (put back before the next shot).
    #[cfg(feature = "shots")]
    shot_saved: Vec<(&'static str, Option<serde_json::Value>)>,
    /// Screenshot mode: the songs and folders put aside while a shot shows quickRS with none.
    #[cfg(feature = "shots")]
    shot_songs: Option<(std::sync::Arc<Vec<qrs_library::SongEntry>>, Vec<PathBuf>)>,
    /// Screenshot mode: since when a shot has waited on a library that was read and empty (`shot_no_songs`).
    #[cfg(feature = "shots")]
    shot_empty_since: Option<std::time::Instant>,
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
    resume_song: Option<crate::devswap::ResumeSong>,
    resume_at: Option<(f64, bool)>,
    /// Started again in the amp room, and after how many lost GPUs in a row (0: none).
    resume_room: bool,
    resume_gpu: u32,
    /// A saved lick being opened: its loop (start, end) and name, set on the player once the song is open.
    lick: Option<(f64, f64, String, Option<f64>)>,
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
        let fit = fit && args.resumed.is_none();
        // (a simulated screen fits always: drive mode, screenshot mode and the self-test see a first start, D697)
        let fit = fit || args.screen.is_some();
        // screenshots never open a sound device (D13: nothing audible at night, and nothing of the owner's moves):
        // their guitar is the stand-in on the no-device backend
        // (nor does drive mode, D180: a test copy beside the owner's quickRS mustn't take the owner's interface;
        // QUICKRS_DRIVE_AUDIO=1 does, on a machine handed over for tests: the real output's timing, P51.4)
        let drive_audio = std::env::var("QUICKRS_DRIVE_AUDIO").is_ok_and(|v| v == "1");
        let mode = audio_mode(&args, crate::drive::on() && !drive_audio);
        let mut state = AppState::new(&cc.egui_ctx, mode);
        // the window as you left it (a restart has put it where it was already)
        let own_window = !(shooting
            || args.gallery
            || args.selftest
            || crate::drive::on()
            || args.size.is_some()
            || args.screen.is_some());
        let place = own_window.then(|| {
            crate::windowplace::WindowPlace::open(
                &state.data.cache(),
                cc.winit_window().map(|w| &**w),
                args.resumed.is_none(),
            )
        });
        let fit = fit && !place.as_ref().is_some_and(|p| p.known());
        #[cfg(windows)]
        {
            // no `on_exit` at a log-off: the scan is told there (the files it is reading are not to blame)
            let library = state.library.clone();
            let takes = state.takes.clone();
            crate::endsession::on_end(move |left| {
                library.closing();
                takes.wait(left); // (still being written past the frame's time)
            });
        }
        crate::captures::init(&state.data.root, &state.config);
        crate::songlevel::init(&state.data.cache());
        crate::applog::write(&format!(
            "startup: window and GPU ready at {t_new} ms, state at {} ms",
            crate::applog::since_start_ms()
        ));
        if !shooting {
            // a recording a crash left in the airlock goes to the recordings folder (P23.13)
            crate::recording::recover_on_start(&mut state);
            // and a loop take it was still recording (D1066)
            state.takes.to(state.config.takes_dir(&state.data.root)).recover();
        }
        if let Some(name) = &args.theme {
            theme::set_theme(ThemeName::parse(name));
        }
        crate::gpu::watch(cc);
        crate::sleep::watch(&cc.egui_ctx);
        crate::endsession::watch(&cc.egui_ctx);
        QuickRs {
            resume_room: args.resumed.as_ref().is_some_and(|r| r.room),
            resume_gpu: args.resumed.as_ref().map_or(0, |r| r.gpu),
            cap_drop: None,
            hwnd,
            place,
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
            loading: None,
            player: None,
            settings: None,
            settings_page: crate::settings::nav::SOUND,
            room: None,
            dim: None,
            tryout: None,
            backdrop: Backdrop::default(),
            dlg_backdrop: Backdrop::default(),
            devstatus: DevStatus::default(),
            awake: Default::default(),
            lag_jumps_logged: (0, std::time::Instant::now()),
            board_input: None,
            notewidget: Default::default(),
            held_shots: Vec::new(),
            #[cfg(feature = "shots")]
            shot_applied: None,
            #[cfg(feature = "shots")]
            shot_pressed: false,
            #[cfg(feature = "shots")]
            shot_saved: Vec::new(),
            #[cfg(feature = "shots")]
            shot_songs: None,
            #[cfg(feature = "shots")]
            shot_empty_since: None,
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
            resume_song: args.resumed.as_ref().and_then(|r| r.song.clone()),
            resume_at: None,
            lick: None,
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
                    speed,
                } => {
                    self.open_song(g, &part);
                    self.lick = Some((start, end, name, speed));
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
        // (you chose: a song waiting to be resumed after a long scan no longer opens over it, round 2 L7)
        (self.resume_song, self.resume_at, self.resume_room) = (None, None, false);
        let e = self.state.song(g).clone();
        let rate = self.state.audio.as_ref().map(|a| a.engine.rate());
        self.lick = None;
        self.tryout = None;
        self.open_paused = false;
        self.open_review = false;
        crate::player::warm_highway(&self.state.ctx);
        self.loading = Some(Loading::start(
            g,
            &e,
            part,
            &self.state.keys,
            rate,
            &self.state.userdata,
            crate::experimental::levels(&self.state.config),
        ));
    }

    /// A new dev build at the exe's path (D67): swap it in, unless a song is playing or a recording running; then
    /// close for it.
    #[cfg(feature = "shots")]
    fn devswap_step(&mut self, ctx: &egui::Context) {
        if self.devswap.as_mut().is_some_and(crate::devswap::DevSwap::poll) {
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
                let resume = self.resume_now(ctx);
                let file = crate::devswap::resume_file(&self.state.data.cache());
                let Some(exe) = self.devswap.as_ref().map(|d| d.exe().to_path_buf()) else {
                    return;
                };
                self.devswap = None; // (once)
                match crate::devswap::write_resume(&file, &resume)
                    .and_then(|()| crate::devswap::relaunch(&exe, Some(&file), false))
                {
                    Ok(_) => {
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

    fn close_player(&mut self) {
        crate::recording::leaving(&mut self.state, crate::recording::Page::Player);
        if let Some(mut p) = self.player.take() {
            p.held_drop();
            p.take_keep(true);
            p.board_leave(&mut self.state);
            p.keep_timing(&mut self.state, false); // (what was played since the last run kept; set at a song's end)
            p.keep_left_loop(&mut self.state.config);
            p.close();
            crate::captures::levels::song_gone();
            // back on the library with the song you played selected (its row now: the library may have been
            // read again while it played)
            self.lib.refresh(&self.state);
            let g = self.state.row_of(&p.entry);
            if let Some(i) = self.lib.items.iter().position(|&x| Some(x) == g) {
                self.lib.sel = i;
                self.lib.top = i.saturating_sub(2);
            }
        }
        self.state.save_config();
        self.state.version += 1; // the scores may have changed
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
                PlayerReq::Settings(section) => self.open_settings(section),
                PlayerReq::Room => self.open_room(),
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
        let section = if section == crate::settings::nav::LAST {
            self.settings_page
        } else {
            section
        };
        // (an input quickRS can't name: Sound opens at the question)
        let section = if self.state.input_unsure()
            && crate::settings::nav::resolve(section) == Some(crate::settings::nav::SOUND)
        {
            "audio_ask"
        } else {
            section
        };
        self.settings = Some(SettingsView::new(section));
    }

    fn close_settings(&mut self) {
        if let Some(s) = self.settings.take() {
            self.settings_page = s.section;
        }
        self.backdrop.clear();
        self.state.save_config();
        if let Some(p) = &mut self.player {
            p.reload_settings(&self.state);
        }
        if let Some(r) = &mut self.room {
            r.settings_closed(&mut self.state);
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
            if let Some(r) = &mut self.room {
                r.ui(ui, &mut self.state, rect); // (F2 in the amp room: the room behind the panel)
                r.want_settings = None;
            } else if let Some(p) = &mut self.player {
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
            let song_hint = s.song_hint.take().filter(|_| self.player.is_some());
            s.closed |= song_hint.is_some();
            if s.closed {
                let setup = s.first_setup;
                let at = s.first_setup_at.take();
                if s.open_room {
                    self.open_room(); // (which closes Settings: Back opens this page of it again)
                } else {
                    self.close_settings();
                }
                if let Some(words) = song_hint
                    && let Some(p) = &mut self.player
                {
                    p.say_for(words, "", 5.0);
                }
                if setup {
                    if self.room.is_some() {
                        self.close_room(); // (its rig kept before the setup takes over)
                    }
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
        let (room, play) = self.setup.take().map_or((false, None), |s| (s.room, s.play));
        self.backdrop.clear();
        self.state.save_config();
        if let Some(p) = &mut self.player {
            p.reload_settings(&self.state);
        }
        if room {
            if self.player.is_some() {
                self.close_player();
            }
            self.lib.view = View::Home;
            self.open_room();
        } else if let Some(g) = play {
            // (the setup's last page: "Play an easy song", opened as Home opens one)
            if self.player.is_some() {
                self.close_player();
            }
            if self.room.is_some() {
                self.close_room();
            }
            let part = crate::library::last_part(&self.state, self.state.song(g))
                .map(|a| (a.name.to_lowercase(), a.key.clone()));
            if let Some((name, key)) = part {
                self.state.config.set("last_arrangement", name);
                self.lib.view = View::All;
                self.open_song(g, &key);
            }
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
            let nothing_over =
                self.lib.picker.is_none() && self.lib.menu.is_none() && self.lib.text_box.is_none();
            // F3: the amp room, from every list as from Home and a song (P63.7)
            if nothing_over
                && matches!(
                    ev,
                    Event::Key {
                        key: Key::F3,
                        pressed: true,
                        repeat: false,
                        ..
                    }
                )
            {
                self.lib.reqs.push(Req::Room);
                continue;
            }
            if self.lib.view == View::Home && nothing_over {
                self.home.handle(&mut self.lib, &mut self.state, ev);
            } else {
                self.lib.handle(&mut self.state, area, ev);
            }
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
        // (the rest is the main window's only: the note widget's own passes come through here too)
        if raw_input.viewport_id != egui::ViewportId::ROOT {
            crate::notewidget::hold_screenshots(&mut self.held_shots, &mut raw_input.events);
            if !self.held_shots.is_empty() {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
            return;
        }
        raw_input.events.append(&mut self.held_shots);
        // (egui's guess is 1/60 s: what eased by it ran more than twice too fast at 144 frames a second, D966)
        raw_input.predicted_dt = crate::repaint::frame_secs();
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

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let _ = &frame; // (only the dev builds' probes use it)
        #[cfg(feature = "shots")]
        if crate::drive::GPU_LOST.swap(false, std::sync::atomic::Ordering::Relaxed)
            && let Some(rs) = frame.wgpu_render_state()
        {
            rs.device.destroy();
        }
        // (the last frame's whole CPU time, known now)
        #[cfg(feature = "shots")]
        if frames_mem()
            && let Some(s) = frame.info().cpu_usage
            && let Ok(mut f) = FRAMES.lock()
            && let Some(last) = f.last_mut()
        {
            last.cpu = s as f64 * 1000.0;
            last.own = crate::perf::own_ms() - last.own_at;
        }
        let _timer = FrameTimer::new(&ctx);
        crate::repaint::begin_frame(&ctx, frame);
        let _end = crate::repaint::EndFrame;
        // a board set before the captures library opened gets its NAM blocks once it has (P37.2, AUDIT B11)
        if crate::captures::is_ready()
            && let Some(a) = self.state.audio.as_ref()
        {
            a.engine.refresh_files();
        }
        crate::gpu::drawn(&ctx);
        if !self.timed.0 {
            self.timed.0 = true;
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
        if let Some(p) = &mut self.place {
            p.follow(&ctx);
        }
        // (not for screenshots: each shows its page as it ends up)
        if self.timed.1 && !self.shooting() {
            // (the player's art made ahead, D634)
            let cfg = &self.state.config;
            crate::player::transport_art::warm(&ctx, || crate::player::knobs_at_rest(cfg));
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
        // started again (D67, D968): the song that was open, at the time it was at
        self.resume_step();
        // a lost GPU, the PC going to sleep
        self.recover_step(&ctx);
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
        // Esc gives up on a song that's still loading (its thread finishes on its own, unheard)
        if self.loading.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            (self.loading, self.tryout) = (None, None);
            (self.open_paused, self.open_review) = (false, false);
        }
        // F2: the settings panel, over whatever page is showing, the amp room too (not while a song is loading, nor
        // the first-time setup)
        if ctx.input(|i| i.key_pressed(Key::F2))
            && self.loading.is_none()
            && self.screen == Screen::Pages
            && self.setup.is_none()
        {
            if self.settings.is_some() {
                self.close_settings();
            } else {
                // (an input to sort out: Sound, whatever page was last)
                let sound = crate::player::f2_opens_sound(
                    self.state.input_unsure(),
                    self.player.as_ref().map(|p| p.hearing()),
                );
                self.open_settings(if sound {
                    crate::settings::nav::SOUND
                } else {
                    crate::settings::nav::LAST
                });
            }
        }
        let piece = crate::perf::piece("app refresh");
        self.state.refresh();
        drop(piece);
        self.check_setup();
        #[cfg(feature = "shots")]
        crate::perf::PLAYING.store(
            self.player.as_ref().is_some_and(|p| p.transport.playing()),
            std::sync::atomic::Ordering::Relaxed,
        );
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
            p.rack.tone_in_step(&self.state);
            p.say(
                format!("Tone: {}", crate::tones::label(&t)),
                "  \u{b7}  this input's tone",
            );
        }
        // how hard the guitar is played into the pedalboard (P56.5)
        crate::inputguard::frame(&mut self.state);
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
        // the old chart sync for every song, told of once, when Home is clear to say it
        if self.lib.view == View::Home
            && self.player.is_none()
            && self.loading.is_none()
            && self.setup.is_none()
            && self.settings.is_none()
            && !self.shooting()
            && self.devstatus.quiet()
            && let Some((msg, tail)) = crate::timing_cal::take_sync_notice(&mut self.state.config)
        {
            self.devstatus.notice(msg, tail);
            self.state.save_config();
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
                    self.state.rec.leave_take();
                    let t0 = std::time::Instant::now();
                    let mut p = PlayerView::new(&mut self.state, loaded);
                    perf_note("PlayerView::new", t0);
                    if std::mem::take(&mut self.open_paused) {
                        p.open_paused(&mut self.state);
                    }
                    if std::mem::take(&mut self.open_review) {
                        p.show_review();
                    }
                    if let Some((a, b, name, speed)) = self.lick.take() {
                        p.set_lick_loop(a, b, &name);
                        if name.is_empty() {
                            p.left_loop_speed(speed);
                        }
                    }
                    #[cfg(feature = "shots")]
                    let shot_page = self.shots.as_ref().and_then(|s| s.current()).map(|s| s.page);
                    #[cfg(feature = "shots")]
                    if let Some(page) = shot_page {
                        p.prepare_shot(&mut self.state, Some(page));
                    }
                    self.player = Some(p);
                    self.try_out();
                    // (a settings shot taken first: its panel over the song just opened)
                    #[cfg(feature = "shots")]
                    if let Some(shots::Page::Settings(sec)) = shot_page {
                        self.open_settings(sec);
                    }
                }
                Err(e) => {
                    self.lick = None;
                    self.tryout = None;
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
                if self.room.is_none() {
                    self.dim_frame(ui, rect);
                }
                if self.loading.is_none() && self.setup.is_none() {
                    self.devstatus.ui(ui, &mut self.state, rect);
                }
                // TONE3000 downloads (P38.3): a card over every page, a badge over a song and in the room
                if self.loading.is_none() {
                    let room = self.room.is_some();
                    let song = self.player.is_some() && self.settings.is_none() && self.setup.is_none();
                    // (with Settings open, a badge at the foot of its nav column, opening into the card there; in the
                    // amp room, at the foot of its list)
                    let dock = self
                        .settings
                        .as_ref()
                        .and_then(|s| s.dock)
                        .or(self
                            .room
                            .as_ref()
                            .and_then(|r| r.t3k_at)
                            .filter(|_| self.settings.is_none()))
                        .filter(|_| self.setup.is_none());
                    let compact =
                        (room || song) && self.settings.is_none() && self.setup.is_none() || dock.is_some();
                    let gap = if song && !room { 150.0 } else { 110.0 };
                    let place = crate::downloads::Place { gap, dock };
                    if let Some(act) = crate::downloads::ui(ui, rect, compact, self.setup.is_none(), place) {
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
                        egui::pos2(w.min.x, w.min.y),
                        egui::pos2(w.max.x, rect.max.y),
                    ),
                    None => rect,
                };
                let over_song = self.player.as_ref().and_then(|p| p.well_rect()).is_some();
                // (the amp room has the take in its foot, to hear at once: a card there lay over the knobs, P63.11)
                match self.room.as_mut().filter(|_| self.settings.is_none()) {
                    Some(r) => r.recorded(&mut self.state),
                    None => crate::recording::saved_notice(ui, &mut self.state, area, gap, over_song),
                }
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
            NoteWidget::ui(&self.notewidget, &ctx, &mut self.state, song, key);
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
        crate::gpu::closing();
        self.save_everything();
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

    /// P61: `--selftest` opened the PC's sound devices (and loaded its ASIO drivers) and played its song on them.
    #[test]
    fn the_self_test_uses_no_sound_device() {
        let mode = |args: &[&str], drive| {
            audio_mode(&Args::parse(args.iter().map(|a| a.to_string())).unwrap(), drive)
        };
        assert_eq!(mode(&["--selftest"], false), AudioMode::Shots);
        assert_eq!(mode(&["--selftest", "--silent"], false), AudioMode::Shots);
        assert_eq!(mode(&[], true), AudioMode::Shots);
        assert_eq!(mode(&["--silent"], false), AudioMode::Silent);
        assert_eq!(mode(&[], false), AudioMode::Devices);
    }
}
