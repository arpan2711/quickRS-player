//! Timing (P36.1, D95; new code, no Python source): the guitar's delay learned from the songs you play, and the
//! offsets' maths. The click test that measured it (the timing tool, P36.2, and the play-along, P38.4) went with the
//! calibration plan of 2026-12-17: players rush or drag a bare click by 30-100 ms, more than any setup hides, so what
//! it measured was the player; playing songs says it better, and Auto calibrate (`decide`) sets it.
//!
//! The three offsets (config.json, seconds):
//! - `input_offset` (shown as the Guitar / Bass latency, -input_offset, D132): the scorer counts a pluck heard at
//!   song time `st` at `st - av_offset + input_offset` (`chart_pluck`); + counts your playing later.
//! - `display_offset` (Screen): the picture only, `draw_now = position - av_offset + display_offset`; + draws the
//!   notes that much further on (a screen that lags).
//! - `av_offset` (Chart sync): a chart against its own music. Per song now (userdata.json `song_audio` `sync_ms`,
//!   D897); config.json's `av_offset` is no longer read, only told of once (`take_sync_notice`).

use qrs_audio::backend::Bus;
use serde_json::{Value, json};

/// The offsets' range (s).
pub const GUITAR_RANGE: (f64, f64) = (-0.25, 0.25);

fn median(v: &[f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

/// The robust spread: 1.4826 x the median absolute deviation (a normal distribution's sigma).
fn spread(v: &[f64], m: f64) -> f64 {
    let d: Vec<f64> = v.iter().map(|x| (x - m).abs()).collect();
    1.4826 * median(&d)
}

/// Round to 1 ms.
pub fn ms_round(s: f64) -> f64 {
    (s * 1000.0).round() / 1000.0
}

/// When the scorer counts a pluck heard at song time `st` (chart time; `player/mod.rs`'s feed).
pub fn chart_pluck(st: f64, av: f64, io: f64) -> f64 {
    st - av + io
}

/// The chart time the picture shows at song position `pos` (the player's draw).
pub fn draw_now(pos: f64, av: f64, disp: f64) -> f64 {
    pos - av + disp
}

/// Whether an output's name says it adds a delay no driver reports (Bluetooth, a TV over HDMI).
pub fn slow_output(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        "bluetooth",
        "hands-free",
        "handsfree",
        "airpods",
        "buds",
        "headset (",
        "hdmi",
        "nvidia high definition",
    ]
    .iter()
    .any(|k| n.contains(k))
}

/// As `slow_output`, and by how the device is attached: Bluetooth headphones are often named for their model alone.
pub fn slow_output_on(name: &str, bus: Bus) -> bool {
    bus == Bus::Bluetooth || slow_output(name)
}

/// The route the learned runs are kept for (config.json `timing_runs`).
pub fn route_of(input: &str, output: &str, mode: &str) -> String {
    format!("{input} -> {output} ({mode})")
}

// -- the delay learned from playing (the results card and the take card) ----------------------------------------
//
// Every note the live scorer credits while a song plays at 1.0x (a whole song, a stretch, a loop, a take) is timed:
// pluck - note. A visit to a song's part is one `RunTiming`; config.json `timing_runs` keeps the last `RUNS_KEPT`
// of them per route, `SONG_RUNS_KEPT` of any one song. A first song (or take) sets the delay at once when it's clearly off (`FIRST_SONG_MIN`: a player
// whose first song feels wrong may not play a second); a smaller difference waits until runs from two different
// songs agree (a fan chart a few tens of ms out of sync makes one song look early for everyone), so one rushed run,
// or one chart, can't keep the delay wrong. With Auto calibrate on (`AUTO_KEY`, the default) what playing says is
// set by itself, between songs, and the results card says so with an Undo; a delay set by hand turns it off.
//
// Single notes say the delay best: a strum's first string is what the pluck detector times, and players put the
// middle of the strum on the beat, so chords read 12-42 ms earlier than single notes (the owner's takes, 2026-12-15
// and 16). A run with enough single notes is judged by them; a chord-heavy run by its chords less the player's own
// strum gap, learned from runs with plenty of both; until a gap is learned, a chord-heavy run isn't used.

/// The timed notes a run needs to count.
pub const RUN_MIN: usize = 30;
/// A run's notes may spread this much (s, robust: 1.4826 x MAD) and still count. Real songs spread 30-60 ms.
pub const RUN_SPREAD: f64 = 0.070;
/// Single notes enough to judge a run by them alone.
pub const SINGLES_MIN: usize = 20;
/// Single notes and chords a run needs of each to say the player's strum gap.
pub const GAP_EACH: usize = 10;
/// The runs kept per route.
pub const RUNS_KEPT: usize = 8;
/// The runs kept of any one song (its newest): replaying one song (to test a chart, say) can't push your other
/// songs out of the kept runs, which Auto calibrate and `song_off` compare it with (the owner's test, 2026-12-19:
/// three plays of one song and two of another left one other song, and "Fix this song" couldn't be offered).
pub const SONG_RUNS_KEPT: usize = 2;
/// The newest songs that, agreeing with each other, win over older runs (`verdict`): three, so one song charted out
/// of step can't pair with one other song and move the latency.
pub const RECENT_SONGS: usize = 3;
/// Runs agree when their delays are within this of the runs' median (s).
pub const AGREE: f64 = 0.015;
/// The least change worth offering (s): below it is the player's feel, inside the noise.
pub const OFFER_MIN: f64 = 0.015;
/// The least change one song alone may set (s): a first song this far off is worth fixing at once (the player may
/// not play a second); less waits for a second song to agree.
pub const FIRST_SONG_MIN: f64 = 0.030;
/// The songs whose runs must agree before a change under `FIRST_SONG_MIN` is set.
pub const SONGS_TO_AGREE: usize = 2;
/// config.json: whether playing sets the delay by itself (Auto calibrate; default on). Set off by a delay set by hand.
pub const AUTO_KEY: &str = "timing_auto";
/// The latency in use was set by hand (and Auto calibrate hasn't set one since).
pub const BY_HAND_KEY: &str = "timing_by_hand";
/// config.json: an Undo of what Auto calibrate set is in force: one song alone no longer sets the delay (it would set
/// the same again at once); two songs must agree. Cleared when Auto calibrate next sets it.
pub const WAIT_KEY: &str = "timing_wait";
/// The most `input_offset` Auto calibrate may set (s; more heard sets this much, and says so): more is more likely a
/// chart out of sync, a bad pass, or a beginner reading the tab late than the guitar, and it's set without asking,
/// so it stays near where an ordinary setup's unreported delay and a player's own feel lie (40 ms at first; 50 ms
/// after the owner's songs came out 42-51 ms early, 2026-12-19; 120 ms when it was only offered, PR #29). A slow
/// output (`slow_output`) may go to `GUITAR_RANGE`.
pub const TAKE_MAX: f64 = 0.050;
pub const RUNS_KEY: &str = "timing_runs";
/// How far one song must come out from your other songs, on two plays or more, before its chart is said to be out
/// of step with its own music (s): less is your feel on that song.
pub const SONG_OFF_MIN: f64 = 0.025;

/// The notes timed while a song's part plays: each pluck - its note (s, + late).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sample {
    pub notes: Vec<f64>,
    pub chords: Vec<f64>,
}

