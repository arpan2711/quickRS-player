//! Recording what you hear (P23.9, owner request): R in the song player or the amp room starts a recording of the
//! output's whole mix (the song, the synth, your guitar through the rig), R again pauses and resumes it, Shift R
//! stops and saves it (owner request, 2026-10-29). One recorder for both pages (`qrs_audio::recorder`: the engine's
//! record tap drained to a WAV on its own thread). Files go to the recordings folder (config.json `recordings_dir`,
//! else `quickRS Recordings` in your Music folder): a song's named after it, `Reptilia - quickRS 2026-10-29
//! 14-03-22.wav`, the amp room's after the time and the rig, `quickRS 2026-10-29 14-03-22 Plexi Crunch.wav`
//! (P23.13). Leaving the page it was started on stops and saves it. While it runs the page shows `badge` (the red
//! lamp, the time, the keys); when it's saved the app shows `saved_notice` (the file's name and Open folder) over
//! whatever page is up.
//!
//! The airlock (P23.13, owner request): a recording is written to `<data>/.quickrs-cache/recording/`, and only once
//! it's stopped, its header written and the file closed (the recorder's thread joined) is it moved into the
//! recordings folder under its final name, so a file there is always whole and never held open. A recording under
//! a second is deleted. One left behind by a crash is moved there on the next start as `... (recovered).wav`.
//!
//! The dry guitar (P63.9): a recording made in the amp room keeps the guitar as it came in too, in `<name> (dry).wav`
//! beside it, so it can go round through another rig later (config.json `recordings_dry`, on unless switched off). The
//! two are one take: written, moved, recovered, renamed and deleted together (`room::takes`). A file whose name ends in
//! `(dry)` is always that: no recording gets such a name. A song's recording has none: it's the song you'd want with it.
//!
//! The song player's loop takes (D30: scored, with their JSON) are Ctrl R and go to the takes folder.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Align2, Pos2, Rect, Response, Sense, Ui, pos2, vec2};
use qrs_audio::Engine;
use qrs_audio::recorder::{Recorder, Saved, dry_beside, is_dry, move_both, repair_both, repair_wav};
use qrs_library::Config;
use qrs_ui::icons;
use qrs_ui::keys::{CapOn, keycap, keycap_width};
use qrs_ui::paint::{self, Fill};
use qrs_ui::text::{self, Style};
use qrs_ui::theme::t;
use qrs_ui::units::px;
use qrs_ui::widgets::{self, ButtonStyle};

use crate::state::AppState;

/// Which page a recording was started on (leaving it stops the recording; it names the file too).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Player,
    Room,
}

/// What a page shows while recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Status {
    pub seconds: f64,
    pub paused: bool,
}

struct Active {
    take: Take,
    page: Page,
}

/// How long the "Saved" notice stays (hovering it keeps it).
const SAVED_FOR: Duration = Duration::from_secs(10);
/// The same for a take the last session closed on, told at the start: the eyes are still on their way in, and it's the
/// one time it's said.
const START_FOR: Duration = Duration::from_secs(20);
/// A recording shorter than this is deleted, not saved (R then Shift R by mistake).
pub const MIN_SECONDS: f64 = 1.0;
/// A file in the airlock untouched for this long was left behind (a running recording rewrites its header every
/// 5 s), so a recording another quickRS is making now is never taken.
const LEFT_BEHIND_AFTER: Duration = Duration::from_secs(30);

/// config.json: keep the dry guitar beside what the amp room records (P63.9; missing: yes).
const KEEP_DRY: &str = "recordings_dry";

pub fn keeps_dry(cfg: &Config) -> bool {
    cfg.bool(KEEP_DRY, true)
}

/// (The caller saves config.json. A recording that runs goes on as it began.)
pub fn set_keeps_dry(cfg: &mut Config, on: bool) {
    cfg.set(KEEP_DRY, on);
}

#[derive(Default)]
pub struct Recording {
    active: Option<Active>,
    /// The last recording saved and when (the notice), how long it was.
    saved: Option<(PathBuf, f64, Instant)>,
    /// Stopped recordings still being copied to a folder on another drive.
    moving: Vec<Moving>,
    /// What a crash left, being recovered (a copy, when the recordings folder is on another drive).
    recovering: Option<std::thread::JoinHandle<Vec<PathBuf>>>,
    /// `saved` is a loop take that was kept (the notice says so).
    take: Option<PathBuf>,
    /// How long that notice stays, until it's been on the screen (its time counts from then).
    take_for: Option<Duration>,
    /// Not in the folder chosen for takes: that one couldn't be written (R4 L1).
    take_moved: bool,
    /// Screenshots: shown as if recording (no file, no engine).
    pub shot: Option<Status>,
    /// Counts what came into the recordings folder (saved, recovered): a list of it reads it again (P63.9).
    pub arrived: u64,
}

impl Recording {
    /// Another file just saved (P54.22, the tab's PDF): the same notice, its button opening the file.
    pub fn show_saved(&mut self, file: PathBuf) {
        self.saved = Some((file, 0.0, Instant::now()));
    }

    /// The amp room says on its own page that a recording was kept: how long it is, and no notice for it (P63.11).
    pub(crate) fn take_saved(&mut self) -> Option<f64> {
        self.saved.take().map(|s| s.1)
    }

    /// A loop take kept as far as it got (`takesave`): the same notice, saying so.
    /// `at_start`: on Home, not in a song (mostly the take the last session closed on).
    /// `chosen`: the takes folder in Settings; the take is somewhere else when that couldn't be written.
    pub fn show_take(&mut self, file: PathBuf, chosen: &Path, at_start: bool) {
        self.take_moved = !file.starts_with(chosen);
        self.take = Some(file.clone());
        self.take_for = Some(if at_start { START_FOR } else { SAVED_FOR });
        self.show_saved(file);
    }

    /// A song opens: a kept take's notice doesn't follow you in (it covered the view keys).
    pub fn leave_take(&mut self) {
        if self
            .saved
            .as_ref()
            .is_some_and(|s| Some(&s.0) == self.take.as_ref())
        {
            self.saved = None;
        }
    }

    /// Where the kept take on show is.
    #[cfg(test)]
    fn where_kept(&self) -> &'static str {
        take_where(self.take_moved)
    }

    pub fn status(&self) -> Option<Status> {
        if let Some(s) = self.shot {
            return Some(s);
        }
        self.active.as_ref().map(|a| Status {
            seconds: a.take.rec.seconds(),
            paused: a.take.rec.paused(),
        })
    }

    pub fn page(&self) -> Option<Page> {
        self.active.as_ref().map(|a| a.page)
    }

    #[cfg(feature = "shots")]
    /// Screenshots: the "Saved" notice for a made-up file.
    pub fn shot_saved(&mut self, path: PathBuf, seconds: f64) {
        self.saved = Some((path, seconds, Instant::now()));
    }

    #[cfg(feature = "shots")]
    /// Screenshots: what a shot staged goes (before the next is staged).
    pub fn clear_shot(&mut self) {
        self.shot = None;
        self.saved = None;
    }

    #[cfg(feature = "shots")]
    /// Screenshots: a recording `what` (recording, paused, saved: see `stage_for`) of 12:34 in the song player.
    pub fn stage(&mut self, st_dir: &Path, what: &str, name: &str) {
        self.stage_for(Page::Player, st_dir, what, name);
    }

    #[cfg(feature = "shots")]
    /// Screenshots: a recording `what` (recording, paused, saved) of 12:34 on `page`.
    pub fn stage_for(&mut self, page: Page, st_dir: &Path, what: &str, name: &str) {
        let seconds = 754.0;
        match what {
            "recording" => {
                self.shot = Some(Status {
                    seconds,
                    paused: false,
                })
            }
            "paused" => {
                self.shot = Some(Status {
                    seconds,
                    paused: true,
                })
            }
            "saved" => {
                let when = chrono::NaiveDate::from_ymd_opt(2026, 10, 29)
                    .and_then(|d| d.and_hms_opt(14, 3, 22))
                    .unwrap_or_default();
                self.shot_saved(st_dir.join(file_name(&when, page, name)), seconds);
            }
            _ => {}
        }
    }
}

// -- naming -----------------------------------------------------------------------------------------------------------

