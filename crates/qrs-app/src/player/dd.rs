//! Dynamic difficulty in the player (new in quickRS, P54.28, D460-D469; the rules are `qrs_analysis::dyndiff`, the
//! data `qrs_formats::Ladder`, the design `../quickRS-reviews-2026-12-05/round2/dynamic-difficulty-design.md`).
//!
//! - The part's ladder is read once with the song and kept in memory (`DdState`). The chart on screen is built from
//!   a level per phrase iteration (`charted`); the engine holds the level each phrase should have (`engine`). They
//!   differ while a change waits for its place: a step made while the song plays shows only on phrases that start
//!   `LEAD` seconds or more ahead, so nothing changes under the hand.
//! - A step while playing builds the new chart on a worker thread; the player swaps it in between frames
//!   (`dd_swap`): the scorer keeps every group before the seam with its judgement (`Scorer::rechart`). A change made
//!   while paused, and a seek back to a phrase whose level is waiting, are applied at once (`dd_rechart`). Nothing
//!   here runs on the audio thread.
//! - Each phrase iteration played through from its start is a pass (`dd_tick`), counted once its last notes are
//!   judged. Passes aren't counted without a guitar, in note by note, in a take, in continuous mode, or inside a
//!   loop while "Step up after clean loops" is on: that ladder owns a loop (speed first, then the looped phrases'
//!   level, D465).
//! - The levels are kept per song and part in progress.json's "dd" (`progress::store_levels`), saved when the song
//!   stops or the player closes.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

use qrs_analysis::detect::{Judgement, LATE};
use qrs_analysis::dyndiff::{Dd, Pass, Step};
use qrs_formats::{Arrangement, Ladder};
use qrs_library::Config;

use super::{Chart, Nota, PlayerView, progress, take};

/// While the song plays, a level change shows only on phrases starting at least this far ahead (chart seconds).
pub const LEAD: f64 = 2.0;
/// A phrase entered within this of its start is played from its start.
const ENTER: f64 = 0.3;
/// Config: passes move the levels ("Adapt as I play").
pub const AUTO: &str = "dd_auto";

/// Auto (P54.39b, D581): one switch for "Adapt the level as I play" (`dd_auto`) and "Step up after clean loops"
/// (`auto_level` / `speed_ladder`, D423): both raised the level after clean play. On only when all three keys are
/// on (an older config with either off keeps it off); `set_auto` writes all three, so older builds read it too.
/// Off until the player turns it on (D692: By hand by default; `dd_auto` is new in 0.6.0, so no upgrader has it,
/// and a config that has it keeps its value).
pub fn auto_on(cfg: &Config) -> bool {
    cfg.bool(AUTO, false) && cfg.bool("auto_level", true) && cfg.bool("speed_ladder", true)
}

/// Write Auto to every key it was before the merge.
pub fn set_auto(cfg: &mut Config, on: bool) {
    cfg.set(AUTO, on);
    cfg.set("auto_level", on);
    cfg.set("speed_ladder", on);
}
/// Config: where a part that has no kept levels starts (default `full`, D692).
pub const START: &str = "dd_start";

/// Whether a phrase pass at `speed` (1 = the song's) can move its level (D576).
pub fn dd_speed_counts(speed: f64) -> bool {
    speed >= progress::LEVEL_SPEED - 1e-6
}

/// Where a part without kept levels starts (config `dd_start`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartAt {
    /// Full for a part already scored at full difficulty, else where the player got to in other songs, else
    /// RS's Medium.
    Auto,
    Easy,
    Medium,
    Full,
}

impl StartAt {
    pub const ALL: [StartAt; 4] = [StartAt::Auto, StartAt::Easy, StartAt::Medium, StartAt::Full];

    pub fn key(self) -> &'static str {
        match self {
            StartAt::Auto => "auto",
            StartAt::Easy => "easy",
            StartAt::Medium => "medium",
            StartAt::Full => "full",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            StartAt::Auto => "Auto",
            StartAt::Easy => "Easy",
            StartAt::Medium => "Medium",
            StartAt::Full => "Full",
        }
    }

    /// The player's choice, else Full (D692: a song opens with every note, as before dynamic difficulty, and Auto
    /// eases a phrase only after two rough passes in a row).
    pub fn from_config(cfg: &Config) -> StartAt {
        let k = cfg.str(START, "full");
        Self::ALL
            .into_iter()
            .find(|s| s.key() == k)
            .unwrap_or(StartAt::Full)
    }
}

/// The level of each phrase for a part with nothing kept. `played_full`: the player has a full-difficulty score for
/// it; `skill`: the mean level of the parts played last (`progress::skill`).
pub fn start_levels(ladder: &Ladder, at: StartAt, played_full: bool, skill: Option<f64>) -> Vec<i32> {
    match at {
        StartAt::Full => ladder.levels_at(1.0),
        StartAt::Easy => ladder.levels_hero(0),
        StartAt::Medium => ladder.levels_hero(1),
        StartAt::Auto if played_full => ladder.levels_at(1.0),
        // (on the slider's tenths, and never below a fifth: a song has to sound like itself)
        StartAt::Auto => match skill {
            Some(s) => ladder.levels_at(((s * 10.0).round() / 10.0).clamp(0.2, 1.0)),
            None => ladder.levels_hero(1),
        },
    }
}