impl Sample {
    pub fn push(&mut self, dt: f64, chord: bool) {
        if dt.is_finite() {
            if chord { &mut self.chords } else { &mut self.notes }.push(dt);
        }
    }

    pub fn len(&self) -> usize {
        self.notes.len() + self.chords.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// One run's timing, as kept: the song it was, the `input_offset` it was played with (s), and its single notes' and
/// chords' counts and medians (s, + late).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunTiming {
    pub song: String,
    pub io: f64,
    pub notes: usize,
    pub note_med: f64,
    pub chords: usize,
    pub chord_med: f64,
}

/// A run's timing from its sample, None when it can't say: too few notes, or too scattered.
pub fn run_timing(s: &Sample, song: &str, io: f64) -> Option<RunTiming> {
    if s.len() < RUN_MIN {
        return None;
    }
    let all: Vec<f64> = s.notes.iter().chain(&s.chords).copied().collect();
    if spread(&all, median(&all)) > RUN_SPREAD {
        return None;
    }
    Some(RunTiming {
        song: song.to_string(),
        io,
        notes: s.notes.len(),
        note_med: median(&s.notes),
        chords: s.chords.len(),
        chord_med: median(&s.chords),
    })
}

/// The player's strum gap (s, chords less single notes; + chords later), from the runs with `GAP_EACH` of each.
pub fn strum_gap(runs: &[RunTiming]) -> Option<f64> {
    let gaps: Vec<f64> = runs
        .iter()
        .filter(|r| r.notes >= GAP_EACH && r.chords >= GAP_EACH)
        .map(|r| r.chord_med - r.note_med)
        .collect();
    (!gaps.is_empty()).then(|| median(&gaps))
}

/// The `input_offset` that centres a run (s): by its single notes when it has `SINGLES_MIN`, else by its chords less
/// the strum gap; None for a chord-heavy run while no gap is known.
pub fn run_target(r: &RunTiming, gap: Option<f64>) -> Option<f64> {
    if r.notes >= SINGLES_MIN {
        Some(r.io - r.note_med)
    } else if r.chords >= SINGLES_MIN {
        gap.map(|g| r.io - (r.chord_med - g))
    } else {
        None
    }
}

/// What playing says the delay should be.
#[derive(Clone, Debug, PartialEq)]
pub struct Learned {
    /// The `input_offset` to set (s): what playing says, held within the route's limit.
    pub target: f64,
    /// What playing says (s), before the limit: more than `target` when the limit held it back.
    pub heard: f64,
    /// The runs that agree on it, and the songs they were.
    pub runs: usize,
    pub songs: usize,
}

/// The delay playing says to set (`verdict`), held within `limit` (`TAKE_MAX`, or `GUITAR_RANGE` on a slow output:
/// past it, the limit is set and the words say so) or within what's already set, when that's further, offered when that differs from `io` (the one in use) by
/// `OFFER_MIN` or more. While the kept runs are all of one song (a first song or take): only when `FIRST_SONG_MIN` or
/// more from `io` (less waits for a second song). So a song charted out of sync can move the delay once, and the next
/// songs, which won't agree with it, offer it back.
pub fn learned_offer(runs: &[RunTiming], io: f64, limit: f64) -> Option<Learned> {
    let Verdict::Agreed {
        m,
        runs: n,
        songs,
        one_song,
    } = verdict(runs)
    else {
        return None;
    };
    let heard = ms_round(m);
    // the limit holds back what playing sets; it never pulls a larger setting you already have back towards it
    let target = heard.clamp((-limit).min(io), limit.max(io));
    let least = if one_song { FIRST_SONG_MIN } else { OFFER_MIN };
    ((target - io).abs() >= least - 1e-9).then_some(Learned {
        target,
        heard,
        runs: n,
        songs,
    })
}

/// What the kept runs say, before the delay in use and the limit are looked at.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// The runs agree on `m` (s): `runs` of them, of `songs` songs (`one_song`: all one song's).
    Agreed {
        m: f64,
        runs: usize,
        songs: usize,
        one_song: bool,
    },
    /// The newest song disagrees with the songs before it, and nothing yet agrees with it: by this much (s, its
    /// target less theirs; + it came out earlier). Playing it again checks its chart (`song_off`); other songs
    /// settle the latency.
    Differs(f64),
    /// Nothing to go on (no runs that can say a delay, or the newest can't).
    Unknown,
}

/// The runs' verdict. First, the newest `RECENT_SONGS` songs, if they agree with each other: how you play now.
/// Else the median of the songs' targets (one vote per song: a song played twice, its plays agreeing, is the median
/// of its runs), with runs of two songs or more within `AGREE` of it and the newest among them. So one song charted
/// out of step can't move the latency on its own: it would need two other songs agreeing with it.
pub fn verdict(runs: &[RunTiming]) -> Verdict {
    // a song whose chart seems out of step with its music (`song_off`, fixed or not) has no vote on the latency
    // every other song is scored by: two such songs together mustn't move it either (the owner, 2026-12-19)
    // (again on what's left, as one such song can hide another: a few rounds at most)
    let mut kept: Vec<RunTiming> = runs.to_vec();
    for _ in 0..3 {
        let mut names: Vec<String> = kept.iter().map(|r| r.song.clone()).collect();
        names.sort_unstable();
        names.dedup();
        let off: Vec<String> = names
            .into_iter()
            .filter(|s| song_off(&kept, s).is_some())
            .collect();
        if off.is_empty() {
            break;
        }
        kept.retain(|r| !off.contains(&r.song));
    }
    verdict_of(&kept)
}

