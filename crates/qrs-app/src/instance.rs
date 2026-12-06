//! One quickRS per data folder (P54.39c, round-3 long-term review #5, D595; new in quickRS). config.json and
//! userdata.json are held in memory and written whole, so a second window on the same data replaced everything the
//! first saved since it started, and the two fought over the sound device. Now the first start holds a named mutex
//! (`Local\quickRS-<hash of the data folder>`; a lock file on other systems); a second start brings the first window
//! forward (or says quickRS is running) and exits.
//!
//! Still fine: a copy on its own data (`QUICKRS_DATA`, another folder: another name), the screenshot, gallery and
//! drive modes (never guarded), and the restarts after an update, a dev build swapped in (D67) or a restore: they
//! start with `--after-update <pid>`, wait for the old one to exit (which lets the mutex go) and then wait a little
//! more for it here.

use std::path::Path;
use std::time::{Duration, Instant};

/// The mutex's name for a data folder (case and slashes don't matter on Windows).
pub fn name_for(root: &Path) -> String {
    use sha2::Digest as _;
    let key = root.to_string_lossy().replace('/', "\\").to_lowercase();
    let h = sha2::Sha256::digest(key.trim_end_matches('\\').as_bytes());
    let hex: String = h.iter().take(8).map(|b| format!("{b:02x}")).collect();
    format!("Local\\quickRS-{hex}")
}

/// Whether this start is guarded: not the screenshot, gallery or drive modes (they run beside the owner's quickRS
/// on scratch data, and tests start several).
pub fn guarded(screenshots: bool, gallery: bool, drive: bool) -> bool {
    !(screenshots || gallery || drive)
}

/// Held for the life of the process (closed by Windows when it exits).
pub struct Guard {
    #[cfg(windows)]
    handle: windows::Win32::Foundation::HANDLE,
    #[cfg(not(windows))]
    _file: std::fs::File,
}

// (a mutex handle is a process-wide kernel handle: fine to hold or close from any thread)
unsafe impl Send for Guard {}

impl Drop for Guard {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

/// Take the guard for `name` (`lock_file`: where the lock lives on systems without named mutexes), trying for up to
/// `wait`. None: another quickRS holds it.
pub fn acquire(name: &str, #[allow(unused)] lock_file: &Path, wait: Duration) -> Option<Guard> {
    let t0 = Instant::now();
    loop {
        if let Some(g) = try_acquire(name, lock_file) {
            return Some(g);
        }
        if t0.elapsed() >= wait {
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(windows)]
fn try_acquire(name: &str, _lock_file: &Path) -> Option<Guard> {
    use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::HSTRING;
    unsafe {
        // (no mutex can be made at all, say a name clash with another kind of object: run unguarded, as before)
        let Ok(h) = CreateMutexW(None, false, &HSTRING::from(name)) else {
            return Some(Guard {
                handle: windows::Win32::Foundation::HANDLE::default(),
            });
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(h);
            return None;
        }
        Some(Guard { handle: h })
    }
}

#[cfg(not(windows))]
fn try_acquire(_name: &str, lock_file: &Path) -> Option<Guard> {
    if let Some(d) = lock_file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let Ok(f) = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_file)
    else {
        return Some(Guard {
            _file: std::fs::File::open("/dev/null").ok()?,
        });
    };
    match f.try_lock() {
        Ok(()) => Some(Guard { _file: f }),
        Err(_) => None,
    }
}

/// Where the running quickRS writes its process id (for a second start to find its window).
pub fn pid_file(cache: &Path) -> std::path::PathBuf {
    cache.join("instance.pid")
}

/// The guard held: this process's id written for a second start.
pub fn note_pid(cache: &Path) {
    let _ = std::fs::create_dir_all(cache);
    let _ = std::fs::write(pid_file(cache), std::process::id().to_string());
}

/// A second start: the first quickRS's window brought forward (restored if minimised). False when it couldn't be
/// found (the caller says quickRS is running).
pub fn bring_forward(cache: &Path) -> bool {
    let Some(pid) = std::fs::read_to_string(pid_file(cache))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
    else {
        return false;
    };
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{HWND, LPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE,
            SetForegroundWindow, ShowWindow,
        };
        use windows::core::BOOL;
        struct Find {
            pid: u32,
            found: Option<HWND>,
        }
        unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
            let f = unsafe { &mut *(l.0 as *mut Find) };
            let mut p = 0u32;
            unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
            if p == f.pid && unsafe { IsWindowVisible(h) }.as_bool() {
                f.found = Some(h);
                return BOOL(0);
            }
            BOOL(1)
        }
        let mut f = Find { pid, found: None };
        let _ = EnumWindows(Some(each), LPARAM(&mut f as *mut Find as isize));
        if let Some(h) = f.found {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = SetForegroundWindow(h);
            return true;
        }
        false
    }
    // macOS: the app with that process id activated, all its windows forward (P54.42, D662). A second copy of
    // quickRS.app started from Finder never gets here (macOS activates the running one itself); this is for two
    // copies of the app (Downloads and Applications) or a start from the terminal
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};
        let Ok(pid) = i32::try_from(pid) else {
            return false;
        };
        let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else {
            return false;
        };
        if app.isTerminated() {
            return false;
        }
        // (macOS 14+ may refuse this from a process that isn't active itself; the copy still exits, and the common
        // case, a second open from Finder or the Dock, never gets here. Opening the bundle with `open` instead was
        // tried and dropped: when the running copy was started outside LaunchServices it starts a new copy, on the
        // default data folder, D662)
        #[allow(deprecated)]
        app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = pid;
        false
    }
}

