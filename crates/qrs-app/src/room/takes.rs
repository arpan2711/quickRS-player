//! Takes (PLAN.md P63.9): what the amp room and the song player recorded, as a list to play back, name, delete, and
//! send round through the rig again ("Loop this take"). New code (no Python source).
//!
//! The recordings folder is the list: nothing is kept elsewhere, so a folder moved, or tidied in Explorer, is still
//! right. What a take is called, when it was and its rig are in the file's name (`recording::file_name`); its length is
//! in its header. Shown are the files named as quickRS names them (and any with a dry guitar beside it): the folder may
//! be the player's own, with other music in it, and this page can delete.
//!
//! A take is one thing in one or two files: the dry guitar beside it (`recorder::dry_beside`) is renamed and deleted with
//! it. A take from before P63 has none: it plays, and can't be looped.
//!
//! Playing is the engine's preview clip, as everywhere in the app. A take may be hours long, so a thread reads it 5
//! minutes at a time. Everything that reads is on a thread; renaming and deleting only touch the folder.
//!
//! The page calls `poll` every frame, `leave` on the way out. What it must do: ask before deleting (`ask_delete`, whose
//! words it shows, then `delete_asked`), and tell the loop that a take plays (`Looper::poll`).

use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use chrono::{Datelike, NaiveDateTime};
use eframe::egui;
use qrs_audio::recorder::{dry_beside, is_dry, look, move_both, read_part};
use qrs_audio::rt::Clip;
use qrs_audio::{Engine, PreviewState};

use super::riff::Looper;
use crate::recording::{self, Page, clean_name, clock, is_wav, unique_path};

/// The switch in the list's menu (`recording::keeps_dry`); `keep_dry_note` says what it's for and its size.
pub const KEEP_DRY: &str = "Also keep the dry guitar";
pub const LOOP: &str = "Loop this take";
pub const EMPTY: &str = "No takes yet: R records what you hear";
pub const DELETE: &str = "Delete";
pub const KEEP: &str = "Keep it";
const NO_DRY: &str = "This take has no dry guitar, so it can't be looped";
const NO_SOUND: &str = "There's no sound output, so the take can't be heard";
const GONE: &str = "That take isn't in the folder any more";
const UNREADABLE: &str = "That take can't be read: open the folder to see it";
/// The longest name a take is given (the date, the rig and the folder come on top of it, and Windows' paths end at 260).
const NAME_MAX: usize = 60;
/// How much is read at a time to play (s).
const AT_ONCE: f64 = 300.0;

/// One take.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    pub path: PathBuf,
    /// The name the player gave it, or the song's ("" for none).
    pub name: String,
    /// The rig it was played with ("" when it isn't known: a song's).
    pub rig: String,
    pub when: NaiveDateTime,
    /// None: the file can't be read (made by another program since, or broken).
    pub seconds: Option<f64>,
    /// Its dry guitar's length (None: there is none).
    pub dry: Option<f64>,
    /// Bytes, both files together.
    pub size: u64,
    /// A crash cut it off, and it was brought back.
    pub recovered: bool,
}

impl Take {
    /// What the list calls it.
    pub fn title(&self) -> &str {
        match (self.name.as_str(), self.rig.as_str()) {
            ("", "") => "Take",
            ("", rig) => rig,
            (name, _) => name,
        }
    }

    pub fn length(&self) -> String {
        self.seconds.map_or("can't be read".into(), |s| clock(s.round()))
    }

    /// "0:42 · today 14:03 · Crunch · 14.2 MB" (the rig when the title isn't it already).
    pub fn line(&self, now: NaiveDateTime) -> String {
        let mut v = vec![self.length(), when_words(self.when, now)];
        if !self.name.is_empty() && !self.rig.is_empty() {
            v.push(self.rig.clone());
        }
        v.push(size_words(self.size));
        if self.recovered {
            v.push("saved from a crash".into());
        }
        v.join("  \u{b7}  ")
    }