/// `what` made fit for a file name on Windows and a Mac: what either forbids (`<>:"/\|?*`, control characters) a
/// space, spaces run together, no dot or space at either end (Windows drops trailing ones, a leading dot hides a
/// file on a Mac), at most 80 characters. Apostrophes and letters from any language stay.
pub fn clean_name(what: &str) -> String {
    let w: String = what
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let w: String = w.trim_start_matches(['.', ' ']).chars().take(80).collect();
    w.trim_end_matches(['.', ' ']).to_string()
}

/// A recording's file name. From a song: `<song> - quickRS <date> <time>.wav` (the song first, so a folder sorted
/// by name keeps a song's recordings together); from the amp room: `quickRS <date> <time> <rig>.wav`. Without a
/// name, `quickRS <date> <time>.wav`.
pub fn file_name(when: &chrono::NaiveDateTime, page: Page, what: &str) -> String {
    let w = clean_name(what);
    // (a rig called "Lead (dry)": its recording isn't a dry guitar)
    let w = match w.strip_suffix("(dry)") {
        Some(w) => format!("{w}dry"),
        None => w,
    };
    let stamp = when.format("%Y-%m-%d %H-%M-%S");
    match (page, w.is_empty()) {
        (_, true) => format!("quickRS {stamp}.wav"),
        (Page::Player, false) => format!("{w} - quickRS {stamp}.wav"),
        (Page::Room, false) => format!("quickRS {stamp} {w}.wav"),
    }
}

/// `dir/name`, or `name (2).wav`, `(3)`... when that's taken, or its dry guitar's name is.
pub fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let free = |p: &Path| !p.exists() && !dry_beside(p).exists();
    let first = dir.join(name);
    if free(&first) {
        return first;
    }
    let stem = name.strip_suffix(".wav").unwrap_or(name);
    (2..)
        .map(|k| dir.join(format!("{stem} ({k}).wav")))
        .find(|p| free(p))
        .unwrap_or(first)
}

/// "4:05", "1:02:03".
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

// -- the airlock ------------------------------------------------------------------------------------------------------

/// Where recordings are written while they run: `<data>/.quickrs-cache/recording`.
pub fn airlock(cache: &Path) -> PathBuf {
    cache.join("recording")
}

/// A recording running: written in the airlock, bound for `dir/name`.
pub struct Take {
    rec: Recorder,
    dir: PathBuf,
    name: String,
}

/// How a take ended.
#[derive(Debug)]
pub enum End {
    /// Moved into the recordings folder, closed and whole.
    Saved(Saved),
    /// Under `MIN_SECONDS` (the seconds it had): deleted.
    TooShort(f64),
    /// The folder is on another drive: the WAV is being copied there on its own thread.
    Moving(Moving),
    /// The recorder or the move failed: what's left (in the recordings folder, or still in the airlock to be
    /// recovered on the next start) and why.
    Failed { left: Option<PathBuf>, why: String },
}

/// A closed recording on its way to another drive.
#[derive(Debug)]
pub struct Moving {
    /// The file in the airlock, the recording's details, and the thread moving it (where it went).
    temp: PathBuf,
    saved: Saved,
    copy: std::thread::JoinHandle<io::Result<PathBuf>>,
    dir: PathBuf,
}

impl Moving {
    /// Wait for the copy: how the take ended.
    pub fn finish(self) -> End {
        let Moving {
            temp,
            saved,
            copy,
            dir,
        } = self;
        match copy
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("the copy stopped")))
        {
            Ok(p) => End::Saved(landed(saved, p)),
            Err(e) => End::Failed {
                left: temp.is_file().then_some(temp),
                why: format!("couldn't move it to {}: {}", dir.display(), disk_words(&e)),
            },
        }
    }
}

/// A recording and the dry guitar beside it, deleted.
fn remove_both(path: &Path) {
    let _ = std::fs::remove_file(dry_beside(path));
    let _ = std::fs::remove_file(path);
}

/// `saved` moved to `to`, its dry guitar with it.
fn landed(mut saved: Saved, to: PathBuf) -> Saved {
    if let Some(d) = saved.dry.as_mut() {
        d.path = dry_beside(&to);
    }
    saved.path = to;
    saved
}

/// Why a file couldn't be written, in words.
fn disk_words(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::StorageFull => "the disk is full".into(),
        _ => e.to_string(),
    }
}

impl Take {
    /// Start recording what `engine` plays into the airlock `temp_dir`, to be saved as `dir/name`; with `dry`, the
    /// guitar as it comes in beside it.
    pub fn start(
        engine: Arc<Engine>,
        temp_dir: &Path,
        dir: PathBuf,
        name: String,
        dry: bool,
    ) -> io::Result<Take> {
        std::fs::create_dir_all(temp_dir)?;
        let temp = unique_path(temp_dir, &name);
        let begin = if dry {
            Recorder::start_with_dry
        } else {
            Recorder::start
        };
        match begin(engine, temp.clone()) {
            Ok(rec) => Ok(Take { rec, dir, name }),
            Err(e) => {
                remove_both(&temp);
                Err(e)
            }
        }
    }

    /// The file being written (in the airlock).
    pub fn temp_path(&self) -> &Path {
        self.rec.path()
    }

    /// Stop: the recorder's thread joined (the file's header written and every handle on it closed), then the
    /// file moved into the recordings folder (or deleted when it's under a second).
    pub fn stop(self) -> End {
        self.stop_with(move_both)
    }

    fn stop_with(self, rename: fn(&Path, &Path) -> io::Result<()>) -> End {
        let Take { rec, dir, name } = self;
        let temp = rec.path().to_path_buf();
        match rec.stop() {
            Ok(mut saved) => {
                if saved.seconds < MIN_SECONDS {
                    remove_both(&temp);
                    return End::TooShort(saved.seconds);
                }
                // (no guitar was plugged in at all: a file with nothing in it isn't kept)
                if let Some(d) = saved.dry.take_if(|d| d.seconds <= 0.0) {
                    let _ = std::fs::remove_file(d.path);
                }
                // a rename is instant; a copy of a long WAV is not, and runs off this (the UI) thread
                let _ = std::fs::create_dir_all(&dir);
                let to = unique_path(&dir, &name);
                if rename(&temp, &to).is_ok() {
                    return End::Saved(landed(saved, to));
                }
                let (from, into) = (temp.clone(), dir.clone());
                let copy = std::thread::Builder::new()
                    .name("qrs-recording-move".into())
                    .spawn(move || move_into(&from, &into, &name));
                match copy {
                    Ok(copy) => End::Moving(Moving {
                        temp,
                        saved,
                        copy,
                        dir,
                    }),
                    Err(e) => End::Failed {
                        left: temp.is_file().then_some(temp),
                        why: format!("couldn't move it to {}: {}", dir.display(), disk_words(&e)),
                    },
                }
            }
            Err(e) => {
                // (the disk failed mid-way: what was written is still saved, its header made right)
                let why = disk_words(&e);
                let left = match repair_both(&temp) {
                    Ok((secs, _)) if secs >= MIN_SECONDS => {
                        Some(move_into(&temp, &dir, &name).unwrap_or(temp))
                    }
                    _ => {
                        remove_both(&temp);
                        None
                    }
                };
                End::Failed { left, why }
            }
        }
    }
}

/// Move a closed file `from`, and the dry guitar beside it, into `dir` as `name` (or `name (2)`...): a rename, or when
/// the folder is on another drive a copy (to a `.part` beside it, renamed when whole) and the originals deleted. Both
/// arrive or neither does; the recording's own name comes last, so where it is its dry guitar is whole. Returns where
/// it went.
pub fn move_into(from: &Path, dir: &Path, name: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let to = unique_path(dir, name);
    if move_both(from, &to).is_ok() {
        return Ok(to);
    }
    copy_both(from, &to)?;
    remove_both(from);
    Ok(to)
}

fn copy_both(from: &Path, to: &Path) -> io::Result<()> {
    let mut files = vec![(from.to_path_buf(), to.to_path_buf())];
    let dry = dry_beside(from);
    if dry.is_file() {
        files.insert(0, (dry, dry_beside(to)));
    }
    let part = |to: &Path| {
        let name = to.file_name().unwrap_or_default().to_string_lossy();
        to.with_file_name(format!(".{name}.part"))
    };
    let mut there = Vec::new();
    let copied = files
        .iter()
        .try_for_each(|(a, b)| std::fs::copy(a, part(b)).map(|_| ()))
        .and_then(|_| {
            files.iter().try_for_each(|(_, b)| {
                std::fs::rename(part(b), b)?;
                there.push(b);
                Ok(())
            })
        });
    copied.inspect_err(|_| {
        for (_, b) in &files {
            let _ = std::fs::remove_file(part(b));
        }
        for b in there {
            let _ = std::fs::remove_file(b);
        }
    })
}