/// No window to bring forward: say so in a message box (the release exe has no console).
pub fn say_running() {
    let msg = "quickRS is already running. Look for its window or its icon on the taskbar.";
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
        use windows::core::HSTRING;
        MessageBoxW(
            None,
            &HSTRING::from(msg),
            &HSTRING::from("quickRS"),
            MB_OK | MB_ICONINFORMATION,
        );
    }
    // macOS: an app bundle has no terminal either, so an alert (osascript's own, which needs no permission)
    #[cfg(target_os = "macos")]
    {
        eprintln!("{msg}");
        let script = "display alert \"quickRS\" message \"quickRS is already running. Look for its window, or \
                      click its icon in the Dock.\"";
        let _ = std::process::Command::new("/usr/bin/osascript")
            .args(["-e", script])
            .status();
    }
    // Linux (P54.43, D673): a desktop notification when the desktop has one (`notify-send`, libnotify; started from
    // the app menu nobody sees stderr); window managers differ too much to bring a window forward from outside
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        eprintln!("{msg}");
        let _ = std::process::Command::new("notify-send")
            .args(["--app-name=quickRS", "--icon=quickrs", "quickRS", msg])
            .stderr(std::process::Stdio::null())
            .status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_folder_one_name_and_case_does_not_matter() {
        let a = name_for(Path::new(r"C:\Users\x\AppData\Roaming\quickRS"));
        assert_eq!(a, name_for(Path::new("c:/users/x/appdata/roaming/quickrs/")));
        assert_ne!(
            a,
            name_for(Path::new(r"C:\scratch\testdata")),
            "QUICKRS_DATA copies run beside it"
        );
        assert!(a.starts_with("Local\\quickRS-") && a.len() == "Local\\quickRS-".len() + 16);
    }

    #[test]
    fn test_modes_are_never_guarded() {
        assert!(guarded(false, false, false));
        assert!(!guarded(true, false, false) && !guarded(false, true, false) && !guarded(false, false, true));
    }

    #[test]
    fn a_second_guard_is_refused_until_the_first_goes() {
        let d = tempfile::tempdir().unwrap();
        let name = name_for(d.path());
        let lock = d.path().join("instance.lock");
        let first = acquire(&name, &lock, Duration::ZERO).expect("the first start");
        let t = Instant::now();
        assert!(
            acquire(&name, &lock, Duration::from_millis(300)).is_none(),
            "a second start"
        );
        assert!(t.elapsed() >= Duration::from_millis(300), "it waited");
        // another data folder: its own guard
        let other = tempfile::tempdir().unwrap();
        assert!(
            acquire(
                &name_for(other.path()),
                &other.path().join("instance.lock"),
                Duration::ZERO
            )
            .is_some()
        );
        // the first one gone (as after an update's restart): the next start gets it, even while waiting
        let h = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(first);
        });
        assert!(acquire(&name, &lock, Duration::from_secs(3)).is_some());
        h.join().unwrap();
    }
}
