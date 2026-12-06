//! A Desktop shortcut to quickRS (P54.39d, D612; new code, no Python source): Settings › About's "Create desktop
//! shortcut", so nobody needs the kit's make_shortcut.ps1 ("Run with PowerShell", which a beginner may not dare).
//! The shortcut is `quickRS.lnk` on the user's Desktop (a OneDrive-redirected one too), pointing at the running exe
//! with its folder as the working folder and its own icon, the same as make_shortcut.ps1 makes.
//!
//! Linux (P54.43, D672): the same button puts quickRS in the desktop's app menu instead (an AppImage or a tar.gz
//! folder isn't installed anywhere, so it's in no menu): `quickrs.desktop` in `$XDG_DATA_HOME/applications`
//! (`~/.local/share/applications`), starting the AppImage (`$APPIMAGE`, set by its runtime) or else this program,
//! with the window's icon written beside it. A Desktop icon on Linux is up to each desktop (GNOME shows none), so
//! the menu is the one place that works everywhere. Macs: none (the app is dragged to Applications).

use std::path::{Path, PathBuf};

/// The shortcut's file name.
#[cfg(not(target_os = "linux"))]
pub const NAME: &str = "quickRS.lnk";
/// The menu entry's file name (the window's app id, so the desktop pairs the window with the entry and its icon).
#[cfg(target_os = "linux")]
pub const NAME: &str = "quickrs.desktop";

/// Whether this system gets the button (Settings › About): Windows' Desktop shortcut, Linux's app-menu entry.
pub const OFFERED: bool = cfg!(any(windows, target_os = "linux"));

/// Where the shortcut goes: `<desktop>/quickRS.lnk` (Linux: `<applications>/quickrs.desktop`).
pub fn link_in(desktop: &Path) -> PathBuf {
    desktop.join(NAME)
}

/// The user's Desktop folder (None off Windows, or when Windows doesn't say).
#[cfg(windows)]
pub fn desktop() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: SHGetKnownFolderPath fills a CoTaskMem string that is read once and freed here.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// Linux: the app menu's folder, `$XDG_DATA_HOME/applications` (`~/.local/share/applications`).
#[cfg(target_os = "linux")]
pub fn desktop() -> Option<PathBuf> {
    data_home().map(|d| d.join("applications"))
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn desktop() -> Option<PathBuf> {
    None
}

/// `$XDG_DATA_HOME`, else `~/.local/share` (the XDG base-directory rule: a relative XDG_DATA_HOME is ignored).
#[cfg(target_os = "linux")]
fn data_home() -> Option<PathBuf> {
    let x = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    if let Some(x) = x.filter(|x| x.is_absolute()) {
        return Some(x);
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|h| h.is_absolute())
        .map(|h| h.join(".local").join("share"))
}

/// Whether a quickRS shortcut is on the Desktop already.
pub fn exists() -> bool {
    desktop().is_some_and(|d| link_in(&d).is_file())
}

/// Make (or remake) the Desktop shortcut to this exe; its path when done.
#[cfg(windows)]
pub fn create() -> Result<PathBuf, String> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};
    let exe = std::env::current_exe().map_err(|e| format!("couldn't tell where quickRS is: {e}"))?;
    let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let desk = desktop().ok_or("Windows didn't say where your Desktop is")?;
    let path = link_in(&desk);
    // SAFETY: COM set up on this thread first (a second call is harmless); every string lives across its call.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| format!("{e}"))?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))
            .map_err(|e| format!("{e}"))?;
        link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))
            .map_err(|e| format!("{e}"))?;
        link.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)
            .map_err(|e| format!("{e}"))?;
        link.SetDescription(&HSTRING::from("quickRS: your RS songs, played and practised"))
            .map_err(|e| format!("{e}"))?;
        let file: IPersistFile = link.cast().map_err(|e| format!("{e}"))?;
        file.Save(&HSTRING::from(path.as_os_str()), true)
            .map_err(|e| format!("{e}"))?;
    }
    Ok(path)
}