/// `verdict` on runs with no song's chart out of step.
fn verdict_of(runs: &[RunTiming]) -> Verdict {
    let gap = strum_gap(runs);
    let targets: Vec<(usize, f64)> = runs
        .iter()
        .enumerate()
        .filter_map(|(i, r)| run_target(r, gap).map(|t| (i, t)))
        .collect();
    let Some(newest) = runs.len().checked_sub(1) else {
        return Verdict::Unknown;
    };
    if targets.last().map(|t| t.0) != Some(newest) {
        return Verdict::Unknown;
    }
    let one_song = targets.iter().all(|t| runs[t.0].song == runs[newest].song);
    let songs_of = |idx: &[usize]| {
        let mut s: Vec<&str> = idx.iter().map(|&i| runs[i].song.as_str()).collect();
        s.sort_unstable();
        s.dedup();
        s.len()
    };
    // the newest `RECENT_SONGS` songs (each its newest play) agreeing with each other: how you play now, first,
    // over older runs (which, half of them from before a change, would settle between the two). Three, not two:
    // one song charted out of step that happens to sit near one other song mustn't move the latency every other
    // song is scored by (the owner, 2026-12-19)
    let mut recent: Vec<(&str, f64)> = Vec::new();
    for &(i, t) in targets.iter().rev() {
        let s = runs[i].song.as_str();
        if !recent.iter().any(|r| r.0 == s) {
            recent.push((s, t));
        }
        if recent.len() == RECENT_SONGS {
            break;
        }
    }
    if !one_song && recent.len() == RECENT_SONGS {
        let ts: Vec<f64> = recent.iter().map(|r| r.1).collect();
        let mr = median(&ts);
        if ts.iter().all(|t| (t - mr).abs() <= AGREE) {
            return Verdict::Agreed {
                m: mr,
                runs: RECENT_SONGS,
                songs: RECENT_SONGS,
                one_song: false,
            };
        }
    }
    // one vote per song: a song played again, its plays agreeing (all within `AGREE` of each other), is the median
    // of its runs, so replaying one song (a chart out of step, say) can't outvote the others. Plays that disagree (how you play
    // moved between them) and one song alone count run by run.
    let mine = |i: usize| -> Vec<f64> {
        targets
            .iter()
            .filter(|t| runs[t.0].song == runs[i].song)
            .map(|t| t.1)
            .collect()
    };
    let merged = |i: usize| -> Option<f64> {
        let ts = mine(i);
        let (lo, hi) = ts
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), &t| (l.min(t), h.max(t)));
        (!one_song && ts.len() >= 2 && hi - lo <= AGREE).then(|| median(&ts))
    };
    let vote = |i: usize, t: f64| merged(i).unwrap_or(t);
    let mut seen: Vec<&str> = Vec::new();
    let votes: Vec<f64> = targets
        .iter()
        .filter(|t| {
            let s = runs[t.0].song.as_str();
            let first = !seen.contains(&s);
            seen.push(s);
            first || merged(t.0).is_none()
        })
        .map(|t| vote(t.0, t.1))
        .collect();
    let m = median(&votes);
    let agree: Vec<usize> = targets
        .iter()
        .filter(|t| (vote(t.0, t.1) - m).abs() <= AGREE)
        .map(|t| t.0)
        .collect();
    let songs = songs_of(&agree);
    if agree.contains(&newest) && (one_song || (agree.len() >= 2 && songs >= 2)) {
        return Verdict::Agreed {
            m,
            runs: agree.len(),
            songs,
            one_song,
        };
    }
    if one_song {
        Verdict::Unknown
    } else {
        let t = targets.last().map_or(0.0, |t| t.1);
        Verdict::Differs(ms_round(vote(newest, t) - m))
    }
}

/// How far `song`'s chart seems out of step with its own music (s, rounded to 1 ms; + you come out earlier on it
/// than on your other songs: its notes are charted late, behind the music). Said when its runs (two or more) agree
/// with each other, your other songs' runs agree (two songs or more), and the two are `SONG_OFF_MIN` or more apart.
/// The song's chart sync that fixes it is its sync now less this (`song_sync_fix`).
pub fn song_off(runs: &[RunTiming], song: &str) -> Option<f64> {
    let gap = strum_gap(runs);
    let (mine, others): (Vec<(&RunTiming, f64)>, Vec<(&RunTiming, f64)>) = runs
        .iter()
        .filter_map(|r| run_target(r, gap).map(|t| (r, t)))
        .partition(|(r, _)| r.song == song);
    if mine.len() < 2 || others.len() < 2 {
        return None;
    }
    let tm: Vec<f64> = mine.iter().map(|m| m.1).collect();
    let m_song = median(&tm);
    if tm.iter().any(|t| (t - m_song).abs() > AGREE) {
        return None;
    }
    // your other songs, one vote each (a song played again, its plays agreeing, is the median of them)
    let mut votes: Vec<(&str, f64)> = Vec::new();
    let mut names: Vec<&str> = others.iter().map(|o| o.0.song.as_str()).collect();
    names.dedup();
    names.sort_unstable();
    names.dedup();
    for name in names {
        let ts: Vec<f64> = others.iter().filter(|o| o.0.song == name).map(|o| o.1).collect();
        let (lo, hi) = ts
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), &t| (l.min(t), h.max(t)));
        if hi - lo <= AGREE {
            votes.push((name, median(&ts)));
        } else {
            votes.extend(ts.iter().map(|&t| (name, t)));
        }
    }
    let m_rest = median(&votes.iter().map(|v| v.1).collect::<Vec<_>>());
    let mut songs: Vec<&str> = votes
        .iter()
        .filter(|v| (v.1 - m_rest).abs() <= AGREE)
        .map(|v| v.0)
        .collect();
    songs.sort_unstable();
    songs.dedup();
    let d = ms_round(m_song - m_rest);
    (songs.len() >= 2 && d.abs() >= SONG_OFF_MIN - 1e-9).then_some(d)
}

/// What the results card says of a song apart from your others (`song_off`).
#[derive(Clone, Debug, PartialEq)]
pub enum SongCheck {
    /// Offer to fix its chart sync by this much (s, as `song_off`).
    Offer(f64),
    /// It was fixed once and is still apart: its chart's timing is inconsistent, past what one shift can line up
    /// (the owner's custom song, 2026-12-19: a 34 ms fix, and it came out 30 ms apart again). No second offer.
    Uneven,
}

/// `song_off`, with the once-a-song rule: a song fixed before (`fixed`) is never offered again.
pub fn song_check(runs: &[RunTiming], song: &str, fixed: bool) -> Option<SongCheck> {
    let d = song_off(runs, song)?;
    Some(if fixed {
        SongCheck::Uneven
    } else {
        SongCheck::Offer(d)
    })
}

/// The results card's words for a song whose chart has inconsistent timing (`SongCheck::Uneven`).
pub const UNEVEN_WORDS: &str = "This song's chart has inconsistent timing, so quickRS can't perfectly align it to \
     your playing. Your latency and other songs aren't affected.";

/// The results card's words for a song whose chart seems `d` out of step (`song_off`).
pub fn song_off_words(d: f64) -> String {
    let ms = (d * 1000.0).abs();
    let (chart, you) = if d > 0.0 {
        ("behind", "earlier")
    } else {
        ("ahead of", "later")
    };
    format!(
        "This song's chart seems {ms:.0} ms {chart} its music: you play it {ms:.0} ms {you} than your other songs."
    )
}

/// The results card's words once a song's chart sync was fixed (`from` -> `to`, s; + notes later).
pub fn song_fixed_words(from: f64, to: f64) -> String {
    let d = to - from;
    let way = if d < 0.0 { "earlier" } else { "later" };
    format!(
        "Fixed for this song only: its notes now come {:.0} ms {way}. Your latency is unchanged.",
        (d * 1000.0).abs()
    )
}

/// Forget one song's runs (its chart sync changed: they were timed against the chart where it was).
pub fn drop_song_runs(cfg: &mut qrs_library::Config, route: &str, song: &str) {
    let mut runs = load_runs(cfg, route);
    let before = runs.len();
    runs.retain(|r| r.song != song);
    if runs.len() != before {
        save_runs(cfg, route, &runs);
    }
}

/// The different songs among the runs that can say a delay (for "Learning your timing, 1 of 2 songs").
pub fn songs_heard(runs: &[RunTiming]) -> usize {
    let gap = strum_gap(runs);
    let mut songs: Vec<&str> = runs
        .iter()
        .filter(|r| run_target(r, gap).is_some())
        .map(|r| r.song.as_str())
        .collect();
    songs.sort_unstable();
    songs.dedup();
    songs.len()
}

