//! Drive match and the noise heard while playing (P56.5, D725-D728). New code (no Python source).
//!
//! Song tones are levelled for a guitar whose loud playing peaks at `calibrate::TARGET_DB` after the input boost. An
//! interface turned up far past that plays every clean amp into breakup. Drive match listens to how loud the playing
//! is, Calibrate's statistic (the 90th percentile of the peaks of 100 ms windows with playing in them), and moves a gain
//! in front of the pedalboard toward it (`Engine::set_board_trim_db`). Plucks, scoring, the recordings and the gates'
//! thresholds hear the input as it came.
//!
//! It must never be felt as the amp changing under the player's hands:
//! - it moves only in a rest (45 dB under the loud playing, or down in the noise), at most 1 dB for each 5 s played: 1 dB
//!   in a short rest, up to 3 in one of 2 s and 6 in a break of 10 s; then not again until something was played;
//! - it starts only at 3 dB or more from the target, on 8 s of playing, over the last minute of playing;
//! - down is what it is for. Up needs three minutes of playing with no loud passage in them, and never happens once loud
//!   playing was heard in this sitting: after that, quieter is meant (the guitar's volume knob, a soft passage). Over 0
//!   it goes only on an input never calibrated, or whose calibration can't be right;
//! - an input boost turned up by hand past what Calibrate set is meant too, and is left standing.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use qrs_audio::board;
use qrs_audio::tone::ToneSpec;
use qrs_library::Config;

use crate::calibrate::{self, InputCal, Kind, TARGET_DB, db};
use crate::state::{AppState, AudioMode};

/// The gain's range (dB).
pub const DOWN_DB: f32 = -18.0;
pub const UP_DB: f32 = 6.0;
/// It leaves alone what is this near the target (dB).
const NEAR_DB: f32 = 3.0;
/// Counts of 100 ms windows: the playing it looks at (a minute), the least it decides on, what going up takes.
const MINUTE: usize = 600;
const LEAST: usize = 80;
const LONG: usize = 1800;
/// Windows of playing for each dB it may move, and the most it saves up for one rest (dB).
const PER_DB: usize = 50;
const MOST_DB: usize = 6;
/// How long a rest is, and what it allows altogether (dB): between notes, after a phrase, between songs.
const RESTS: [(usize, usize); 3] = [(4, 1), (20, 3), (100, MOST_DB)];
/// This far under the loud playing nothing sounds that a small change could be heard on (dB).
const UNDER_DB: f32 = 45.0;
/// A steady 1.5 s is no note: hiss or hum, or a buzzing cable.
const STEADY: usize = 15;
/// After this long with nothing played (10 minutes) it is a new sitting.
const SITTING: usize = 6000;

/// 100 ms of the input as it came (before the boost), in dBFS.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub peak: f32,
    pub rms: f32,
}

impl Window {
    pub fn of(x: &[f32]) -> Window {
        let peak = x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let rms = (x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32).sqrt();
        Window {
            peak: db(peak),
            rms: db(rms),
        }
    }
}

fn percentile(v: impl Iterator<Item = f32>, q: usize) -> Option<f32> {
    let mut v: Vec<f32> = v.collect();
    v.sort_by(f32::total_cmp);
    v.get((v.len() * q / 100).min(v.len().checked_sub(1)?)).copied()
}

/// The estimator: fed the input 100 ms at a time, it says when the gain moves and where to.
#[derive(Clone, Debug)]
pub struct Match {
    /// The gain now (dB), and at the start of this sitting.
    pub db: f32,
    start: f32,
    /// The input boost in use, and the one that is meant to bring loud playing to the target.
    trim: f32,
    base: f32,
    /// It may go over 0 (`may_boost`).
    boost: bool,
    /// The saved noise floor, as it came (None: none, or not believed).
    saved_floor: Option<f32>,
    /// The newest windows, each with whether it was part of a steady stretch.
    recent: VecDeque<(Window, bool)>,
    /// The peaks of the windows with playing in them, oldest first.
    loud: VecDeque<f32>,
    /// Loud playing was heard in this sitting.
    heard_loud: bool,
    /// On its way down (from `NEAR_DB` off until it is there).
    going: bool,
    /// Windows played and not yet spent on a move.
    saved_up: usize,
    quiet: usize,
    idle: usize,
    /// Moved in this rest (dB).
    rested: usize,
    /// Levels of steady stretches with nothing played.
    floors: VecDeque<f32>,
    since_floor: usize,
    /// Windows with playing in them, ever, and the levels (RMS) of the newest (as `loud`, a minute of them).
    played: u64,
    levels: VecDeque<f32>,
}

impl Match {
    pub fn new(cal: &InputCal) -> Match {
        let start = cal.drive_db.unwrap_or(0.0).clamp(DOWN_DB, UP_DB);
        Match {
            db: start,
            start,
            trim: cal.trim_db,
            base: base(cal),
            boost: may_boost(cal),
            saved_floor: cal.floor_db.filter(|f| board::floor_plausible(f + cal.trim_db)),
            recent: VecDeque::new(),
            loud: VecDeque::new(),
            heard_loud: false,
            going: false,
            saved_up: 0,
            quiet: 0,
            idle: 0,
            rested: 0,
            floors: VecDeque::new(),
            since_floor: 0,
            played: 0,
            levels: VecDeque::new(),
        }
    }

    /// Whether it was made for this calibration (else: start again with it).
    fn fits(&self, cal: &InputCal) -> bool {
        self.base == base(cal)
            && self.boost == may_boost(cal)
            && self.db == cal.drive_db.unwrap_or(0.0).clamp(DOWN_DB, UP_DB)
    }