    fn of(path: PathBuf) -> Option<Take> {
        let file = |p: &Path| std::fs::metadata(p).ok().filter(|m| m.is_file());
        let there = file(&path)?;
        let stem = path.file_stem()?.to_string_lossy().into_owned();
        let dry = dry_beside(&path);
        let dry_size = file(&dry).map(|m| m.len());
        let named = match parse(&stem) {
            Some(n) => n,
            // (renamed in Explorer, both files: its dry guitar says it's ours)
            None => Named {
                recovered: dry_size.map(|_| false)?,
                name: stem,
                rig: String::new(),
                when: there
                    .modified()
                    .map(|t| chrono::DateTime::<chrono::Local>::from(t).naive_local())
                    .unwrap_or_default(),
            },
        };
        Some(Take {
            seconds: look(&path).ok().map(|w| w.seconds()),
            dry: dry_size.and_then(|_| look(&dry).ok()).map(|w| w.seconds()),
            size: there.len() + dry_size.unwrap_or(0),
            name: named.name,
            rig: named.rig,
            when: named.when,
            recovered: named.recovered,
            path,
        })
    }
}

const RECOVERED: &str = " (recovered)";
const STAMP: &str = "%Y-%m-%d %H-%M-%S";

struct Named {
    name: String,
    rig: String,
    when: NaiveDateTime,
    recovered: bool,
}

/// What a file's name says (`named` and `recording::file_name` write it): `<name> - quickRS <date> <time> <rig>`.
fn parse(stem: &str) -> Option<Named> {
    let recovered = stem.ends_with(RECOVERED);
    let stem = stem.strip_suffix(RECOVERED).unwrap_or(stem);
    stem.rmatch_indices("quickRS ").find_map(|(i, m)| {
        let rest = &stem[i + m.len()..];
        let when = NaiveDateTime::parse_from_str(rest.get(..19)?, STAMP).ok()?;
        let name = match &stem[..i] {
            "" => "",
            s => s.strip_suffix(" - ")?,
        };
        Some(Named {
            name: name.to_string(),
            rig: rest[19..].trim().to_string(),
            when,
            recovered,
        })
    })
}

/// The file name of a take called `name` ("" for none).
fn named(name: &str, when: &NaiveDateTime, rig: &str) -> String {
    if name.is_empty() {
        return recording::file_name(when, Page::Room, rig);
    }
    let whole = recording::file_name(when, Page::Player, name);
    let rig = clean_name(rig);
    match whole.strip_suffix(".wav") {
        Some(stem) if !rig.is_empty() => format!("{stem} {rig}.wav"),
        _ => whole,
    }
}

/// "today 14:03", "yesterday 14:03", "29 Oct 14:03", "29 Oct 2025".
pub fn when_words(when: NaiveDateTime, now: NaiveDateTime) -> String {
    let time = when.format("%H:%M");
    match (now.date() - when.date()).num_days() {
        0 => format!("today {time}"),
        1 => format!("yesterday {time}"),
        _ if when.year() == now.year() => format!("{} {} {time}", when.day(), when.format("%b")),
        _ => format!("{} {}", when.day(), when.format("%b %Y")),
    }
}

/// "840 KB", "14.2 MB", "1.3 GB".
pub fn size_words(b: u64) -> String {
    match b as f64 {
        b if b < 1e6 => format!("{:.0} KB", (b / 1e3).ceil()),
        b if b < 1e9 => format!("{:.1} MB", b / 1e6),
        b => format!("{:.1} GB", b / 1e9),
    }
}

/// The switch's line, with what a minute takes on this input and output.
pub fn keep_dry_note(engine: Option<&Engine>) -> String {
    let (out, inp) = engine.map_or((48000, 48000), |e| (e.rate(), e.capture().rate()));
    let mb = |bytes: u64| (bytes as f64 * 60.0 / 1e6).round().max(1.0) as u64;
    // (16-bit stereo; 24-bit mono)
    let (wet, dry) = (mb(u64::from(out) * 4), mb(u64::from(inp) * 3));
    format!(
        "So a take can go round through another rig later. A minute takes {} MB with it, {wet} MB without.",
        wet + dry
    )
}

/// Every take in `dir`, the newest first.
fn read(dir: &Path) -> io::Result<Vec<Take>> {
    let files = match std::fs::read_dir(dir) {
        // (nothing recorded yet)
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        d => d?,
    };
    let mut v: Vec<Take> = files
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_wav(p) && !is_dry(p))
        .filter_map(Take::of)
        .collect();
    v.sort_by(|a, b| b.when.cmp(&a.when).then_with(|| b.path.cmp(&a.path)));
    Ok(v)
}

