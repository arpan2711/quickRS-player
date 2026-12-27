//! "Loop my riff" (PLAN.md P63.8): the player's last phrase going round through the rig while both hands are on the
//! knobs. New code (no Python source). The state and the rules; the page draws it (`view`) and gives it the keys.
//!
//! The engine holds the riff and steps aside for the player by itself (`Engine::hold_riff`, `riff_gives_way`). Here is
//! what comes before and after: finding the phrase, reading a file or a take's dry guitar, bringing it to the input's
//! rate (all on a thread), saying plainly why there's no loop, and keeping the last one for the next visit
//! (`<data>/last-riff.wav`). It never starts by itself, and never switches Hear guitar on: with it off it says so.
//!
//! The page calls `poll` every frame, `press` for L, `end` for Esc (true: it was a loop's), `leave` on the way out.

use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui;
use qrs_analysis::instrument::Instrument;
use qrs_audio::Engine;
use qrs_audio::recorder::read_part;
use qrs_audio::riff::{LONGEST, Riff, SHORTEST};

/// The key's label, and the last loop's in its menu.
pub const LABEL: &str = "Loop my riff";
pub const LAST: &str = "Your last riff";
/// The key while something goes round.
pub const END: &str = "End the loop";
/// The loop comes back this long (s) after the player's last note.
const GIVES_WAY: f32 = 2.5;
/// A take goes round this much (s) of it at most: 5 minutes, 58 MB at 48 kHz.
pub const LOOP_MOST: f64 = 300.0;
const FILE: &str = "last-riff.wav";

const HEAR_OFF: &str = "Hear guitar is off, so a loop can't be heard: M turns it on";
const NO_INPUT: &str = "There's no guitar input, so there's nothing to loop through";
const NO_ENGINE: &str = "There's no sound engine, so nothing can be looped";
const NO_PHRASE: &str = "No phrase heard yet: play something, then press L";
const BROKEN: &str = "Couldn't make a loop of that";

/// A riff of ours (`assets/riffs/`, the owner's own playing): its name and its WAV. Any that is there is here (a test
/// sees to it); there are none yet, and the page mentions them only when there are.
pub struct House {
    pub name: &'static str,
    wav: &'static [u8],
}

pub const HOUSE: &[House] = &[];

/// What goes round.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// The phrase just played.
    Phrase,
    /// The last loop, from this visit or the one before.
    Last,
    /// A take's dry guitar, by the take's title; `cut`: only the first 5 minutes of what was asked for.
    Take { title: String, cut: bool },
    /// (none ships yet: `HOUSE`)
    #[allow(dead_code)]
    House(&'static str),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Off,
    /// Being found or read.
    Getting,
    On,
    /// It waits for the player (or a take being played).
    Aside,
    /// It's held, but can't be heard: Hear guitar went off, or the input is gone.
    Silent,
}

/// The loop as the page shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub state: State,
    /// How far round it is, 0 to 1.
    pub round: f32,
    pub seconds: f64,
    pub words: String,
}

struct Job {
    what: What,
    rx: Receiver<Result<Riff, String>>,
}

struct Held {
    what: What,
    seconds: f64,
    /// Where its notes begin, 0 to 1.
    starts: Vec<f32>,
}

pub struct Looper {
    engine: Option<Arc<Engine>>,
    ctx: egui::Context,
    inst: Instrument,
    file: PathBuf,
    held: Option<Held>,
    job: Option<Job>,
    /// The last loop of the player's own playing. (Kept in memory too: a disk that can't be written costs only the
    /// next visit's.)
    last: Option<Arc<Riff>>,
    /// The one kept on disk, being read.
    opening: Option<Receiver<Riff>>,
    /// A take is being played: the loop waits.
    quiet: bool,
}

