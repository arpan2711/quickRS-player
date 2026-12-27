//! Drive mode (`QUICKRS_DRIVE=DIR`, D180): lets a script (or an agent) use the real app the way a person does,
//! without touching the owner's screen, mouse or data. The window opens off-screen and doesn't take focus; input
//! goes straight into egui, not through the OS.
//!
//! The driver appends commands to `DIR/cmd.txt`, one per line, and reads `DIR/log.txt`: each command gets a line
//! `ok <n> <command>` once done (so the driver waits for it). Coordinates are window pixels, as in the shots.
//!
//!   click X Y        move there, press, release (on separate frames, as a hand does)
//!   move X Y         hover
//!   drag X Y X2 Y2   press at X Y, move to X2 Y2 with the button held, let go
//!   scroll DY        mouse wheel at the pointer, in points (negative scrolls down)
//!   key NAME         press and release a key (egui's names: Enter, Escape, Tab, F2, ArrowDown, A, ...), with
//!                    modifiers before it if wanted: `key Ctrl+R`, `key Shift+Enter`, `key Ctrl+Shift+Z`
//!   text STRING      type the text
//!   wait MS          let the app run that long
//!   shot NAME        save the window as DIR/NAME.png
//!   hush / ring      nobody plays the stand-in guitar / it rings again (it rings from the start)
//!   unplug / replug  pull the stand-in guitar interface out / plug it back in (the null backend's test hook, P54.41)
//!   perf NAME        the frames since the last `perf` into DIR/NAME.csv (QUICKRS_FRAMES=mem; tools/perfcheck.py)
//!   gpulost          destroy the GPU device, as a driver reset or update does
//!   sleep / wake     as Windows says the PC is going to sleep, and woke
//!   crash            panic in the next frame
//!   pluck BPM        the stand-in guitar plucks its note BPM times a minute (0: holds it)
//!   quit             close the window as its close button does (the exit saves run)
//!   size W H         resize the window to W x H points (P54.41's churn)
//!   theme NAME       midnight | graphite | black | daylight, for this run (not saved)
//!   textsize N       the text size in percent, for this run (not saved)
//!
//! File dialogs don't open: the next line of `DIR/pick.txt` is taken as the picked path (none: cancelled), and a
//! `dialog <title> -> <path>` line is logged. Web pages don't open: `url <address>` is logged instead.
//! It refuses to start without QUICKRS_DATA, so it never reads or writes the owner's own settings.

use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Event, Modifiers, PointerButton, Pos2};

/// `gpulost` asked for: `App::ui` has the device (it destroys it).
pub static GPU_LOST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// `crash` asked for.
pub static CRASH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Started again by quickRS itself (`--resume`): the log goes on, and the commands already given aren't run again.
fn resumed() -> bool {
    std::env::args().any(|a| a == "--resume")
}

/// The drive folder, when drive mode is on.
pub fn dir() -> Option<&'static PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| std::env::var_os("QUICKRS_DRIVE").map(PathBuf::from))
        .as_ref()
}

pub fn on() -> bool {
    dir().is_some()
}

/// Appends a line to the log.
pub fn log(line: &str) {
    let Some(d) = dir() else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(d.join("log.txt"))
    {
        let _ = writeln!(f, "{line}");
    }
}

/// In drive mode, a web page is logged rather than opened: true when it was.
pub fn intercept_url(url: &str) -> bool {
    if on() {
        log(&format!("url {url}"));
        true
    } else {
        false
    }
}

/// In drive mode, a file dialog's answer: the next line of pick.txt (taken off it), or None for cancelled.
/// `None` outside drive mode (the real dialog opens).
pub fn pick(title: &str) -> Option<Option<PathBuf>> {
    let d = dir()?;
    let path = d.join("pick.txt");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let got = lines.next().map(|l| PathBuf::from(l.trim()));
    let rest: Vec<&str> = lines.collect();
    let _ = std::fs::write(&path, rest.join("\n"));
    log(&format!(
        "dialog {title} -> {}",
        got.as_ref()
            .map_or("(cancelled)".to_string(), |p| p.display().to_string())
    ));
    Some(got)
}

