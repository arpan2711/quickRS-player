//! `quickrs --selftest [--screen WxH] [--songs DIR]` (0.6.0 QA, D697): a first start, checked, in every build, so the
//! release check (tools/release-check.py) can run the downloads themselves. On a fresh data folder (main.rs makes
//! one unless QUICKRS_DATA names one) and a simulated screen (`--screen`, 1366 x 768 by default): the window opens at
//! the screen and fits itself to it (D693), the first-time setup goes through every page (its diagrams: the D695
//! crash), the songs folder is added, then a song opens in the player and plays a few seconds. Every frame's text is
//! checked against egui's font atlas (`qrs_ui::text::take_audit`: the 1366 x 768 blank player, D696). It prints one
//! line, `selftest: ok ...` or `selftest: FAIL ...`, and exits 0 when it passed; a panic or an abort exits non-zero.

use std::path::PathBuf;
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;

use super::QuickRs;

/// The exit code: 2 until the run finishes (a window closed early is a failure too).
static EXIT: AtomicI32 = AtomicI32::new(2);

pub fn exit_code() -> i32 {
    EXIT.load(Ordering::Relaxed)
}

/// Frames in a row with blank text before it fails (one can be a real one-frame glitch: a font added just before
/// the note widget's own pass makes egui's atlas again under text already laid out).
const BLANK_FRAMES: u32 = 3;
/// Each setup page is up this long.
const PAGE: Duration = Duration::from_millis(700);
/// The song plays this long.
const PLAY: Duration = Duration::from_secs(4);
/// The whole run, at most.
const LIMIT: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// The window fitting itself to the screen.
    Start,
    Setup,
    /// The library being read, then a song opening.
    Library,
    Player,
    Done,
}

pub struct SelfTest {
    screen: (u32, u32),
    songs: Option<PathBuf>,
    /// `--play TITLE`: the song to open (else the library's first).
    play: Option<String>,
    phase: Phase,
    began: Instant,
    at: Instant,
    pages: usize,
    folder_added: bool,
    blank_run: u32,
    failures: Vec<String>,
    frames: u64,
    texts: u64,
    title: Option<String>,
    title_seen: bool,
    player_frames: u64,
    scales: Vec<f32>,
    /// egui's fonts renewed in the player (as a font loaded late does), once.
    renewed: bool,
    /// The first-time setup was up (a fresh data folder).
    setup_seen: bool,
}

impl SelfTest {
    pub fn new(screen: (u32, u32), songs: Option<PathBuf>, play: Option<String>) -> SelfTest {
        qrs_ui::text::audit(true);
        // (a window that stops drawing never reaches the checks: the watchdog fails the run)
        std::thread::spawn(|| {
            std::thread::sleep(LIMIT + Duration::from_secs(15));
            if EXIT.load(Ordering::Relaxed) == 2 {
                let line = "selftest: FAIL (no frames: the window stopped drawing or never finished)";
                println!("{line}");
                crate::applog::write(line);
                std::process::exit(3);
            }
        });
        let now = Instant::now();
        SelfTest {
            screen,
            songs,
            play,
            phase: Phase::Start,
            began: now,
            at: now,
            pages: 0,
            folder_added: false,
            blank_run: 0,
            failures: Vec::new(),
            frames: 0,
            texts: 0,
            title: None,
            title_seen: false,
            player_frames: 0,
            scales: Vec::new(),
            renewed: false,
            setup_seen: false,
        }
    }

    fn fail(&mut self, why: String) {
        crate::applog::write(&format!("selftest: {why}"));
        self.failures.push(why);
        self.phase = Phase::Done;
    }

    fn enter(&mut self, phase: Phase) {
        crate::applog::write(&format!(
            "selftest: {phase:?} at {:.1} s",
            self.began.elapsed().as_secs_f32()
        ));
        self.phase = phase;
        self.at = Instant::now();
    }