impl Looper {
    /// The room opens: nothing plays. The last loop is looked for in the data folder `data`, on a thread.
    pub fn open(ctx: &egui::Context, engine: Option<Arc<Engine>>, inst: Instrument, data: &Path) -> Looper {
        let file = data.join(FILE);
        let (tx, rx) = channel();
        let (path, wake) = (file.clone(), ctx.clone());
        let opening = thread("qrs-riff-open", move || {
            // (missing, broken, or not one of ours: not offered, and the next loop is written over it)
            if let Ok(r) = read_last(&path) {
                let _ = tx.send(r);
                wake.request_repaint();
            }
        });
        Looper {
            engine,
            ctx: ctx.clone(),
            inst,
            file,
            held: None,
            job: None,
            last: None,
            opening: opening.then_some(rx),
            quiet: false,
        }
    }

    /// L: loop the last phrase played, or end the loop. What to say.
    pub fn press(&mut self) -> Option<String> {
        if self.end() {
            return Some("Loop off".into());
        }
        let file = self.file.clone();
        self.get(What::Phrase, move |e| {
            let r = e.last_phrase().ok_or(NO_PHRASE)?;
            Ok((r, Some(file)))
        })
    }

    /// Esc, or the key again: the loop ends (or won't start). False: there was none.
    pub fn end(&mut self) -> bool {
        let was = self.job.take().is_some() | self.held.is_some();
        if self.held.take().is_some()
            && let Some(e) = &self.engine
        {
            e.hold_riff(None);
        }
        was
    }

    /// The room is left: the loop lets go. (So does dropping it.)
    pub fn leave(&mut self) {
        self.end();
        self.opening = None;
    }

    /// Seconds in "Your last riff" (None: there is none, and nothing is offered).
    pub fn last(&self) -> Option<f64> {
        self.last.as_ref().map(|r| r.seconds())
    }

    /// Loop the last riff.
    pub fn play_last(&mut self) -> Option<String> {
        let last = self.last.clone()?;
        self.get(What::Last, move |_| Ok(((*last).clone(), None)))
    }

    /// Loop one of ours (`HOUSE`).
    #[allow(dead_code)] // (none ships yet)
    pub fn play_house(&mut self, i: usize) -> Option<String> {
        let h = HOUSE.get(i)?;
        self.get(What::House(h.name), |_| {
            let pcm = qrs_audio::decode::decode_symphonia(h.wav, "wav").map_err(|e| e.to_string())?;
            let x: Vec<f32> = pcm
                .samples
                .iter()
                .step_by(pcm.channels.max(1) as usize)
                .copied()
                .collect();
            Ok((Riff::of_take(&x, pcm.rate).ok_or(BROKEN)?, None))
        })
    }

    /// Loop the playing in a take's dry guitar `dry` (`part` of it, in seconds; None: all), whatever the rig is now.
    /// `Takes::loop_take` calls it: that knows whether there is one.
    pub fn play_take(
        &mut self,
        dry: &Path,
        title: &str,
        seconds: f64,
        part: Option<Range<f64>>,
    ) -> Option<String> {
        let all = part.is_none();
        let part = part.unwrap_or(0.0..seconds);
        let (from, to) = (part.start.max(0.0), part.end.min(seconds));
        if to - from < SHORTEST as f64 {
            return Some("That's too short to loop: take half a second or more".into());
        }
        let what = What::Take {
            title: title.to_string(),
            cut: to - from > LOOP_MOST,
        };
        let dry = dry.to_path_buf();
        self.get(what, move |_| {
            let (wav, x) = read_part(&dry, from, (to - from).min(LOOP_MOST)).map_err(|e| {
                crate::applog::write(&format!("riff: {}: {e}", dry.display()));
                "The take's dry guitar can't be read"
            })?;
            let none = match all {
                true => "There's no playing in this take's dry guitar",
                false => "There's no playing in that part of the take",
            };
            Ok((Riff::of_take(&x, wav.rate).ok_or(none)?, None))
        })
    }