    fn floor(&self) -> Option<f32> {
        (self.floors.len() >= 3)
            .then(|| percentile(self.floors.iter().copied(), 70))
            .flatten()
            .or(self.saved_floor)
    }

    /// The noise floor heard between notes (dBFS, as it came), once it was heard often enough.
    pub fn heard_floor(&self) -> Option<f32> {
        (self.floors.len() >= 5)
            .then(|| percentile(self.floors.iter().copied(), 70))
            .flatten()
    }

    /// How loud the playing is (Calibrate's statistic, over the last minute of playing; dBFS as it came).
    pub fn loudness(&self) -> Option<f32> {
        let n = self.loud.len();
        (n >= LEAST)
            .then(|| percentile(self.loud.iter().skip(n.saturating_sub(MINUTE)).copied(), 90))
            .flatten()
    }

    /// How strong the playing is: the level (RMS, dBFS as it came) of its louder 100 ms over the last minute of playing
    /// (the 90th percentile). By level and not by peak: a tone's loudness follows it, whatever the pickup's peaks.
    pub fn strength(&self) -> Option<f32> {
        (self.levels.len() >= LEAST)
            .then(|| percentile(self.levels.iter().copied(), 90))
            .flatten()
    }

    /// The next 100 ms. Returns the gain (dB) when it moves.
    pub fn feed(&mut self, w: Window) -> Option<f32> {
        // steady: noise, however loud. What was playing joins the playing once it can't be part of a steady stretch
        self.recent.push_back((w, false));
        self.since_floor += 1;
        if self.recent.len() > STEADY {
            let (old, steady) = self.recent.pop_front().unwrap_or((w, true));
            let gate = self.floor().map_or(-60.0, |f| (f + 15.6).max(-60.0));
            if !steady && old.peak > gate {
                self.loud.push_back(old.peak);
                self.played += 1;
                self.levels.push_back(old.rms);
                if self.levels.len() > MINUTE {
                    self.levels.pop_front();
                }
                if self.loud.len() > LONG {
                    self.loud.pop_front();
                }
            }
        }
        if let Some((level, spread)) = self.steady() {
            if spread < 1.0 {
                self.recent.iter_mut().for_each(|r| r.1 = true);
            }
            // (a floor is far under the playing; a held note that hardly decays isn't one)
            let low = match self.loudness() {
                Some(l) => level < l - 25.0,
                None => board::floor_plausible(level + self.trim),
            };
            if low && level > -95.0 && self.since_floor >= STEADY {
                self.since_floor = 0;
                self.floors.push_back(level);
                if self.floors.len() > 9 {
                    self.floors.pop_front();
                }
            }
        }
        // a rest: at or just over the noise (nothing known of it: under -56 dBFS), or far under the loud playing (on
        // real takes a hot input's noise stands at -55 to -60 as it came, over any fixed line)
        let line = self
            .floor()
            .map_or(-56.0, |f| (f + self.trim + 6.0).clamp(-66.0, -30.0))
            .max(self.loudness().map_or(-66.0, |l| l + self.trim - UNDER_DB));
        if w.rms + self.trim > line {
            self.quiet = 0;
            self.idle = 0;
            self.rested = 0;
            self.saved_up = (self.saved_up + 1).min(PER_DB * MOST_DB);
            return None;
        }
        self.quiet += 1;
        self.idle += 1;
        if self.idle == SITTING {
            self.start = self.db;
            self.heard_loud = false;
            self.going = false;
            self.loud.clear();
        }
        let &(_, all) = RESTS.iter().find(|r| r.0 == self.quiet)?;
        let most = (all - self.rested).min(self.saved_up / PER_DB);
        let to = self.wanted()?;
        let step = (to - self.db).clamp(-(most as f32), most as f32);
        if most == 0 || step.abs() < 0.05 {
            return None;
        }
        let spent = step.abs().ceil() as usize;
        self.rested += spent;
        self.saved_up = self.saved_up.saturating_sub(PER_DB * spent);
        self.db = ((self.db + step) * 10.0).round() / 10.0;
        Some(self.db)
    }

    /// The newest 1.5 s as noise: (its level, how far it spreads), when it neither swells nor decays.
    fn steady(&self) -> Option<(f32, f32)> {
        if self.recent.len() < STEADY {
            return None;
        }
        let v: Vec<f32> = self.recent.iter().map(|r| r.0.rms).collect();
        let lo = v.iter().copied().fold(f32::MAX, f32::min);
        let hi = v.iter().copied().fold(f32::MIN, f32::max);
        let mean = |s: &[f32]| s.iter().sum::<f32>() / s.len() as f32;
        let third = STEADY / 3;
        let drift = (mean(&v[..third]) - mean(&v[v.len() - third..])).abs();
        (hi - lo < 2.0 && drift < 0.5).then(|| (mean(&v), hi - lo))
    }

    /// Where the gain should go, when it should move.
    fn wanted(&mut self) -> Option<f32> {
        let down = TARGET_DB - self.base.min(self.trim) - self.loudness()?;
        if down < self.db + NEAR_DB {
            self.heard_loud = true;
        }
        self.going = down < self.db - if self.going { 0.25 } else { NEAR_DB };
        if self.going {
            return Some(down.max(DOWN_DB));
        }
        if self.heard_loud || self.loud.len() < LONG {
            return None;
        }
        let up = TARGET_DB - self.base.max(self.trim) - percentile(self.loud.iter().copied(), 97)?;
        let most = if self.boost { UP_DB } else { 0.0 }.min(self.start + UP_DB);
        (up > self.db + NEAR_DB && most > self.db).then_some(up.min(most))
    }
}