/// Whether playing sets the delay by itself (config.json `timing_auto`, default on).
pub fn auto_on(cfg: &qrs_library::Config) -> bool {
    cfg.bool(AUTO_KEY, true)
}

/// The most a learned delay may be on this route (s).
pub fn learned_limit(route: &str, output: Bus) -> f64 {
    if slow_output_on(route, output) {
        GUITAR_RANGE.1
    } else {
        TAKE_MAX
    }
}

/// What the results card (and the take card) says about timing after a song.
#[derive(Clone, Debug, PartialEq)]
pub enum TimingNote {
    /// Auto calibrate set the delay (`input_offset`, s) from `old` to `new`; `undone` once the player took it back.
    Set {
        old: f64,
        new: f64,
        words: String,
        undone: bool,
    },
    /// Still learning: the songs heard so far, of `SONGS_TO_AGREE`.
    Learning(usize),
    /// The song just played came out differently from the ones before it, by this much (s, + earlier): playing it
    /// again checks its chart, other songs settle the latency.
    Differs(f64),
    /// This song's chart seems out of step with its music (`song_off`): its chart sync `from` -> `to` (s, + notes
    /// later) is offered ("Fix it for this song"), and `fixed` once it was taken.
    ChartOff { from: f64, to: f64, fixed: bool },
    /// This song was fixed once and is still apart (`SongCheck::Uneven`): nothing more is offered.
    Uneven,
}

/// After a song: what Auto calibrate does with the kept runs (`io` the delay in use, `limit` the route's). None with
/// it off (a delay set by hand: nothing is said or set), or when there's nothing to say.
pub fn decide(runs: &[RunTiming], io: f64, limit: f64, auto: bool, wait: bool) -> Option<TimingNote> {
    if !auto {
        return None;
    }
    if let Some(l) = learned_offer(runs, io, limit).filter(|l| !wait || l.songs >= SONGS_TO_AGREE) {
        return Some(TimingNote::Set {
            old: io,
            new: l.target,
            words: calibrated_words(&l, io),
            undone: false,
        });
    }
    let n = songs_heard(runs);
    if (1..SONGS_TO_AGREE).contains(&n) {
        return Some(TimingNote::Learning(n));
    }
    match verdict(runs) {
        Verdict::Differs(d) => Some(TimingNote::Differs(d)),
        _ => None,
    }
}

/// The results card's line when Auto calibrate set the delay.
pub fn calibrated_words(l: &Learned, io: f64) -> String {
    let d = l.heard - io; // + : count plucks later: they came early
    let (ms, way) = ((d * 1000.0).abs(), if d > 0.0 { "early" } else { "late" });
    if (l.heard - l.target).abs() > 0.0005 {
        let set = ((l.target - io) * 1000.0).abs();
        let key = if d > 0.0 { "Shorter" } else { "Longer" };
        format!(
            "Timing calibrated: your notes came {ms:.0} ms {way}; quickRS allows for {set:.0} ms, its most. Still \
             {way}? Settings \u{203a} Timing, {key}."
        )
    } else {
        format!(
            "Timing calibrated to your setup: your notes came about {ms:.0} ms {way}, so quickRS now accounts for that."
        )
    }
}

/// config.json: the old sync for every song (`av_offset`) has been told of (`take_sync_notice`).
pub const SYNC_TOLD_KEY: &str = "av_offset_told";

/// Chart sync was one setting for every song (config.json `av_offset`) and is per song now: a config with a non-zero
/// one gets these words, once (its message and tail). The old value stays in the file.
pub fn take_sync_notice(cfg: &mut qrs_library::Config) -> Option<(String, String)> {
    let ms = (cfg.f64("av_offset", 0.0) * 1000.0).round();
    if ms == 0.0 || cfg.bool(SYNC_TOLD_KEY, false) {
        return None;
    }
    cfg.set(SYNC_TOLD_KEY, true);
    Some((
        "Chart sync is now per song".to_string(),
        format!("  \u{b7}  your old {ms:+.0} ms for all songs is no longer used"),
    ))
}

/// Config step 2 (`state::CONFIG_STEPS`): a latency from before Auto calibrate was chosen by you, so it starts off
/// there and doesn't move what you set. With runs kept, Auto was already at work (a trial build before this step):
/// what it set stays its own.
pub fn keep_set_latency(cfg: &mut qrs_library::Config) {
    if cfg.get(AUTO_KEY).is_none()
        && cfg.get(RUNS_KEY).is_none()
        && cfg.f64("input_offset", 0.0).abs() >= 0.0005
    {
        cfg.set(AUTO_KEY, false);
    }
}

/// Forget the kept runs (an Undo: learning starts again from the next song).
pub fn clear_runs(cfg: &mut qrs_library::Config) {
    cfg.set(RUNS_KEY, Value::Null);
}

/// Whether an Undo is in force (`WAIT_KEY`).
pub fn waiting(cfg: &qrs_library::Config) -> bool {
    cfg.bool(WAIT_KEY, false)
}