    /// Get a riff on a thread and hold it (`poll`). The one going round goes on until the new one is there. `f` says too
    /// where it's to be kept.
    fn get(
        &mut self,
        what: What,
        f: impl FnOnce(&Engine) -> Result<(Riff, Option<PathBuf>), String> + Send + 'static,
    ) -> Option<String> {
        self.job = None;
        let e = match self.deaf() {
            Some(why) => return Some(self.inst.say(why)),
            None => self.engine.clone()?,
        };
        let (tx, rx) = channel();
        let wake = self.ctx.clone();
        let started = thread("qrs-riff", move || {
            let got = f(&e).and_then(|(r, keep)| {
                // (at the input's rate here: the engine would do it while the page waits)
                let at = r.at_rate(e.capture().rate()).ok_or(BROKEN)?;
                Ok((at, keep.map(|path| (r, path))))
            });
            let (send, keep) = match got {
                Ok((at, keep)) => (Ok(at), keep),
                Err(why) => (Err(why), None),
            };
            let wanted = tx.send(send).is_ok();
            wake.request_repaint();
            if let Some((r, path)) = keep.filter(|_| wanted) {
                keep_last(&r, &path);
            }
        });
        if !started {
            return Some(BROKEN.into());
        }
        self.job = Some(Job { what, rx });
        None
    }

    /// Why a loop can't be heard now.
    fn deaf(&self) -> Option<&'static str> {
        let Some(e) = &self.engine else {
            return Some(NO_ENGINE);
        };
        if e.status().input.is_none() {
            Some(NO_INPUT)
        } else if !e.monitor_heard() {
            Some(HEAR_OFF)
        } else {
            None
        }
    }

    /// Every frame. `inst`: the instrument now; `take_plays`: a take is being played, so the loop waits. What to say, when
    /// a loop has begun or couldn't.
    pub fn poll(&mut self, inst: Instrument, take_plays: bool) -> Option<String> {
        self.inst = inst;
        if let Some(rx) = &self.opening {
            match rx.try_recv() {
                Ok(r) => {
                    // (one played since is newer)
                    self.last.get_or_insert(Arc::new(r));
                    self.opening = None;
                }
                Err(TryRecvError::Disconnected) => self.opening = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        if take_plays != self.quiet {
            self.quiet = take_plays;
            if self.held.is_some()
                && let Some(e) = &self.engine
            {
                e.riff_aside(take_plays);
            }
        }
        let got = match self.job.as_ref()?.rx.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(BROKEN.to_string()),
            Ok(got) => got,
        };
        let what = self.job.take()?.what;
        match got {
            Ok(r) => Some(self.hold(what, r)),
            Err(why) => Some(self.inst.say(&why)),
        }
    }

    fn hold(&mut self, what: What, r: Riff) -> String {
        let n = r.samples.len().max(1) as f32;
        self.held = Some(Held {
            seconds: r.seconds(),
            starts: r.starts.iter().map(|&s| s as f32 / n).collect(),
            what: what.clone(),
        });
        if what == What::Phrase {
            self.last = Some(Arc::new(r.clone()));
        }
        if let Some(e) = &self.engine {
            e.riff_gives_way(GIVES_WAY);
            e.hold_riff(Some(r));
            if self.quiet {
                e.riff_aside(true);
            }
        }
        let head = match &what {
            What::Take { title, cut: true } => {
                return format!(
                    "Looping {} minutes of \u{201c}{title}\u{201d}, the longest a loop can be: pick a shorter part of it to \
                     loop that instead",
                    LOOP_MOST / 60.0
                );
            }
            What::Take { title, .. } => format!("Looping \u{201c}{title}\u{201d}"),
            What::House(name) => format!("Looping \u{201c}{name}\u{201d}"),
            What::Last => "Looping your last riff".into(),
            What::Phrase => format!("Looping {}", self.length()),
        };
        format!("{head}  \u{b7}  play and it waits for you, L or Esc ends it")
    }

    /// "your last 8 seconds".
    fn length(&self) -> String {
        let secs = self.held.as_ref().map_or(0.0, |h| h.seconds);
        match secs.round() as u64 {
            0 | 1 => "your last second".into(),
            n => format!("your last {n} seconds"),
        }
    }

    pub fn state(&self) -> State {
        if self.held.is_none() {
            return match self.job {
                Some(_) => State::Getting,
                None => State::Off,
            };
        }
        if self.deaf().is_some() {
            return State::Silent;
        }
        match self.at() {
            Some(a) if a.aside => State::Aside,
            _ => State::On,
        }
    }

    fn at(&self) -> Option<qrs_audio::rt::RiffAt> {
        self.engine.as_ref()?.riff_at().filter(|a| a.len > 0)
    }

    pub fn view(&self) -> View {
        let state = self.state();
        let words = match (state, self.held.as_ref().map(|h| &h.what)) {
            (State::Off, _) | (_, None) if self.job.is_none() => String::new(),
            (State::Getting, _) | (_, None) => match self.job.as_ref().map(|j| &j.what) {
                Some(What::Take { .. }) => "Getting the take ready\u{2026}".into(),
                Some(What::Phrase) => "Finding your last phrase\u{2026}".into(),
                _ => "Getting the riff ready\u{2026}".into(),
            },
            (State::Silent, _) => match self.deaf() {
                Some(HEAR_OFF) => self
                    .inst
                    .say("The loop is silent: Hear guitar is off, M turns it on"),
                _ => self.inst.say("The loop is silent: there's no guitar input"),
            },
            (State::Aside, _) if self.quiet => "The loop waits while the take plays".into(),
            (State::Aside, _) => "Your turn: the loop comes back when you stop".into(),
            (_, Some(what)) => {
                let what = match what {
                    What::Phrase => {
                        let l = self.length();
                        l.replacen("your", "Your", 1)
                    }
                    What::Last => LAST.into(),
                    What::Take { title, .. } => format!("\u{201c}{title}\u{201d}"),
                    What::House(name) => format!("\u{201c}{name}\u{201d}"),
                };
                format!("{what}, round and round")
            }
        };
        View {
            state,
            round: self.at().map_or(0.0, |a| a.at as f32 / a.len as f32),
            seconds: self.held.as_ref().map_or(0.0, |h| h.seconds),
            words,
        }
    }

    /// Seconds until the next note of the loop begins (None: it isn't sounding). For what should change on a note
    /// (`compare::Compare::tick`).
    pub fn next_note_in(&self) -> Option<f32> {
        let h = self.held.as_ref().filter(|_| self.state() == State::On)?;
        let at = self.at()?;
        Some(until_next(&h.starts, at.at as f32 / at.len as f32) * h.seconds as f32)
    }
}