/// The hand learnt from a song (P61 round 3): where the saved one (`was`) goes when the player's playing came in at
/// `playing` dBFS at the board (`Match::strength`) and the part's own notes, on the strings tones are levelled on picked
/// `at` dB, come to `part` by the same measure. Whole dB; it stays within `HAND_NEAR_DB` of what was heard (the same song sounds the same next time), and
/// moves 3 dB a song at most.
pub fn hand_after(was: Option<f32>, playing: f32, part: f32, at: f32) -> Option<f32> {
    use qrs_audio::board::level::{HAND_DB, HAND_DEFAULT_DB};
    let heard = (playing - (part - at)).clamp(HAND_DB.0, HAND_DB.1);
    let old = was.unwrap_or(HAND_DEFAULT_DB);
    if !heard.is_finite() || (heard - old).abs() < HAND_NEAR_DB {
        return was;
    }
    Some((old + (heard - old).clamp(-3.0, 3.0)).round())
}

/// The hand stays while the playing is this near it (dB).
const HAND_NEAR_DB: f32 = 2.0;
/// A song teaches the hand on this many 100 ms of playing (45 s).
const HAND_LEAST: u64 = 450;

/// How strong the playing is at the board (dBFS: `Match::strength`, after the input boost and drive match), and how
/// many 100 ms of playing were heard so far. None: not a dry guitar, or too little played.
pub fn playing() -> Option<(f32, u64)> {
    GUARD.with_borrow(|g| {
        let m = g.matching.as_ref()?;
        Some((m.strength()? + m.trim + m.db, m.played))
    })
}

/// 100 ms of playing heard so far (for `learn_hand`'s `since`).
pub fn played() -> u64 {
    GUARD.with_borrow(|g| g.matching.as_ref().map_or(0, |m| m.played))
}

/// A song is left: the hand learnt from what was played in it since `since`, kept with the input and in force for the next
/// song (never while one is open: its tones were levelled for the old one). `part`: `SongRig::picked_db`.
pub fn learn_hand(st: &mut AppState, part: Option<f32>, since: u64) {
    let (Some(part), Some((playing, n))) = (part, playing()) else {
        return;
    };
    let Some((id, mut cal, kind)) = input(st) else {
        return;
    };
    if n < since + HAND_LEAST || kind != Kind::Dry || cal.instrument.is_bass() {
        return;
    }
    let to = hand_after(cal.hand_db, playing, part, board::level::hand_db());
    if to != cal.hand_db {
        cal.hand_db = to;
        calibrate::save(&mut st.config, &id, &cal);
        st.save_config();
        board::level::set_hand_db(to);
    }
}

/// The input boost that brings this input's loud playing to the target: Calibrate's, else the one it first ran with.
fn base(cal: &InputCal) -> f32 {
    cal.rec_trim_db.or(cal.drive_trim_db).unwrap_or(cal.trim_db)
}

/// Going over 0 is for an input never calibrated, or whose calibration can't be right: else how loud the guitar gets is
/// known, and less is meant.
fn may_boost(cal: &InputCal) -> bool {
    cal.peak_db.is_none() || doubt(cal, Kind::Dry, false).is_some()
}

/// config.json `board_drive_match` (on unless switched off).
pub fn enabled(cfg: &Config) -> bool {
    cfg.get("board_drive_match")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true)
}

/// The gain in front of the board for an input of this kind (`kind`: Automatic resolved).
pub fn gain_for(cfg: &Config, cal: &InputCal, kind: Kind) -> f32 {
    if enabled(cfg) && kind == Kind::Dry {
        cal.drive_db.unwrap_or(0.0).clamp(DOWN_DB, UP_DB)
    } else {
        0.0
    }
}

/// The input listening now: its id, calibration and kind (Automatic resolved).
pub fn input(st: &AppState) -> Option<(String, InputCal, Kind)> {
    let (id, name) = calibrate::current_input(st)?;
    let cal = calibrate::load(&st.config, &id);
    let kind = match cal.kind {
        Kind::Auto => calibrate::auto_kind(st, &name),
        k => k,
    };
    Some((id, cal, kind))
}

/// The saved noise reading after the boost, when it is too loud to be one (`board::FLOOR_PLAUSIBLE_DB`).
pub fn wrong_floor(cal: &InputCal) -> Option<f32> {
    cal.floor_db
        .map(|f| f + cal.trim_db)
        .filter(|f| !board::floor_plausible(*f))
}

/// What is wrong with an input's level that no gain inside quickRS can put right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// The interface clips: the damage is done before the signal gets here.
    Clipping,
    /// The saved boost doesn't fit the level measured with it, and nobody set it by hand (an old calibration).
    Stale,
}

impl Level {
    /// One line of it, for a tooltip.
    pub fn short(self) -> &'static str {
        match self {
            Level::Clipping => "Too loud for your interface: turn its gain knob down",
            Level::Stale => "The saved input boost doesn't fit the level measured",
        }
    }

    /// What to do, in plain words.
    pub fn words(self) -> &'static str {
        match self {
            Level::Clipping => {
                "Your playing is too loud for your interface, so it crackles before quickRS gets it. Turn the gain knob \
                 on the interface down a little, then Calibrate again."
            }
            Level::Stale => {
                "The saved input boost doesn't fit the level that was measured, so your tones may come out too loud and \
                 rough. Calibrate again."
            }
        }
    }
}

/// `Level` for a dry input: `clipped` is that it clipped while being played. Read only: the saved calibration stays.
pub fn doubt(cal: &InputCal, kind: Kind, clipped: bool) -> Option<Level> {
    if kind != Kind::Dry {
        return None;
    }
    // (Calibrate calls a peak over -1 dBFS clipping)
    if clipped || cal.peak_db.is_some_and(|p| p > -1.0) {
        return Some(Level::Clipping);
    }
    // (a boost beside a recommendation was moved by hand, and is meant)
    (cal.rec_trim_db.is_none()
        && cal
            .peak_db
            .is_some_and(|p| p + cal.trim_db > TARGET_DB + NEAR_DB + 1.0))
    .then_some(Level::Stale)
}