/// On start: recordings left in the airlock `temp_dir` by a crash (untouched for 30 s) made whole and moved into
/// `dir` as `<name> (recovered).wav`, each with its dry guitar; ones under a second deleted. A dry guitar whose recording
/// is gone is somebody's playing too: `<name> (recovered) (dry).wav`. Returns what was recovered.
pub fn recover(temp_dir: &Path, dir: &Path) -> Vec<PathBuf> {
    recover_older_than(temp_dir, dir, LEFT_BEHIND_AFTER)
}

fn recover_older_than(temp_dir: &Path, dir: &Path, age: Duration) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(temp_dir) else {
        return out;
    };
    let mut found: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| {
            let left = e
                .metadata()
                .ok()
                .filter(|m| m.is_file())
                .and_then(|m| m.modified().ok())
                .is_some_and(|t| t.elapsed().unwrap_or_default() >= age);
            left && is_wav(&e.path())
        })
        .map(|e| e.path())
        .collect();
    // (the dry ones last: by then the ones that have a recording have gone with it, or stay with it)
    found.sort_by_key(|p| is_dry(p));
    for p in found {
        let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let (name, made) = match stem.strip_suffix(" (dry)") {
            Some(of) => {
                if !p.exists() || p.with_file_name(format!("{of}.wav")).exists() {
                    continue;
                }
                (format!("{of} (recovered) (dry).wav"), repair_wav(&p))
            }
            None => (
                format!("{stem} (recovered).wav"),
                repair_both(&p).map(|(secs, _)| secs),
            ),
        };
        match made {
            Ok(secs) if secs >= MIN_SECONDS => match move_into(&p, dir, &name) {
                Ok(to) => {
                    crate::applog::write(&format!(
                        "recording: recovered {} ({secs:.1} s) from {}",
                        to.display(),
                        p.display()
                    ));
                    out.push(to);
                }
                Err(e) => crate::applog::write(&format!(
                    "recording: couldn't recover {} into {}: {e}",
                    p.display(),
                    dir.display()
                )),
            },
            Ok(_) => remove_both(&p),
            Err(e) => crate::applog::write(&format!("recording: left {} ({e})", p.display())),
        }
    }
    out
}

/// Whether `p` is named as a recording is.
pub fn is_wav(p: &Path) -> bool {
    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav"))
}

/// On start (AppState::new): what a crash left is recovered on a thread of its own; `poll` says when it's done.
pub fn recover_on_start(st: &mut AppState) {
    let dir = st.config.recordings_dir(&st.data.root);
    let temp = airlock(&st.data.cache());
    st.rec.recovering = std::thread::Builder::new()
        .name("qrs-recording-recover".into())
        .spawn(move || recover(&temp, &dir))
        .ok();
    st.ctx.request_repaint();
}

/// The recovery finished: said, and the "Saved" notice shows the last (unless another is being recorded).
fn recovered(st: &mut AppState, found: Vec<PathBuf>) {
    let Some(last) = found.last() else { return };
    let what = match found.len() {
        1 => "a recording".to_string(),
        n => format!("{n} recordings"),
    };
    st.say(format!("Recovered {what} left by a crash"));
    st.rec.arrived += 1;
    if st.rec.active.is_none() {
        st.rec.saved = Some((last.clone(), 0.0, Instant::now()));
    }
}

// -- the keys ---------------------------------------------------------------------------------------------------------

/// R: start recording (named after `what`, the song or the rig), or stop and save. Returns a message for the
/// page's toast (none when the "Saved" notice says it).
pub fn toggle(st: &mut AppState, page: Page, what: &str) -> Option<(String, String)> {
    if st.rec.shot.is_some() {
        return None;
    }
    if st.rec.active.is_some() {
        return stop(st);
    }
    let Some(engine) = st.audio.as_ref().map(|a| a.engine.clone()) else {
        return Some(("Can't record: ".into(), "there's no sound engine".into()));
    };
    let dir = st.config.recordings_dir(&st.data.root);
    let dir = std::path::absolute(&dir).unwrap_or(dir);
    let name = file_name(&chrono::Local::now().naive_local(), page, what);
    let temp = airlock(&st.data.cache());
    let dry = page == Page::Room && keeps_dry(&st.config);
    let no_guitar = page == Page::Room && engine.status().input.is_none();
    match Take::start(engine, &temp, dir, name, dry) {
        Ok(take) => {
            st.rec.active = Some(Active { take, page });
            st.rec.saved = None;
            if no_guitar {
                // (in the room there's nothing else to record: said now, not found out from a silent file)
                return Some((
                    st.instrument()
                        .say("Recording, but there's no guitar input  \u{b7}  "),
                    "Shift R stops".into(),
                ));
            }
            Some((
                "Recording what you hear  \u{b7}  ".into(),
                "R pauses, Shift R stops and saves".into(),
            ))
        }
        Err(e) => {
            crate::applog::write(&format!("recording: couldn't start in {}: {e}", temp.display()));
            Some(("Couldn't record: ".into(), format!("{e} ({})", temp.display())))
        }
    }
}

/// R: start recording, or pause / resume the one running.
pub fn press(st: &mut AppState, page: Page, what: &str) -> Option<(String, String)> {
    if st.rec.shot.is_some() || st.rec.active.is_some() {
        pause(st)
    } else {
        toggle(st, page, what)
    }
}

/// Shift R: stop and save (a hint when not recording).
pub fn finish(st: &mut AppState) -> Option<(String, String)> {
    if st.rec.shot.is_some() {
        return None;
    }
    if st.rec.active.is_none() {
        return Some(("Not recording: ".into(), "R starts".into()));
    }
    stop(st)
}

/// Pause or resume (nothing when not recording).
pub fn pause(st: &mut AppState) -> Option<(String, String)> {
    if let Some(s) = st.rec.shot.as_mut() {
        s.paused = !s.paused;
        return None;
    }
    let Some(a) = st.rec.active.as_ref() else {
        return Some(("Not recording: ".into(), "R starts".into()));
    };
    let p = !a.take.rec.paused();
    a.take.rec.set_paused(p);
    Some(if p {
        (
            "Recording paused  \u{b7}  ".into(),
            "R carries on, Shift R stops and saves".into(),
        )
    } else {
        (
            "Recording again  \u{b7}  ".into(),
            "R pauses, Shift R stops and saves".into(),
        )
    })
}

/// Stop and save (the "Saved" notice, or a message).
pub fn stop(st: &mut AppState) -> Option<(String, String)> {
    let a = st.rec.active.take()?;
    let temp = a.take.temp_path().to_path_buf();
    let end = a.take.stop();
    ended(st, temp, end)
}

/// A recording stopped and saved (the "Saved" notice, or a message); one still copying is kept and watched.
fn ended(st: &mut AppState, temp: PathBuf, end: End) -> Option<(String, String)> {
    match end {
        End::Moving(m) => {
            st.rec.moving.push(m);
            st.ctx.request_repaint();
            Some(("Saving the recording".into(), String::new()))
        }
        End::Saved(saved) => {
            let lost = |secs: f64| match secs > 0.0 {
                true => format!(", {secs:.1} s lost to a stall"),
                false => String::new(),
            };
            let dry = saved.dry.as_ref().map_or(String::new(), |d| {
                let short = d.cut_short.as_ref().map(|why| format!(", cut short: {why}"));
                format!(
                    "; dry guitar {:.1} s{}{}",
                    d.seconds,
                    lost(d.lost_seconds),
                    short.unwrap_or_default()
                )
            });
            crate::applog::write(&format!(
                "recording: saved {} ({:.1} s{}{dry})",
                saved.path.display(),
                saved.seconds,
                lost(saved.lost_seconds),
            ));
            let words = saved_words(&saved).map(|(a, b)| (st.instrument().say(&a), b));
            st.rec.arrived += 1;
            st.rec.saved = Some((saved.path, saved.seconds, Instant::now()));
            words
        }
        End::TooShort(secs) => {
            crate::applog::write(&format!("recording: {secs:.1} s, deleted ({})", temp.display()));
            Some((
                "Nothing saved: ".into(),
                "the recording was under a second".into(),
            ))
        }
        End::Failed { left, why } => {
            crate::applog::write(&format!("recording: {}: {why}", temp.display()));
            st.rec.arrived += 1;
            st.rec.saved = left.map(|p| (p, 0.0, Instant::now()));
            Some(("The recording didn't save properly: ".into(), why))
        }
    }
}