/// A chart for a level per phrase (what the worker thread and the blocking path both build).
fn build_chart(
    ladder: &Ladder,
    base: &Arrangement,
    levels: &[i32],
    audio_len: f64,
    nota: &Nota,
    no_capo: bool,
) -> Chart {
    let mut arr = ladder.arrangement(base, levels);
    if no_capo {
        arr.drop_capo();
    }
    Chart::new(arr, audio_len, nota)
}

/// A chart being built for levels ahead: from which phrase iteration, the levels it's built for.
struct Job {
    from: usize,
    levels: Vec<i32>,
    rx: Receiver<Chart>,
    /// Asked for again after a build that died (round-3 E6): not again.
    retry: bool,
}

/// A part's ladder, its levels and the passes being watched.
pub struct DdState {
    pub ladder: Arc<Ladder>,
    /// The part as loaded (every note, the capo as charted): what a chart at any levels is built on.
    pub base: Arc<Arrangement>,
    pub engine: Dd,
    /// The level each phrase iteration has in the chart on screen.
    pub charted: Vec<i32>,
    /// The iteration being played through from its start (None after a jump into the middle of one).
    through: Option<usize>,
    /// The iteration the playhead was in last frame, and where it was.
    was: Option<(usize, f64)>,
    /// The song was playing last frame (it stopping keeps the levels).
    playing_was: bool,
    /// Iterations played through whose last notes are still being judged.
    waiting: Vec<usize>,
    job: Option<Job>,
    /// Build in this thread (tests and screenshots: no waiting on a worker).
    pub sync: bool,
    /// The last step, for the tile: (the phrase iteration, what its group did, when).
    pub last: Option<(usize, Step, Instant)>,
    /// The levels changed since they were kept.
    dirty: bool,
    /// The chart with every note, for the tab's faded notes (built the first time they show, P54.39b).
    full: Option<Arc<Chart>>,
}

impl DdState {
    /// A part's ladder with its kept levels (`progress.json`, when they're for this chart), else its starting
    /// levels (`start_levels`).
    pub fn open(
        ladder: Ladder,
        base: Arrangement,
        cfg: &Config,
        progress: &std::path::Path,
        key: &str,
        played_full: bool,
    ) -> DdState {
        let mut engine = Dd::new(&ladder);
        engine.auto = auto_on(cfg);
        // (levels kept a moment ago are read back: round-3 E8)
        let kept = progress::latest_levels(progress, key).is_some_and(|(saved, _)| engine.restore(&saved));
        if !kept && engine.in_play() {
            let at = StartAt::from_config(cfg);
            let skill = (at == StartAt::Auto && !played_full)
                .then(|| progress::skill(progress, key))
                .flatten();
            engine.start(&start_levels(&ladder, at, played_full, skill));
        }
        let charted = engine.levels();
        DdState {
            ladder: Arc::new(ladder),
            base: Arc::new(base),
            engine,
            charted,
            through: None,
            was: None,
            playing_was: false,
            waiting: Vec::new(),
            job: None,
            sync: cfg!(test) || crate::shotclock::shot_now().is_some(),
            last: None,
            dirty: !kept,
            full: None,
        }
    }

    /// The chart on screen as an arrangement (the capo as charted).
    pub fn arrangement(&self) -> Arrangement {
        self.ladder.arrangement(&self.base, &self.charted)
    }

    /// The song's level as the chart on screen has it, 0..1: 1 only when every phrase is at its top (one note
    /// short of a 5,000-note chart is 99%, not 100%: the high score needs every note).
    pub fn charted_level(&self) -> f64 {
        if self.charted_full() {
            1.0
        } else {
            self.ladder.fraction(&self.charted).min(0.99)
        }
    }

    /// Whether every phrase on screen is at its top.
    pub fn charted_full(&self) -> bool {
        self.ladder
            .phrases
            .iter()
            .zip(&self.charted)
            .all(|(p, &lv)| lv >= p.top)
    }

    /// The song's level where the engine has it (what the tile shows: a step counts at once).
    pub fn level(&self) -> f64 {
        self.ladder.fraction(&self.engine.levels())
    }

    /// The window of phrase iteration `i` (as the ladder cuts the chart: the first reaches back to the start, the
    /// last on to the end).
    pub fn window(&self, i: usize) -> (f64, f64) {
        let p = &self.ladder.phrases;
        let lo = if i == 0 { f64::NEG_INFINITY } else { p[i].start };
        let hi = p.get(i + 1).map_or(f64::INFINITY, |n| n.start);
        (lo, hi)
    }

    /// The phrase iterations a loop [a, b) practises: those whose middle is inside it, else the one its own middle
    /// is in.
    pub fn in_range(&self, a: f64, b: f64) -> Vec<usize> {
        let p = &self.ladder.phrases;
        let end = |i: usize| p.get(i + 1).map_or(p[i].end.max(p[i].start), |n| n.start);
        let v: Vec<usize> = (0..p.len())
            .filter(|&i| {
                let mid = (p[i].start + end(i)) / 2.0;
                a <= mid && mid < b
            })
            .collect();
        if v.is_empty() {
            self.ladder.at_time((a + b) / 2.0).into_iter().collect()
        } else {
            v
        }
    }
}