/// `doubt` about the input listening now.
pub fn level_doubt(st: &AppState) -> Option<Level> {
    let (id, cal, kind) = input(st)?;
    let clipped = GUARD.with_borrow(|g| g.id == id && g.clipped >= CLIPPED);
    doubt(&cal, kind, clipped)
}

/// What drive match is doing to this input, for the IN meters' tooltips (None: nothing).
pub fn tip(st: &AppState) -> Option<String> {
    let (_, cal, kind) = input(st)?;
    words(gain_for(&st.config, &cal, kind))
}

fn words(db: f32) -> Option<String> {
    (db.abs() >= 0.5).then(|| {
        format!(
            "Your playing is {}: {} {:.0} dB into the rig",
            if db < 0.0 { "loud" } else { "quiet" },
            if db < 0.0 { "turned down" } else { "turned up" },
            db.abs()
        )
    })
}

// -- once a frame ------------------------------------------------------------------------------------------------

#[derive(Default)]
struct Guard {
    id: String,
    pos: u64,
    buf: Vec<f32>,
    matching: Option<Match>,
    /// The engine's clip count seen, and how many looks found it higher.
    clips_seen: Option<u32>,
    clipped: usize,
    /// Learn noise from Settings: the levels so far.
    learn: Option<(Instant, Vec<f32>)>,
}

/// This many 100 ms with a clip in them is an interface turned up too far, not one hard hit (Calibrate's count).
const CLIPPED: usize = 3;
/// Learn noise listens this many windows, the first skipped (the click of the button).
const LEARN: usize = 25;
const LEARN_SKIP: usize = 3;

thread_local! {
    static GUARD: RefCell<Guard> = RefCell::default();
}

/// Check level is done: what clipped before it doesn't count any more.
pub fn level_checked() {
    GUARD.with_borrow_mut(|g| g.clipped = 0);
}

/// Learn the input's noise, hands off the strings (Settings' button; the amp room has its own).
pub fn learn_start() {
    GUARD.with_borrow_mut(|g| g.learn = Some((Instant::now(), Vec::new())));
}

/// How far Learn noise is (0..1), while it listens.
pub fn learning() -> Option<f32> {
    GUARD.with_borrow(|g| {
        g.learn
            .as_ref()
            .map(|(_, v)| (v.len() as f32 / LEARN as f32).min(1.0))
    })
}

