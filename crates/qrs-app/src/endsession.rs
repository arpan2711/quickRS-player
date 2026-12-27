//! Windows log-off and shutdown (P61.28, D972): no `on_exit` runs then, so what's queued to be saved is written
//! before Windows is answered. A hidden window of its own thread, so a busy window thread doesn't hold it up. Once
//! the session really ends, the app is asked to save what only it holds (the recording, the loop take, the room's
//! rig, the learned timing), as after a crash (round 2 L2).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui;

/// The app is asked to save, by when.
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
static SAVED: AtomicBool = AtomicBool::new(false);
static APP: OnceLock<egui::Context> = OnceLock::new();

/// Once, after Windows said the session ends: save everything within this long, then call `saved`.
pub fn asked() -> Option<Duration> {
    let by = ASKED.lock().unwrap_or_else(PoisonError::into_inner).take()?;
    Some(by.saturating_duration_since(Instant::now()))
}

pub fn saved() {
    SAVED.store(true, SeqCst);
}

/// Ask the app to save, and wait for it (at most `limit`): its next frame does it (`app_recover`).
#[cfg_attr(not(windows), allow(dead_code))]
fn ask_app(limit: Duration) {
    let Some(ctx) = APP.get() else { return };
    SAVED.store(false, SeqCst);
    let t = Instant::now();
    *ASKED.lock().unwrap_or_else(PoisonError::into_inner) = Some(t + limit);
    ctx.request_repaint();
    while !SAVED.load(SeqCst) && t.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// What else to do once Windows says the session really ends.
#[cfg(windows)]
type OnEnd = Box<dyn Fn(Duration) + Send>;
#[cfg(windows)]
static ON_END: Mutex<Option<OnEnd>> = Mutex::new(None);

/// Run `f` when the log-off or shutdown goes through (the last one given counts), within the time it's given.
#[cfg(windows)]
pub fn on_end(f: impl Fn(Duration) + Send + 'static) {
    *ON_END.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(f));
}

/// Drive mode's `logoff`: what a log-off runs, on a thread of its own, then the process ended as Windows ends it.
#[cfg(all(windows, feature = "shots"))]
pub fn log_off() {
    let _ = std::thread::Builder::new().name("log-off".into()).spawn(|| {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        unsafe {
            proc(
                HWND::default(),
                windows::Win32::UI::WindowsAndMessaging::WM_ENDSESSION,
                WPARAM(1),
                LPARAM(0),
            )
        };
        std::process::exit(0);
    });
}

/// Windows waits about 5 s for each answer before it ends the app anyway: everything an answer waits for shares this
/// (they were 3, 4 and 2 s one after the other, R3 L3).
#[cfg_attr(not(windows), allow(dead_code))] // (only Windows asks)
const LIMIT: Duration = Duration::from_millis(4500);

/// Run `steps` one after the other in `limit` altogether: each may take its share (the first of the pair) of what is
/// left then, so a step that hangs never uses up the later ones' time, and what a quick one leaves is theirs.
#[cfg_attr(not(windows), allow(dead_code))]
fn in_turn(limit: Duration, steps: &[(f32, &dyn Fn(Duration))]) {
    let end = Instant::now() + limit;
    for (i, (share, step)) in steps.iter().enumerate() {
        let left = end.saturating_duration_since(Instant::now());
        let of: f32 = steps[i..].iter().map(|s| s.0).sum();
        step(left.mul_f32((share / of).clamp(0.0, 1.0)));
    }
}

#[cfg(windows)]
pub fn watch(ctx: &egui::Context) {
    if APP.set(ctx.clone()).is_err() {
        return; // (watching already)
    }
    let thread = std::thread::Builder::new().name("qrs-end-session".into());
    let _ = thread.spawn(|| unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DispatchMessageW, GWLP_WNDPROC, GetMessageW, MSG, SetWindowLongPtrW,
            WINDOW_EX_STYLE, WS_OVERLAPPED,
        };
        use windows::core::w;
        // (a top-level window, never shown: message-only windows aren't asked)
        let Ok(window) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!(""),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        ) else {
            return;
        };
        SetWindowLongPtrW(window, GWLP_WNDPROC, proc as *const () as isize);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    });
}

