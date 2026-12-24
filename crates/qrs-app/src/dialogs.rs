//! The system's file dialogs (rfd: Windows' own, the Mac's, and on Linux the desktop's own through its xdg portal):
//! a folder of songs, a keys file. They block the window while open, as any native dialog does.
//!
//! Linux (P28.3): a desktop without a portal (a bare window manager, some minimal installs) shows no dialog at all, and
//! rfd answers "nothing picked" at once. A pick that ends that fast with nothing is taken as no dialog, and
//! `unavailable` says so, for the caller to say what to do instead.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// What to do when there's no file dialog (shown by the callers).
pub const NO_PICKER: &str = "No file picker on this desktop: drop the folder onto quickRS's window instead (or install \
     xdg-desktop-portal-gtk, or -kde on KDE)";

static UNAVAILABLE: AtomicBool = AtomicBool::new(false);

/// Whether the last pick found no dialog to show (Linux without an xdg portal).
pub fn unavailable() -> bool {
    UNAVAILABLE.load(Ordering::Relaxed)
}

/// Runs a pick and notes whether a dialog was there: nothing picked within a moment is no dialog (no one cancels
/// that fast). Only on Linux, where a missing portal is possible.
fn noted(pick: impl FnOnce() -> Option<PathBuf>) -> Option<PathBuf> {
    let t = Instant::now();
    let got = pick();
    let none_shown = cfg!(target_os = "linux") && got.is_none() && t.elapsed() < Duration::from_millis(300);
    UNAVAILABLE.store(none_shown, Ordering::Relaxed);
    got
}

// Android has no rfd: the pickers find nothing (songs and keys go in the app's files folder, see android.rs)
#[cfg(target_os = "android")]
mod rfd {
    use std::path::{Path, PathBuf};
    pub struct FileDialog;
    impl FileDialog {
        pub fn new() -> Self { FileDialog }
        pub fn set_title(self, _: &str) -> Self { self }
        pub fn set_directory(self, _: &Path) -> Self { self }
        pub fn add_filter(self, _: &str, _: &[&str]) -> Self { self }
        pub fn pick_folder(self) -> Option<PathBuf> { None }
        pub fn pick_file(self) -> Option<PathBuf> { None }
        pub fn pick_files(self) -> Option<Vec<PathBuf>> { None }
        pub fn set_file_name(self, _: &str) -> Self { self }
        pub fn save_file(self) -> Option<PathBuf> { None }
    }
}

/// A folder of songs, starting at `from` when it's a folder.
pub fn pick_folder(from: Option<&Path>) -> Option<PathBuf> {
    pick_folder_titled("Add a folder of songs", from)
}

/// A folder for something else (`title` says what), starting at `from` when it's a folder.
pub fn pick_folder_titled(title: &str, from: Option<&Path>) -> Option<PathBuf> {
    if let Some(got) = crate::drive::pick(title) {
        return got;
    }
    let mut d = rfd::FileDialog::new().set_title(title);
    if let Some(f) = from.filter(|f| f.is_dir()) {
        d = d.set_directory(f);
    }
    noted(|| d.pick_folder())
}

/// Captures to add, as many as you like (P54.16): .nam files (amps, pedals) and .wav files (cab IRs). `only`: just one
/// kind's extension (the captures dialog's tab). Empty: none picked.
pub fn pick_capture_files_of(title: &str, only: Option<(&str, &str)>) -> Vec<PathBuf> {
    if let Some(got) = crate::drive::pick(title) {
        return got.into_iter().collect();
    }
    let d = match only {
        Some((what, ext)) => rfd::FileDialog::new().set_title(title).add_filter(what, &[ext]),
        None => rfd::FileDialog::new()
            .set_title(title)
            .add_filter("NAM captures and IRs", &["nam", "wav"]),
    }
    .add_filter("All files", &["*"]);
    let t = Instant::now();
    let got = d.pick_files().unwrap_or_default();
    UNAVAILABLE.store(
        cfg!(target_os = "linux") && got.is_empty() && t.elapsed() < Duration::from_millis(300),
        Ordering::Relaxed,
    );
    got
}

/// `pick_capture_files_of` for any capture.
pub fn pick_capture_files() -> Vec<PathBuf> {
    pick_capture_files_of("Add NAM captures and IRs", None)
}

/// A keys file (keys.json, or Notepad's keys.json.txt), or an RS tool's file to find the keys in (D198).
pub fn pick_keys_file() -> Option<PathBuf> {
    if let Some(got) = crate::drive::pick("Load a keys file") {
        return got;
    }
    let d = rfd::FileDialog::new()
        .set_title("Load a keys file")
        .add_filter("Keys file or RS tool", &["json", "txt", "dll"])
        .add_filter("All files", &["*"]);
    noted(|| d.pick_file())
}

/// Where to save the tab's PDF (P54.22), `name` offered; ".pdf" added when the name typed has no such ending.
pub fn save_pdf(name: &str) -> Option<PathBuf> {
    let got = match crate::drive::pick("Export as PDF") {
        Some(got) => got,
        None => noted(|| {
            rfd::FileDialog::new()
                .set_title("Export as PDF")
                .set_file_name(name)
                .add_filter("PDF", &["pdf"])
                .save_file()
        }),
    }?;
    Some(with_pdf(got))
}

fn with_pdf(p: PathBuf) -> PathBuf {
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        p
    } else {
        let mut s = p.into_os_string();
        s.push(".pdf");
        PathBuf::from(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_keeps_its_name_and_gets_its_ending() {
        assert_eq!(with_pdf("a/Song.PDF".into()), PathBuf::from("a/Song.PDF"));
        assert_eq!(with_pdf("a/Song v1.2".into()), PathBuf::from("a/Song v1.2.pdf"));
    }
}