/// What the page asks before a take is deleted, with `DELETE` and `KEEP` under it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub path: PathBuf,
    /// "Delete “Crunch”?"
    pub title: String,
    /// What goes, and that it doesn't come back.
    pub body: String,
}

/// A take being played, as the page shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Playing {
    pub path: PathBuf,
    /// Seconds in, and how long it is.
    pub at: f64,
    pub seconds: f64,
    /// Being read: nothing is heard yet.
    pub loading: bool,
}

/// Between the page and the thread that plays a take.
#[derive(Default)]
struct Deck {
    /// Which play this is: a thread of an older one stops.
    turn: u64,
    /// The engine's clip (0: none yet) and where in the take it begins.
    clip: u64,
    from: f64,
    over: bool,
    failed: bool,
}

struct Player {
    path: PathBuf,
    seconds: f64,
}

pub struct Takes {
    engine: Option<Arc<Engine>>,
    ctx: egui::Context,
    dir: PathBuf,
    list: Option<Result<Vec<Take>, String>>,
    reading: Option<Receiver<io::Result<Vec<Take>>>>,
    /// It changed while it was being read: once more.
    again: bool,
    /// `Recording::arrived` when it was read.
    arrived: u64,
    asked: Option<Ask>,
    deck: Arc<Mutex<Deck>>,
    player: Option<Player>,
}