impl Drop for Looper {
    fn drop(&mut self) {
        self.leave();
    }
}

/// How far (of the whole way round) it is from `at` to the next of `starts`; from the last one to the first again.
fn until_next(starts: &[f32], at: f32) -> f32 {
    let next = starts.iter().find(|&&s| s > at);
    next.copied()
        .unwrap_or(1.0 + starts.first().copied().unwrap_or(0.0))
        - at
}

fn thread(name: &str, f: impl FnOnce() + Send + 'static) -> bool {
    std::thread::Builder::new().name(name.into()).spawn(f).is_ok()
}

/// (No longer than a phrase can be, at any rate an input has: anything bigger isn't what `keep_last` wrote.)
fn read_last(path: &Path) -> io::Result<Riff> {
    if std::fs::metadata(path)?.len() > (LONGEST as u64 + 1) * 192_000 * 3 {
        return Err(io::Error::other("too long"));
    }
    Riff::load(path)
}

/// Keep `r` for the next visit. Two at once (L, Esc, L) take turns: the later one is written last.
fn keep_last(r: &Riff, path: &Path) {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    if let Err(e) = r.save(path) {
        crate::applog::write(&format!("riff: couldn't keep {}: {e}", path.display()));
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use qrs_audio::backend::{Backend, BufferSize, DeviceId};
    use std::time::{Duration, Instant};

    /// An engine on the null devices: a note a second in (`null:sine`), silence (`null`), or no input.
    pub fn engine(input: Option<&str>) -> Arc<Engine> {
        let e = Arc::new(Engine::new());
        let device = |id: &str| DeviceId {
            backend: Backend::Null,
            id: id.into(),
        };
        e.open(qrs_audio::Route {
            input: input.map(|id| qrs_audio::InputRoute {
                device: device(id),
                channel: 0,
            }),
            output: Some(device("null")),
            exclusive: false,
            buffer: BufferSize::Frames(256),
            base_channel: 0,
        });
        assert!(e.settle(Duration::from_secs(10)));
        e.set_monitor(true);
        e
    }

    pub fn folder(what: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("qrs-room-{what}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    pub fn looper(e: &Arc<Engine>, data: &Path) -> Looper {
        Looper::open(
            &egui::Context::default(),
            Some(e.clone()),
            Instrument::Guitar,
            data,
        )
    }

    pub fn until(what: &str, mut f: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !f() {
            assert!(Instant::now() < end, "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// What the job in hand says when it's done.
    pub fn said(l: &mut Looper) -> String {
        let mut words = None;
        until("a loop, or why not", || {
            words = l.poll(Instrument::Guitar, false);
            words.is_some()
        });
        words.unwrap()
    }

    fn riff() -> Riff {
        Riff::of_take(&qrs_audio::riff::test_phrase(48000), 48000).unwrap()
    }

    /// The last loop is on the disk, whole.
    fn kept(data: &Path) {
        until("kept", || read_last(&data.join(FILE)).is_ok());
    }

    #[test]
    fn l_loops_the_last_phrase_and_l_or_esc_ends_it() {
        let e = engine(Some("null:sine"));
        let data = folder("loop");
        let mut l = looper(&e, &data);
        assert_eq!((l.view(), e.riff_at()), (View::default(), None), "not by itself");
        until("some playing", || e.capture().written() > 3 * 48000);
        for esc in [false, true] {
            assert_eq!(l.press(), None);
            assert_eq!(l.view().state, State::Getting);
            assert_eq!(l.view().words, "Finding your last phrase\u{2026}");
            let words = said(&mut l);
            assert!(words.starts_with("Looping your last"), "{words}");
            until("held", || e.riff_at().is_some());
            assert!(l.view().seconds > 0.5);
            match esc {
                true => assert!(l.end()),
                false => assert_eq!(l.press().as_deref(), Some("Loop off")),
            }
            assert_eq!(l.view().state, State::Off);
            until("let go", || e.riff_at().is_none());
        }
        assert!(!l.end(), "Esc is the room's again");
        // ended before it was found: it doesn't start after all
        l.press();
        assert!(l.end());
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(l.poll(Instrument::Guitar, false), None);
        assert_eq!(e.riff_at(), None);
        kept(&data);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn why_there_is_no_loop_is_said_and_hear_guitar_is_never_switched_on() {
        let data = folder("why");
        let ctx = egui::Context::default();
        let mut l = Looper::open(&ctx, None, Instrument::Guitar, &data);
        assert_eq!(l.press().as_deref(), Some(NO_ENGINE));
        // no guitar in
        let e = engine(None);
        assert_eq!(looper(&e, &data).press().as_deref(), Some(NO_INPUT));
        // Hear guitar off: the player's own business
        let e = engine(Some("null"));
        e.set_monitor(false);
        let mut l = looper(&e, &data);
        assert_eq!(l.press().as_deref(), Some(HEAR_OFF));
        assert!(!e.monitor() && l.view().state == State::Off);
        l.poll(Instrument::Bass, false);
        assert_eq!(
            l.press().as_deref(),
            Some("Hear bass is off, so a loop can't be heard: M turns it on")
        );
        // on, and nothing was played
        e.set_monitor(true);
        assert_eq!(l.press(), None);
        assert_eq!(said(&mut l), NO_PHRASE);
        assert_eq!(l.view().state, State::Off);
        assert!(!data.join(FILE).exists());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_loop_that_can_not_be_heard_says_why_and_goes_on_after() {
        let e = engine(Some("null"));
        let data = folder("silent");
        let mut l = looper(&e, &data);
        l.last = Some(Arc::new(riff()));
        assert_eq!(l.play_last(), None);
        said(&mut l);
        assert_eq!(l.view().state, State::On);
        assert_eq!(l.view().words, "Your last riff, round and round");
        e.set_monitor(false);
        until("silent", || l.view().state == State::Silent);
        assert!(l.view().words.contains("M turns it on"));
        assert_eq!(l.next_note_in(), None);
        e.set_monitor(true);
        until("on", || l.view().state == State::On);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_loop_steps_aside_for_the_player_and_for_a_take() {
        // a note every second: it never gets a word in
        let e = engine(Some("null:sine"));
        let data = folder("aside");
        let mut l = looper(&e, &data);
        l.last = Some(Arc::new(riff()));
        l.play_last();
        said(&mut l);
        until("aside", || l.view().state == State::Aside);
        assert_eq!(l.view().words, "Your turn: the loop comes back when you stop");
        // nobody plays, but a take does
        let e = engine(Some("null"));
        let mut l = looper(&e, &data);
        l.last = Some(Arc::new(riff()));
        l.play_last();
        said(&mut l);
        let far = l.view().round;
        until("going round", || l.view().round > far + 0.02);
        let next = l.next_note_in().unwrap();
        assert!(next > 0.0 && next < 3.6, "{next}");
        l.poll(Instrument::Guitar, true);
        until("aside", || l.view().state == State::Aside);
        assert_eq!(l.view().words, "The loop waits while the take plays");
        l.poll(Instrument::Guitar, false);
        until("back", || l.view().state == State::On);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_last_riff_is_offered_next_visit_and_leaving_lets_go() {
        let e = engine(Some("null:sine"));
        let data = folder("next");
        let mut l = looper(&e, &data);
        until("some playing", || e.capture().written() > 3 * 48000);
        l.press();
        said(&mut l);
        let secs = l.last().expect("offered in this visit too");
        l.leave();
        until("let go", || e.riff_at().is_none());
        kept(&data);
        let mut l = looper(&e, &data);
        assert_eq!(l.view().state, State::Off);
        until("offered", || {
            l.poll(Instrument::Guitar, false);
            l.last().is_some()
        });
        assert!((l.last().unwrap() - secs).abs() < 1e-3);
        assert_eq!(e.riff_at(), None, "offered, not started");
        l.play_last();
        assert!(said(&mut l).starts_with("Looping your last riff"));
        drop(l);
        until("let go", || e.riff_at().is_none());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_broken_last_riff_is_not_offered_and_is_written_over() {
        let e = engine(Some("null:sine"));
        let data = folder("broken");
        std::fs::write(data.join(FILE), b"RIFF and then nothing of the kind").unwrap();
        let mut l = looper(&e, &data);
        until("looked at", || {
            l.poll(Instrument::Guitar, false);
            l.opening.is_none()
        });
        assert_eq!((l.last(), l.play_last()), (None, None));
        until("some playing", || e.capture().written() > 3 * 48000);
        l.press();
        said(&mut l);
        kept(&data);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_next_note_of_a_loop_is_found_past_its_end() {
        assert_eq!(until_next(&[0.0, 0.25, 0.5], 0.25), 0.25);
        assert_eq!(until_next(&[0.0, 0.25, 0.5], 0.75), 0.25);
        assert_eq!(until_next(&[], 0.75), 0.25);
    }

    /// A WAV put in `assets/riffs/` is offered, or this fails. None there: none here.
    #[test]
    fn every_house_riff_there_is_is_offered() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/riffs");
        let there = std::fs::read_dir(dir).map_or(0, |d| {
            d.flatten()
                .filter(|e| crate::recording::is_wav(&e.path()))
                .count()
        });
        assert_eq!(HOUSE.len(), there);
        for h in HOUSE {
            assert!(!h.name.is_empty());
            let pcm = qrs_audio::decode::decode_symphonia(h.wav, "wav").unwrap();
            assert!(pcm.duration() <= LONGEST as f64);
        }
    }
}