#[cfg(windows)]
unsafe extern "system" fn proc(
    window: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_ENDSESSION, WM_QUERYENDSESSION};
    if msg == WM_QUERYENDSESSION {
        let _ = qrs_library::saver::flush(LIMIT);
    }
    // (only once it's certain: a log-off another program calls off leaves the app running)
    if msg == WM_ENDSESSION && wparam.0 != 0 {
        // the app first: it queues what matters most first (`save_within`), and the takes and the files are written
        // meanwhile, each on its own thread. Then what it didn't get to wait for.
        in_turn(
            LIMIT,
            &[
                (6.0, &ask_app),
                (2.0, &|left| {
                    let _ = qrs_library::saver::flush(left);
                }),
                (1.0, &|left| {
                    if let Some(f) = &*ON_END.lock().unwrap_or_else(PoisonError::into_inner) {
                        f(left);
                    }
                }),
            ],
        );
    }
    unsafe { DefWindowProcW(window, msg, wparam, lparam) }
}

#[cfg(not(windows))]
pub fn watch(ctx: &egui::Context) {
    let _ = APP.set(ctx.clone());
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::WM_QUERYENDSESSION;

    #[test]
    fn a_log_off_is_allowed_once_the_saves_are_written() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("note.json");
        qrs_library::saver::job({
            let p = p.clone();
            move || {
                std::thread::sleep(Duration::from_millis(100));
                let _ = qrs_library::paths::write_atomic(&p, "{}");
            }
        });
        // (no window needed: DefWindowProc of none answers the question with TRUE or 0, the flush is the point)
        let none = windows::Win32::Foundation::HWND::default();
        unsafe { proc(none, WM_QUERYENDSESSION, WPARAM(0), LPARAM(0)) };
        assert!(p.is_file());
    }

    /// Round 2 L2: once the session really ends, the app is asked to save, and Windows waits for it.
    #[test]
    fn the_app_is_asked_to_save_and_waited_for() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let _ = APP.set(egui::Context::default());
        let done = std::sync::Arc::new(AtomicBool::new(false));
        let d = done.clone();
        let app = std::thread::spawn(move || {
            while asked().is_none() {
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(Duration::from_millis(100));
            d.store(true, Ordering::SeqCst);
            saved();
        });
        ask_app(Duration::from_secs(3));
        assert!(done.load(Ordering::SeqCst), "answered before the app had saved");
        app.join().unwrap();
    }

    /// R3 L3: whatever hangs, Windows is answered in time, and every step still gets some.
    #[test]
    fn the_steps_share_one_limit() {
        use std::cell::RefCell;
        let got = RefCell::new(Vec::new());
        let hang = |left: Duration| {
            got.borrow_mut().push(left.as_millis() as i64);
            std::thread::sleep(left);
        };
        let quick = |left: Duration| got.borrow_mut().push(left.as_millis() as i64);
        let t = Instant::now();
        in_turn(
            Duration::from_millis(2700),
            &[(6.0, &hang), (2.0, &hang), (1.0, &hang)],
        );
        assert!(t.elapsed() < Duration::from_millis(4000), "{:?}", t.elapsed());
        assert!(got.borrow().iter().all(|g| *g > 20), "{got:?}");
        got.borrow_mut().clear();
        in_turn(
            Duration::from_millis(900),
            &[(6.0, &quick), (2.0, &quick), (1.0, &quick)],
        );
        // (what the quick ones left is the last one's)
        assert!(got.borrow()[2] > 700, "{got:?}");
        assert!(LIMIT < Duration::from_secs(5));
    }

    /// P61 L4: a log-off mid-scan is a clean close (the scan's marker is cleared), a called-off one isn't.
    #[test]
    fn a_log_off_that_goes_through_is_told() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use windows::Win32::UI::WindowsAndMessaging::WM_ENDSESSION;
        let told = Arc::new(AtomicUsize::new(0));
        let n = told.clone();
        on_end(move |_| {
            n.fetch_add(1, Ordering::SeqCst);
        });
        let none = windows::Win32::Foundation::HWND::default();
        unsafe {
            proc(none, WM_QUERYENDSESSION, WPARAM(0), LPARAM(0));
            proc(none, WM_ENDSESSION, WPARAM(0), LPARAM(0));
        }
        assert_eq!(told.load(Ordering::SeqCst), 0);
        unsafe { proc(none, WM_ENDSESSION, WPARAM(1), LPARAM(0)) };
        assert_eq!(told.load(Ordering::SeqCst), 1);
    }
}