impl PlayerView {
    /// The song's level in whole percents when the chart on screen is below full (some phrase under its top), None
    /// at full or for a chart with one level.
    pub(super) fn dd_levelled(&self) -> Option<i64> {
        let d = self
            .dd
            .as_ref()
            .filter(|d| d.engine.in_play() && !d.charted_full())?;
        Some((d.charted_level() * 100.0).floor() as i64)
    }

    /// The phrases below their top on screen: (start, level / top), for the tab's level ticks (D579).
    pub(super) fn dd_ticks(&self) -> Vec<(f64, f32)> {
        let Some(d) = self.dd.as_ref().filter(|d| d.engine.in_play()) else {
            return Vec::new();
        };
        d.ladder
            .phrases
            .iter()
            .zip(&d.charted)
            .filter(|(p, lv)| p.top > 0 && **lv < p.top)
            .map(|(p, &lv)| (p.start, lv as f32 / p.top as f32))
            .collect()
    }

    /// A chart with every note (the PDF's default, D580), with the song's key; None for a chart with one level.
    pub(super) fn dd_full_chart(&self) -> Option<Chart> {
        let d = self.dd.as_ref().filter(|d| d.engine.in_play())?;
        let mut chart = build_chart(
            &d.ladder,
            &d.base,
            &d.ladder.levels_at(1.0),
            self.transport.duration(),
            &self.nota,
            self.no_capo,
        );
        if self.song_key.is_some() {
            chart.key = self.song_key;
        }
        Some(chart)
    }

    /// The full chart for the tab's faded notes when `on` and the chart on screen is below full (built once per
    /// part, on the first frame it shows: about as long as opening the part).
    pub(super) fn dd_ghost(&mut self, on: bool) -> Option<Arc<Chart>> {
        if !on || self.dd_levelled().is_none() {
            return None;
        }
        if self.dd.as_ref()?.full.is_none() {
            let chart = Arc::new(self.dd_full_chart()?);
            self.dd.as_mut()?.full = Some(chart);
        }
        self.dd.as_ref()?.full.clone()
    }

    /// The level a whole run is kept at (P54.9's "difficulty"): with levels per phrase, the level it was played at
    /// rounded down to a tenth (D467).
    pub(super) fn run_level(&self) -> f64 {
        match &self.dd {
            Some(d) if d.engine.in_play() => progress::run_level(d.charted_level(), d.charted_full()),
            _ => self.mastery,
        }
    }

    /// Whether passes count now (see the module's notes). Not below 85% speed (P54.39b, D576): a clean pass at half
    /// speed proves nothing about the phrase at tempo, and the levels are kept for tomorrow's first run at it.
    pub(super) fn dd_counting(&self) -> bool {
        self.has_input()
            && dd_speed_counts(self.speed())
            && !self.nbn
            && !self.continuous
            && !self.take.as_ref().is_some_and(take::Session::going)
            && !(self.ladder_runs() && self.range().is_some())
    }

    /// Phrase iteration `i` as it was played: its notes hit, late or early, and all of them. A note still in its
    /// late window isn't counted either way (a loop going round under it).
    fn dd_tally(&self, i: usize, now: f64) -> Pass {
        let Some(d) = &self.dd else {
            return Pass::default();
        };
        let (lo, hi) = d.window(i);
        let g = &self.scorer.groups;
        let a = g.partition_point(|x| x.t < lo);
        let b = g.partition_point(|x| x.t < hi);
        let mut pass = Pass::default();
        for x in &g[a..b.max(a)] {
            match x.state {
                Some(Judgement::Hit) => pass.hit += 1,
                Some(Judgement::Late) | Some(Judgement::Early) => pass.off += 1,
                Some(Judgement::Miss) => {}
                None if x.t >= now - LATE => continue,
                None => {}
            }
            pass.total += 1;
        }
        pass
    }

    /// A pass of phrase iteration `i` is in: the engine decides; a step asks for the chart ahead.
    fn dd_judge(&mut self, i: usize, now: f64) {
        let Some((lo, hi)) = self.dd.as_ref().map(|d| d.window(i)) else {
            return;
        };
        if self.scorer.unheard_in(lo, hi) || !self.heard.within(&self.scorer.groups, lo, hi) {
            return; // (a guitar not heard in this phrase isn't a rough pass, D990)
        }
        let pass = self.dd_tally(i, now);
        let Some(d) = self.dd.as_mut() else { return };
        let before = d.engine.save();
        let step = d.engine.pass(i, d.charted.get(i).copied().unwrap_or(0), pass);
        if d.engine.save() != before {
            d.dirty = true;
        }
        if step.moved() {
            d.last = Some((i, step, Instant::now()));
            self.dd_request();
        }
    }

