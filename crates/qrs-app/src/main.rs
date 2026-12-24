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

fn main() -> anyhow::Result<()> {
    qrs_app::desktop_main()
}