/// What to say of a recording that was saved but isn't all there (None: it is, and the "Saved" notice says enough).
fn saved_words(s: &Saved) -> Option<(String, String)> {
    // (a gap under a twentieth of a second isn't worth a word)
    let gap = |secs: f64| {
        let much = format!("{secs:.1} s of it is silence, as this computer couldn't keep up");
        (secs >= 0.05).then_some(much)
    };
    if s.full {
        return Some(("Recording stopped: ".into(), "a WAV file can't be longer".into()));
    }
    if let Some(much) = gap(s.lost_seconds) {
        return Some(("Saved, with a gap: ".into(), much));
    }
    let d = s.dry.as_ref()?;
    if d.cut_short.is_some() {
        return Some((
            "Saved, but its dry guitar is shorter: ".into(),
            format!("it stops at {}", clock(d.seconds)),
        ));
    }
    gap(d.lost_seconds).map(|much| ("Saved, with a gap in its dry guitar: ".into(), much))
}

/// Leaving `page`: a recording started there is stopped and saved.
pub fn leaving(st: &mut AppState, page: Page) {
    st.rec.shot = None;
    if st.rec.page() == Some(page)
        && let Some((a, b)) = stop(st)
    {
        st.say(format!("{a}{b}"));
    }
}

/// Every frame: a recording that ended by itself (the size limit, a full disk) is saved and said.
pub fn poll(st: &mut AppState) -> Option<(String, String)> {
    if st.rec.recovering.as_ref().is_some_and(|h| h.is_finished()) {
        let found = st.rec.recovering.take().and_then(|h| h.join().ok());
        recovered(st, found.unwrap_or_default());
    } else if st.rec.recovering.is_some() {
        st.ctx.request_repaint_after(Duration::from_millis(200));
    }
    if let Some(i) = st.rec.moving.iter().position(|m| m.copy.is_finished()) {
        let m = st.rec.moving.remove(i);
        let temp = m.temp.clone();
        let end = m.finish();
        return ended(st, temp, end);
    }
    if !st.rec.moving.is_empty() {
        st.ctx.request_repaint_after(Duration::from_millis(200));
    }
    if st.rec.active.as_ref().is_some_and(|a| a.take.rec.ended()) {
        return stop(st).or(Some(("Recording stopped".into(), String::new())));
    }
    None
}

/// Quitting: wait for recordings still being copied.
pub fn finish_moves(st: &mut AppState) {
    if let Some(h) = st.rec.recovering.take() {
        let _ = h.join();
    }
    for m in std::mem::take(&mut st.rec.moving) {
        let temp = m.temp.clone();
        let end = m.finish();
        let _ = ended(st, temp, end);
    }
}

// -- showing it in Explorer / Finder ----------------------------------------------------------------------------------

/// The systems quickRS opens folders on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    Mac,
    Other,
}

impl Os {
    pub const HERE: Os = if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::Mac
    } else {
        Os::Other
    };
}

/// A command that shows a folder: the program and its arguments. On Windows they're `raw`: Explorer reads its own
/// command line (not the C runtime's way), so `/select,` and the quoted path must reach it exactly as built here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenCmd {
    pub program: &'static str,
    pub args: Vec<String>,
    pub raw: bool,
}

/// A path as Explorer wants it: backslashes only, no `\\?\` prefix, no trailing backslash (but a drive's `C:\`).
fn explorer_path(p: &Path) -> String {
    let mut s = p.to_string_lossy().replace('/', "\\");
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        s = format!(r"\\{rest}");
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        s = rest.to_string();
    }
    while s.len() > 3 && s.ends_with('\\') {
        s.pop();
    }
    s
}

/// The command that shows `target` on `os`: with `select`, its folder with it selected (Explorer's `/select,`,
/// Finder's `open -R`); else the folder `target` itself. `target` should be absolute.
///
/// P23.13: the "Saved" notice's Open folder went to the wrong place. Its argument was `/select,C:\...\quickRS
/// Recordings\x.wav`; Rust quotes an argument holding a space whole (`"/select,C:\...x.wav"`), which Explorer
/// doesn't take apart, so it opened its default folder. Explorer wants `/select,"C:\...x.wav"`, raw.
pub fn open_cmd(os: Os, target: &Path, select: bool) -> OpenCmd {
    match os {
        Os::Windows => {
            let p = explorer_path(target);
            OpenCmd {
                program: "explorer",
                args: vec![if select {
                    format!("/select,\"{p}\"")
                } else {
                    format!("\"{p}\"")
                }],
                raw: true,
            }
        }
        Os::Mac => {
            let p = target.to_string_lossy().into_owned();
            OpenCmd {
                program: "open",
                args: if select { vec!["-R".into(), p] } else { vec![p] },
                raw: false,
            }
        }
        Os::Other => {
            let dir = if select {
                target.parent().unwrap_or(target)
            } else {
                target
            };
            OpenCmd {
                program: "xdg-open",
                args: vec![dir.to_string_lossy().into_owned()],
                raw: false,
            }
        }
    }
}

fn spawn(cmd: &OpenCmd) -> io::Result<()> {
    let mut c = std::process::Command::new(cmd.program);
    #[cfg(windows)]
    if cmd.raw {
        use std::os::windows::process::CommandExt;
        for a in &cmd.args {
            c.raw_arg(a);
        }
    } else {
        c.args(&cmd.args);
    }
    #[cfg(not(windows))]
    c.args(&cmd.args);
    c.spawn().map(|_| ())
}

/// Show a saved file in its folder, selected (Explorer, Finder); its folder when the file's gone.
pub fn reveal(file: &Path) {
    let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    if file.is_file() {
        if let Err(e) = spawn(&open_cmd(Os::HERE, &file, true)) {
            crate::applog::write(&format!("recording: couldn't show {}: {e}", file.display()));
        }
    } else if let Some(dir) = file.parent() {
        open_dir(dir);
    }
}

/// Open a file in the program the system has for it (a PDF in the reader).
pub fn open_file(file: &Path) {
    let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    if let Err(e) = spawn(&open_cmd(Os::HERE, &file, false)) {
        crate::applog::write(&format!("couldn't open {}: {e}", file.display()));
    }
}

/// Open a folder (made first if it isn't there yet, so the Library page's Open shows the recordings folder
/// itself, not the one it would be made in).
pub fn open_dir(dir: &Path) {
    let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    let _ = std::fs::create_dir_all(&dir);
    if let Err(e) = spawn(&open_cmd(Os::HERE, &dir, false)) {
        crate::applog::write(&format!("recording: couldn't open {}: {e}", dir.display()));
    }
}

/// The badge's forms: with its keys, lamp and word and time, or lamp and time alone (D1050: the pill ran over the
/// song clock at 980).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Badge {
    Whole,
    Short,
    Tiny,
}

// -- drawing ----------------------------------------------------------------------------------------------------------

/// The badge's height and its lamp's halo (points; the row's band test reads them, P54.34).
pub const BADGE_H: f32 = 26.0;
pub const LAMP_HALO: f32 = 10.0;