    /// Every frame: a finished build swapped in; while the song plays, the phrase being played through, and the
    /// passes whose notes are all judged.
    pub(super) fn dd_tick(&mut self) {
        self.dd_poll();
        let playing = self.transport.playing();
        let now = self.now();
        let counting = self.dd_counting();
        let first_note = self.chart.first_note;
        // the song stopping keeps the levels (a pause doesn't break the pass being played: `was` stays)
        if self
            .dd
            .as_mut()
            .is_some_and(|d| std::mem::replace(&mut d.playing_was, playing) && !playing)
        {
            self.dd_save();
        }
        let Some(d) = self.dd.as_mut() else { return };
        if !playing {
            return;
        }
        let Some(i) = d.ladder.at_time(now) else { return };
        let prev = d.was.replace((i, now));
        match prev {
            // carried on from last frame (a pause steps back a little to what was heard)
            Some((pi, pt)) if now >= pt - 0.3 && now <= pt + 1.0 => {
                if pi != i {
                    if d.through == Some(pi) && pi + 1 == i {
                        d.waiting.push(pi);
                    }
                    d.through = Some(i);
                }
            }
            // started or jumped here: from its start only when that's where the playhead landed
            _ => {
                d.waiting.clear();
                let from_start = now <= d.ladder.phrases[i].start + ENTER || (i == 0 && now <= first_note);
                d.through = from_start.then_some(i);
            }
        }
        if !counting {
            d.waiting.clear();
            return;
        }
        let due: Vec<usize> = d
            .waiting
            .iter()
            .copied()
            .filter(|&k| now >= d.window(k).1 + LATE + 0.05)
            .collect();
        d.waiting.retain(|k| !due.contains(k));
        for k in due {
            self.dd_judge(k, now);
        }
    }

    /// Before the playhead jumps or stops (a loop going round, the song's end): the passes played through are
    /// judged now; the phrase being played counts when it was played to its end.
    pub(super) fn dd_flush(&mut self) {
        let now = self.now();
        let counting = self.dd_counting();
        let Some(d) = self.dd.as_mut() else { return };
        // (only what was played up to here: a playhead moved since the last frame played nothing through)
        if !d.was.is_some_and(|(_, at)| (now - at).abs() < 1.0) {
            d.waiting.clear();
            d.through = None;
            d.was = None;
            return;
        }
        let mut due = std::mem::take(&mut d.waiting);
        if let Some(t) = d.through.take() {
            let (_, hi) = d.window(t);
            let ended = if hi.is_finite() {
                now >= hi - ENTER
            } else {
                now >= d.ladder.phrases[t].end.min(self.chart.length) - ENTER
            };
            if ended && !due.contains(&t) {
                due.push(t);
            }
        }
        d.was = None;
        if counting {
            for k in due {
                self.dd_judge(k, now);
            }
        }
    }

    /// After a seek to chart time `now`: the passes being watched are off, and levels waiting from here on are
    /// applied at once. The phrase the playhead landed in changes too when it landed at its start, or when nothing
    /// is lost by it (a loop, a run that isn't a whole run any more); in a whole run it waits for its next turn.
    pub(super) fn dd_seeked(&mut self, now: f64) {
        let whole_run = self.run_scored && self.range().is_none() && self.started_playing();
        let Some(d) = self.dd.as_mut() else { return };
        d.was = None;
        d.through = None;
        d.waiting.clear();
        let Some(here) = d.ladder.at_time(now) else { return };
        let at_start =
            now <= d.ladder.phrases[here].start + ENTER || here == 0 && now <= self.chart.first_note;
        let first = if at_start || !whole_run { here } else { here + 1 };
        let want = d.engine.levels();
        if let Some(from) = (first..want.len()).find(|&i| want[i] != d.charted[i]) {
            self.dd_rechart(from);
        }
    }

    /// The chart for the engine's levels from phrase iteration `from` on, built here and swapped in.
    pub(super) fn dd_rechart(&mut self, from: usize) {
        let Some(d) = self.dd.as_mut() else { return };
        d.job = None;
        let want = d.engine.levels();
        let from = from.min(want.len());
        let mut levels = d.charted.clone();
        levels[from..].copy_from_slice(&want[from..]);
        if levels == d.charted {
            return;
        }
        let chart = build_chart(
            &d.ladder,
            &d.base,
            &levels,
            self.transport.duration(),
            &self.nota,
            self.no_capo,
        );
        self.dd_swap(chart, from, levels);
    }

    /// The engine's levels changed while the song plays: the chart for them, from the first phrase far enough ahead
    /// that differs, built on a worker thread (`dd_poll` swaps it in).
    pub(super) fn dd_request(&mut self) {
        let now = self.now();
        let (len, nota, no_capo) = (self.transport.duration(), self.nota, self.no_capo);
        let Some(d) = self.dd.as_mut() else { return };
        let want = d.engine.levels();
        let Some(from) =
            (0..want.len()).find(|&i| d.ladder.phrases[i].start >= now + LEAD && want[i] != d.charted[i])
        else {
            d.job = None;
            return;
        };
        if d.sync {
            // (only what's ahead: the same seam the worker's chart would get)
            let mut levels = d.charted.clone();
            levels[from..].copy_from_slice(&want[from..]);
            let chart = build_chart(&d.ladder, &d.base, &levels, len, &nota, no_capo);
            self.dd_swap(chart, from, levels);
            return;
        }
        let mut levels = d.charted.clone();
        levels[from..].copy_from_slice(&want[from..]);
        if d.job
            .as_ref()
            .is_some_and(|j| j.from == from && j.levels == levels)
        {
            return;
        }
        let (tx, rx) = channel();
        let (ladder, base, lv) = (d.ladder.clone(), d.base.clone(), levels.clone());
        let spawned = std::thread::Builder::new()
            .name("qrs-dd-chart".into())
            .spawn(move || {
                let _ = tx.send(build_chart(&ladder, &base, &lv, len, &nota, no_capo));
            })
            .is_ok();
        d.job = spawned.then_some(Job {
            from,
            levels,
            rx,
            retry: false,
        });
    }

