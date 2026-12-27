//! After the window has gone for a bad reason (new in quickRS): a lost GPU saves and starts again where you were
//! (D968), a crash saves and says so (D969). The app is kept here, outside eframe (`Shell`), so that it is still
//! there to save once a panic has unwound.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

use eframe::egui;

use crate::app::QuickRs;
use crate::devswap::{self, Resume};

/// A third lost GPU in a row stops.
const GIVE_UP: u32 = 3;

pub type Slot = Rc<RefCell<Option<QuickRs>>>;

/// What eframe runs: the app in its slot.
pub struct Shell(pub Slot);

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if let Some(app) = self.0.borrow_mut().as_mut() {
            app.ui(ui, frame);
        }
    }

    /// (also run while the window is hidden, when `ui` isn't: sleep and log-off are acted on minimised, round 2 L3)
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Ok(mut s) = self.0.try_borrow_mut()
            && let Some(app) = s.as_mut()
        {
            app.power_step(ctx);
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Ok(mut s) = self.0.try_borrow_mut()
            && let Some(app) = s.as_mut()
        {
            app.raw_input_hook(ctx, raw);
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        match self.0.try_borrow() {
            Ok(s) if s.is_some() => s
                .as_ref()
                .map_or_else(Default::default, |a| a.clear_color(visuals)),
            _ => [0.0, 0.0, 0.0, 1.0],
        }
    }

    fn on_exit(&mut self) {
        if let Some(app) = self.0.borrow_mut().as_mut() {
            app.on_exit();
        }
    }
}

/// The main thread's panic came out of the graphics libraries.
static GPU_PANIC: AtomicBool = AtomicBool::new(false);

/// Note where the main thread panics (after `applog::init`, whose hook still logs it).
pub fn note_panics() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().name() == Some("main")
            && info.location().is_some_and(|l| l.file().contains("wgpu"))
        {
            GPU_PANIC.store(true, SeqCst);
        }
        before(info);
    }));
}

/// The window closed because of the graphics.
pub fn gpu_failed() -> bool {
    crate::gpu::lost() || GPU_PANIC.load(SeqCst)
}

/// How this run was started, for the next.
pub struct Start {
    pub silent: bool,
    /// A test run (drive, screenshots, the self-test): no message box.
    pub quiet: bool,
    /// Where this run was to resume, in case it died before it got there.
    pub resumed: Option<Resume>,
}

fn log_line() -> String {
    crate::applog::path().map_or_else(String::new, |p| p.display().to_string())
}

/// Stop the sound behind whatever comes next (round 2 M4): a message box can wait for hours.
fn quiet(app: &Slot) {
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Ok(s) = app.try_borrow() else { return };
        if let Some(audio) = s.as_ref().and_then(|a| a.state.audio.as_ref())
            && !audio.engine.silence()
        {
            crate::applog::write("crash: the sound couldn't be stopped");
        }
    }));
    if ran.is_err() {
        crate::applog::write("crash: stopping the sound failed");
    }
}

/// Save what's open; where to resume, and whether it all saved.
fn save(app: &Slot, start: &Start) -> (Resume, bool) {
    let mut resume = start.resumed.clone().unwrap_or_default();
    let mut saved = true;
    quiet(app);
    let run = |f: &mut dyn FnMut(&mut QuickRs)| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if let Ok(mut s) = app.try_borrow_mut()
                && let Some(app) = s.as_mut()
            {
                f(app);
            }
        }))
        .is_ok()
    };
    // (saving first, each on its own: a panic in finding where you were mustn't lose what you did, round 2 L1)
    let ran = run(&mut |app| saved = app.save_everything());
    run(&mut |app| resume = app.resume_after_crash());
    (resume, saved && ran)
}

/// The graphics failed: save, then start again where you were; after a third time in a row, stop and say why.
pub fn after_gpu(app: &Slot, start: &Start, cache: &Path) {
    let (mut resume, saved) = save(app, start);
    let streak = crate::gpu::note_loss(cache);
    crate::applog::write(&format!(
        "graphics: failed ({streak} in a row), everything saved: {saved}"
    ));
    if streak >= GIVE_UP {
        tell(
            start,
            &format!(
                "quickRS's graphics stopped working three times in a row, so it has closed.\n\n{}\n\n\
                 Restarting the computer or updating the graphics driver usually fixes this. Details are in:\n{}",
                saved_words(saved),
                log_line()
            ),
            false,
        );
        return;
    }
    resume.gpu = streak;
    let file = devswap::resume_file(cache);
    let again = devswap::write_resume(&file, &resume)
        .and_then(|()| devswap::this_exe())
        .and_then(|exe| devswap::relaunch(&exe, Some(&file), start.silent));
    match again {
        Ok(pid) => crate::applog::write(&format!("graphics: started quickRS again (process {pid})")),
        Err(e) => {
            crate::applog::write(&format!("graphics: couldn't start again: {e}"));
            tell(
                start,
                &format!(
                    "quickRS's graphics stopped working and it couldn't start again.\n\n{}\n\n\
                     Please open quickRS again. Details are in:\n{}",
                    saved_words(saved),
                    log_line()
                ),
                false,
            );
        }
    }
}

/// quickRS crashed: save, say what happened and where the log is, and offer to start again.
pub fn after_crash(app: &Slot, start: &Start) {
    let ran = app.try_borrow().is_ok_and(|s| s.is_some());
    let (_, saved) = save(app, start);
    let saved = if ran { saved_words(saved) } else { "" };
    let text = format!(
        "quickRS stopped because something went wrong inside it.\n\n{saved}{}What happened is written in:\n{}",
        if saved.is_empty() { "" } else { "\n\n" },
        log_line()
    );
    if tell(start, &text, cfg!(windows))
        && let Err(e) = devswap::this_exe().and_then(|exe| devswap::relaunch(&exe, None, start.silent))
    {
        crate::applog::write(&format!("crash: couldn't start again: {e}"));
    }
}

fn saved_words(saved: bool) -> &'static str {
    if saved {
        "Your settings, scores and any recording were saved."
    } else {
        "Some of what you did last may not have been saved."
    }
}

/// A plain system message; `ask`: with "start it again?", and whether the answer was yes. A test run only logs it.
fn tell(start: &Start, text: &str, ask: bool) -> bool {
    let text = if ask {
        format!("{text}\n\nStart quickRS again?")
    } else {
        text.to_string()
    };
    if start.quiet || cfg!(test) {
        crate::applog::write(&format!("message (not shown in a test run): {text}"));
        return false;
    }
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            IDYES, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_YESNO, MessageBoxW,
        };
        use windows::core::HSTRING;
        let buttons = if ask { MB_YESNO } else { MB_OK };
        return MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from("quickRS"),
            buttons | MB_ICONERROR | MB_SETFOREGROUND,
        ) == IDYES
            && ask;
    }
    #[cfg(target_os = "macos")]
    {
        let esc = text.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!("display alert \"quickRS\" message \"{esc}\"");
        let _ = std::process::Command::new("/usr/bin/osascript")
            .args(["-e", &script])
            .status();
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        eprintln!("{text}");
        let _ = std::process::Command::new("notify-send")
            .args(["--app-name=quickRS", "--icon=quickrs", "quickRS", &text])
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[allow(unreachable_code)]
    false
}