/// Linux: the app menu's entry (and its icon), remade each time so it follows a moved or renamed AppImage.
#[cfg(target_os = "linux")]
pub fn create() -> Result<PathBuf, String> {
    let target = match std::env::var_os("APPIMAGE").map(PathBuf::from) {
        Some(a) if a.is_file() => a,
        _ => std::env::current_exe().map_err(|e| format!("couldn't tell where quickRS is: {e}"))?,
    };
    let apps = desktop().ok_or("no home folder (HOME isn't set)")?;
    let icons = data_home()
        .ok_or("no home folder (HOME isn't set)")?
        .join("icons/hicolor/256x256/apps");
    std::fs::create_dir_all(&apps).map_err(|e| format!("{}: {e}", apps.display()))?;
    std::fs::create_dir_all(&icons).map_err(|e| format!("{}: {e}", icons.display()))?;
    let icon = icons.join("quickrs.png");
    std::fs::write(&icon, crate::ICON_PNG).map_err(|e| format!("{}: {e}", icon.display()))?;
    let path = link_in(&apps);
    std::fs::write(&path, desktop_entry(&target, &icon)).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn create() -> Result<PathBuf, String> {
    Err("A Desktop shortcut is made on Windows only".into())
}

/// The app menu's entry for `program` (Linux; the same keys as the AppImage's own, tools/linux/bundle.sh).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn desktop_entry(program: &Path, icon: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=quickRS\nGenericName=Guitar practice player\n\
         Comment=Play your own RS2014 songs with your real guitar\nExec={} %f\nIcon={}\nTerminal=false\n\
         Categories=AudioVideo;Audio;Music;\nKeywords=guitar;bass;rocksmith;tab;practice;\n\
         StartupWMClass=quickrs\n",
        exec_arg(&program.to_string_lossy()),
        icon.to_string_lossy().replace('\\', "\\\\")
    )
}

/// A path as one argument of a desktop entry's `Exec` key: quoted when it has to be, with `"`, `` ` ``, `$` and `\`
/// escaped inside the quotes, then every backslash doubled again for the key's string escaping (the Desktop Entry
/// Specification's two levels).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn exec_arg(s: &str) -> String {
    const RESERVED: &[char] = &[
        ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')', '`',
    ];
    let s = s.replace('%', "%%");
    if !s.contains(RESERVED) {
        return s;
    }
    let mut q = String::from("\"");
    for c in s.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            q.push('\\');
        }
        q.push(c);
    }
    q.push('"');
    q.replace('\\', "\\\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(not(target_os = "linux"))]
    fn the_shortcut_is_quickrs_lnk_on_the_desktop() {
        assert_eq!(link_in(Path::new("D")), Path::new("D").join("quickRS.lnk"));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn the_menu_entry_is_named_for_the_app_id() {
        assert_eq!(link_in(Path::new("A")), Path::new("A").join("quickrs.desktop"));
    }

    #[test]
    fn exec_paths_are_quoted_only_when_they_must_be() {
        assert_eq!(exec_arg("/home/a/quickRS.AppImage"), "/home/a/quickRS.AppImage");
        assert_eq!(exec_arg("/home/a/My Apps/q"), "\"/home/a/My Apps/q\"");
        // `$` escaped for the quoting, that backslash doubled for the key
        assert_eq!(exec_arg("/x/$y z"), "\"/x/\\\\$y z\"");
        assert_eq!(exec_arg("/x/50%"), "/x/50%%");
    }

    #[test]
    fn the_entry_starts_the_program_with_its_icon() {
        let e = desktop_entry(
            Path::new("/opt/q q/quickRS.AppImage"),
            Path::new("/h/.local/share/icons/quickrs.png"),
        );
        assert!(e.starts_with("[Desktop Entry]\n"));
        assert!(e.contains("\nExec=\"/opt/q q/quickRS.AppImage\" %f\n"));
        assert!(e.contains("\nIcon=/h/.local/share/icons/quickrs.png\n"));
        assert!(e.contains("\nStartupWMClass=quickrs\n"));
    }
}