    /// A chart built for levels ahead is ready: swapped in when its seam is still ahead and it's still what's
    /// wanted, else asked for again.
    fn dd_poll(&mut self) {
        let now = self.now();
        let Some(d) = self.dd.as_mut() else { return };
        let Some(job) = d.job.take() else { return };
        match job.rx.try_recv() {
            Ok(chart) => {
                let want = d.engine.levels();
                let ahead = d.ladder.phrases[job.from].start > now + 0.25;
                if ahead && job.levels[job.from..] == want[job.from..] {
                    self.dd_swap(chart, job.from, job.levels);
                } else {
                    self.dd_request();
                }
            }
            Err(TryRecvError::Empty) => d.job = Some(job),
            Err(TryRecvError::Disconnected) => {
                // the build died (a panic on its thread): asked for once more, then left to the next step
                // (round-3 E6)
                crate::applog::write(&format!("dd: the chart build from phrase {} died", job.from));
                if !job.retry {
                    self.dd_request();
                    if let Some(j) = self.dd.as_mut().and_then(|d| d.job.as_mut()) {
                        j.retry = true;
                    }
                }
            }
        }
    }

    /// A chart for `levels` takes the place of the one on screen from phrase iteration `from` on. What was judged
    /// before the seam stays judged; judged notes behind a seam that isn't ahead are dropped, and the run is then
    /// no longer a whole run.
    fn dd_swap(&mut self, mut chart: Chart, from: usize, levels: Vec<i32>) {
        let Some(d) = self.dd.as_mut() else { return };
        let seam = if from == 0 {
            f64::NEG_INFINITY
        } else {
            d.ladder.phrases.get(from).map_or(f64::INFINITY, |p| p.start)
        };
        d.charted = levels;
        self.mastery = d.charted_level();
        if self.song_key.is_some() {
            chart.key = self.song_key;
        }
        let started = self.started_playing();
        let now = self.now();
        self.chart = chart;
        // ear mode: what was heard before the seam stays shown
        let kept = self.chart.gtimes.partition_point(|&t| t < seam);
        self.revealed.truncate(kept);
        self.revealed.resize(self.chart.glyphs.len(), false);
        let dropped = self.scorer.rechart(&self.chart.arr, seam);
        self.relink_glyphs();
        self.judged_was = self.scorer.groups.iter().map(|g| g.state).collect();
        self.states.clone_from(&self.judged_was);
        if seam <= now {
            self.nbn_release(true); // (the note waited at was the old chart's)
            self.scorer.reset_from(now);
        }
        if dropped > 0 && started {
            self.run_scored = false;
        }
    }

    /// The engine's levels were changed by hand: playing, the phrases ahead follow (`dd_request`); stopped, the
    /// phrase under the playhead changes at once (the whole chart before the song has started).
    pub(super) fn dd_by_hand(&mut self) {
        let now = self.now();
        let (playing, started) = (self.transport.playing(), self.started_playing());
        let Some(d) = self.dd.as_mut() else { return };
        d.dirty = true;
        d.last = None;
        if playing {
            self.dd_request();
        } else {
            let from = if started {
                d.ladder.at_time(now).unwrap_or(0)
            } else {
                0
            };
            self.dd_rechart(from);
            self.dd_save();
        }
    }

    /// The phrase iteration under the playhead.
    pub(super) fn dd_here(&self) -> Option<usize> {
        self.dd.as_ref()?.ladder.at_time(self.now())
    }