/// The badge while recording, from `left` (its left edge, vertically centred there): the red lamp, REC and the
/// time (PAUSED in amber), then the keys: "R pause · Shift R stop and save". A click on it stops and saves. Where the
/// row has less room, without the keys (P37.4b), or its lamp (two bars while paused) and time alone (D1050).
pub(crate) fn badge_sized(ui: &Ui, left: Pos2, s: Status, form: Badge) -> Response {
    let _steady = qrs_ui::text::steady();
    let th = t();
    let p = ui.painter();
    let ctx = ui.ctx();
    let col = if s.paused { th.accent_ink } else { th.miss };
    let word = if s.paused { "PAUSED" } else { "REC" };
    let label = Style::caps(11.0, col);
    let time = Style::new(15.0, 800, th.text);
    let hint = Style::new(12.0, 600, th.caption);
    let ww = text::width(ctx, word, label);
    let h = px(BADGE_H);
    let lamp_d = 12.0;
    let second = if s.paused { "resume" } else { "pause" };
    let hints: [(&str, &str); 2] = [("R", second), ("Shift R", "stop and save")];
    let [whole, short, tiny] = widths(ctx, s);
    let main_w = if form == Badge::Tiny { tiny } else { short };
    let w = if form == Badge::Whole { whole } else { main_w };
    let r = Rect::from_min_size(pos2(left.x, left.y - h / 2.0), vec2(w, h));
    // (a press counts in at least 24 window pixels, mostly above the badge: the footer's seek bar is under it)
    let high = h.max(qrs_ui::units::pixels(24.0) + 0.1);
    let resp = widgets::interact(
        ui,
        Rect::from_min_max(pos2(r.min.x, r.max.y - high), pos2(r.min.x + main_w, r.max.y)),
        "rec-badge",
        Sense::click(),
    );
    paint::inset(p, r, Some(h / 2.0), 2.0, Fill::Base);
    p.rect_stroke(
        r.shrink(1.0),
        h / 2.0,
        egui::Stroke::new(1.5, col.gamma_multiply(if resp.hovered() { 0.9 } else { 0.55 })),
        egui::StrokeKind::Inside,
    );
    if resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let cy = r.center().y;
    let pad = if form == Badge::Tiny { TINY_PAD } else { 12.0 };
    let lc = pos2(r.min.x + px(pad) + px(lamp_d) / 2.0, cy);
    // the lamp: lit (and breathing) while recording, half-lit when paused
    let now = ctx.input(|i| i.time);
    let lit = if s.paused {
        0.35
    } else {
        0.8 + 0.2 * (now * std::f64::consts::TAU / 1.6).sin().abs() as f32
    };
    if s.paused && form == Badge::Tiny {
        icons::icon(p, icons::Icon::Pause, lc, 10.0, col);
    } else {
        qrs_ui::keys::jewel_lamp(p, lc, lamp_d, lit, false);
    }
    if !s.paused {
        paint::glow(
            p,
            Rect::from_center_size(lc, vec2(px(lamp_d), px(lamp_d))),
            col,
            LAMP_HALO,
            Some(0.5),
            None,
        );
    }
    let mut x = lc.x + px(lamp_d) / 2.0;
    if form == Badge::Tiny {
        x += px(TINY_GAP);
    } else {
        x += px(8.0);
        text::draw(p, word, pos2(x, cy), Align2::LEFT_CENTER, label, None);
        x += ww + px(7.0);
    }
    text::draw(p, &clock(s.seconds), pos2(x, cy), Align2::LEFT_CENTER, time, None);
    if form != Badge::Whole {
        if !s.paused {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        return resp;
    }
    // the divider, then the keys
    let dx = r.min.x + main_w;
    p.line_segment(
        [pos2(dx, r.min.y + px(7.0)), pos2(dx, r.max.y - px(7.0))],
        egui::Stroke::new(1.0, th.divider),
    );
    let mut x = dx + px(12.0);
    for (i, (keys, what)) in hints.iter().enumerate() {
        if i > 0 {
            x += px(8.0);
            let d = text::draw(p, "\u{b7}", pos2(x, cy), Align2::LEFT_CENTER, hint, None);
            x = d.max.x + px(8.0);
        }
        let kr = keycap(p, keys, pos2(x, cy), Align2::LEFT_CENTER, 10.0, CapOn::Material);
        x = kr.max.x + px(3.0);
        let d = text::draw(p, what, pos2(x + px(3.0), cy), Align2::LEFT_CENTER, hint, None);
        x = d.max.x;
    }
    if !s.paused {
        // (the time and the lamp move)
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    resp
}

/// The badge's widths: whole, short (lamp, word, time) and tiny (lamp and time).
pub fn badge_widths(ui: &Ui, s: Status) -> [f32; 3] {
    widths(ui.ctx(), s)
}

/// The tiny badge's padding and the gap from its lamp to the time (points).
const TINY_PAD: f32 = 8.0;
const TINY_GAP: f32 = 6.0;

/// The badge's widths: whole, short (its clickable part: lamp, word, time) and tiny.
fn widths(ctx: &egui::Context, s: Status) -> [f32; 3] {
    let _steady = qrs_ui::text::steady();
    let th = t();
    let word = if s.paused { "PAUSED" } else { "REC" };
    let label = Style::caps(11.0, th.miss);
    let time = Style::new(15.0, 800, th.text);
    let hint = Style::new(12.0, 600, th.caption);
    let cap = |k: &str| keycap_width(ctx, k, 10.0) + px(3.0);
    let second = if s.paused { "resume" } else { "pause" };
    let hw = cap("R")
        + px(3.0)
        + text::width(ctx, second, hint)
        + px(8.0)
        + text::width(ctx, "\u{b7}", hint)
        + px(8.0)
        + cap("Shift R")
        + px(3.0)
        + text::width(ctx, "stop and save", hint);
    let main_w = px(12.0)
        + px(12.0)
        + px(8.0)
        + text::width(ctx, word, label)
        + px(7.0)
        + text::width(ctx, &clock(s.seconds), time)
        + px(12.0);
    let tiny = px(2.0 * TINY_PAD) + px(12.0) + px(TINY_GAP) + text::width(ctx, &clock(s.seconds), time);
    [main_w + px(12.0) + hw + px(12.0), main_w, tiny]
}

/// Where a kept take is, as its notice says it.
fn take_where(moved: bool) -> &'static str {
    if moved {
        "your takes folder can't be written, so it's in quickRS's own"
    } else {
        "in your takes folder"
    }
}

/// The "Saved" notice over the page (bottom centre of `area`, above `bottom_gap`): the file's name, how long, the
/// folder, and Open folder (a click anywhere on it opens the folder too). Gone after 10 s unless hovered.
pub fn saved_notice(ui: &Ui, st: &mut AppState, area: Rect, bottom_gap: f32, at_top: bool) {
    let Some((path, secs, mut at)) = st.rec.saved.clone() else {
        return;
    };
    let kept_take = st.rec.take.as_ref() == Some(&path);
    if kept_take && let Some(long) = st.rec.take_for.take() {
        at = Instant::now() + long.saturating_sub(SAVED_FOR);
        st.rec.saved = Some((path.clone(), secs, at));
    }
    let th = t();
    let ctx = ui.ctx().clone();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // (a take kept for you: no file name or path to read over a song; Open folder has both)
    let (name, dir) = if kept_take {
        (
            "Your take, kept".to_string(),
            take_where(st.rec.take_moved).to_string(),
        )
    } else {
        let dir = path.parent().map(|d| d.display().to_string()).unwrap_or_default();
        (format!("Saved: {name}"), dir)
    };
    let title = Style::new(15.0, 800, th.text);
    let cap = Style::new(12.0, 500, th.caption);
    // (a document, the tab's PDF: Open opens it; a click elsewhere on the card still shows its folder)
    let doc = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    let open_label = if doc { "Open" } else { "Open folder" };
    let bw = widgets::button_width(&ctx, open_label, "", 13.0, false);
    let text_w = text::width(&ctx, &name, title)
        .max(text::width(&ctx, &dir, cap) + px(60.0))
        .min(area.width() - px(160.0) - bw);
    let w = px(20.0) + text_w + px(16.0) + bw + px(16.0);
    let h = px(64.0);
    let r = Rect::from_min_size(
        pos2(
            area.center().x - w / 2.0,
            // (over a song, at the top: the foot of the highway is its fret numbers)
            if at_top {
                area.min.y + px(8.0)
            } else {
                area.max.y - bottom_gap - h
            },
        ),
        vec2(w, h),
    );
    let card = widgets::interact(ui, r, "rec-saved", Sense::click());
    if at.elapsed() > SAVED_FOR && !card.hovered() {
        st.rec.saved = None;
        return;
    }
    ctx.request_repaint_after(Duration::from_millis(250));
    let p = ui.painter();
    paint::raised(p, r, Some(16.0), 4.0, Fill::Base, 0.0);
    let x = r.min.x + px(20.0);
    text::draw(
        p,
        &name,
        pos2(x, r.min.y + px(22.0)),
        Align2::LEFT_CENTER,
        title,
        Some(text_w),
    );
    let sub = if secs > 0.0 {
        format!("{}  \u{b7}  {dir}", clock(secs))
    } else {
        dir
    };
    text::draw(
        p,
        &sub,
        pos2(x, r.min.y + px(44.0)),
        Align2::LEFT_CENTER,
        cap,
        Some(text_w),
    );
    let b = Rect::from_min_size(
        pos2(r.max.x - px(16.0) - bw, r.center().y - px(18.0)),
        vec2(bw, px(36.0)),
    );
    let open = widgets::button(
        ui,
        b,
        "rec-open",
        open_label,
        "",
        ButtonStyle {
            primary: true,
            size: 13.0,
            r: Some(12.0),
            ..Default::default()
        },
    );
    if card.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if doc && open.clicked() {
        open_file(&path);
        st.rec.saved = None;
    } else if open.clicked() || card.clicked() {
        reveal(&path);
        st.rec.saved = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn when() -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, 10, 29)
            .unwrap()
            .and_hms_opt(14, 3, 22)
            .unwrap()
    }

    /// R4 L1: the takes folder on a drive that's gone: the take is in quickRS's own, and the notice says so.
    #[test]
    fn a_take_kept_elsewhere_says_so() {
        let mut r = Recording::default();
        let (chosen, own) = (Path::new("E:/takes"), Path::new("C:/data/takes"));
        r.show_take(chosen.join("A - B/x.wav"), chosen, false);
        assert_eq!(r.where_kept(), "in your takes folder");
        r.show_take(own.join("A - B/x.wav"), chosen, false);
        assert!(r.where_kept().contains("can't be written"));
    }

    /// A folder of its own under the system's temp folder (with a space and an apostrophe in it).
    fn scratch(what: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("qrs rec's {what} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_songs_recording_starts_with_the_song_the_rooms_with_the_time() {
        let w = when();
        assert_eq!(
            file_name(&w, Page::Player, "Reptilia"),
            "Reptilia - quickRS 2026-10-29 14-03-22.wav"
        );
        assert_eq!(
            file_name(&w, Page::Room, "Plexi Crunch"),
            "quickRS 2026-10-29 14-03-22 Plexi Crunch.wav"
        );
        // apostrophes and any language's letters stay
        assert_eq!(
            file_name(&w, Page::Player, "Knockin' on Heaven's Door"),
            "Knockin' on Heaven's Door - quickRS 2026-10-29 14-03-22.wav"
        );
        assert_eq!(
            file_name(&w, Page::Player, "Sigur Rós – Hoppípolla 日本"),
            "Sigur Rós – Hoppípolla 日本 - quickRS 2026-10-29 14-03-22.wav"
        );
        // what Windows or a Mac forbids goes; a dot or space at either end too
        assert_eq!(
            file_name(&w, Page::Player, "AC/DC: Back in Black?  "),
            "AC DC Back in Black - quickRS 2026-10-29 14-03-22.wav"
        );
        assert_eq!(
            file_name(&w, Page::Room, "a<b>c\"d|e*f\\g\tz"),
            "quickRS 2026-10-29 14-03-22 a b c d e f g z.wav"
        );
        assert_eq!(
            file_name(&w, Page::Player, "...Lead..."),
            "Lead - quickRS 2026-10-29 14-03-22.wav"
        );
        assert_eq!(
            file_name(&w, Page::Player, " "),
            "quickRS 2026-10-29 14-03-22.wav"
        );
        assert_eq!(file_name(&w, Page::Room, ""), "quickRS 2026-10-29 14-03-22.wav");
        let long = "x".repeat(200);
        assert_eq!(
            file_name(&w, Page::Room, &long).len(),
            "quickRS 2026-10-29 14-03-22 .wav".len() + 80
        );
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let dir = scratch("names");
        let a = unique_path(&dir, "Reptilia - quickRS x.wav");
        assert_eq!(a, dir.join("Reptilia - quickRS x.wav"));
        std::fs::write(&a, b"").unwrap();
        let b = unique_path(&dir, "Reptilia - quickRS x.wav");
        assert_eq!(b, dir.join("Reptilia - quickRS x (2).wav"));
        std::fs::write(&b, b"").unwrap();
        assert_eq!(
            unique_path(&dir, "Reptilia - quickRS x.wav"),
            dir.join("Reptilia - quickRS x (3).wav")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_clock_reads_minutes_then_hours() {
        assert_eq!(clock(0.4), "0:00");
        assert_eq!(clock(65.9), "1:05");
        assert_eq!(clock(3723.0), "1:02:03");
    }

    #[test]
    fn explorer_gets_select_and_the_path_quoted_apart() {
        let f = Path::new(
            r"C:\Users\arpan\Music\quickRS Recordings\Knockin' on Heaven's Door - quickRS 2026-10-29 14-03-22.wav",
        );
        let c = open_cmd(Os::Windows, f, true);
        assert_eq!(c.program, "explorer");
        assert!(c.raw, "Explorer's argument must reach it exactly as built");
        assert_eq!(
            c.args,
            vec![format!(r#"/select,"{}""#, f.display())],
            "one argument: /select, then the whole path in quotes"
        );
        // non-ASCII kept as it is
        let f = Path::new(r"D:\Música\Sigur Rós\日本 - quickRS.wav");
        assert_eq!(
            open_cmd(Os::Windows, f, true).args,
            vec![r#"/select,"D:\Música\Sigur Rós\日本 - quickRS.wav""#.to_string()]
        );
        // forward slashes (a config.json written by hand) and the verbatim prefix are what Explorer can't read
        assert_eq!(
            open_cmd(Os::Windows, Path::new("C:/My Recs/a b.wav"), true).args,
            vec![r#"/select,"C:\My Recs\a b.wav""#.to_string()]
        );
        assert_eq!(
            open_cmd(Os::Windows, Path::new(r"\\?\C:\My Recs\a.wav"), true).args,
            vec![r#"/select,"C:\My Recs\a.wav""#.to_string()]
        );
        assert_eq!(
            open_cmd(Os::Windows, Path::new(r"\\?\UNC\nas\share\a.wav"), true).args,
            vec![r#"/select,"\\nas\share\a.wav""#.to_string()]
        );
        // a folder: just the folder, quoted, without a trailing backslash (a drive's root keeps its own)
        assert_eq!(
            open_cmd(
                Os::Windows,
                Path::new(r"C:\Users\arpan\Music\quickRS Recordings\"),
                false
            )
            .args,
            vec![r#""C:\Users\arpan\Music\quickRS Recordings""#.to_string()]
        );
        assert_eq!(
            open_cmd(Os::Windows, Path::new(r"E:\"), false).args,
            vec![r#""E:\""#.to_string()]
        );
    }

    #[test]
    fn finder_and_xdg_get_the_path_as_one_argument() {
        let f = Path::new("/Users/me/Music/quickRS Recordings/Knockin' on Heaven's Door - quickRS.wav");
        let c = open_cmd(Os::Mac, f, true);
        assert_eq!((c.program, c.raw), ("open", false));
        assert_eq!(c.args, vec!["-R".to_string(), f.to_string_lossy().into_owned()]);
        let d = Path::new("/Users/me/Music/quickRS Recordings");
        assert_eq!(
            open_cmd(Os::Mac, d, false).args,
            vec![d.to_string_lossy().into_owned()]
        );
        let c = open_cmd(Os::Other, f, true);
        assert_eq!(c.program, "xdg-open");
        assert_eq!(c.args, vec![d.to_string_lossy().into_owned()], "its folder");
    }

    fn null_engine() -> Arc<Engine> {
        use qrs_audio::backend::{Backend, BufferSize, DeviceId};
        let e = Arc::new(Engine::new());
        e.open(qrs_audio::Route {
            input: None,
            output: Some(DeviceId {
                backend: Backend::Null,
                id: "null".into(),
            }),
            exclusive: false,
            buffer: BufferSize::Frames(256),
            base_channel: 0,
        });
        assert!(e.settle(Duration::from_secs(10)));
        e
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }

    /// Nothing holds the file: it opens for writing with no sharing at all (Windows), and it can be renamed.
    fn not_locked(p: &Path) {
        let mut o = std::fs::OpenOptions::new();
        o.read(true).write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            o.share_mode(0);
        }
        drop(o.open(p).expect("the saved file opens for exclusive writing"));
        let moved = p.with_extension("moved.wav");
        std::fs::rename(p, &moved).expect("the saved file can be renamed");
        std::fs::rename(&moved, p).unwrap();
    }

    #[test]
    fn a_recording_is_written_aside_then_moved_in_closed() {
        let e = null_engine();
        let root = scratch("airlock");
        let (temp, dir) = (
            root.join("cache").join("recording"),
            root.join("Récordings ünd 'so'"),
        );
        let name = file_name(&when(), Page::Player, "Knockin' on Heaven's Door");
        // one already there: this one gets " (2)"
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(&name), b"older").unwrap();
        let take = Take::start(e.clone(), &temp, dir.clone(), name.clone(), false).unwrap();
        let written = take.temp_path().to_path_buf();
        assert!(written.starts_with(&temp), "{}", written.display());
        assert_eq!(
            files_in(&dir).len(),
            1,
            "nothing in the recordings folder while it runs"
        );
        std::thread::sleep(Duration::from_millis(1500));
        let End::Saved(saved) = take.stop() else {
            panic!("not saved")
        };
        let want = dir.join("Knockin' on Heaven's Door - quickRS 2026-10-29 14-03-22 (2).wav");
        assert_eq!(saved.path, want);
        assert!(saved.seconds >= MIN_SECONDS, "{saved:?}");
        assert!(
            files_in(&temp).is_empty(),
            "the airlock is empty: {:?}",
            files_in(&temp)
        );
        assert!(e.record_tap().is_none());
        let (rate, ch, s) = qrs_audio::decode::read_wav_i16(&std::fs::read(&saved.path).unwrap()).unwrap();
        assert_eq!((rate, ch), (48000, 2));
        assert!(((s.len() / 2) as f64 / rate as f64 - saved.seconds).abs() < 1e-6);
        not_locked(&saved.path);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// P61: a recordings folder on another drive (the rename refused): the copy runs on its own thread.
    #[test]
    fn a_recording_for_another_drive_is_copied_off_this_thread() {
        let e = null_engine();
        let root = scratch("other-drive");
        let (temp, dir) = (root.join("airlock"), root.join("recs"));
        let take = Take::start(e, &temp, dir.clone(), "x.wav".into(), false).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        let End::Moving(m) = take.stop_with(|_, _| Err(io::Error::other("another drive"))) else {
            panic!("not moving")
        };
        let End::Saved(saved) = m.finish() else {
            panic!("not saved")
        };
        assert_eq!(saved.path, dir.join("x.wav"));
        assert!(saved.path.is_file() && files_in(&temp).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_recording_under_a_second_is_deleted() {
        let e = null_engine();
        let root = scratch("short");
        let (temp, dir) = (root.join("airlock"), root.join("recs"));
        let take = Take::start(e, &temp, dir.clone(), "x.wav".into(), false).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(matches!(take.stop(), End::TooShort(s) if s < MIN_SECONDS));
        assert!(files_in(&temp).is_empty());
        assert!(files_in(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// What the recorder writes first: a 16-bit stereo header with sizes 0 (as a crash before the first 5 s left).
    fn left_behind(path: &Path, seconds: f64) {
        let rate = 48000u32;
        let mut h = Vec::new();
        h.extend_from_slice(b"RIFF");
        h.extend_from_slice(&36u32.to_le_bytes());
        h.extend_from_slice(b"WAVEfmt ");
        h.extend_from_slice(&16u32.to_le_bytes());
        h.extend_from_slice(&1u16.to_le_bytes());
        h.extend_from_slice(&2u16.to_le_bytes());
        h.extend_from_slice(&rate.to_le_bytes());
        h.extend_from_slice(&(rate * 4).to_le_bytes());
        h.extend_from_slice(&4u16.to_le_bytes());
        h.extend_from_slice(&16u16.to_le_bytes());
        h.extend_from_slice(b"data");
        h.extend_from_slice(&0u32.to_le_bytes());
        h.extend(std::iter::repeat_n(3u8, (seconds * rate as f64) as usize * 4));
        std::fs::write(path, h).unwrap();
    }

    /// P61: starting up doesn't wait for the recovery (a long copy); `poll` says it once it's done.
    #[test]
    fn recovering_at_startup_runs_off_this_thread() {
        let root = scratch("recover-start");
        let dir = root.join("recs");
        let ctx = egui::Context::default();
        let mut st = AppState::for_test(&ctx, root.clone(), Default::default());
        st.config
            .set_folder(qrs_library::config::RECORDINGS_DIR, Some(&dir));
        let temp = airlock(&st.data.cache());
        std::fs::create_dir_all(&temp).unwrap();
        let left = temp.join("x.wav");
        left_behind(&left, 2.0);
        let old = std::time::SystemTime::now() - Duration::from_secs(60);
        let f = std::fs::File::options().write(true).open(&left).unwrap();
        f.set_modified(old).unwrap();
        drop(f);
        recover_on_start(&mut st);
        assert!(st.rec.saved.is_none(), "not done on this thread");
        let asked = Instant::now();
        while st.rec.saved.is_none() && asked.elapsed() < Duration::from_secs(20) {
            let _ = poll(&mut st);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(dir.join("x (recovered).wav").is_file());
        assert!(st.toast.as_ref().is_some_and(|t| t.0.starts_with("Recovered")));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_crash_leftover_is_recovered_on_start() {
        let root = scratch("recover");
        let (temp, dir) = (root.join("airlock"), root.join("recs"));
        std::fs::create_dir_all(&temp).unwrap();
        left_behind(&temp.join("Reptilia - quickRS 2026-10-29 14-03-22.wav"), 2.0);
        left_behind(&temp.join("quickRS 2026-10-29 15-00-00.wav"), 0.2);
        // just written: as a recording running in another quickRS would be, it's left alone
        assert!(recover(&temp, &dir).is_empty());
        assert_eq!(files_in(&temp).len(), 2);
        let got = recover_older_than(&temp, &dir, Duration::ZERO);
        let want = dir.join("Reptilia - quickRS 2026-10-29 14-03-22 (recovered).wav");
        assert_eq!(got, vec![want.clone()]);
        assert!(
            files_in(&temp).is_empty(),
            "the short one deleted: {:?}",
            files_in(&temp)
        );
        // its header made right: it plays, all of it
        let (rate, ch, s) = qrs_audio::decode::read_wav_i16(&std::fs::read(&want).unwrap()).unwrap();
        assert_eq!((rate, ch, s.len()), (48000, 2, 2 * 96000));
        not_locked(&want);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn moving_in_keeps_what_is_there() {
        let root = scratch("move");
        let dir = root.join("recs");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.wav"), b"one").unwrap();
        let from = root.join("a.wav");
        std::fs::write(&from, b"two").unwrap();
        let to = move_into(&from, &dir, "a.wav").unwrap();
        assert_eq!(to, dir.join("a (2).wav"));
        assert!(!from.exists());
        assert_eq!(std::fs::read(dir.join("a.wav")).unwrap(), b"one");
        assert_eq!(std::fs::read(&to).unwrap(), b"two");
        let _ = std::fs::remove_dir_all(&root);
    }

    // -- the dry guitar beside it (P63.9) -----------------------------------------------------------------------------

    /// An engine that hears a plucked note a second.
    fn played_engine() -> Arc<Engine> {
        use qrs_audio::backend::{Backend, BufferSize, DeviceId};
        let e = Arc::new(Engine::new());
        let device = |id: &str| DeviceId {
            backend: Backend::Null,
            id: id.into(),
        };
        e.open(qrs_audio::Route {
            input: Some(qrs_audio::InputRoute {
                device: device("null:sine"),
                channel: 0,
            }),
            output: Some(device("null")),
            exclusive: false,
            buffer: BufferSize::Frames(256),
            base_channel: 0,
        });
        assert!(e.settle(Duration::from_secs(10)));
        e
    }

    fn dry_left_behind(path: &Path, seconds: f64) {
        let mut b = Vec::new();
        left_behind(path, 0.0);
        b.extend(std::fs::read(path).unwrap());
        b[22] = 1; // mono, 24 bits, 3 bytes a frame
        b[34] = 24;
        b[32] = 3;
        b.extend(std::iter::repeat_n(5u8, (seconds * 48000.0) as usize * 3));
        std::fs::write(path, b).unwrap();
    }

    #[test]
    fn a_take_and_its_dry_guitar_go_in_together() {
        let e = played_engine();
        for other_drive in [false, true] {
            let root = scratch(&format!("pair-{other_drive}"));
            let (temp, dir) = (root.join("airlock"), root.join("recs"));
            // the name's taken by a dry guitar alone: both get the next one
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("x (dry).wav"), b"older").unwrap();
            let take = Take::start(e.clone(), &temp, dir.clone(), "x.wav".into(), true).unwrap();
            assert_eq!(files_in(&temp), ["x (dry).wav", "x.wav"]);
            std::thread::sleep(Duration::from_millis(1500));
            let end = match other_drive {
                false => take.stop(),
                true => match take.stop_with(|_, _| Err(io::Error::other("another drive"))) {
                    End::Moving(m) => m.finish(),
                    e => panic!("not moving: {e:?}"),
                },
            };
            let End::Saved(saved) = end else {
                panic!("not saved")
            };
            assert_eq!(saved.path, dir.join("x (2).wav"));
            let dry = saved.dry.expect("a dry guitar");
            assert_eq!(dry.path, dir.join("x (2) (dry).wav"));
            assert_eq!(files_in(&dir), ["x (2) (dry).wav", "x (2).wav", "x (dry).wav"]);
            assert!(files_in(&temp).is_empty());
            let (_, x) = qrs_audio::recorder::read_part(&dry.path, 0.0, 9.0).unwrap();
            assert!(x.iter().any(|v| v.abs() > 0.1), "the guitar is in it");
            not_locked(&saved.path);
            not_locked(&dry.path);
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn a_short_take_leaves_nothing_and_one_without_a_guitar_no_empty_file() {
        let root = scratch("pair-short");
        let (temp, dir) = (root.join("airlock"), root.join("recs"));
        let take = Take::start(played_engine(), &temp, dir.clone(), "x.wav".into(), true).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(matches!(take.stop(), End::TooShort(_)));
        assert!(files_in(&temp).is_empty() && files_in(&dir).is_empty());
        let take = Take::start(null_engine(), &temp, dir.clone(), "x.wav".into(), true).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        let End::Saved(saved) = take.stop() else {
            panic!("not saved")
        };
        assert!(saved.dry.is_none());
        assert_eq!(files_in(&dir), ["x.wav"]);
        assert!(files_in(&temp).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A folder that can't take one of the two takes neither, and both are still where they were.
    #[test]
    fn a_take_that_can_not_be_copied_stays_whole_where_it_is() {
        let root = scratch("pair-blocked");
        let dir = root.join("recs");
        let from = root.join("x.wav");
        left_behind(&from, 1.0);
        dry_left_behind(&root.join("x (dry).wav"), 1.0);
        for blocked in ["y.wav", "y (dry).wav"] {
            std::fs::create_dir_all(dir.join(blocked).join("in the way")).unwrap();
            assert!(copy_both(&from, &dir.join("y.wav")).is_err());
            assert_eq!(files_in(&dir), [blocked]);
            assert!(from.is_file() && root.join("x (dry).wav").is_file());
            std::fs::remove_dir_all(dir.join(blocked)).unwrap();
        }
        let to = move_into(&from, &dir, "y.wav").unwrap();
        assert_eq!(to, dir.join("y.wav"));
        assert_eq!(files_in(&dir), ["y (dry).wav", "y.wav"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_crash_gives_back_a_take_with_its_dry_guitar() {
        let root = scratch("pair-crash");
        let (temp, dir) = (root.join("airlock"), root.join("recs"));
        std::fs::create_dir_all(&temp).unwrap();
        left_behind(&temp.join("a.wav"), 2.0);
        dry_left_behind(&temp.join("a (dry).wav"), 2.0);
        left_behind(&temp.join("short.wav"), 0.2);
        dry_left_behind(&temp.join("short (dry).wav"), 0.2);
        // the dry guitar alone (the recording had gone already), and a dry file nothing reached
        dry_left_behind(&temp.join("b (dry).wav"), 1.5);
        left_behind(&temp.join("c.wav"), 1.5);
        std::fs::write(temp.join("c (dry).wav"), b"").unwrap();
        assert!(recover(&temp, &dir).is_empty(), "just written: maybe running");
        assert_eq!(files_in(&temp).len(), 7);
        let got = recover_older_than(&temp, &dir, Duration::ZERO);
        assert_eq!(got.len(), 3, "takes, not files: {got:?}");
        assert_eq!(
            files_in(&dir),
            [
                "a (recovered) (dry).wav",
                "a (recovered).wav",
                "b (recovered) (dry).wav",
                "c (recovered).wav"
            ]
        );
        assert!(files_in(&temp).is_empty(), "{:?}", files_in(&temp));
        let secs = |n: &str| qrs_audio::recorder::look(&dir.join(n)).unwrap().seconds();
        assert_eq!(secs("a (recovered).wav"), 2.0);
        assert_eq!(secs("a (recovered) (dry).wav"), 2.0);
        assert_eq!(secs("b (recovered) (dry).wav"), 1.5);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn no_recording_is_named_as_a_dry_guitar() {
        let n = file_name(&when(), Page::Room, "Lead (dry)");
        assert_eq!(n, "quickRS 2026-10-29 14-03-22 Lead dry.wav");
        assert!(!is_dry(Path::new(&n)));
        assert!(!is_dry(Path::new(&file_name(&when(), Page::Room, "(dry)"))));
    }

    /// A config from before has no word of it: on. In a song nothing changes.
    #[test]
    fn the_room_keeps_the_dry_guitar_unless_told_not_to_and_a_song_never_does() {
        let root = scratch("pair-switch");
        let ctx = egui::Context::default();
        std::fs::write(root.join("config.json"), br#"{"latency_ms": 12}"#).unwrap();
        let mut st = AppState::for_test(&ctx, root.clone(), Default::default());
        st.config
            .set_folder(qrs_library::config::RECORDINGS_DIR, Some(&root.join("recs")));
        assert!(keeps_dry(&st.config));
        let device = || {
            qrs_audio::Choice::Device(qrs_audio::DevicePref {
                backend: qrs_audio::backend::Backend::Null,
                id: "null:sine".into(),
                name: "Test signal".into(),
            })
        };
        st.audio = Some(qrs_audio::Audio::start(
            qrs_audio::AudioPrefs {
                input: device(),
                channel: Some(0),
                output: device(),
                use_rs_setup: false,
                ..Default::default()
            },
            Vec::new(),
        ));
        let engine = st.audio.as_ref().unwrap().engine.clone();
        let until = Instant::now() + Duration::from_secs(30);
        while engine.status().input.is_none() {
            assert!(Instant::now() < until, "no input");
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut record = |page, dry: bool| {
            set_keeps_dry(&mut st.config, dry);
            let said = toggle(&mut st, page, "Crunch").unwrap().0;
            assert!(said.starts_with("Recording what you hear"), "{said}");
            let temp = st.rec.active.as_ref().unwrap().take.temp_path().to_path_buf();
            let there = dry_beside(&temp).exists();
            std::thread::sleep(Duration::from_millis(1300));
            stop(&mut st);
            there
        };
        assert!(record(Page::Room, true));
        assert!(!record(Page::Room, false));
        assert!(!record(Page::Player, true));
        assert_eq!(st.rec.arrived, 3);
        assert_eq!(files_in(&root.join("recs")).len(), 4);
        // nothing plugged in: said at once, in the player's own words
        engine.open(qrs_audio::Route {
            input: None,
            ..engine.status().route
        });
        assert!(engine.settle(Duration::from_secs(10)));
        if engine.status().input.is_none() {
            let said = toggle(&mut st, Page::Room, "").unwrap().0;
            assert!(said.contains("there's no guitar input"), "{said}");
            stop(&mut st);
        }
        drop(st);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_take_that_is_not_all_there_says_so() {
        let dry = |lost_seconds, cut_short: Option<&str>| qrs_audio::recorder::Dry {
            path: PathBuf::new(),
            seconds: 65.0,
            lost_seconds,
            start: 0,
            cut_short: cut_short.map(String::from),
        };
        let said = |lost_seconds, dry| {
            let words = saved_words(&Saved {
                path: PathBuf::new(),
                seconds: 90.0,
                lost_seconds,
                full: false,
                dry,
            });
            words.map_or(String::new(), |(a, b)| a + &b)
        };
        assert_eq!(said(0.0, None), "");
        assert_eq!(said(0.01, Some(dry(0.0, None))), "");
        assert_eq!(
            said(1.24, Some(dry(3.0, None))),
            "Saved, with a gap: 1.2 s of it is silence, as this computer couldn't keep up"
        );
        assert_eq!(
            said(0.0, Some(dry(3.0, None))),
            "Saved, with a gap in its dry guitar: 3.0 s of it is silence, as this computer couldn't keep up"
        );
        assert_eq!(
            said(0.0, Some(dry(0.0, Some("os error 112")))),
            "Saved, but its dry guitar is shorter: it stops at 1:05"
        );
        assert_eq!(disk_words(&io::ErrorKind::StorageFull.into()), "the disk is full");
    }
}