/// Checks drive mode can start (QUICKRS_DATA set), before the window opens.
pub fn check() -> anyhow::Result<()> {
    if let Some(d) = dir() {
        if std::env::var_os("QUICKRS_DATA").is_none() {
            anyhow::bail!(
                "QUICKRS_DRIVE needs QUICKRS_DATA (a scratch data folder), so the owner's data stays out"
            );
        }
        std::fs::create_dir_all(d)?;
        if !resumed() {
            let _ = std::fs::write(d.join("log.txt"), "");
        }
        if !d.join("cmd.txt").exists() {
            let _ = std::fs::write(d.join("cmd.txt"), "");
        }
    }
    Ok(())
}

/// `Ctrl+Shift+R` -> the key and its modifiers (P54.41); a bare name has none. `+` alone is the plus key.
fn key_of(spec: &str) -> Option<(egui::Key, Modifiers)> {
    let mut m = Modifiers::NONE;
    let mut parts: Vec<&str> = spec.split('+').collect();
    let name = match parts.pop()? {
        "" if spec.ends_with('+') => {
            parts.pop();
            "+"
        }
        n => n,
    };
    for p in parts {
        match p.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => {
                m.ctrl = true;
                m.command = true;
            }
            "shift" => m.shift = true,
            "alt" => m.alt = true,
            _ => return None,
        }
    }
    egui::Key::from_name(name).map(|k| (k, m))
}

enum Step {
    Events(Vec<Event>),
    /// `wait`: its time counts from when the steps before it are done (counted from when it was read, a script's
    /// waits all ran at once: P51's Mac run paused its song 12 s in instead of 55)
    Wait(Duration),
    Until(Instant),
    Shot(String),
    Perf(String),
    Tally(String),
    Quit,
    Size(egui::Vec2),
    Pixels(egui::Vec2),
    Done(String),
    /// A command that acts at once, in its turn (run as the script was read, an `unplug` after a long wait came at
    /// the start).
    Run(Box<dyn FnOnce()>),
}

pub struct Driver {
    read: usize,
    n: usize,
    steps: VecDeque<Step>,
    pos: Pos2,
    shooting: Option<String>,
    last_poll: Instant,
}

impl Driver {
    pub fn new() -> Option<Driver> {
        let done = dir().filter(|_| resumed()).map(|d| {
            let text = std::fs::read_to_string(d.join("cmd.txt")).unwrap_or_default();
            let n = text
                .lines()
                .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
                .count();
            (text.lines().count(), n)
        });
        let (read, n) = done.unwrap_or_default();
        on().then(|| Driver {
            read,
            n,
            steps: VecDeque::new(),
            pos: Pos2::new(1.0, 1.0),
            shooting: None,
            last_poll: Instant::now() - Duration::from_secs(1),
        })
    }

    fn poll(&mut self) {
        if self.last_poll.elapsed() < Duration::from_millis(100) {
            return;
        }
        self.last_poll = Instant::now();
        let Some(d) = dir() else { return };
        let text = std::fs::read_to_string(d.join("cmd.txt")).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        // (a line still being written has no newline yet: wait for it)
        let complete = if text.ends_with('\n') {
            lines.len()
        } else {
            lines.len().saturating_sub(1)
        };
        for line in lines.iter().take(complete).skip(self.read) {
            self.parse(line.trim());
        }
        self.read = self.read.max(complete);
    }