fn lock(d: &Mutex<Deck>) -> MutexGuard<'_, Deck> {
    d.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Takes {
    /// The takes in the recordings folder `dir` (`Config::recordings_dir`), read on a thread. `arrived`: as for `poll`.
    pub fn open(ctx: &egui::Context, engine: Option<Arc<Engine>>, dir: PathBuf, arrived: u64) -> Takes {
        let mut t = Takes {
            engine,
            ctx: ctx.clone(),
            dir,
            list: None,
            reading: None,
            again: false,
            arrived,
            asked: None,
            deck: Arc::default(),
            player: None,
        };
        t.refresh();
        t
    }

    /// Read the folder again (the page does when the list is opened: files come and go in Explorer).
    pub fn refresh(&mut self) {
        if self.reading.is_some() {
            self.again = true;
            return;
        }
        let (tx, rx) = channel();
        let (dir, wake) = (self.dir.clone(), self.ctx.clone());
        let started = std::thread::Builder::new()
            .name("qrs-takes".into())
            .spawn(move || {
                let _ = tx.send(read(&dir));
                wake.request_repaint();
            });
        if started.is_ok() {
            self.reading = Some(rx);
        }
    }

    /// Every frame, with `Recording::arrived`: the list as it is read, a take that has played out. What to say.
    pub fn poll(&mut self, arrived: u64) -> Option<String> {
        if arrived != self.arrived {
            self.arrived = arrived;
            self.refresh();
        }
        match self.reading.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => {}
            Some(got) => {
                self.reading = None;
                if std::mem::take(&mut self.again) {
                    // (what was read is of before the change: the next one counts)
                    self.refresh();
                } else if let Ok(r) = got {
                    self.list = Some(r.map_err(|e| {
                        crate::applog::write(&format!("takes: {}: {e}", self.dir.display()));
                        "The recordings folder can't be read".to_string()
                    }));
                }
            }
        }
        self.player.as_ref()?;
        let failed = {
            let d = lock(&self.deck);
            if !d.over {
                return None;
            }
            d.failed
        };
        self.player = None;
        failed.then(|| UNREADABLE.into())
    }

    /// The takes, the newest first (None: being read for the first time; Err: why there's no list).
    pub fn list(&self) -> Option<Result<&[Take], &str>> {
        self.list.as_ref().map(|r| r.as_deref().map_err(String::as_str))
    }

    fn find(&self, path: &Path) -> Option<&Take> {
        self.list()?.ok()?.iter().find(|t| t.path == path)
    }

    /// All of it on the disk: "12 takes · 340.0 MB" ("" for none).
    pub fn total(&self) -> String {
        let Some(Ok(v)) = self.list() else {
            return String::new();
        };
        let size = size_words(v.iter().map(|t| t.size).sum());
        match v.len() {
            0 => String::new(),
            1 => format!("1 take  \u{b7}  {size}"),
            n => format!("{n} takes  \u{b7}  {size}"),
        }
    }

    // -- playing ------------------------------------------------------------------------------------------------------

    /// Play a take from `from` (s) on. What to say if it can't be.
    pub fn play(&mut self, path: &Path, from: f64) -> Option<String> {
        self.stop();
        let Some(t) = self.find(path) else {
            return Some(GONE.into());
        };
        let Some(seconds) = t.seconds else {
            return Some(UNREADABLE.into());
        };
        let Some(e) = self.engine.clone().filter(|e| e.status().output.is_some()) else {
            return Some(NO_SOUND.into());
        };
        // (a click at the very end: its last moment, not nothing)
        let from = from.clamp(0.0, (seconds - 0.1).max(0.0));
        let turn = {
            let mut d = lock(&self.deck);
            *d = Deck {
                turn: d.turn + 1,
                from,
                ..Default::default()
            };
            d.turn
        };
        let (deck, wake, file) = (self.deck.clone(), self.ctx.clone(), path.to_path_buf());
        let started = std::thread::Builder::new()
            .name("qrs-take-play".into())
            .spawn(move || {
                let ok = play_through(&e, &file, from, seconds, turn, &deck);
                let mut d = lock(&deck);
                if d.turn == turn {
                    d.over = true;
                    d.failed = !ok;
                }
                drop(d);
                wake.request_repaint();
            });
        if started.is_err() {
            return Some("Couldn't play it: try again".into());
        }
        self.player = Some(Player {
            path: path.to_path_buf(),
            seconds,
        });
        None
    }

    pub fn stop(&mut self) {
        if self.player.take().is_none() {
            return;
        }
        let mut d = lock(&self.deck);
        d.turn += 1;
        if d.clip != 0
            && let Some(e) = &self.engine
            && e.preview_state(d.clip) != PreviewState::Over
        {
            e.stop_preview(false);
        }
    }

    /// The take that plays (the page asks for frames while there is one).
    pub fn playing(&self) -> Option<Playing> {
        let p = self.player.as_ref()?;
        let e = self.engine.as_ref()?;
        let d = lock(&self.deck);
        let heard = d.clip != 0 && e.preview_state(d.clip) == PreviewState::Playing;
        let into = if heard { e.preview_position().0 } else { 0.0 };
        Some(Playing {
            path: p.path.clone(),
            at: (d.from + into).min(p.seconds),
            seconds: p.seconds,
            loading: d.clip == 0,
        })
    }

    /// The room is left. (So does dropping it.)
    pub fn leave(&mut self) {
        self.stop();
        self.asked = None;
    }

    // -- the files ----------------------------------------------------------------------------------------------------

    /// Call a take `name` ("" takes its name away), its dry guitar with it. Where it is now, or why not.
    pub fn rename(&mut self, path: &Path, name: &str) -> Result<PathBuf, String> {
        let t = self.find(path).ok_or(GONE)?.clone();
        let name: String = clean_name(name).chars().take(NAME_MAX).collect();
        let name = name.trim_end_matches(['.', ' ']);
        if name == t.name {
            return Ok(t.path);
        }
        let file = named(name, &t.when, &t.rig);
        let whole = self.dir.join(&file);
        // ("solo" to "Solo": the file in the way is this one)
        let same = whole.to_string_lossy().to_lowercase() == t.path.to_string_lossy().to_lowercase();
        let to = if same {
            whole
        } else {
            unique_path(&self.dir, &file)
        };
        self.stop_if(path);
        move_both(&t.path, &to).map_err(|e| {
            crate::applog::write(&format!("takes: rename {}: {e}", t.path.display()));
            match e.kind() {
                io::ErrorKind::NotFound => GONE.to_string(),
                _ => "Couldn't rename it: another program may have it open".into(),
            }
        })?;
        if let Some(Ok(list)) = &mut self.list
            && let Some(t) = list.iter_mut().find(|t| t.path == path)
            && let Some(new) = Take::of(to.clone())
        {
            *t = new;
        }
        self.refresh();
        Ok(to)
    }

    /// Before a take is deleted: what to ask. Nothing goes until `delete_asked`.
    pub fn ask_delete(&mut self, path: &Path) -> Option<&Ask> {
        let t = self.find(path)?;
        let what = match dry_beside(path).is_file() {
            true => "The recording and its dry guitar both go",
            false => "The recording goes",
        };
        self.asked = Some(Ask {
            path: path.to_path_buf(),
            title: format!("Delete the take \u{201c}{}\u{201d}?", t.title()),
            body: format!(
                "{}, {}. {what} from your disk ({}), and can't be brought back.",
                t.length(),
                when_words(t.when, chrono::Local::now().naive_local()),
                size_words(t.size)
            ),
        });
        self.asked.as_ref()
    }

    /// The question that's open.
    pub fn asked(&self) -> Option<&Ask> {
        self.asked.as_ref()
    }

    /// "Keep it", or Esc.
    pub fn keep_asked(&mut self) {
        self.asked = None;
    }

    /// Yes: the take asked about is deleted, both files. What to say.
    pub fn delete_asked(&mut self) -> Option<String> {
        let path = self.asked.take()?.path;
        self.stop_if(&path);
        let gone = |p: &Path| match std::fs::remove_file(p) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                crate::applog::write(&format!("takes: delete {}: {e}", p.display()));
                false
            }
            _ => true,
        };
        // (the recording first: if that can't go, the take is still whole)
        if !gone(&path) {
            return Some("Couldn't delete it: another program may have it open".into());
        }
        if let Some(Ok(list)) = &mut self.list {
            list.retain(|t| t.path != path);
        }
        self.refresh();
        Some(match gone(&dry_beside(&path)) {
            true => "Take deleted".into(),
            false => "Take deleted, but not its dry guitar: another program may have it open".into(),
        })
    }

    fn stop_if(&mut self, path: &Path) {
        if self.player.as_ref().is_some_and(|p| p.path == path) {
            self.stop();
        }
    }

    /// The recordings folder in Explorer or Finder, with the take `of` picked out in it.
    pub fn open_folder(&self, of: Option<&Path>) {
        match of {
            Some(p) => recording::reveal(p),
            None => recording::open_dir(&self.dir),
        }
    }

    // -- through a rig again ------------------------------------------------------------------------------------------

    /// Why a take can't be looped (None: it can): the page dims `LOOP` and shows this.
    pub fn no_loop(&self, path: &Path) -> Option<&'static str> {
        match self.find(path) {
            None => Some(GONE),
            Some(t) => t.dry.is_none().then_some(NO_DRY),
        }
    }

    /// "Loop this take", or `part` of it (s): its dry guitar goes round through the rig that's on, whichever that is
    /// then. A loop is 5 minutes at most (`riff::LOOP_MOST`; it says so). What to say now; the rest comes from
    /// `Looper::poll`.
    pub fn loop_take(
        &mut self,
        looper: &mut Looper,
        path: &Path,
        part: Option<Range<f64>>,
    ) -> Option<String> {
        if let Some(why) = self.no_loop(path) {
            return Some(why.into());
        }
        let t = self.find(path)?;
        let said = looper.play_take(&dry_beside(path), t.title(), t.dry?, part);
        if said.is_none() {
            // (the take itself would play over it)
            self.stop();
        }
        said
    }
}