    /// The run is over: its line, its exit code, and the window closed.
    fn report(&self, ctx: &egui::Context) {
        let (w, h) = self.screen;
        let scales: Vec<String> = self.scales.iter().map(|s| format!("{s:.3}")).collect();
        let line = if self.failures.is_empty() {
            format!(
                "selftest: ok (screen {w}x{h}, scales {}, {}, {} player frames, {} frames, {} lines of text, {:.1} s)",
                scales.join(" -> "),
                if self.setup_seen {
                    format!("{} setup pages", self.pages + 1)
                } else {
                    "setup done before".to_string()
                },
                self.player_frames,
                self.frames,
                self.texts,
                self.began.elapsed().as_secs_f32()
            )
        } else {
            format!(
                "selftest: FAIL (screen {w}x{h}, scales {}): {}",
                scales.join(" -> "),
                self.failures.join("; ")
            )
        };
        println!("{line}");
        crate::applog::write(&line);
        EXIT.store(i32::from(!self.failures.is_empty()), Ordering::Relaxed);
        qrs_ui::text::audit(false);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl QuickRs {
    /// One step of the self-test, at the end of each frame (nothing without `--selftest`).
    pub(super) fn selftest_step(&mut self, ctx: &egui::Context) {
        let Some(mut t) = self.selftest.take() else {
            return;
        };
        let was = t.phase;
        self.selftest_run(ctx, &mut t);
        // (told here, whichever way the step ended: without songs it returned early and never said it was done, P61)
        if was != Phase::Done && t.phase == Phase::Done {
            t.report(ctx);
        }
        self.selftest = Some(t);
    }

    fn selftest_run(&mut self, ctx: &egui::Context, t: &mut SelfTest) {
        if t.phase == Phase::Done {
            return;
        }
        ctx.request_repaint();
        t.frames += 1;
        let scale = qrs_ui::units::scale() as f32;
        if t.scales.last().is_none_or(|s| (s - scale).abs() > 1e-3) {
            t.scales.push(scale);
        }
        // this frame's text: any drawn blank?
        let audit = qrs_ui::text::take_audit(ctx);
        t.texts += audit.drawn.len() as u64;
        if audit.blank.is_empty() {
            t.blank_run = 0;
        } else {
            t.blank_run += 1;
            if t.blank_run >= BLANK_FRAMES {
                let some: Vec<&str> = audit.blank.iter().take(8).map(String::as_str).collect();
                let why = format!(
                    "text drawn blank for {BLANK_FRAMES} frames in {:?} at scale {scale:.3}: {} of {} lines, e.g. {some:?}",
                    t.phase,
                    audit.blank.len(),
                    audit.drawn.len()
                );
                t.fail(why);
            }
        }
        if t.phase == Phase::Player
            && let Some(title) = &t.title
            && audit.drawn.iter().any(|d| d.contains(title.as_str()))
        {
            t.title_seen = true;
        }
        if t.began.elapsed() > LIMIT && t.phase != Phase::Done {
            t.fail(format!(
                "not finished after {} s (stuck in {:?})",
                LIMIT.as_secs(),
                t.phase
            ));
        }
        match t.phase {
            Phase::Start => {
                // the window fitted (or given up on), then a moment at the fitted size
                if self.fit_window == 0 && t.at.elapsed() > Duration::from_millis(500) {
                    // (a data folder used before, its setup done: Home, then the song, as a later start goes; that
                    // is the 1366 x 768 blank player's way, D696)
                    t.enter(if self.setup.is_some() {
                        Phase::Setup
                    } else {
                        Phase::Library
                    });
                }
            }
            Phase::Setup => {
                let Some(s) = &mut self.setup else {
                    t.enter(Phase::Library);
                    return;
                };
                t.setup_seen = true;
                if !t.folder_added
                    && let Some(dir) = t.songs.clone()
                {
                    t.folder_added = true;
                    if let Err(e) = self.state.add_folder(&dir) {
                        t.fail(format!("couldn't add the songs folder {}: {e}", dir.display()));
                        return;
                    }
                }
                if t.at.elapsed() >= PAGE {
                    t.at = Instant::now();
                    let n = s.flow.pages().len();
                    if t.pages + 1 >= n {
                        crate::setup::record(&mut self.state.config, "skipped");
                        self.close_setup();
                        t.enter(Phase::Library);
                    } else {
                        s.flow.next();
                        t.pages += 1;
                    }
                }
            }
            Phase::Library => {
                if t.songs.is_none() {
                    // (no songs given: Home only)
                    if t.at.elapsed() > Duration::from_secs(2) {
                        t.enter(Phase::Done);
                    }
                    return;
                }
                if self.player.is_some() {
                    t.enter(Phase::Player);
                } else if self.loading.is_none()
                    && t.title.is_none()
                    && !self.state.scanning()
                    && !self.state.groups.is_empty()
                {
                    let want = t.play.as_deref().map(str::to_lowercase);
                    let g = (0..self.state.groups.len())
                        .find(|&g| {
                            want.as_ref().is_none_or(|w| {
                                self.state
                                    .song(g)
                                    .display_title()
                                    .to_lowercase()
                                    .contains(w.as_str())
                            })
                        })
                        .unwrap_or(0);
                    let entry = self.state.song(g).clone();
                    let part = crate::library::last_part(&self.state, &entry)
                        .map(|a| a.key.clone())
                        .unwrap_or_default();
                    t.title = Some(entry.title.clone());
                    self.open_song(g, &part);
                    self.play_pending = true;
                } else if t.title.is_none() && t.at.elapsed() > Duration::from_secs(30) {
                    t.fail("the library found no songs in 30 s".into());
                }
            }
            Phase::Player => {
                t.player_frames += 1;
                if self.player.is_none() {
                    t.fail("the player closed by itself".into());
                } else if !t.renewed && t.at.elapsed() >= PLAY / 3 {
                    // (at the frame's end, so the next frame draws everything on a new atlas: the 1366 x 768 blank
                    // player's way, made sure of; D696)
                    t.renewed = true;
                    qrs_ui::text::renew_fonts(ctx);
                } else if t.at.elapsed() >= PLAY {
                    if !t.title_seen {
                        let title = t.title.clone().unwrap_or_default();
                        t.fail(format!("the player never drew the song's title {title:?}"));
                    } else {
                        t.enter(Phase::Done);
                    }
                }
            }
            Phase::Done => {}
        }
    }
}