    fn parse(&mut self, line: &str) {
        if line.is_empty() || line.starts_with('#') {
            return;
        }
        self.n += 1;
        let done = Step::Done(format!("ok {} {line}", self.n));
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        let nums: Vec<f32> = rest.split_whitespace().filter_map(|s| s.parse().ok()).collect();
        let at = |i: usize| nums.get(i).copied().unwrap_or(0.0);
        // (window pixels: made points when the step is sent, at that frame's scale. Made points here, as the script
        // was read, a click aimed with the first frame's scale: on a Mac that is the screen's 2.0, before quickRS
        // sets its own zoom, so every click landed 9 % up and left and missed: P54.42, D666)
        let p = Pos2::new(at(0), at(1));
        let m = Modifiers::NONE;
        let arg = rest.trim().to_string();
        let first = at(0);
        let mut run = |f: Box<dyn FnOnce()>| self.steps.push_back(Step::Run(f));
        match cmd {
            "gpulost" => run(Box::new(|| {
                GPU_LOST.store(true, std::sync::atomic::Ordering::Relaxed)
            })),
            "crash" => run(Box::new(|| {
                CRASH.store(true, std::sync::atomic::Ordering::Relaxed)
            })),
            #[cfg(windows)]
            "logoff" => run(Box::new(|| {
                crate::endsession::log_off();
            })),
            "sleep" => run(Box::new(|| {
                crate::sleep::suspend();
            })),
            "wake" => run(Box::new(|| {
                crate::sleep::resume();
            })),
            "theme" => run(Box::new(move || {
                qrs_ui::theme::set_theme(qrs_ui::theme::ThemeName::parse(&arg))
            })),
            "textsize" => run(Box::new(move || {
                qrs_ui::text::set_text_size(first.clamp(50.0, 300.0) as u32)
            })),
            "unplug" | "replug" => {
                let out = cmd == "unplug";
                run(Box::new(move || qrs_audio::backend::null::set_unplugged(out)))
            }
            // (nobody plays the stand-in guitar, or it rings again: perfcheck's idle and paused figures)
            "hush" | "ring" => {
                let on = cmd == "hush";
                run(Box::new(move || qrs_audio::backend::null::set_hushed(on)))
            }
            "pluck" => run(Box::new(move || {
                qrs_audio::backend::null::set_pluck(first.max(0.0) as u32)
            })),
            "click" => {
                self.steps.push_back(Step::Events(vec![Event::PointerMoved(p)]));
                self.steps.push_back(Step::Events(vec![Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: m,
                }]));
                self.steps.push_back(Step::Events(vec![Event::PointerButton {
                    pos: p,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: m,
                }]));
                self.steps.push_back(Step::Until(Instant::now()));
            }
            "drag" => {
                let to = Pos2::new(at(2), at(3));
                let button = |pos, pressed| Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: m,
                };
                self.steps.push_back(Step::Events(vec![Event::PointerMoved(p)]));
                self.steps.push_back(Step::Events(vec![button(p, true)]));
                for k in 1..=12 {
                    let q = p + (to - p) * (k as f32 / 12.0);
                    self.steps.push_back(Step::Events(vec![Event::PointerMoved(q)]));
                }
                self.steps.push_back(Step::Events(vec![button(to, false)]));
                self.steps.push_back(Step::Until(Instant::now()));
            }
            "move" => self.steps.push_back(Step::Events(vec![Event::PointerMoved(p)])),
            "scroll" => self.steps.push_back(Step::Events(vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, at(0)),
                phase: egui::TouchPhase::Move,
                modifiers: m,
            }])),
            "key" => match key_of(rest.trim()) {
                Some((key, modifiers)) => {
                    for pressed in [true, false] {
                        self.steps.push_back(Step::Events(vec![Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers,
                        }]));
                    }
                }
                None => {
                    log(&format!("error {} unknown key {rest}", self.n));
                    return;
                }
            },
            "text" => self
                .steps
                .push_back(Step::Events(vec![Event::Text(rest.to_string())])),
            "wait" => self
                .steps
                .push_back(Step::Wait(Duration::from_millis(at(0).max(0.0) as u64))),
            "shot" => self.steps.push_back(Step::Shot(rest.trim().to_string())),
            "perf" => self.steps.push_back(Step::Perf(rest.trim().to_string())),
            "tally" => self.steps.push_back(Step::Tally(rest.trim().to_string())),
            "quit" => self.steps.push_back(Step::Quit),
            "size" => self
                .steps
                .push_back(Step::Size(egui::vec2(at(0).max(200.0), at(1).max(150.0)))),
            // (the window's inside in physical pixels, whatever the scale)
            "pixels" => self
                .steps
                .push_back(Step::Pixels(egui::vec2(at(0).max(200.0), at(1).max(150.0)))),
            _ => {
                log(&format!("error {} unknown command {line}", self.n));
                return;
            }
        }
        self.steps.push_back(done);
    }

    /// Before each frame: the next step's input into the frame.
    pub fn input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.poll();
        // a screenshot being taken: save it when it arrives, nothing else meanwhile
        if let Some(name) = self.shooting.clone() {
            for ev in &raw.events {
                if let Event::Screenshot { user_data, image, .. } = ev
                    && user_data
                        .data
                        .as_ref()
                        .and_then(|d| d.downcast_ref::<String>())
                        .is_some_and(|n| *n == format!("drive:{name}"))
                {
                    let [w, h] = image.size;
                    let rgba: Vec<u8> = image
                        .pixels
                        .iter()
                        .flat_map(|c| [c.r(), c.g(), c.b(), 255])
                        .collect();
                    let path = dir().map(|d| d.join(format!("{name}.png")));
                    if let (Some(path), Some(img)) =
                        (path, image::RgbaImage::from_raw(w as u32, h as u32, rgba))
                    {
                        let _ = img.save(&path);
                    }
                    self.shooting = None;
                }
            }
            return;
        }
        while let Some(step) = self.steps.pop_front() {
            match step {
                Step::Events(mut evs) => {
                    let ppp = ctx.pixels_per_point();
                    for e in &mut evs {
                        match e {
                            Event::PointerMoved(p) => {
                                *p = (p.to_vec2() / ppp).to_pos2();
                                self.pos = *p;
                            }
                            Event::PointerButton { pos, .. } => *pos = (pos.to_vec2() / ppp).to_pos2(),
                            _ => {}
                        }
                    }
                    raw.events.extend(evs);
                    return;
                }
                Step::Wait(d) => {
                    self.steps.push_front(Step::Until(Instant::now() + d));
                    return;
                }
                Step::Until(t) => {
                    if Instant::now() < t {
                        self.steps.push_front(Step::Until(t));
                        return;
                    }
                }
                Step::Shot(name) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(format!(
                        "drive:{name}"
                    ))));
                    self.shooting = Some(name);
                    return;
                }
                Step::Tally(name) => {
                    if let Some(d) = dir() {
                        crate::perf::ask_tally(d.join(format!("{name}.txt")));
                    }
                }
                Step::Perf(name) => {
                    let csv = crate::app::take_frames();
                    if let Some(d) = dir() {
                        let _ = std::fs::write(d.join(format!("{name}.csv")), csv);
                        // where its textures were made: place, how many, ms
                        let made: String = qrs_ui::paint::take_made_by()
                            .iter()
                            .map(|(at, n, us)| format!("{at}\t{n}\t{:.1}\n", *us as f64 / 1000.0))
                            .collect();
                        let px = ctx.content_rect().size() * ctx.pixels_per_point();
                        let atlas = ctx.fonts(|f| (f.font_image_size(), f.font_atlas_fill_ratio()));
                        let made = format!(
                            "window {:.0}x{:.0} atlas {}x{} full {:.2} playing {}\n{made}",
                            px.x,
                            px.y,
                            atlas.0[0],
                            atlas.0[1],
                            atlas.1,
                            crate::perf::PLAYING.load(std::sync::atomic::Ordering::Relaxed)
                        );
                        let _ = std::fs::write(d.join(format!("{name}.made")), made);
                    }
                }
                Step::Pixels(v) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(v / ctx.pixels_per_point()));
                    return;
                }
                Step::Size(v) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(v));
                    return;
                }
                Step::Quit => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
                Step::Done(line) => log(&line),
                Step::Run(f) => f(),
            }
        }
    }

    /// After each frame: keep frames coming while there's work, else poll the command file now and then.
    pub fn after(&self, ctx: &egui::Context) {
        if self.steps.is_empty() && self.shooting.is_none() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::key_of;
    use eframe::egui::Key;

    #[test]
    fn keys_take_modifiers() {
        assert_eq!(
            key_of("Enter").map(|(k, m)| (k, m.any())),
            Some((Key::Enter, false))
        );
        let (k, m) = key_of("Ctrl+R").unwrap();
        assert!(k == Key::R && m.ctrl && m.command && !m.shift);
        let (k, m) = key_of("Ctrl+Shift+Z").unwrap();
        assert!(k == Key::Z && m.ctrl && m.shift);
        assert!(key_of("Hyper+R").is_none());
        assert!(key_of("Nope").is_none());
    }
}