/// config.json `timing_runs`: the route they were played on and the runs, oldest first. Another route starts afresh.
pub fn load_runs(cfg: &qrs_library::Config, route: &str) -> Vec<RunTiming> {
    let Some(v) = cfg.get(RUNS_KEY) else {
        return Vec::new();
    };
    if v.get("route").and_then(Value::as_str).unwrap_or("") != route {
        return Vec::new();
    }
    let ms = |r: &Value, k: &str| r.get(k).and_then(Value::as_f64).unwrap_or(0.0) / 1000.0;
    let n = |r: &Value, k: &str| r.get(k).and_then(Value::as_u64).unwrap_or(0) as usize;
    v.get("runs")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|r| RunTiming {
                    song: r.get("song").and_then(Value::as_str).unwrap_or("").to_string(),
                    io: ms(r, "io_ms"),
                    notes: n(r, "notes"),
                    note_med: ms(r, "note_ms"),
                    chords: n(r, "chords"),
                    chord_med: ms(r, "chord_ms"),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Add a run to the route's kept runs (the song's oldest dropped past `SONG_RUNS_KEPT`, then the oldest past
/// `RUNS_KEPT`) and save them; returns them, oldest first.
pub fn add_run(cfg: &mut qrs_library::Config, route: &str, run: RunTiming) -> Vec<RunTiming> {
    let mut runs = load_runs(cfg, route);
    runs.push(run);
    let song = runs.last().map(|r| r.song.clone()).unwrap_or_default();
    while runs.iter().filter(|r| r.song == song).count() > SONG_RUNS_KEPT {
        let i = runs.iter().position(|r| r.song == song).unwrap_or(0);
        runs.remove(i);
    }
    let cut = runs.len().saturating_sub(RUNS_KEPT);
    runs.drain(..cut);
    save_runs(cfg, route, &runs);
    runs
}

/// Keep `runs` as config.json `timing_runs` for `route`.
fn save_runs(cfg: &mut qrs_library::Config, route: &str, runs: &[RunTiming]) {
    let r1 = |s: f64| (s * 10_000.0).round() / 10.0;
    let a: Vec<Value> = runs
        .iter()
        .map(|r| {
            json!({"song": r.song, "io_ms": r1(r.io), "notes": r.notes, "note_ms": r1(r.note_med),
                   "chords": r.chords, "chord_ms": r1(r.chord_med)})
        })
        .collect();
    cfg.set(RUNS_KEY, json!({"route": route, "runs": a}));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A seeded normal (Box-Muller on a small LCG): the tests' jitter.
    struct Rng(u64);
    impl Rng {
        fn uniform(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 11) as f64 + 0.5) / (1u64 << 53) as f64
        }
        fn normal(&mut self, sd: f64) -> f64 {
            let (u, v) = (self.uniform(), self.uniform());
            sd * (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
        }
    }

    #[test]
    fn the_offsets_move_the_scoring_and_the_picture_apart() {
        // a pluck 37 ms late, counted 37 ms earlier, lands on its note whatever the chart sync
        for av in [-0.05, 0.0, 0.05] {
            for t in [1.2, 7.8, 33.0] {
                let dt = chart_pluck(t + 0.037, av, -0.037) - (t - av);
                assert!(dt.abs() < 1e-9, "{dt}");
            }
        }
        assert!((draw_now(10.0, 0.0, 0.032) - 10.032).abs() < 1e-9);
        assert_eq!(chart_pluck(10.0, 0.0, 0.0), 10.0);
        assert_eq!(ms_round(0.0374), 0.037);
    }

    #[test]
    fn auto_calibrate_never_moves_a_larger_latency_back_towards_its_limit() {
        // 80 ms set, played dead on time: what was heard is what's set, whatever the limit
        for (heard, want) in [
            (-0.080, None),
            (-0.110, None),
            (-0.060, Some(-0.060)),
            (-0.020, Some(-0.020)),
        ] {
            // (the runs were played at 80 ms: their notes' median is what's left over)
            let runs = [
                run("a", -0.080, 60, -0.080 - heard, 0, 0.0),
                run("b", -0.080, 60, -0.080 - heard, 0, 0.0),
            ];
            let got = learned_offer(&runs, -0.080, TAKE_MAX).map(|l| l.target);
            assert_eq!(got, want, "heard {heard}");
        }
        // the limit still holds what it sets from inside it
        let runs = [run("a", 0.0, 60, 0.080, 0, 0.0), run("b", 0.0, 60, 0.080, 0, 0.0)];
        assert_eq!(
            learned_offer(&runs, 0.0, TAKE_MAX).map(|l| l.target),
            Some(-TAKE_MAX)
        );
    }

    #[test]
    fn a_latency_from_before_auto_calibrate_stays() {
        use qrs_library::Config;
        let mut c = Config::default();
        c.set("input_offset", -0.080);
        assert!(c.migrate(crate::state::CONFIG_STEPS));
        assert!(!auto_on(&c));
        // none set, or Auto's own switch already there: left alone
        let mut c = Config::default();
        c.migrate(crate::state::CONFIG_STEPS);
        assert!(auto_on(&c));
        let mut c = Config::default();
        c.set("input_offset", -0.040);
        c.set(AUTO_KEY, true);
        c.migrate(crate::state::CONFIG_STEPS);
        assert!(auto_on(&c));
    }

    #[test]
    fn the_old_sync_for_every_song_is_told_of_once() {
        let mut c = qrs_library::Config::default();
        assert_eq!(take_sync_notice(&mut c), None);
        c.set("av_offset", -0.040);
        let (msg, tail) = take_sync_notice(&mut c).expect("told");
        assert!(msg.contains("per song") && tail.contains("-40 ms"), "{msg}{tail}");
        assert_eq!(take_sync_notice(&mut c), None);
        assert_eq!(c.f64("av_offset", 0.0), -0.040, "the old value stays in the file");
    }

    /// P61 L6: names as Windows gives them.
    #[test]
    fn bluetooth_headphones_are_slow_whatever_they_are_called() {
        for (name, bus, slow) in [
            ("Headphones (WH-1000XM5)", Bus::Bluetooth, true),
            ("Speakers (JBL Flip 6)", Bus::Bluetooth, true),
            ("Headphones (Realtek(R) Audio)", Bus::Pci, false),
            ("Speakers (USB Audio CODEC)", Bus::Usb, false),
            ("LG TV (NVIDIA High Definition Audio)", Bus::Pci, true),
        ] {
            assert_eq!(slow_output_on(name, bus), slow, "{name}");
            let route = route_of("Focusrite", name, "WASAPI shared");
            let limit = if slow { GUITAR_RANGE.1 } else { TAKE_MAX };
            assert_eq!(learned_limit(&route, bus), limit, "{name}");
        }
    }

    /// P61 L2: a delay Auto set in the trial build (runs kept, no switch in the file) leaves Auto on.
    #[test]
    fn a_delay_auto_calibrate_set_leaves_it_on() {
        let mut c = qrs_library::Config::default();
        c.set("input_offset", 0.05);
        keep_set_latency(&mut c);
        assert!(!auto_on(&c), "set by hand: off");
        let mut c = qrs_library::Config::default();
        c.set("input_offset", 0.05);
        save_runs(&mut c, "in -> out (System)", &[]);
        keep_set_latency(&mut c);
        assert!(auto_on(&c), "learned: stays on");
    }

    #[test]
    fn slow_outputs_are_told_by_name() {
        assert!(slow_output("Headphones (WH-1000XM4 Hands-Free AG Audio)"));
        assert!(slow_output("LG TV (NVIDIA High Definition Audio)"));
        assert!(slow_output("Galaxy Buds2 Pro"));
        assert!(!slow_output("Speakers (Realtek(R) Audio)"));
        assert_eq!(
            route_of("NUX", "Buds", "WASAPI shared"),
            "NUX -> Buds (WASAPI shared)"
        );
    }

    fn sample(notes: &[(usize, f64)], chords: &[(usize, f64)], sd: f64, seed: u64) -> Sample {
        let mut r = Rng(seed);
        let mut s = Sample::default();
        for &(n, m) in notes {
            (0..n).for_each(|_| s.push(m + r.normal(sd), false));
        }
        for &(n, m) in chords {
            (0..n).for_each(|_| s.push(m + r.normal(sd), true));
        }
        s
    }

    fn run(song: &str, io: f64, notes: usize, note_med: f64, chords: usize, chord_med: f64) -> RunTiming {
        RunTiming {
            song: song.into(),
            io,
            notes,
            note_med,
            chords,
            chord_med,
        }
    }

    #[test]
    fn a_run_needs_enough_steady_notes() {
        // the owner's dry take, 2026-12-16: single notes on time, chords 41 ms early, about 34 ms of spread
        let s = sample(&[(58, 0.001)], &[(100, -0.041)], 0.025, 3);
        let r = run_timing(&s, "bib", 0.004).unwrap();
        assert_eq!((r.notes, r.chords), (58, 100));
        assert!(
            (r.note_med - 0.001).abs() < 0.008 && (r.chord_med + 0.041).abs() < 0.008,
            "{r:?}"
        );
        // too few notes, or scattered past `RUN_SPREAD`: says nothing
        assert_eq!(run_timing(&sample(&[(29, 0.0)], &[], 0.01, 4), "x", 0.0), None);
        assert_eq!(run_timing(&sample(&[(60, 0.0)], &[], 0.12, 5), "x", 0.0), None);
    }

    #[test]
    fn single_notes_set_the_delay_and_chord_heavy_runs_wait_for_the_strum_gap() {
        // 26 ms early on single notes with the delay at +4 ms (input_offset -0.004): count plucks 26 ms later
        let notes = run("a", -0.004, 40, -0.026, 60, -0.060);
        assert!((run_target(&notes, None).unwrap() - 0.022).abs() < 1e-9);
        // a song of chords: no target until the player's strum gap is known, then its chords less the gap
        let chords = run("b", 0.0, 5, 0.0, 80, -0.060);
        assert_eq!(run_target(&chords, None), None);
        let gap = strum_gap(&[notes.clone(), run("c", 0.0, 15, -0.010, 15, -0.045)]).unwrap();
        assert!((gap + 0.0345).abs() < 1e-9, "{gap}"); // (the median of -34 and -35 ms)
        assert!((run_target(&chords, Some(gap)).unwrap() - 0.0255).abs() < 1e-9);
        // a run with too few of either says nothing either way
        assert_eq!(run_target(&run("d", 0.0, 12, 0.0, 12, 0.0), Some(gap)), None);
    }

    #[test]
    fn playing_offers_a_delay_after_one_song_then_when_songs_agree() {
        // a first song (or take) clearly off (`FIRST_SONG_MIN`): offered at once, and said to be this song's
        let mut runs = vec![run("bib", 0.0, 40, -0.030, 0, 0.0)];
        let l = learned_offer(&runs, 0.0, TAKE_MAX).unwrap();
        assert_eq!((l.target, l.runs, l.songs), (0.030, 1, 1));
        assert!(calibrated_words(&l, 0.0).contains("about 30 ms early"));
        runs.push(run("bib", 0.0, 40, -0.032, 0, 0.0));
        assert_eq!(
            learned_offer(&runs, 0.0, TAKE_MAX).map(|l| (l.runs, l.songs)),
            Some((2, 1))
        );
        // a second song agrees: offered, from the runs' median
        runs.push(run("tnt", 0.0, 40, -0.028, 0, 0.0));
        let l = learned_offer(&runs, 0.0, TAKE_MAX).unwrap();
        assert_eq!((l.target, l.runs, l.songs), (0.030, 3, 2));
        assert!(calibrated_words(&l, 0.0).contains("30 ms early"));
        // already set (within `OFFER_MIN`): nothing to offer
        assert_eq!(learned_offer(&runs, 0.025, TAKE_MAX), None);
        // the newest run disagrees: how you play now isn't settled, so no offer
        runs.push(run("fly", 0.0, 40, 0.020, 0, 0.0));
        assert_eq!(learned_offer(&runs, 0.0, TAKE_MAX), None);
        // a first song charted 40 ms out of sync set the delay; the next song, on time, doesn't agree with it, and
        // once a third agrees with that one, the delay is offered back
        let mut sync = vec![
            run("off", 0.0, 40, -0.040, 0, 0.0),
            run("ok1", 0.040, 40, 0.040, 0, 0.0),
        ];
        assert_eq!(learned_offer(&sync, 0.040, TAKE_MAX), None);
        sync.push(run("ok2", 0.040, 40, 0.039, 0, 0.0));
        assert_eq!(
            learned_offer(&sync, 0.040, TAKE_MAX).map(|l| l.target),
            Some(0.001)
        );
        // runs taken at another delay count from where they were played: +30 ms set, notes now on time
        let after = vec![
            run("bib", 0.0, 40, -0.030, 0, 0.0),
            run("tnt", 0.030, 40, 0.0, 0, 0.0),
        ];
        assert_eq!(
            learned_offer(&after, 0.0, TAKE_MAX).map(|l| l.target),
            Some(0.030)
        );
        // a first song only a little off waits for a second song to agree
        let small = vec![run("bib", 0.0, 40, -0.020, 0, 0.0)];
        assert_eq!(learned_offer(&small, 0.0, TAKE_MAX), None);
        assert_eq!(songs_heard(&small), 1);
        let small2 = vec![small[0].clone(), run("tnt", 0.0, 40, -0.018, 0, 0.0)];
        assert_eq!(
            learned_offer(&small2, 0.0, TAKE_MAX).map(|l| (l.target, l.songs)),
            Some((0.019, 2))
        );
        assert_eq!(songs_heard(&small2), SONGS_TO_AGREE);
        // set without asking, so within 50 ms on an ordinary output: 55 ms late sets 50 ms, and says so
        let late55 = vec![run("a", 0.0, 40, 0.055, 0, 0.0)];
        let l = learned_offer(&late55, 0.0, TAKE_MAX).unwrap();
        assert_eq!((l.target, l.heard), (-0.050, -0.055));
        let words = calibrated_words(&l, 0.0);
        assert!(
            words.contains("came 55 ms late") && words.contains("allows for 50 ms"),
            "{words}"
        );
        // already at the limit: nothing more to set
        assert_eq!(learned_offer(&late55, -0.050, TAKE_MAX), None);
        let late50 = vec![run("a", 0.0, 40, 0.050, 0, 0.0)];
        let l = learned_offer(&late50, 0.0, TAKE_MAX).unwrap();
        assert_eq!(l.target, -0.050);
        assert!(calibrated_words(&l, 0.0).ends_with("accounts for that."));
        // past the limit only on a slow output
        let far = vec![run("a", 0.0, 40, -0.2, 0, 0.0), run("b", 0.0, 40, -0.2, 0, 0.0)];
        assert_eq!(
            learned_offer(
                &far,
                0.0,
                learned_limit("Cable -> Speakers (WASAPI)", Bus::Unknown)
            )
            .map(|l| l.target),
            Some(0.050)
        );
        assert_eq!(
            learned_offer(
                &far,
                0.0,
                learned_limit("Cable -> TV (NVIDIA High Definition) (WASAPI)", Bus::Unknown)
            )
            .map(|l| l.target),
            Some(0.2)
        );
    }

    #[test]
    fn the_newest_songs_win_when_how_you_play_has_moved() {
        // the owner's runs, 2026-12-18: four songs from 0.6.0 (18-19 ms early, one 51), then, with the screen now
        // 70 ms earlier, Smoke on the Water 42.5 ms early. The newest disagrees with the median (19): one more says
        let mut runs = vec![
            run("boston", 0.0, 153, -0.0511, 321, -0.0272),
            run("acdc", 0.0, 252, -0.0183, 246, -0.0362),
            run("smoke", 0.0, 617, -0.0191, 0, 0.0),
            run("burnin", 0.019, 463, 0.0015, 167, -0.0231),
            run("smoke", 0.0, 457, -0.0425, 133, -0.0418),
        ];
        assert_eq!(learned_offer(&runs, 0.0, TAKE_MAX), None);
        assert!(matches!(verdict(&runs), Verdict::Differs(_)));
        assert!(matches!(
            decide(&runs, 0.0, TAKE_MAX, true, false),
            Some(TimingNote::Differs(_))
        ));
        // the same song again isn't a second opinion (its chart could be out of sync)
        let mut again = runs.clone();
        again.remove(0);
        again.push(run("smoke", 0.0, 450, -0.041, 130, -0.040));
        assert!(matches!(
            decide(&again, 0.0, TAKE_MAX, true, false),
            Some(TimingNote::Differs(_))
        ));
        // another song agreeing with it isn't enough (two could be one chart out of step and one song near it)
        runs.remove(0);
        runs.push(run("tnt", 0.0, 300, -0.041, 50, -0.070));
        assert_eq!(learned_offer(&runs, 0.0, TAKE_MAX), None);
        // a third song agreeing: the newest three win (within the 50 ms limit), and it's said
        runs.push(run("whisky", 0.0, 300, -0.042, 0, 0.0));
        match decide(&runs, 0.0, TAKE_MAX, true, false) {
            Some(TimingNote::Set { new, words, .. }) => {
                assert_eq!(new, 0.042);
                assert!(
                    words.contains("about 42 ms early") && words.ends_with("accounts for that."),
                    "{words}"
                );
            }
            other => panic!("{other:?}"),
        }
        // the newest disagreeing with them and the rest: still settling
        runs.push(run("fly", 0.0, 60, 0.010, 0, 0.0));
        assert!(matches!(verdict(&runs), Verdict::Differs(_)));
    }

    #[test]
    fn a_song_whose_chart_is_off_has_no_vote() {
        // the owner's runs, 2026-12-19: Smoke on the Water moved 60 ms late on purpose (three plays near -100),
        // a custom song near -63, and three official songs (-33, -52.5, -33)
        let runs = vec![
            run("boston", 0.037, 152, -0.0277, 322, -0.0028),
            run("boston", 0.037, 157, -0.0246, 323, -0.0056),
            run("smoke", 0.037, 460, -0.0674, 140, -0.0492),
            run("smoke", 0.037, 474, -0.0589, 141, -0.0418),
            run("smoke", 0.037, 487, -0.0624, 145, -0.0417),
            run("burnin", 0.037, 485, 0.0039, 163, -0.0052),
            run("rush", 0.037, 697, -0.0155, 210, -0.0213),
            run("whisky", 0.037, 985, 0.0039, 15, -0.0049),
        ];
        // Smoke on the Water is apart from the rest (its chart): it's offered a fix, and has no say on the latency;
        // without it the custom song is apart too (30 ms from the official songs), and has no say either
        assert!(song_off(&runs, "smoke").is_some_and(|d| d > 0.05));
        let official: Vec<RunTiming> = runs
            .iter()
            .filter(|r| r.song != "smoke" && r.song != "boston")
            .cloned()
            .collect();
        assert_eq!(verdict(&runs), verdict(&official));
        // Whiskey in the Jar agrees with Burnin' for You (-33), and -37 is within 15 ms of it: nothing to say
        // (it said "came out differently" while the two songs whose charts are off still voted)
        assert_eq!(decide(&runs, 0.037, TAKE_MAX, true, false), None);
        // a song that does come out apart says how far and which way
        let mut later = runs.clone();
        later.push(run("tnt", 0.037, 300, 0.030, 0, 0.0));
        match decide(&later, 0.037, TAKE_MAX, true, false) {
            Some(TimingNote::Differs(d)) => assert!(d < -0.02, "{d}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_song_is_offered_one_fix_then_called_uneven() {
        // the owner's custom song, 2026-12-19: fixed by 34 ms, it came out 30 ms apart from the official songs
        // again (-73 against -33, -52.5, -33). Its chart's timing is inconsistent: no second fix, and it says so
        let mut runs = vec![
            run("burnin", 0.037, 485, 0.0039, 163, -0.0052),
            run("rush", 0.037, 697, -0.0155, 210, -0.0213),
            run("whisky", 0.037, 985, 0.0039, 15, -0.0049),
            run("boston", 0.037, 157, -0.0361, 324, 0.0128),
        ];
        // one play after the fix: nothing yet
        assert_eq!(song_check(&runs, "boston", true), None);
        runs.push(run("boston", 0.037, 155, -0.034, 320, 0.010));
        assert_eq!(song_check(&runs, "boston", true), Some(SongCheck::Uneven));
        // not fixed before (moved by hand since, or the fix undone): offered
        assert!(matches!(song_check(&runs, "boston", false), Some(SongCheck::Offer(d)) if d > 0.025));
        // and its timing still has no say on the latency
        let official: Vec<RunTiming> = runs.iter().filter(|r| r.song != "boston").cloned().collect();
        assert_eq!(verdict(&runs), verdict(&official));
        assert!(UNEVEN_WORDS.contains("inconsistent timing") && !UNEVEN_WORDS.contains("chord"));
    }

    #[test]
    fn one_song_charted_out_of_step_never_moves_the_latency() {
        // the owner's ask, 2026-12-19: three songs charted in sync say 40 ms early (latency -40 set); a custom
        // song charted 45 ms late comes out 85 ms early, played and played again, with a song near it
        let good = [
            run("smoke", 0.040, 400, 0.0, 0, 0.0),
            run("burnin", 0.040, 400, -0.003, 0, 0.0),
            run("whisky", 0.040, 400, 0.002, 0, 0.0),
        ];
        let mut runs = good.to_vec();
        for k in 0..3 {
            runs.push(run("cdlc", 0.040, 200, -0.045 - 0.002 * k as f64, 0, 0.0));
            let note = decide(&runs, 0.040, TAKE_MAX, true, false);
            assert!(
                !matches!(note, Some(TimingNote::Set { .. })),
                "play {k}: {note:?}"
            );
        }
        // a song between them, near the custom one (the newest two would have paired): still nothing set
        runs.push(run("near", 0.040, 200, -0.035, 0, 0.0));
        let note = decide(&runs, 0.040, TAKE_MAX, true, false);
        assert!(!matches!(note, Some(TimingNote::Set { .. })), "{note:?}");
        // and the custom song is offered its own fix
        assert!(song_off(&runs, "cdlc").is_some_and(|d| d > 0.035));
    }

    #[test]
    fn a_song_played_again_is_one_vote() {
        // the owner's runs, 2026-12-19: two official songs (-37, -48 ms), then a custom chart twice (-65, -64 ms).
        // Counted run by run, the custom song's two plays pulled the median to 56 ms; one vote per song keeps it at
        // the official songs' 48, and the custom song stays apart (not quite far enough to blame its chart)
        let runs = vec![
            run("smoke", 0.0, 465, -0.0371, 140, -0.0415),
            run("burnin", 0.037, 469, -0.011, 168, -0.021),
            run("boston", 0.037, 152, -0.0277, 322, -0.0028),
            run("boston", 0.037, 150, -0.027, 320, -0.003),
        ];
        assert!(matches!(verdict(&runs), Verdict::Differs(_)));
        assert!(matches!(
            decide(&runs, 0.037, TAKE_MAX, true, false),
            Some(TimingNote::Differs(_))
        ));
        assert_eq!(song_off(&runs, "boston"), None);
        // the official songs alone agree, and -37 is within 15 ms of where they say: nothing to set
        assert_eq!(learned_offer(&runs[..2], 0.037, TAKE_MAX), None);
    }

    #[test]
    fn a_song_apart_from_your_others_is_its_chart() {
        // your songs agree on about 20 ms early; one custom song comes out 50 ms early, twice
        let mut runs = vec![
            run("acdc", 0.0, 200, -0.018, 0, 0.0),
            run("smoke", 0.0, 400, -0.020, 0, 0.0),
            run("cdlc", 0.0, 150, -0.050, 0, 0.0),
        ];
        // once isn't enough (it could be you, rushing a hard song)
        assert_eq!(song_off(&runs, "cdlc"), None);
        runs.push(run("cdlc", 0.0, 150, -0.048, 0, 0.0));
        // 30 ms earlier than your others (49 against 19): its notes are charted late, so they move 30 ms earlier
        let d = song_off(&runs, "cdlc").unwrap();
        assert!((d - 0.030).abs() < 1e-9, "{d}");
        let words = song_off_words(d);
        assert!(
            words.contains("30 ms behind its music") && words.contains("30 ms earlier"),
            "{words}"
        );
        assert!(song_off_words(-d).contains("ahead of its music"));
        assert!(song_fixed_words(0.0, -0.030).contains("30 ms earlier"));
        // your other songs say nothing about it, and nor does a song only a little apart
        assert_eq!(song_off(&runs, "acdc"), None);
        let near = vec![
            runs[0].clone(),
            runs[1].clone(),
            run("ok", 0.0, 150, -0.035, 0, 0.0),
            run("ok", 0.0, 150, -0.037, 0, 0.0),
        ];
        assert_eq!(song_off(&near, "ok"), None);
        // its two plays disagreeing, or too few other songs: nothing
        let unsure = vec![
            runs[0].clone(),
            runs[1].clone(),
            run("cdlc", 0.0, 150, -0.050, 0, 0.0),
            run("cdlc", 0.0, 150, -0.020, 0, 0.0),
        ];
        assert_eq!(song_off(&unsure, "cdlc"), None);
        assert_eq!(song_off(&runs[1..], "cdlc"), None);
        // fixing it forgets that song's runs (timed against the chart where it was), and keeps the others
        let mut cfg = qrs_library::Config::default();
        let route = route_of("in", "out", "System");
        for r in &runs {
            add_run(&mut cfg, &route, r.clone());
        }
        drop_song_runs(&mut cfg, &route, "cdlc");
        let left: Vec<String> = load_runs(&cfg, &route).into_iter().map(|r| r.song).collect();
        assert_eq!(left, ["acdc", "smoke"]);
        // the owner's test, 2026-12-19: Smoke on the Water moved 60 ms late on purpose and played twice (-104, -96
        // ms) beside Burnin' for You (-48) and a custom song played twice (-65, -62): that song is one vote, so
        // the others say -55, and the fix takes 45 of the 60 ms back (39 when it was two votes)
        let owner = vec![
            run("burnin", 0.037, 469, -0.011, 168, -0.021),
            run("boston", 0.037, 152, -0.0277, 322, -0.0028),
            run("boston", 0.037, 150, -0.0246, 320, -0.0056),
            run("smoke", 0.037, 465, -0.0674, 140, -0.0492),
            run("smoke", 0.037, 460, -0.0589, 140, -0.050),
        ];
        let d = song_off(&owner, "smoke").unwrap();
        assert!((d - 0.045).abs() < 1e-9, "{d}");
    }

    #[test]
    fn auto_calibrate_sets_says_learning_or_stays_quiet() {
        // a first song 34 ms late: set at once, with words for the results card
        let late = vec![run("bib", 0.0, 40, 0.034, 0, 0.0)];
        match decide(&late, 0.0, TAKE_MAX, true, false) {
            Some(TimingNote::Set {
                old,
                new,
                words,
                undone,
            }) => {
                assert_eq!((old, new, undone), (0.0, -0.034, false));
                assert!(words.contains("about 34 ms late"), "{words}");
            }
            other => panic!("{other:?}"),
        }
        // a first song a little off: learning, 1 of 2
        let small = vec![run("bib", 0.0, 40, -0.020, 0, 0.0)];
        assert_eq!(
            decide(&small, 0.0, TAKE_MAX, true, false),
            Some(TimingNote::Learning(1))
        );
        // two songs on time: nothing to say
        let fine = vec![
            run("a", 0.0, 40, 0.002, 0, 0.0),
            run("b", 0.0, 40, -0.003, 0, 0.0),
        ];
        assert_eq!(decide(&fine, 0.0, TAKE_MAX, true, false), None);
        // set by hand (Auto calibrate off): nothing set or said, however far off
        assert_eq!(decide(&late, 0.0, TAKE_MAX, false, false), None);
        // after an Undo, one song alone doesn't set it again; two songs that agree do
        assert_eq!(
            decide(&late, 0.0, TAKE_MAX, true, true),
            Some(TimingNote::Learning(1))
        );
        let two = vec![late[0].clone(), run("tnt", 0.0, 40, 0.036, 0, 0.0)];
        assert!(matches!(
            decide(&two, 0.0, TAKE_MAX, true, true),
            Some(TimingNote::Set { .. })
        ));
        // a chord-heavy first song with no strum gap known yet can't say anything
        let chords = vec![run("c", 0.0, 5, 0.0, 80, -0.060)];
        assert_eq!(decide(&chords, 0.0, TAKE_MAX, true, false), None);
        // an Undo forgets the runs
        let mut cfg = qrs_library::Config::default();
        let route = route_of("in", "out", "System");
        add_run(&mut cfg, &route, late[0].clone());
        clear_runs(&mut cfg);
        assert!(load_runs(&cfg, &route).is_empty());
        assert!(auto_on(&cfg));
    }

    #[test]
    fn runs_are_kept_per_route_the_last_eight_two_a_song() {
        let mut cfg = qrs_library::Config::default();
        let route = route_of("KATANA", "Speakers", "System");
        for i in 0..10 {
            add_run(
                &mut cfg,
                &route,
                run(&format!("s{i}"), -0.022, 40, -0.0031, 60, -0.0409),
            );
        }
        let runs = load_runs(&cfg, &route);
        assert_eq!(runs.len(), RUNS_KEPT);
        assert_eq!(runs[0].song, "s2");
        let r = &runs[7];
        assert_eq!((r.song.as_str(), r.notes, r.chords), ("s9", 40, 60));
        // (kept to 0.1 ms)
        assert!(
            (r.io + 0.022).abs() < 1e-9
                && (r.note_med + 0.0031).abs() < 1e-9
                && (r.chord_med + 0.0409).abs() < 1e-9
        );
        // one song played again and again keeps its newest two, and the other songs stay
        for _ in 0..4 {
            add_run(&mut cfg, &route, run("smoke", 0.0, 40, -0.060, 0, 0.0));
        }
        let runs = load_runs(&cfg, &route);
        assert_eq!(runs.iter().filter(|r| r.song == "smoke").count(), SONG_RUNS_KEPT);
        assert_eq!(runs.len(), RUNS_KEPT);
        assert_eq!(runs[0].song, "s4");
        // another route starts afresh
        assert!(load_runs(&cfg, &route_of("Cable", "Speakers", "System")).is_empty());
        assert_eq!(
            add_run(&mut cfg, "other", run("x", 0.0, 40, 0.0, 0, 0.0)).len(),
            1
        );
    }
}