    /// Why the levels can't be moved now ("" when they can).
    fn dd_held(&self) -> &'static str {
        if self.take.as_ref().is_some_and(take::Session::going) {
            "The level holds still during a take"
        } else if self.continuous {
            "The level holds still in continuous mode"
        } else {
            ""
        }
    }

    /// The player's difficulty actions: `dd_up` / `dd_down` (this phrase), `dd_lock`, `dd_auto`. True when `name`
    /// was one.
    pub(super) fn dd_act(&mut self, st: &mut crate::state::AppState, name: &str) -> bool {
        match name {
            "dd_up" | "dd_down" => {
                let up = name == "dd_up";
                let held = self.dd_held();
                let here = self.dd_here();
                let Some((d, i)) = self.dd.as_mut().zip(here).filter(|(d, _)| d.engine.in_play()) else {
                    self.say_no_levels();
                    return true;
                };
                if !held.is_empty() {
                    self.say(held, "");
                    return true;
                }
                let step = d.engine.nudge(i, if up { 1 } else { -1 });
                let (level, top) = (d.engine.level(i), d.engine.top(i));
                if top <= 0 {
                    self.say("This phrase has one level", "");
                } else if step.moved() {
                    let when = if self.transport.playing() {
                        "  ·  from its next turn"
                    } else {
                        ""
                    };
                    self.say(format!("This phrase: level {level} of {top}"), when);
                    self.dd_by_hand();
                } else {
                    self.say(
                        if up {
                            "This phrase is at its top: every note shows"
                        } else {
                            "This phrase is at its easiest"
                        },
                        "",
                    );
                }
            }
            "dd_lock" => {
                let here = self.dd_here();
                let Some((d, i)) = self.dd.as_mut().zip(here).filter(|(d, i)| d.engine.top(*i) > 0) else {
                    if self.levels_on {
                        self.say("This phrase has one level", "");
                    } else {
                        self.say_no_levels();
                    }
                    return true;
                };
                let on = !d.engine.locked(i);
                d.engine.lock(i, on);
                d.dirty = true;
                self.say(
                    if on {
                        "This phrase is locked at its level"
                    } else {
                        "This phrase is free again"
                    },
                    "",
                );
                if !self.transport.playing() {
                    self.dd_save();
                }
            }
            "dd_auto" => self.set_auto(st, !auto_on(&st.config)),
            _ => {
                let Some(at) = name
                    .strip_prefix("dd_start:")
                    .and_then(|k| StartAt::ALL.into_iter().find(|s| s.key() == k))
                else {
                    return false;
                };
                st.config.set(START, at.key());
                self.say(
                    format!("New songs start at: {}", at.label()),
                    match at {
                        StartAt::Auto => "  ·  where you've got to in other songs",
                        StartAt::Easy => "  ·  RS's Easy level for each phrase",
                        StartAt::Medium => "  ·  RS's Medium level for each phrase",
                        StartAt::Full => "  ·  every note",
                    },
                );
            }
        }
        true
    }

    /// A key or a slider asked for a level where there's none to move.
    pub(super) fn say_no_levels(&mut self) {
        if self.levels_on {
            self.say("This chart has one level: every note shows", "");
        } else {
            self.say(crate::experimental::LEVELS_OFF, crate::experimental::WHERE);
        }
    }

    /// Auto on or off (D581): the phrases' levels follow the passes and a loop's ladder steps its speed, then its
    /// level; off, both stay where they're put.
    pub(super) fn set_auto(&mut self, st: &mut crate::state::AppState, on: bool) {
        set_auto(&mut st.config, on);
        if let Some(d) = self.dd.as_mut() {
            d.engine.auto = on;
        }
        self.practice.ladder_on = on;
        self.climb = None;
        self.practice.ladders.clear();
        self.say(
            match (on, self.levels_on) {
                (true, true) => "Auto: the level and a loop's speed follow how you play",
                (false, true) => "By hand: the level and the speed stay where you put them",
                (true, false) => "A loop's speed steps up after clean passes",
                (false, false) => "A loop's speed stays where you put it",
            },
            "",
        );
    }

    /// The song's level, by hand: `steps` tenths of every free phrase's ladder up or down (the keys, the knob), or
    /// every free phrase to `target` of its ladder (the slider). False when the chart has no levels.
    pub(super) fn dd_set_song(&mut self, steps: i32, target: Option<f64>) -> bool {
        let held = self.dd_held();
        let Some(d) = self.dd.as_mut().filter(|d| d.engine.in_play()) else {
            return false;
        };
        if !held.is_empty() {
            self.say(held, "");
            return true;
        }
        let moved = match target {
            Some(t) => d.engine.set_all(t),
            None => (0..steps.abs()).fold(false, |m, _| d.engine.nudge_all(steps) | m),
        };
        let pc = (d.level() * 100.0).round() as i64;
        if moved {
            let when = if self.transport.playing() {
                "  ·  from the next phrase"
            } else {
                ""
            };
            self.say(format!("Level {pc}%"), when);
            self.dd_by_hand();
        } else {
            self.say(
                if target.unwrap_or(steps as f64) > 0.0 {
                    "Already at the top: every note shows"
                } else {
                    "Already at the easiest level"
                },
                "",
            );
        }
        true
    }

    /// The loop's ladder says step up at full speed (two clean loop passes, D423): the looped phrases a step up.
    /// The seek back to the loop's start shows them. Returns the words for the toast, None when nothing rose.
    pub(super) fn dd_raise_loop(&mut self) -> Option<String> {
        let (a, b) = self.range()?;
        let d = self.dd.as_mut()?;
        let phrases = d.in_range(a, b);
        if !d.engine.raise(&phrases) {
            return None;
        }
        d.dirty = true;
        let i = *phrases.iter().find(|&&i| d.engine.top(i) > 0)?;
        Some(format!("level {} of {}", d.engine.level(i), d.engine.top(i)))
    }

    /// The loop's ladder takes back its level step (rough passes after it, P54.39b): the looped phrases a step
    /// down. Returns the words for the toast, None when nothing moved.
    pub(super) fn dd_lower_loop(&mut self) -> Option<String> {
        let (a, b) = self.range()?;
        let d = self.dd.as_mut()?;
        let phrases = d.in_range(a, b);
        if !d.engine.lower(&phrases) {
            return None;
        }
        d.dirty = true;
        let i = *phrases.iter().find(|&&i| d.engine.top(i) > 0)?;
        Some(format!("level {} of {}", d.engine.level(i), d.engine.top(i)))
    }

    /// Screenshot mode: every phrase at its top (the chart as the Python app shows it and as every other shot was
    /// taken), or, `staged`, a song part-way up for the Teacher's shots: levels that differ from group to group, a
    /// group locked, the ones at their top mastered. Nothing of it is kept.
    #[cfg(feature = "shots")]
    pub(super) fn shot_levels(&mut self, staged: bool) {
        let Some(d) = self.dd.as_mut() else { return };
        d.sync = true;
        d.job = None;
        d.last = None;
        d.engine.start(&d.ladder.levels_at(1.0));
        if staged {
            const PART: [f64; 7] = [1.0, 0.75, 1.0, 0.6, 0.4, 0.5, 0.25];
            let mut s = d.engine.save();
            s.levels = s
                .tops
                .iter()
                .enumerate()
                .map(|(k, &top)| (PART[k % PART.len()] * top as f64).round() as i32)
                .collect();
            s.locked = vec![3];
            s.mastered = (0..s.tops.len()).step_by(7).collect();
            d.engine.restore(&s);
        }
        self.dd_rechart(0);
        if let Some(d) = self.dd.as_mut() {
            d.dirty = false;
        }
    }

    /// Every free phrase to `target` of its ladder from the next seek on: the chart on screen, and the run just
    /// judged on it, stay as they are. False when nothing moved.
    pub(super) fn dd_set_next(&mut self, target: f64) -> bool {
        let Some(d) = self.dd.as_mut() else {
            return false;
        };
        if !d.engine.set_all(target) {
            return false;
        }
        d.dirty = true;
        d.last = None;
        true
    }

    /// Keep the levels (when they changed): the song stopped, the part or the player is going.
    pub(super) fn dd_save(&mut self) {
        let key = self.history_key();
        let Some(d) = self.dd.as_mut().filter(|d| d.dirty && d.engine.in_play()) else {
            return;
        };
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |t| t.as_secs_f64());
        // (on the writer thread, so a locked progress.json doesn't freeze the frame; a failure is logged: round-3 E8)
        progress::store_levels_later(&self.practice.path, &key, d.engine.save(), d.level(), at);
        d.dirty = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrs_formats::{LadderLevel, LadderPhrase, Note};

    /// Round 2 L8: opening a part doesn't wait for the writer, and still reads back the levels kept a moment ago.
    #[test]
    fn opening_a_part_doesnt_wait_for_a_busy_writer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("progress.json");
        let saved = qrs_analysis::dyndiff::Saved::default();
        let _held = progress::hold_write();
        qrs_library::saver::job(|| std::thread::sleep(std::time::Duration::from_millis(700)));
        progress::store_levels_later(&path, "s|Lead", saved.clone(), 0.4, 0.0);
        let t = std::time::Instant::now();
        let _ = DdState::open(
            ladder(),
            Arrangement::new("Lead"),
            &Config::default(),
            &path,
            "s|Lead",
            false,
        );
        assert!(
            t.elapsed() < std::time::Duration::from_millis(500),
            "{:?}",
            t.elapsed()
        );
        assert_eq!(progress::latest_levels(&path, "s|Lead"), Some((saved, 0.4)));
    }

    fn ladder() -> Ladder {
        let phrase = |start: f64, id: i32, top: i32, hero: [i32; 3]| LadderPhrase {
            start,
            end: start + 4.0,
            phrase: id,
            top,
            hero,
            levels: (0..=top)
                .map(|k| LadderLevel {
                    notes: (0..=k).map(|n| Note::new(start + n as f64 * 0.1, 0, 3)).collect(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let mut l = Ladder {
            phrases: vec![
                phrase(0.0, 0, 0, [0, 0, 0]),
                phrase(4.0, 1, 10, [2, 6, 10]),
                phrase(8.0, 2, 20, [5, 12, 20]),
                phrase(12.0, 1, 10, [2, 6, 10]),
            ],
        };
        l.link(&[]);
        l
    }

    #[test]
    fn a_new_part_starts_where_the_setting_says() {
        let l = ladder();
        assert_eq!(start_levels(&l, StartAt::Full, false, None), [0, 10, 20, 10]);
        assert_eq!(start_levels(&l, StartAt::Easy, true, Some(0.9)), [0, 2, 5, 2]);
        assert_eq!(start_levels(&l, StartAt::Medium, false, None), [0, 6, 12, 6]);
        // auto: a part already scored at full starts at full
        assert_eq!(start_levels(&l, StartAt::Auto, true, Some(0.3)), [0, 10, 20, 10]);
        // else where the player got to in other songs, on the tenths, a fifth at the least
        assert_eq!(start_levels(&l, StartAt::Auto, false, Some(0.74)), [0, 7, 14, 7]);
        assert_eq!(start_levels(&l, StartAt::Auto, false, Some(0.05)), [0, 2, 4, 2]);
        // else RS's Medium
        assert_eq!(start_levels(&l, StartAt::Auto, false, None), [0, 6, 12, 6]);
    }

    #[test]
    fn the_start_setting_reads_from_the_config_and_an_unknown_one_is_full() {
        // (D692: an upgrader or a new player with nothing set opens songs with every note, as in 0.5.6)
        let mut cfg = Config::default();
        assert_eq!(StartAt::from_config(&cfg), StartAt::Full);
        for s in StartAt::ALL {
            cfg.set(START, s.key());
            assert_eq!(StartAt::from_config(&cfg), s, "a value the player set is kept");
        }
        cfg.set(START, "expert");
        assert_eq!(StartAt::from_config(&cfg), StartAt::Full);
        cfg.set(START, 3);
        assert_eq!(StartAt::from_config(&cfg), StartAt::Full);
    }

    #[test]
    fn auto_is_off_until_turned_on_and_keeps_the_old_keys() {
        // (D692: By hand by default, an upgrader's 0.5.6 config included: it has no dd_auto)
        let mut cfg = Config::default();
        assert!(!auto_on(&cfg));
        cfg.set("auto_level", true);
        cfg.set("speed_ladder", true);
        assert!(!auto_on(&cfg), "0.5.6's loop keys alone don't turn it on");
        set_auto(&mut cfg, true);
        assert!(auto_on(&cfg));
        assert!(cfg.bool("auto_level", false) && cfg.bool("speed_ladder", false));
        // (D581: any of the three off keeps it off)
        cfg.set("speed_ladder", false);
        assert!(!auto_on(&cfg));
        set_auto(&mut cfg, false);
        assert!(!cfg.bool(AUTO, true) && !cfg.bool("auto_level", true) && !cfg.bool("speed_ladder", true));
    }

    #[test]
    fn kept_levels_come_back_and_another_charts_are_dropped() {
        let dir = std::env::temp_dir().join(format!("qrs-dd-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("progress.json");
        // nothing kept, nothing set: every note (D692)
        let base = Arrangement::new("Lead");
        let d = DdState::open(ladder(), base.clone(), &Config::default(), &path, "s|Lead", false);
        assert_eq!(d.charted, [0, 10, 20, 10]);
        let d = DdState::open(ladder(), base.clone(), &Config::default(), &path, "s|Lead", false);
        assert!(!d.engine.auto, "By hand unless Auto was turned on (D692)");
        let mut cfg = Config::default();
        cfg.set(START, "medium");
        set_auto(&mut cfg, true);
        // nothing kept, Medium and Auto set: RS's Medium, auto on
        let mut d = DdState::open(ladder(), base.clone(), &cfg, &path, "s|Lead", false);
        assert_eq!(d.charted, [0, 6, 12, 6]);
        assert!(d.engine.auto && d.dirty);
        assert!(!d.charted_full());
        d.engine.nudge(1, 1);
        d.engine.lock(2, true);
        progress::store_levels(&path, "s|Lead", &d.engine.save(), d.level(), 5.0).unwrap();
        // kept: the same levels and the lock, whatever the start setting says now
        let mut full = Config::default();
        full.set(START, "full");
        set_auto(&mut full, false);
        let again = DdState::open(ladder(), base.clone(), &full, &path, "s|Lead", true);
        assert_eq!(again.charted, [0, 7, 12, 7]);
        assert!(again.engine.locked(2) && !again.engine.auto && !again.dirty);
        // with Auto, another song starts from where this one got to (the skill), unless it was already scored at full
        let mut auto = Config::default();
        auto.set(START, "auto");
        let other = DdState::open(ladder(), base.clone(), &auto, &path, "t|Lead", false);
        let skill = progress::skill(&path, "t|Lead").unwrap();
        assert_eq!(other.charted, ladder().levels_at((skill * 10.0).round() / 10.0));
        let scored = DdState::open(ladder(), base.clone(), &auto, &path, "t|Lead", true);
        assert!(scored.charted_full());
        // the chart changed under kept levels (a ladder of another shape): they're dropped
        let mut changed = ladder();
        changed.phrases[2].top = 12;
        changed.phrases[2].levels.truncate(13);
        let fresh = DdState::open(changed, base, &full, &path, "s|Lead", false);
        assert!(fresh.charted_full() && fresh.dirty);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn passes_count_only_at_85_percent_speed_or_more() {
        // (P54.39b, D576)
        assert!(dd_speed_counts(1.0));
        assert!(dd_speed_counts(0.85));
        assert!(dd_speed_counts(1.2));
        assert!(!dd_speed_counts(0.8));
        assert!(!dd_speed_counts(0.5));
    }

    #[test]
    fn a_loop_practises_the_phrases_whose_middle_it_covers() {
        let cfg = Config::default();
        let path = std::env::temp_dir().join("qrs-dd-none.json");
        let d = DdState::open(ladder(), Arrangement::new("Lead"), &cfg, &path, "s|Lead", false);
        assert_eq!(d.in_range(4.0, 12.0), [1, 2]);
        assert_eq!(d.in_range(5.0, 11.0), [1, 2]);
        assert_eq!(
            d.in_range(9.0, 10.0),
            [2],
            "a loop inside one phrase is that phrase"
        );
        assert_eq!(d.in_range(0.0, 99.0), [0, 1, 2, 3]);
        assert_eq!(d.window(0), (f64::NEG_INFINITY, 4.0));
        assert_eq!(d.window(3), (12.0, f64::INFINITY));
    }
}