impl Drop for Takes {
    fn drop(&mut self) {
        self.leave();
    }
}

/// Play `file` from `from` to its end, a piece at a time, for as long as it's this `turn`. False: it couldn't be read.
fn play_through(e: &Engine, file: &Path, from: f64, seconds: f64, turn: u64, deck: &Mutex<Deck>) -> bool {
    let mine = || lock(deck).turn == turn;
    let piece = |from: f64| -> io::Result<Clip> {
        let (wav, x) = read_part(file, from, AT_ONCE)?;
        let samples = match wav.channels {
            1 => x.iter().flat_map(|&v| [v, v]).collect(),
            _ => x,
        };
        // (at the output's rate here: `play_preview` would do it with the deck held)
        let rate = e.rate();
        let samples = match wav.rate == rate {
            true => samples,
            false => qrs_audio::decode::resample(samples, 2, wav.rate, rate).map_err(io::Error::other)?,
        };
        Ok(Clip { rate, samples })
    };
    let (mut at, mut next) = (from, None);
    while at < seconds && mine() {
        let clip = match next.take().unwrap_or_else(|| piece(at)) {
            Ok(c) => c,
            Err(e) => {
                crate::applog::write(&format!("takes: {}: {e}", file.display()));
                return false;
            }
        };
        let id = {
            let mut d = lock(deck);
            if d.turn != turn {
                return true;
            }
            d.clip = e.play_preview(clip, false, false);
            d.from = at;
            d.clip
        };
        at += AT_ONCE;
        // (the next piece is there before this one ends)
        if at < seconds {
            next = Some(piece(at));
        }
        while mine() && e.preview_state(id) != PreviewState::Over {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    true
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::riff::tests::{engine, folder, looper, said, until};
    use super::*;
    use crate::room::riff::State;
    use qrs_audio::riff::test_phrase;

    /// A finished file as the recorder writes them: the mix (`x` on both sides), or a dry guitar.
    pub fn wav(path: &Path, x: &[f32]) {
        let dry = is_dry(path);
        let (channels, bits) = if dry { (1u16, 24u16) } else { (2, 16) };
        let frame = u32::from(channels * bits / 8);
        let data = x.len() as u32 * frame;
        let mut b = Vec::new();
        b.extend(b"RIFF");
        b.extend((36 + data).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(channels.to_le_bytes());
        b.extend(48000u32.to_le_bytes());
        b.extend((48000 * frame).to_le_bytes());
        b.extend((frame as u16).to_le_bytes());
        b.extend(bits.to_le_bytes());
        b.extend(b"data");
        b.extend(data.to_le_bytes());
        for v in x {
            if dry {
                b.extend(&((v * 8_388_607.0) as i32).to_le_bytes()[..3]);
            } else {
                let i = ((v * 32767.0) as i16).to_le_bytes();
                b.extend([i[0], i[1], i[0], i[1]]);
            }
        }
        std::fs::write(path, b).unwrap();
    }

    fn quiet(secs: f64) -> Vec<f32> {
        vec![0.0; (secs * 48000.0) as usize]
    }

    fn takes(dir: &Path, e: Option<Arc<Engine>>) -> Takes {
        let mut t = Takes::open(&egui::Context::default(), e, dir.to_path_buf(), 0);
        assert!(t.list().is_none(), "read on a thread");
        settled(&mut t);
        t
    }

    fn settled(t: &mut Takes) {
        until("read", || {
            t.poll(t.arrived);
            t.reading.is_none()
        });
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    fn rows(t: &Takes) -> &[Take] {
        t.list().unwrap().unwrap()
    }

    const CRUNCH: &str = "quickRS 2026-10-29 14-03-22 Crunch.wav";
    const LEAD: &str = "quickRS 2026-10-28 09-00-00 Lead.wav";

    /// A take with its dry guitar (`test_phrase`), and one from before P63.
    fn two(what: &str) -> PathBuf {
        let dir = folder(what);
        wav(&dir.join(CRUNCH), &quiet(3.0));
        wav(&dry_beside(&dir.join(CRUNCH)), &test_phrase(48000));
        wav(&dir.join(LEAD), &quiet(2.0));
        dir
    }

    #[test]
    fn the_list_says_what_each_take_is() {
        let dir = two("list");
        for (name, secs) in [
            ("Reptilia - quickRS 2026-10-30 20-00-00.wav", 1.0),
            ("quickRS 2026-10-27 08-00-00 Edge (2) (recovered).wav", 65.0),
            // not takes: other music, a dry guitar alone
            ("Holiday.wav", 1.0),
            ("Lost (dry).wav", 1.0),
        ] {
            wav(&dir.join(name), &quiet(secs));
        }
        std::fs::write(dir.join("quickRS 2026-10-26 08-00-00.wav"), b"not sound").unwrap();
        // (nor one still being copied in)
        std::fs::write(dir.join(".quickRS 2026-10-31 08-00-00.wav.part"), b"").unwrap();
        let t = takes(&dir, None);
        let now = NaiveDateTime::parse_from_str("2026-10-30 21-00-00", STAMP).unwrap();
        let lines: Vec<String> = rows(&t)
            .iter()
            .map(|t| format!("{} | {}", t.title(), t.line(now)).replace("  \u{b7}  ", ", "))
            .collect();
        assert_eq!(
            lines,
            [
                "Reptilia | 0:01, today 20:00, 193 KB",
                "Crunch | 0:03, yesterday 14:03, 1.1 MB",
                "Lead | 0:02, 28 Oct 09:00, 385 KB",
                "Edge (2) | 1:05, 27 Oct 08:00, 12.5 MB, saved from a crash",
                "Take | can't be read, 26 Oct 08:00, 1 KB",
            ]
        );
        assert!(rows(&t)[1].dry.is_some() && rows(&t)[2].dry.is_none());
        assert!(t.total().starts_with("5 takes  \u{b7}  14."), "{}", t.total());
        // no folder yet: no takes, not an error
        let t = takes(&dir.join("not there"), None);
        assert!(rows(&t).is_empty() && t.total().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_take_comes_into_the_list_by_itself() {
        let dir = two("arrives");
        let mut t = takes(&dir, None);
        assert_eq!(rows(&t).len(), 2);
        wav(&dir.join("quickRS 2026-10-30 09-00-00.wav"), &quiet(1.0));
        t.poll(1);
        settled(&mut t);
        assert_eq!(rows(&t).len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_take_is_renamed_with_its_dry_guitar_and_keeps_its_date_and_rig() {
        let dir = two("rename");
        let mut t = takes(&dir, None);
        let to = t.rename(&dir.join(CRUNCH), " My solo: take 1? ").unwrap();
        assert_eq!(
            to,
            dir.join("My solo take 1 - quickRS 2026-10-29 14-03-22 Crunch.wav")
        );
        let row = rows(&t)[0].clone();
        assert_eq!(
            (row.title(), row.rig.as_str(), row.dry.is_some()),
            ("My solo take 1", "Crunch", true)
        );
        assert_eq!(row.when.format(STAMP).to_string(), "2026-10-29 14-03-22");
        settled(&mut t);
        assert_eq!(rows(&t)[0], row, "as the folder says");
        // the case alone, the same name, a name another file has
        let to = t.rename(&to, "My Solo take 1").unwrap();
        assert!(to.ends_with("My Solo take 1 - quickRS 2026-10-29 14-03-22 Crunch.wav"));
        assert_eq!(t.rename(&to, "My Solo take 1").unwrap(), to);
        assert_eq!(files(&dir).len(), 3);
        wav(&dir.join(CRUNCH), &quiet(1.0));
        let to = t.rename(&to, "").unwrap();
        assert_eq!(
            to,
            dir.join("quickRS 2026-10-29 14-03-22 Crunch (2).wav"),
            "nothing written over"
        );
        assert!(dry_beside(&to).is_file());
        // a name that would look like a dry guitar's doesn't
        let to = t.rename(&to, "Solo (dry)").unwrap();
        assert!(!is_dry(&to) && dry_beside(&to).is_file());
        assert_eq!(t.rename(&dir.join("gone.wav"), "x"), Err(GONE.into()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deleting_asks_first_and_takes_both_files() {
        let dir = two("delete");
        let mut t = takes(&dir, None);
        assert_eq!(t.delete_asked(), None, "nobody asked");
        let ask = t.ask_delete(&dir.join(CRUNCH)).unwrap().clone();
        assert_eq!(ask.title, "Delete the take \u{201c}Crunch\u{201d}?");
        assert!(ask.body.starts_with("0:03, "), "{}", ask.body);
        assert!(ask.body.ends_with(
            "The recording and its dry guitar both go from your disk (1.1 MB), and can't be brought back."
        ));
        t.keep_asked();
        assert_eq!((t.delete_asked(), files(&dir).len()), (None, 3));
        t.ask_delete(&dir.join(CRUNCH));
        assert_eq!(t.delete_asked().as_deref(), Some("Take deleted"));
        assert_eq!(files(&dir), [LEAD]);
        assert_eq!(rows(&t).len(), 1);
        let ask = t.ask_delete(&dir.join(LEAD)).unwrap();
        assert!(ask.body.contains("The recording goes from your disk"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A recording another program holds open stays whole: its dry guitar isn't gone while it's still there.
    #[cfg(windows)]
    #[test]
    fn a_take_that_can_not_be_deleted_keeps_its_dry_guitar() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = two("held");
        let mut t = takes(&dir, None);
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(dir.join(CRUNCH))
            .unwrap();
        t.ask_delete(&dir.join(CRUNCH));
        assert!(t.delete_asked().unwrap().starts_with("Couldn't delete it"));
        assert!(t.rename(&dir.join(CRUNCH), "x").is_err());
        assert_eq!(files(&dir).len(), 3);
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_take_plays_stops_and_is_sought_in() {
        let dir = two("play");
        let mut t = takes(&dir, None);
        let path = dir.join(CRUNCH);
        assert_eq!(t.play(&path, 0.0).as_deref(), Some(NO_SOUND));
        let e = engine(None);
        t.engine = Some(e.clone());
        assert_eq!(t.play(&path, 0.0), None);
        until("heard", || t.playing().is_some_and(|p| p.at > 0.05));
        assert!(t.playing().unwrap().at < 2.0);
        assert_eq!(t.play(&dir.join(CRUNCH), 2.0), None);
        until("heard further on", || {
            t.playing().is_some_and(|p| !p.loading && p.at >= 2.0)
        });
        t.stop();
        assert_eq!(t.playing(), None);
        until("quiet", || !e.previewing());
        // to its end, and then it's over by itself
        t.play(&path, 2.8);
        until("over", || {
            assert_eq!(t.poll(0), None);
            t.playing().is_none()
        });
        // renamed or deleted while it plays: stopped first
        t.play(&path, 0.0);
        let to = t.rename(&path, "x").unwrap();
        assert_eq!(t.playing(), None);
        assert_eq!(t.play(&path, 0.0).as_deref(), Some(GONE));
        t.play(&to, 0.0);
        t.ask_delete(&to);
        t.delete_asked();
        assert_eq!(t.playing(), None);
        until("quiet", || !e.previewing());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_old_take_goes_round_through_the_rig_and_one_without_a_dry_guitar_says_why_not() {
        let dir = two("again");
        let e = engine(Some("null"));
        let mut t = takes(&dir, Some(e.clone()));
        let mut l = looper(&e, &dir);
        let old = dir.join(LEAD);
        assert_eq!(t.loop_take(&mut l, &old, None).as_deref(), Some(NO_DRY));
        let path = dir.join(CRUNCH);
        assert_eq!((t.no_loop(&old), t.no_loop(&path)), (Some(NO_DRY), None));
        t.play(&path, 0.0);
        assert_eq!(t.loop_take(&mut l, &path, None), None);
        assert_eq!(t.playing(), None, "one of them at a time");
        assert_eq!(l.view().words, "Getting the take ready\u{2026}");
        let words = said(&mut l);
        assert!(words.starts_with("Looping \u{201c}Crunch\u{201d}"), "{words}");
        assert!(l.view().seconds > 2.0);
        assert!(l.last().is_none(), "it's in Takes already, not a last riff");
        // a part of it
        assert_eq!(t.loop_take(&mut l, &path, Some(0.0..1.2)), None);
        said(&mut l);
        assert!(l.view().seconds <= 1.2);
        let short = t.loop_take(&mut l, &path, Some(1.0..1.2)).unwrap();
        assert!(short.contains("too short"));
        assert_eq!(l.view().state, State::On, "the one before goes on");
        // nobody played in it
        wav(&dry_beside(&path), &quiet(3.6));
        t.loop_take(&mut l, &path, None);
        assert_eq!(said(&mut l), "There's no playing in this take's dry guitar");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A longer take goes round for as long as a loop can be, and it says so.
    #[test]
    fn a_long_take_goes_round_for_five_minutes_and_says_so() {
        let dir = two("long");
        let one = test_phrase(48000);
        let x: Vec<f32> = one.iter().cycle().take(310 * 48000).copied().collect();
        wav(&dry_beside(&dir.join(CRUNCH)), &x);
        let e = engine(Some("null"));
        let mut t = takes(&dir, Some(e.clone()));
        let mut l = looper(&e, &dir);
        let t0 = std::time::Instant::now();
        assert_eq!(t.loop_take(&mut l, &dir.join(CRUNCH), None), None);
        let words = said(&mut l);
        println!("5 minutes ready in {:?}", t0.elapsed());
        assert!(
            words.starts_with("Looping 5 minutes of \u{201c}Crunch\u{201d}, the longest a loop can be"),
            "{words}"
        );
        let secs = l.view().seconds;
        assert!(secs > 290.0 && secs <= 300.0, "{secs}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_size_of_a_minute_is_said_where_it_is_switched() {
        assert_eq!(
            keep_dry_note(None),
            "So a take can go round through another rig later. A minute takes 21 MB with it, 12 MB without."
        );
        assert_eq!(size_words(1_340_000_000), "1.3 GB");
    }
}