/// Once a frame: the input's new windows go to the estimator, and what it says to the engine and config.json.
pub fn frame(st: &mut AppState) {
    if matches!(st.audio_mode, AudioMode::Off | AudioMode::Shots) {
        return;
    }
    let Some(e) = st.audio.as_ref().map(|a| a.engine.clone()) else {
        return;
    };
    GUARD.with_borrow_mut(|g| {
        if let Some((at, _)) = &g.learn {
            st.ctx.request_repaint();
            if at.elapsed() > Duration::from_secs(6) {
                // (an input that sends nothing)
                g.learn = None;
                st.say("Nothing heard to learn: is the guitar plugged in?");
            }
        }
        let ring = e.capture();
        let (n, now) = ((ring.rate() / 10).max(1) as usize, ring.written());
        // (no frames for a while, or another recording: from now on)
        if now < g.pos || now - g.pos > ring.window() {
            g.pos = now;
            if let Some(m) = &mut g.matching {
                m.recent.clear();
            }
        }
        if now - g.pos < n as u64 {
            return;
        }
        let Some((id, mut cal, kind)) = input(st) else {
            g.pos = now;
            g.learn = None;
            return;
        };
        let on = enabled(&st.config) && kind == Kind::Dry;
        if g.id != id || !on {
            g.matching = None;
            if g.id != id {
                (g.clipped, g.clips_seen) = (0, None);
            }
            g.id.clone_from(&id);
        }
        let clips = e.meters().clips;
        if kind == Kind::Dry && g.clips_seen.is_some_and(|c| clips > c) {
            g.clipped += 1;
        }
        g.clips_seen = Some(clips);
        // (only a board has the gain: on another tone nothing is learnt)
        let listening = on && matches!(e.tone(), ToneSpec::Board { .. });
        if on {
            if cal.rec_trim_db.is_none() && cal.drive_trim_db.is_none() {
                // (kept, so a boost turned up by hand later is known for one)
                cal.drive_trim_db = Some(cal.trim_db);
                calibrate::save(&mut st.config, &id, &cal);
            }
            if !g.matching.as_ref().is_some_and(|m| m.fits(&cal)) {
                g.matching = Some(Match::new(&cal));
            }
        }
        g.buf.resize(n, 0.0);
        let mut moved = None;
        while now - g.pos >= n as u64 {
            let ok = ring.read(g.pos, &mut g.buf);
            g.pos += n as u64;
            if !ok {
                continue;
            }
            let w = Window::of(&g.buf);
            if let Some((_, v)) = &mut g.learn {
                v.push(w.rms);
            }
            if listening && let Some(m) = &mut g.matching {
                m.trim = cal.trim_db;
                moved = m.feed(w).or(moved);
            }
        }
        if let Some(v) = moved {
            cal.drive_db = Some(v);
            calibrate::save(&mut st.config, &id, &cal);
            st.save_config();
        }
        // no noise floor to believe: the one heard between notes
        if (cal.floor_db.is_none() || wrong_floor(&cal).is_some())
            && let Some(f) = g.matching.as_ref().and_then(Match::heard_floor)
            && board::floor_plausible(f + cal.trim_db)
            && cal.heard_floor_db.is_none_or(|h| (h - f).abs() >= 2.0)
        {
            cal.heard_floor_db = Some(f);
            calibrate::save(&mut st.config, &id, &cal);
            st.save_config();
            calibrate::apply(st);
        }
        let gain = gain_for(&st.config, &cal, kind);
        if e.board_trim_db() != gain {
            e.set_board_trim_db(gain);
        }
        if let Some((_, v)) = g.learn.take_if(|(_, v)| v.len() >= LEARN)
            && calibrate::learn_noise(st, &v[LEARN_SKIP..]).is_none()
        {
            st.say("Nothing heard to learn: is the guitar plugged in?");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Round 3: the hand follows how hard a song was really picked, stays put when that's near (the same song sounds the same
    /// next time), moves 3 dB a song at most and never out of its range.
    #[test]
    fn the_hand_follows_the_playing_slowly() {
        use qrs_audio::board::level::{HAND_DB, HAND_DEFAULT_DB};
        // the part's notes come to -14 dBFS on the strings picked as the default hand does
        let (part, at) = (-14.0, HAND_DEFAULT_DB);
        // played as hard as that: nothing learnt
        assert_eq!(hand_after(None, -14.5, part, at), None);
        assert_eq!(hand_after(Some(-1.0), -14.0, part, at), Some(-1.0));
        // 6 dB softer: 3 dB a song, and there after two
        let one = hand_after(None, -20.0, part, at);
        assert_eq!(one, Some(HAND_DEFAULT_DB - 3.0));
        // (the next song's tones are levelled for the new hand: its part comes 3 dB lower)
        let two = hand_after(one, -20.0, part - 3.0, at - 3.0);
        assert_eq!(two, Some(HAND_DEFAULT_DB - 6.0));
        assert_eq!(hand_after(two, -20.0, part - 6.0, at - 6.0), two);
        // a guitar far too hot or hardly heard: within the range
        let hot = hand_after(Some(HAND_DB.1), 0.0, part, at);
        let faint = hand_after(Some(HAND_DB.0), -60.0, part, at);
        assert_eq!((hot, faint), (Some(HAND_DB.1), Some(HAND_DB.0)));
    }

    /// A guitar played into an interface: strums that ring and decay over a noise floor.
    struct Player {
        noise: u32,
        floor: f32,
        m: Match,
        /// Every move: (seconds in, the gain, the input's level in the 100 ms before it).
        moves: Vec<(f32, f32, f32)>,
        t: f32,
        /// Windows with playing in them, as a listener would count them.
        played: usize,
    }

    impl Player {
        fn new(cal: &InputCal, floor: f32) -> Player {
            Player {
                noise: 7,
                floor,
                m: Match::new(cal),
                moves: Vec::new(),
                t: 0.0,
                played: 0,
            }
        }

        fn hiss(&mut self) -> f32 {
            self.noise = self.noise.wrapping_mul(1664525).wrapping_add(1013904223);
            let w = (self.noise >> 8) as f32 / (1 << 23) as f32 - 1.0;
            w * 1.732 * calibrate::lin(self.floor)
        }

        fn put(&mut self, x: &[f32], sounding: bool) {
            for c in x.chunks_exact(4800) {
                let w = Window::of(c);
                if let Some(db) = self.m.feed(w) {
                    self.moves.push((self.t, db, w.rms));
                }
                self.t += 0.1;
                self.played += usize::from(sounding);
            }
        }

        /// `secs` of strums peaking at `peak` dBFS, `every` s apart, each decaying `decay` dB/s, for `on` s of every
        /// `bar`; the rest of the bar damped. The strums differ by a dB or two, as a hand's do.
        fn strum(&mut self, secs: f32, peak: f32, every: f32, decay: f32, on: f32, bar: f32) {
            let mut n = 0;
            while (n as f32) < secs * 10.0 {
                let mut x = vec![0.0; 4800];
                let mut sounding = false;
                for (i, s) in x.iter_mut().enumerate() {
                    let t = n as f32 * 0.1 + i as f32 / 48000.0;
                    let (b, hiss) = (t % bar, self.hiss());
                    *s = hiss;
                    if b < on {
                        sounding = true;
                        let k = (b / every) as i32;
                        let a = calibrate::lin(peak - (k % 3) as f32 * 0.7 - decay * (b % every));
                        let w = std::f32::consts::TAU * t;
                        *s += a * (0.6 * (110.0 * w).sin() + 0.4 * (331.0 * w).sin());
                    }
                }
                self.put(&x, sounding);
                n += 1;
            }
        }

        fn rest(&mut self, secs: f32) {
            self.strum(secs, -120.0, 1.0, 0.0, 0.0, 1.0);
        }
    }

    fn calibrated(peak: f32, trim: f32) -> InputCal {
        InputCal {
            trim_db: trim,
            rec_trim_db: Some(trim),
            peak_db: Some(peak),
            floor_db: Some(-72.0),
            ..InputCal::default()
        }
    }

    /// The owner's input as saved: peaks +0.5 dBFS, a boost of -2 nobody recommended, a floor of -34.3.
    fn owners() -> InputCal {
        InputCal {
            trim_db: -2.0,
            peak_db: Some(0.5),
            floor_db: Some(-34.3),
            ..InputCal::default()
        }
    }

    #[test]
    fn a_hot_input_comes_down_within_a_minute_of_playing_and_stays() {
        for cal in [InputCal::default(), calibrated(-12.0, 0.0), owners()] {
            let trim = cal.trim_db;
            let mut p = Player::new(&cal, -70.0);
            while p.played < 600 {
                p.strum(4.0, -2.0 - trim, 0.5, 8.0, 3.0, 4.0);
            }
            let loud = p.m.loudness().expect("heard") + trim + p.m.db;
            assert!(
                (loud - TARGET_DB).abs() <= 1.0,
                "{loud} dBFS into the board, gain {}",
                p.m.db
            );
            let there = p.m.db;
            p.strum(300.0, -2.0 - trim, 0.5, 8.0, 3.0, 4.0);
            assert!((p.m.db - there).abs() <= 1.0, "{there} then {}", p.m.db);
        }
    }

    #[test]
    fn it_moves_slowly_and_only_in_a_rest() {
        let mut p = Player::new(&InputCal::default(), -70.0);
        p.strum(120.0, -2.0, 0.5, 8.0, 6.0, 8.0);
        assert!(p.moves.len() >= 8, "{:?}", p.moves);
        let mut last = (0.0, 0.0);
        for &(t, db, level) in &p.moves {
            assert!(level < -46.0, "moved at {t} s with {level} dBFS sounding");
            assert!((db - last.1).abs() <= 2.0, "{:?}", p.moves);
            // (from the start: never ahead of 1 dB in 5 s)
            assert!(db.abs() <= t / 5.0 + 0.1, "{db} dB after {t} s");
            last = (t, db);
        }
        // playing on and on without a rest: not once
        let mut p = Player::new(&InputCal::default(), -70.0);
        p.strum(90.0, -2.0, 0.5, 8.0, 100.0, 100.0);
        assert!(p.moves.is_empty(), "{:?}", p.moves);
        // a chord left to ring out: not before it is 45 dB down
        let mut p = Player::new(&InputCal::default(), -70.0);
        p.strum(90.0, -2.0, 10.0, 6.0, 10.0, 10.0);
        for &(t, _, level) in &p.moves {
            assert!(level < -46.0, "moved at {t} s with {level} dBFS ringing");
        }
    }

    #[test]
    fn silence_hum_and_a_buzzing_cable_move_nothing() {
        let mut p = Player::new(&InputCal::default(), -70.0);
        p.rest(600.0);
        assert!(p.moves.is_empty());
        // hum and hiss at -40
        let mut p = Player::new(&InputCal::default(), -40.0);
        p.rest(300.0);
        assert!(p.moves.is_empty());
        // half a minute of a loose cable at full scale, then quiet
        let mut p = Player::new(&calibrated(-12.0, 0.0), -70.0);
        let buzz: Vec<f32> = (0..48000 * 30)
            .map(|i| if (i / 480) % 2 == 0 { 0.9 } else { -0.9 })
            .collect();
        p.put(&buzz, false);
        p.rest(60.0);
        assert!(p.moves.is_empty(), "{:?}", p.moves);
        // and silence after playing: what was saved up, once, then nothing
        let mut p = Player::new(&InputCal::default(), -70.0);
        p.strum(30.0, -2.0, 0.5, 8.0, 30.0, 30.0);
        p.rest(5.0);
        assert!(p.m.db >= -3.0 && p.m.db < 0.0, "{:?}", p.moves);
        p.rest(15.0);
        let n = p.moves.len();
        assert!(n <= 3 && p.m.db >= -6.0, "{:?}", p.moves);
        p.rest(300.0);
        assert_eq!(p.moves.len(), n);
    }

    #[test]
    fn quiet_playing_is_raised_by_six_at_most_and_only_uncalibrated() {
        let mut p = Player::new(&InputCal::default(), -75.0);
        p.strum(200.0, -30.0, 0.5, 8.0, 3.0, 4.0);
        assert_eq!(
            p.m.db, 0.0,
            "not in the first three minutes of playing: {:?}",
            p.moves
        );
        p.strum(900.0, -30.0, 0.5, 8.0, 3.0, 4.0);
        assert!(p.m.db > 3.0 && p.m.db <= UP_DB, "{}", p.m.db);
        // Calibrate heard how loud this guitar gets: soft playing is soft playing
        let mut p = Player::new(&calibrated(-12.0, 0.0), -75.0);
        p.strum(1100.0, -30.0, 0.5, 8.0, 3.0, 4.0);
        assert!(p.moves.is_empty(), "{:?}", p.moves);
    }

    #[test]
    fn soft_passages_palm_mutes_and_the_volume_knob_are_left_alone() {
        for cal in [InputCal::default(), calibrated(-12.0, 0.0)] {
            let mut p = Player::new(&cal, -72.0);
            let moved = |p: &Player, what: &str| assert!(p.m.db.abs() < 2.0, "{what}: {:?}", p.moves);
            for _ in 0..6 {
                p.strum(40.0, -11.0, 0.5, 8.0, 6.0, 8.0);
                p.strum(20.0, -28.0, 1.0, 5.0, 6.0, 8.0);
            }
            moved(&p, "soft parts between loud ones");
            // palm mutes: short thumps, as loud at their start
            p.strum(240.0, -13.0, 0.25, 70.0, 6.0, 8.0);
            moved(&p, "palm mutes");
            // the volume knob down 10 dB for ten minutes, then up again
            p.strum(600.0, -21.0, 0.5, 8.0, 6.0, 8.0);
            moved(&p, "the volume knob down");
            p.strum(120.0, -11.0, 0.5, 8.0, 6.0, 8.0);
            moved(&p, "and up again");
        }
    }

    #[test]
    fn a_matched_input_stays_put_when_the_knob_goes_down() {
        // a hot input brought down, then the guitar turned down: the gain must not chase it
        let mut p = Player::new(&owners(), -70.0);
        p.strum(120.0, 0.0, 0.5, 8.0, 3.0, 4.0);
        let there = p.m.db;
        assert!(there < -8.0, "{there}");
        p.strum(600.0, -12.0, 0.5, 8.0, 3.0, 4.0);
        assert_eq!(p.m.db, there);
        // the next sitting starts where this one ended; softer playing for minutes brings it back at most 6 dB
        p.rest(601.0);
        p.strum(1200.0, -20.0, 0.5, 8.0, 3.0, 4.0);
        assert!(
            p.m.db >= there && p.m.db <= there + UP_DB,
            "{there} then {}",
            p.m.db
        );
    }

    #[test]
    fn a_boost_turned_by_hand_is_meant() {
        let p = |trim: f32| {
            let mut cal = calibrated(-12.0, 0.0);
            cal.trim_db = trim;
            let mut p = Player::new(&cal, -72.0);
            p.strum(240.0, -12.0, 0.5, 8.0, 3.0, 4.0);
            p.m.db
        };
        assert_eq!(p(8.0), 0.0, "turned up for more drive");
        assert_eq!(p(-8.0), 0.0, "turned down");
        // turned down because the input is hot: not turned down twice
        let cal = InputCal {
            drive_trim_db: Some(0.0),
            trim_db: -10.0,
            ..InputCal::default()
        };
        let mut p = Player::new(&cal, -72.0);
        p.strum(240.0, -2.0, 0.5, 8.0, 3.0, 4.0);
        assert_eq!(p.m.db, 0.0);
    }

    #[test]
    fn the_noise_between_notes_is_heard_and_a_ringing_note_is_not() {
        let mut p = Player::new(&owners(), -62.0);
        p.strum(120.0, -2.0, 0.5, 8.0, 4.0, 8.0);
        let f = p.m.heard_floor().expect("heard");
        assert!((f + 62.0).abs() < 1.0, "{f}");
        // chords ringing into each other: nothing to hear
        let mut p = Player::new(&owners(), -62.0);
        p.strum(120.0, -2.0, 4.0, 6.0, 200.0, 200.0);
        assert_eq!(p.m.heard_floor(), None);
    }

    #[test]
    fn the_gates_take_the_heard_floor_only_for_a_missing_or_wrong_one() {
        let mut c = owners();
        assert!(wrong_floor(&c).is_some_and(|f| (f + 36.3).abs() < 0.01));
        assert!(
            c.gate_floor().is_some_and(|f| (f + 36.3).abs() < 0.01),
            "the engine holds it"
        );
        c.heard_floor_db = Some(-64.0);
        assert_eq!(c.gate_floor(), Some(-66.0));
        c.floor_db = Some(-70.0);
        assert_eq!((c.gate_floor(), wrong_floor(&c)), (Some(-72.0), None));
        c.floor_db = None;
        assert_eq!((c.gate_floor(), wrong_floor(&c)), (Some(-66.0), None));
    }

    #[test]
    fn off_or_on_a_modeller_nothing_is_turned_and_calibrating_starts_again() {
        let mut cfg = Config::default();
        let mut c = owners();
        c.drive_db = Some(-9.5);
        c.drive_trim_db = Some(-2.0);
        c.heard_floor_db = Some(-61.5);
        calibrate::save(&mut cfg, "x", &c);
        assert_eq!(calibrate::load(&cfg, "x"), c, "kept per input");
        assert!(enabled(&cfg));
        assert_eq!(gain_for(&cfg, &c, Kind::Dry), -9.5);
        assert_eq!(gain_for(&cfg, &c, Kind::Modeller), 0.0);
        assert_eq!(gain_for(&cfg, &c, Kind::Mic), 0.0);
        cfg.set("board_drive_match", false);
        assert_eq!(gain_for(&cfg, &c, Kind::Dry), 0.0);
        assert!(Match::new(&c).fits(&c));
        // Check level's result has no gain: the estimator made for the old one doesn't fit it
        assert!(!Match::new(&c).fits(&calibrated(-1.0, -11.0)));
    }

    /// The check's hot input, with drive match: every amp of ours at a clean setting plays within 2 LU of what it plays
    /// at the right level, and without it some are far over.
    #[test]
    fn clean_amps_on_a_hot_input_play_as_at_the_right_level() {
        use qrs_audio::board::{Block, Board, Kind as Part, catalog, level};
        // (strums that peak where Calibrate puts them: the reference as it was before round 3)
        let dry = level::reference_old(false);
        let hot: Vec<f32> = dry.iter().map(|s| s * calibrate::lin(10.0)).collect();
        let mut p = Player::new(&InputCal::default(), -80.0);
        for _ in 0..60 {
            p.put(&hot, true);
            p.rest(0.7);
        }
        let gain = calibrate::lin(p.m.db);
        let matched: Vec<f32> = hot.iter().map(|s| s * gain).collect();
        let mut without = 0.0f32;
        for (i, m) in catalog::MODELS.iter().enumerate() {
            if m.kind != Part::Amp || m.file || m.knob_index("gain").is_none() {
                continue;
            }
            let board = Board {
                blocks: vec![
                    Block::new(i).with("gain", 3.0),
                    Block::of("cab_4x12").expect("cab"),
                ],
                ..Board::default()
            };
            let play = |x: &[f32]| level::lufs(&board::render(&board, 48000, x));
            let right = play(dry);
            let d = play(&matched) - right;
            assert!(d.abs() < 2.0, "{}: {d} LU off with {} dB", m.id, p.m.db);
            without = without.max(play(&hot) - right);
        }
        assert!(without > 4.0, "{without}");
    }

    /// By hand, on real playing: `QRS_TAKES` is a folder of takes (dry WAVs); each is played on and on for six minutes
    /// into an input never calibrated, as recorded, 10 dB hotter and 10 dB quieter, and every move is printed.
    #[test]
    #[ignore = "needs recorded takes"]
    fn real_takes() {
        let dir = std::env::var("QRS_TAKES").expect("QRS_TAKES");
        let mut dirs = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = dirs.pop() {
            for f in std::fs::read_dir(d).expect("folder").flatten().map(|f| f.path()) {
                if f.is_dir() {
                    dirs.push(f);
                } else if f.extension().is_some_and(|x| x == "wav") {
                    real_take(&f);
                }
            }
        }
    }

    fn real_take(f: &std::path::Path) {
        let wav = std::fs::read(f).expect("read");
        let Ok(pcm) = qrs_audio::decode::decode_symphonia(&wav, "wav") else {
            return;
        };
        let x: Vec<f32> = pcm
            .samples
            .iter()
            .step_by(pcm.channels.max(1) as usize)
            .copied()
            .collect();
        println!("{}: {:.0} s", f.display(), x.len() as f32 / pcm.rate as f32);
        let n = pcm.rate as usize / 10;
        for gain in [0.0, 10.0, -10.0] {
            let mut m = Match::new(&InputCal::default());
            let mut moves = Vec::new();
            for i in 0..3600 {
                let at = (i * n) % (x.len() / n * n).max(1);
                let Some(c) = x.get(at..at + n) else { break };
                let w = Window::of(&c.iter().map(|s| s * calibrate::lin(gain)).collect::<Vec<_>>());
                if let Some(db) = m.feed(w) {
                    moves.push(format!("{:.0}s {db:+.1} (at {:.0})", i as f32 * 0.1, w.rms));
                }
            }
            println!(
                "  {gain:+.0}: loud {:?}, noise {:?}, gain {:+.1}: {}",
                m.loudness(),
                m.heard_floor(),
                m.db,
                moves.join(", ")
            );
        }
    }

    #[test]
    fn a_clipped_input_and_an_old_boost_are_doubted() {
        let at = |c: &InputCal| doubt(c, Kind::Dry, false);
        // the owner's: it clipped, and the boost should have been about -12.5
        assert_eq!(at(&owners()), Some(Level::Clipping));
        let old = InputCal {
            peak_db: Some(-4.0),
            ..owners()
        };
        assert_eq!(at(&old), Some(Level::Stale));
        assert_eq!(
            at(&InputCal {
                trim_db: -8.0,
                ..old.clone()
            }),
            None
        );
        // moved by hand, or never calibrated: nothing to doubt
        assert_eq!(
            at(&InputCal {
                rec_trim_db: Some(-8.0),
                ..old
            }),
            None
        );
        assert_eq!(at(&InputCal::default()), None);
        assert_eq!(
            doubt(&InputCal::default(), Kind::Dry, true),
            Some(Level::Clipping)
        );
        assert_eq!(doubt(&owners(), Kind::Modeller, true), None);
    }

    #[test]
    fn the_words_say_which_way() {
        assert_eq!(words(0.2), None);
        assert_eq!(
            words(-8.0).as_deref(),
            Some("Your playing is loud: turned down 8 dB into the rig")
        );
    }

    /// The whole of it on a running engine (the null test guitar, heard by nobody): the gain reaches the board, the
    /// switch and the kind take it away, Learn noise saves what it hears.
    #[test]
    fn a_running_engine_gets_the_gain_and_learns_noise() {
        use qrs_audio::backend::Backend;
        let dir = std::env::temp_dir().join(format!("qrs-inputguard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let ctx = eframe::egui::Context::default();
        let mut st = AppState::for_test(&ctx, dir.clone(), Default::default());
        let device = || {
            qrs_audio::Choice::Device(qrs_audio::DevicePref {
                backend: Backend::Null,
                id: "null:sine".into(),
                name: "Test signal".into(),
            })
        };
        st.audio_mode = AudioMode::Devices;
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
        let e = st.audio.as_ref().unwrap().engine.clone();
        e.set_tone(ToneSpec::Board {
            board: Default::default(),
        });
        let run = |st: &mut AppState, until: &dyn Fn(&AppState) -> bool| {
            let t = Instant::now();
            while !until(st) {
                assert!(t.elapsed() < Duration::from_secs(40), "nothing came of it");
                frame(st);
                std::thread::sleep(Duration::from_millis(15));
            }
        };
        run(&mut st, &|st| input(st).is_some());
        let (id, ..) = input(&st).unwrap();
        let cal = InputCal {
            trim_db: -2.0,
            kind: Kind::Dry,
            peak_db: Some(0.5),
            floor_db: Some(-34.3),
            drive_db: Some(-9.0),
            drive_trim_db: Some(-2.0),
            ..Default::default()
        };
        calibrate::save(&mut st.config, &id, &cal);
        run(&mut st, &|_| e.board_trim_db() == -9.0);
        st.config.set("board_drive_match", false);
        run(&mut st, &|_| e.board_trim_db() == 0.0);
        st.config.set("board_drive_match", true);
        run(&mut st, &|_| e.board_trim_db() == -9.0);
        calibrate::save(
            &mut st.config,
            &id,
            &InputCal {
                kind: Kind::Modeller,
                ..cal.clone()
            },
        );
        run(&mut st, &|_| e.board_trim_db() == 0.0);
        calibrate::save(&mut st.config, &id, &cal);
        learn_start();
        assert!(learning().is_some());
        run(&mut st, &|_| learning().is_none());
        let now = calibrate::load(&st.config, &id);
        let floor = now.floor_db.unwrap();
        // (the test guitar, taken for noise: what it measures, with no boost added or taken off)
        assert!(floor != -34.3 && (-60.0..-8.0).contains(&floor), "{floor}");
        assert_eq!((now.trim_db, now.peak_db), (-2.0, Some(0.5)));
        st.audio = None;
        let _ = std::fs::remove_dir_all(dir);
    }
}
