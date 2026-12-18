//! The timing tool's maths (P36.1, D95; new code, no Python source; the setup review's "proposed timing step"):
//! plucks against clicks, a robust estimate of how late they land, whether to trust it, and what to set.
//!
//! The three offsets (config.json, seconds):
//! - `input_offset` (shown as the Guitar / Bass delay, -input_offset, D132): the scorer counts a pluck heard at song time `st` at `st - av_offset +
//!   input_offset` (`chart_pluck`); + counts your playing later.
//! - `display_offset` (Screen): the picture only, `draw_now = position - av_offset + display_offset`; + draws the
//!   notes that much further on (a screen that lags).
//! - `av_offset` (Chart sync): a chart against its own music. The timing tool never sets it.
//!
//! Guitar timing: strum on each click. The clicks are audio, heard on the jam's clock (the engine stamps output
//! blocks with when they're heard and input with when it was played, so device latency it knows of is already out);
//! each pluck's residual is `pluck - click`. What's left is unreported latency + the detector's bias + your feel,
//! and `input_offset = -median` makes your hits count where you feel them. Screen timing: no sound, strum as each
//! gem crosses the line; `display_offset += m_screen - m_guitar` (the feel and the detector cancel).

use serde_json::{Value, json};

/// The timing tool or the note check is reading the plucks (P36.2): an open song (paused under Settings) leaves them
/// to it. Set and cleared by the tool's run (cleared when it's dropped, however the setup is left).
static ONSETS_HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn onsets_held() -> bool {
    ONSETS_HELD.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn hold_onsets(on: bool) {
    ONSETS_HELD.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The click's tempo (bpm), the count-in and the clicks that count.
pub const BPM: f64 = 100.0;
pub const COUNT_IN: usize = 4;
/// The fewest strums a run counts (it goes on from here until the estimate is good enough, up to `MAX_SCORED`).
pub const SCORED: usize = 16;
/// The most clicks a run goes on for: at 100 bpm about 25 seconds after the count-in.
pub const MAX_SCORED: usize = 42;
/// Clicks that must be hit, of `SCORED`.
pub const NEED: usize = 12;
/// The estimate's 95% interval (the median's: 1.96 x 1.253 x spread / √n) must be within this (s): a 25 ms spread over
/// 16 strums gives ±15 ms, a 40 ms one ±25 ms. Twenty is a fifth of the scorer's perfect window (D95): it was ten,
/// which needed a spread under about 16 ms over 15 notes, tighter than players keep in a song (30-45 ms), so
/// players were turned away again and again, and only a lucky, unusually even run (often one steady habit of
/// playing ahead of or behind the click) was ever accepted.
pub const MAX_CI: f64 = 0.020;
/// A measured offset beyond this (s) is not set by itself: no ordinary device delays a guitar's signal by that much
/// after the engine has taken off what the driver reports, so it is more likely how the run was played (reading
/// the tab ahead of the click, say) than the setup, and a song would score it wrongly (a take of 31 s was 150 ms
/// late after a run of -116 ms set the delay). Forty: players rush a bare click by 30-100 ms (the owner's runs, -60 to
/// -100 ms, and another guitarist's -47 and -48, while their songs were on time), and an ordinary setup hides little
/// past what its driver reports; at sixty a run 48 ms ahead was set, and songs then scored 48 ms late.
pub const SANE_OFFSET: f64 = 0.040;
/// A screen run's result beyond this (s: the screen's own share, what is left of the strums' offset on the dots after
/// the player's own timing on the clicks is taken off) is not set by itself: a screen that lags this much is rare, and
/// most often the dots were struck to the beat of the song's habit, or the guitar's own timing (run 1) is out.
pub const SCREEN_SANE: f64 = 0.120;
/// The offsets' ranges (s).
pub const GUITAR_RANGE: (f64, f64) = (-0.25, 0.25);
pub const SCREEN_RANGE: (f64, f64) = (-0.05, 0.25);

/// How far a measured offset may be before it is held back, on this route ("input -> output (mode)"): a slow output
/// (Bluetooth, a TV: `slow_output`) really does add a delay no driver reports, so it may be as large as the range.
pub fn offset_limit(route: &str) -> f64 {
    if slow_output(route) {
        GUITAR_RANGE.1
    } else {
        SANE_OFFSET
    }
}

/// The click period (s).
pub fn period() -> f64 {
    60.0 / BPM
}

/// The click times (s from the first click of the count-in): `COUNT_IN + SCORED` of them; the first `COUNT_IN`
/// don't count.
pub fn clicks() -> Vec<f64> {
    clicks_to(SCORED)
}

/// The click times for a run of up to `scored` clicks that count.
pub fn clicks_to(scored: usize) -> Vec<f64> {
    (0..COUNT_IN + scored).map(|k| k as f64 * period()).collect()
}

/// A pluck further than this from its click is a stray, not a late or early hit (s): under half a period, so a
/// big offset can't wrap round to the next click.
pub fn window(t: f64) -> f64 {
    0.25f64.min(t / 2.0 - 0.05)
}

/// The plucks matched to clicks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Matched {
    /// The first pluck's residual (pluck - click, s) per click hit.
    pub residuals: Vec<f64>,
    /// Which scored click (0 = the first after the count-in) each of those residuals is of.
    pub hit_clicks: Vec<usize>,
    /// Plucks after the first on the same click.
    pub doubles: usize,
    /// Plucks near no click (or in the count-in).
    pub strays: usize,
}

/// Match plucks (s, any order) to `clicks` (sorted), skipping the first `skip` clicks (the count-in).
pub fn match_plucks(clicks: &[f64], plucks: &[f64], skip: usize) -> Matched {
    let mut m = Matched::default();
    if clicks.len() < 2 {
        return m;
    }
    let t = clicks[1] - clicks[0];
    let w = window(t);
    let mut ps: Vec<f64> = plucks.iter().copied().filter(|p| p.is_finite()).collect();
    ps.sort_by(f64::total_cmp);
    let mut taken = vec![false; clicks.len()];
    for p in ps {
        // the nearest click
        let i = clicks.partition_point(|c| *c < p);
        let k = [i.checked_sub(1), (i < clicks.len()).then_some(i)]
            .into_iter()
            .flatten()
            .min_by(|a, b| (clicks[*a] - p).abs().total_cmp(&(clicks[*b] - p).abs()));
        let Some(k) = k else { continue };
        let r = p - clicks[k];
        if r.abs() >= w || k < skip {
            m.strays += 1;
        } else if taken[k] {
            m.doubles += 1;
        } else {
            taken[k] = true;
            m.residuals.push(r);
            m.hit_clicks.push(k - skip);
        }
    }
    m
}

/// The median of `v` (0 for none).
pub fn median_of(v: &[f64]) -> f64 {
    median(v)
}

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

/// A robust estimate of a set of residuals.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fit {
    /// The median residual (s; + late) and the spread (s).
    pub offset: f64,
    pub spread: f64,
    /// Residuals kept, and dropped as outliers.
    pub n: usize,
    pub outliers: usize,
    /// The estimate's 95% interval (s, ±): 1.96 x 1.253 x spread / √n (the median's standard error).
    pub ci: f64,
}

/// Median and spread, outliers (over max(3 spread, 60 ms) off) dropped, then again on the rest.
pub fn fit(residuals: &[f64]) -> Fit {
    if residuals.is_empty() {
        return Fit::default();
    }
    let m0 = median(residuals);
    let s0 = spread(residuals, m0);
    let lim = (3.0 * s0).max(0.06);
    let kept: Vec<f64> = residuals
        .iter()
        .copied()
        .filter(|r| (r - m0).abs() <= lim)
        .collect();
    let m = median(&kept);
    let s = spread(&kept, m);
    let n = kept.len();
    Fit {
        offset: m,
        spread: s,
        n,
        outliers: residuals.len() - n,
        ci: 1.96 * 1.253 * s / (n.max(1) as f64).sqrt(),
    }
}

/// Why a run can't be trusted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Too few clicks hit (n of `SCORED`).
    Missed,
    /// The strums too far apart to say where they land.
    Scattered,
    /// Steady, but further off than a setup's delay can be (`SANE_OFFSET`): not set by itself.
    TooFar,
}

/// What to say when a steady run is further off than the route's limit (`offset_limit`): `offset` is its median (s, + late).
pub fn too_far_words(offset: f64) -> String {
    let ms = (offset * 1000.0).abs().round();
    if offset < 0.0 {
        // (ahead: never a device, which can only make you late; players rush a bare click)
        format!(
            "You played about {ms:.0} ms ahead of the beat. Most players rush a bare click by 30-100 ms, so your \
             delay is left as it was: quickRS learns your real timing from the songs you play and will offer the \
             right delay."
        )
    } else {
        format!(
            "You played about {ms:.0} ms behind the beat: more than a setup normally delays you, so your delay is left \
             as it was. quickRS learns your real timing from the songs you play and will offer the right delay. If \
             your setup really is that slow (Bluetooth, a TV), set the delay by hand in Fine-tune."
        )
    }
}

/// A run's result.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub fit: Fit,
    pub doubles: usize,
    pub strays: usize,
    /// Every strum's offset (s, + late: the first on each click it hit, in order), as measured.
    pub residuals: Vec<f64>,
    /// None: trusted.
    pub problem: Option<Problem>,
    /// The clicks it scored (at least `SCORED`; a run goes on to `MAX_SCORED`), for "n of these".
    pub clicks: usize,
}

impl Run {
    pub fn ok(&self) -> bool {
        self.problem.is_none()
    }

    /// What it says, in a line (the result's words), for the guitar run (strum on the clicks).
    #[cfg(test)] // (the app says `words_for` / `measure_for`)
    pub fn words(&self) -> String {
        self.words_for(false)
    }

    /// `words`, for the run `screen` (strum as each dot fills the ring: silent, so no clicks to say anything about).
    pub fn words_for(&self, screen: bool) -> String {
        let ms = (self.fit.offset * 1000.0).round();
        let dir = if ms >= 0.0 { "late" } else { "early" };
        let (things, on) = if screen {
            ("dots", "as each dot fills the ring")
        } else {
            ("clicks", "on every click")
        };
        match self.problem {
            None => format!(
                "Your strums landed {:.0} ms {dir} on average (±{:.0} ms; {} strums, {:.0} ms apart).",
                ms.abs(),
                (self.fit.ci * 1000.0).max(1.0),
                self.fit.n,
                self.fit.spread * 1000.0
            ),
            Some(Problem::Missed) if self.doubles >= 3 => format!(
                "Only {} of {} {things} counted, and {} strums counted twice: lower the note sensitivity (Settings > Sound), then try again.",
                self.fit.n, self.clicks, self.doubles
            ),
            Some(Problem::Missed) => format!(
                "Only {} of {} {things} heard a strum. Strum a little harder, {on}, or raise the note sensitivity (Settings > Sound), then try again.",
                self.fit.n, self.clicks
            ),
            Some(Problem::Scattered) => format!(
                "The strums were spread too widely to tell ({:.0} ms apart). Strum short and muted, {}, and try again.",
                self.fit.spread * 1000.0,
                if screen {
                    "the moment each dot fills the ring"
                } else {
                    "right on the click"
                }
            ),
            Some(Problem::TooFar) => too_far_words(self.fit.offset),
        }
    }
}

/// What to say when a screen run says the screen lags (+) or runs ahead of (-) the sound by more than `SCREEN_SANE`:
/// `rest` is the screen's share (s).
pub fn screen_too_far_words(rest: f64) -> String {
    let ms = (rest * 1000.0).abs().round();
    let dir = if rest >= 0.0 { "behind" } else { "ahead of" };
    format!(
        "Your screen looks about {ms:.0} ms {dir} the sound: more than a screen usually is, so Screen is left as \
         it was. Strum the moment each dot fills the ring (the clicks are silent here) and try again; if it is \
         really that far off, set Screen by hand in Fine-tune."
    )
}

// -- a run under way: what it says, and when it has enough ---------------------------------------------------------

/// What a run says while the strums come in. Never about early or late: a player told that starts to correct it,
/// and the calibration would then measure the correction and not the setup. Only how steady the strums are and how
/// many more it needs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Say {
    Listening,
    /// Three clicks in a row with no strum.
    Missing,
    /// About this many more strums.
    Good(usize),
    LockingIn,
    Uneven,
    Drifting,
    Erratic,
}

/// How a run ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Enough strums, steady and precise enough: judge it now.
    Accept,
    /// Too uneven to ever be precise enough in `MAX_SCORED` clicks: stop and say so (it would only waste time).
    Erratic,
    /// The clicks ran out, or too few strums came: judge it as it stands.
    Out,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Track {
    pub say: Say,
    pub verdict: Option<Verdict>,
    /// Strums counted so far, and about how many it will take (at least `SCORED`, at most `MAX_SCORED`).
    pub n: usize,
    pub total: usize,
    pub spread: f64,
}

/// A spread (s) this wide after 12 strums ends the run.
pub const ERRATIC_SPREAD: f64 = 0.080;
/// Beyond this (s) the strums are called a bit uneven (and the run still goes on).
pub const UNEVEN_SPREAD: f64 = 0.060;

/// Whether the latest strums sit away from the earlier ones (a tiring or speeding player): the median of the last 6
/// against the rest, further than 30 ms and further than 3 standard errors.
fn drifting(res: &[f64], spread: f64) -> bool {
    let n = res.len();
    if n < 12 {
        return false;
    }
    let (before, recent) = res.split_at(n - 6);
    let se = spread * 1.25 * (1.0 / 6.0 + 1.0 / before.len() as f64).sqrt();
    (median(recent) - median(before)).abs() > (3.0 * se).max(0.030)
}

/// The run so far: `res` the strums' offsets in order, `hits` the click each is of, `passed` how many scored clicks
/// are over. What it says, and whether it is done.
pub fn track(res: &[f64], hits: &[usize], passed: usize) -> Track {
    let n = res.len();
    let f = fit(res);
    let miss_run = match hits.last() {
        Some(&k) => passed.saturating_sub(k + 1),
        None => passed,
    };
    let need = if n >= 4 {
        ((1.96 * 1.253 * f.spread / MAX_CI).powi(2)).ceil() as usize
    } else {
        SCORED
    };
    let total = need.clamp(SCORED, MAX_SCORED).max(n);
    // (the estimate has stopped moving: without the last 4 strums it is within 10 ms)
    let settled = n < 5 || (fit(&res[..n - 4]).offset - f.offset).abs() < 0.010;
    let drift = drifting(res, f.spread);
    let (say, mut verdict) = if n >= SCORED && f.ci <= MAX_CI && settled && !drift {
        (Say::LockingIn, Some(Verdict::Accept))
    } else if (n >= 12 && f.spread > ERRATIC_SPREAD) || (n >= SCORED && need > MAX_SCORED) {
        (Say::Erratic, Some(Verdict::Erratic))
    } else if miss_run >= 3 {
        (Say::Missing, None)
    } else if n < 6 {
        (Say::Listening, None)
    } else if drift {
        (Say::Drifting, None)
    } else if f.spread > UNEVEN_SPREAD {
        (Say::Uneven, None)
    } else if total > n {
        (Say::Good(total - n), None)
    } else {
        (Say::LockingIn, None)
    };
    if verdict.is_none() && (passed >= MAX_SCORED || (passed >= 24 && n < 10)) {
        verdict = Some(Verdict::Out);
    }
    Track {
        say,
        verdict,
        n,
        total,
        spread: f.spread,
    }
}

impl Say {
    /// The words (`screen`: the run is silent, the strums are to the dots).
    pub fn words(self, screen: bool) -> String {
        match self {
            Say::Listening => "Listening…".into(),
            Say::Missing => {
                if screen {
                    "Strum with every dot.".into()
                } else {
                    "Strum on every click.".into()
                }
            }
            Say::Good(more) if more >= 2 => format!("Good timing! About {more} more."),
            Say::Good(_) => "Good timing! Almost there.".into(),
            Say::LockingIn => "Locking in…".into(),
            Say::Uneven => "A little uneven: short and steady, keep going.".into(),
            Say::Drifting => "Your timing is drifting…".into(),
            Say::Erratic => "Timing too erratic to pin down: try again.".into(),
        }
    }
}

/// Plucks against clicks: the estimate, and whether it's trusted (at least `NEED` clicks hit, its interval within
/// `MAX_CI`, its size within `SANE_OFFSET`).
#[cfg(test)] // (the app says `words_for` / `measure_for`)
pub fn measure(clicks: &[f64], plucks: &[f64], skip: usize) -> Run {
    measure_for(clicks, plucks, skip, SANE_OFFSET)
}

/// `measure`, with the size limit of the route (`offset_limit`).
pub fn measure_for(clicks: &[f64], plucks: &[f64], skip: usize, limit: f64) -> Run {
    let m = match_plucks(clicks, plucks, skip);
    let f = fit(&m.residuals);
    let problem = if f.n < NEED {
        Some(Problem::Missed)
    } else if f.ci > MAX_CI {
        Some(Problem::Scattered)
    } else if f.offset.abs() > limit {
        Some(Problem::TooFar)
    } else {
        None
    };
    Run {
        fit: f,
        doubles: m.doubles,
        strays: m.strays,
        residuals: m.residuals,
        problem,
        clicks: clicks.len().saturating_sub(skip),
    }
}

/// Round to 1 ms.
pub fn ms_round(s: f64) -> f64 {
    (s * 1000.0).round() / 1000.0
}

/// Your hits after a guitar run: the plucks land `m` late, so count them `m` earlier (absolute: what the run
/// measured excludes the old `input_offset`).
pub fn guitar_offset(m: f64) -> f64 {
    ms_round((-m).clamp(GUITAR_RANGE.0, GUITAR_RANGE.1))
}

/// The screen's offset after a screen run (`m_screen`, drawn with `old` in place), against how the player's notes
/// land on the sound (`m_guitar`: -`input_offset`, the Guitar delay in use).
pub fn screen_offset(old: f64, m_screen: f64, m_guitar: f64) -> f64 {
    ms_round((old + m_screen - m_guitar).clamp(SCREEN_RANGE.0, SCREEN_RANGE.1))
}

/// When the scorer counts a pluck heard at song time `st` (chart time; `player/mod.rs`'s feed).
pub fn chart_pluck(st: f64, av: f64, io: f64) -> f64 {
    st - av + io
}

/// The chart time the picture shows at song position `pos` (the player's draw).
pub fn draw_now(pos: f64, av: f64, disp: f64) -> f64 {
    pos - av + disp
}

// -- what was measured, and on what ------------------------------------------------------------------------------

/// config.json `timing_cal`: the last run, and the devices it was measured on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    /// "input name -> output name (mode)".
    pub route: String,
    /// Seconds since 1970.
    pub at: f64,
    pub guitar_ms: Option<f64>,
    pub spread_ms: Option<f64>,
    pub n: Option<usize>,
    pub screen_ms: Option<f64>,
}

pub const KEY: &str = "timing_cal";

impl Record {
    pub fn load(cfg: &qrs_library::Config) -> Option<Record> {
        let v = cfg.get(KEY)?;
        let f = |k: &str| v.get(k).and_then(Value::as_f64);
        Some(Record {
            route: v.get("route").and_then(Value::as_str).unwrap_or("").to_string(),
            at: f("measured_at").unwrap_or(0.0),
            guitar_ms: f("m_a"),
            spread_ms: f("s_a"),
            n: v.get("n_a").and_then(Value::as_u64).map(|n| n as usize),
            screen_ms: f("m_v"),
        })
    }

    pub fn save(&self, cfg: &mut qrs_library::Config) {
        let mut v = json!({"route": self.route, "measured_at": self.at.round()});
        for (k, x) in [
            ("m_a", self.guitar_ms),
            ("s_a", self.spread_ms),
            ("m_v", self.screen_ms),
        ] {
            if let Some(x) = x {
                v[k] = json!((x * 10.0).round() / 10.0);
            }
        }
        if let Some(n) = self.n {
            v["n_a"] = json!(n);
        }
        cfg.set(KEY, v);
    }
}

/// Whether timing measured on `saved` should be checked again on `now` (another input or output device, or the
/// output mode; a buffer's own latency is reported and allowed for, so it isn't part of a route).
pub fn timing_stale(saved: &str, now: &str) -> bool {
    !saved.is_empty() && !now.is_empty() && saved != now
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

/// The route as `Record` keeps it.
pub fn route_of(input: &str, output: &str, mode: &str) -> String {
    format!("{input} -> {output} ({mode})")
}

// -- the delay learned from playing (the results card and the take card) ----------------------------------------
//
// Every note the live scorer credits while a song plays at 1.0x (a whole song, a stretch, a loop, a take) is timed:
// pluck - note. A visit to a song's part is one `RunTiming`; config.json `timing_runs` keeps the last `RUNS_KEPT`
// of them per route. A first song (or take) sets the delay at once when it's clearly off (`FIRST_SONG_MIN`: a player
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
pub const RUNS_KEPT: usize = 5;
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
/// The most `input_offset` playing may offer (s): more is more likely a chart out of sync, or a bad pass, than the
/// guitar; a slow output (`slow_output`) may go to `GUITAR_RANGE`.
pub const TAKE_MAX: f64 = 0.120;
pub const RUNS_KEY: &str = "timing_runs";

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
    /// The `input_offset` to set (s).
    pub target: f64,
    /// The runs that agree on it, and the songs they were.
    pub runs: usize,
    pub songs: usize,
}

/// The delay playing says to set, offered when it differs from `io` (the one in use) by `OFFER_MIN` or more and is
/// within `limit` (`TAKE_MAX`, or `GUITAR_RANGE` on a slow output). While the kept runs are all of one song (a first
/// song or take): that song's runs, the newest within `AGREE` of their median, and only when `FIRST_SONG_MIN` or more
/// from `io` (less waits for a second song).
/// Once two songs or more are kept: the median of the runs' targets, with runs of two songs or more within `AGREE` of
/// it and the newest among them (an offer says how you play now). So a song charted out of sync can move the delay
/// once, and the next songs, which won't agree with it, offer it back.
pub fn learned_offer(runs: &[RunTiming], io: f64, limit: f64) -> Option<Learned> {
    let gap = strum_gap(runs);
    let targets: Vec<(usize, f64)> = runs
        .iter()
        .enumerate()
        .filter_map(|(i, r)| run_target(r, gap).map(|t| (i, t)))
        .collect();
    let newest = runs.len().checked_sub(1)?;
    if targets.last().map(|t| t.0) != Some(newest) {
        return None;
    }
    let one_song = targets.iter().all(|t| runs[t.0].song == runs[newest].song);
    let m = median(&targets.iter().map(|t| t.1).collect::<Vec<_>>());
    let agree: Vec<usize> = targets
        .iter()
        .filter(|t| (t.1 - m).abs() <= AGREE)
        .map(|t| t.0)
        .collect();
    if !agree.contains(&newest) {
        return None;
    }
    let mut songs: Vec<&str> = agree.iter().map(|&i| runs[i].song.as_str()).collect();
    songs.sort_unstable();
    songs.dedup();
    if !one_song && (agree.len() < 2 || songs.len() < 2) {
        return None;
    }
    let target = ms_round(m);
    let least = if one_song { FIRST_SONG_MIN } else { OFFER_MIN };
    ((target - io).abs() >= least - 1e-9 && target.abs() <= limit).then_some(Learned {
        target,
        runs: agree.len(),
        songs: songs.len(),
    })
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
pub fn learned_limit(route: &str) -> f64 {
    if slow_output(route) {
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
}

/// After a song: what Auto calibrate does with the kept runs (`io` the delay in use, `limit` the route's). None with
/// it off (a delay set by hand: nothing is said or set), or when there's nothing to say.
pub fn decide(runs: &[RunTiming], io: f64, limit: f64, auto: bool) -> Option<TimingNote> {
    if !auto {
        return None;
    }
    if let Some(l) = learned_offer(runs, io, limit) {
        return Some(TimingNote::Set {
            old: io,
            new: l.target,
            words: calibrated_words(&l, io),
            undone: false,
        });
    }
    let n = songs_heard(runs);
    (1..SONGS_TO_AGREE)
        .contains(&n)
        .then_some(TimingNote::Learning(n))
}

/// The results card's line when Auto calibrate set the delay.
pub fn calibrated_words(l: &Learned, io: f64) -> String {
    let d = l.target - io; // + : count plucks later: they came early
    let (ms, way) = ((d * 1000.0).abs(), if d > 0.0 { "early" } else { "late" });
    format!(
        "Timing calibrated to your setup: your notes came about {ms:.0} ms {way}, so quickRS now accounts for that."
    )
}

/// Forget the kept runs (an Undo: learning starts again from the next song).
pub fn clear_runs(cfg: &mut qrs_library::Config) {
    cfg.set(RUNS_KEY, Value::Null);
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

/// Add a run to the route's kept runs (the oldest dropped past `RUNS_KEPT`) and save them; returns them, oldest first.
pub fn add_run(cfg: &mut qrs_library::Config, route: &str, run: RunTiming) -> Vec<RunTiming> {
    let mut runs = load_runs(cfg, route);
    runs.push(run);
    let cut = runs.len().saturating_sub(RUNS_KEPT);
    runs.drain(..cut);
    let r1 = |s: f64| (s * 10_000.0).round() / 10.0;
    let a: Vec<Value> = runs
        .iter()
        .map(|r| {
            json!({"song": r.song, "io_ms": r1(r.io), "notes": r.notes, "note_ms": r1(r.note_med),
                   "chords": r.chords, "chord_ms": r1(r.chord_med)})
        })
        .collect();
    cfg.set(RUNS_KEY, json!({"route": route, "runs": a}));
    runs
}

// -- the note check's diagnosis (P1.3) ---------------------------------------------------------------------------

/// One note of the note check, as it was played.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoteResult {
    /// The note expected (MIDI; the lowest of a chord).
    pub expected: i32,
    /// The first pluck in its window (pluck - note, s), None: no pluck counted.
    pub dt: Option<f64>,
    /// Plucks counted in its window.
    pub plucks: usize,
    /// The pitch heard around it (MIDI, fractional), if any.
    pub heard: Option<f64>,
    /// The loudest level around it was under the pluck threshold, but within 10 dB of it.
    pub soft: bool,
}

/// What the note check says about the misses.
#[derive(Clone, Debug, PartialEq)]
pub enum Diagnosis {
    /// Every note heard on time and in tune.
    AllGood,
    /// Nothing heard at all.
    Nothing,
    /// Played, but under the pluck threshold.
    Sensitivity,
    /// A note heard as another: (expected, heard).
    Tuning(i32, f64),
    /// Each note counted twice.
    TooSensitive,
    /// Every pluck the same way off (s, + late): the setup's latency, Apply is `-offset`.
    Offset(f64),
    /// Detection and latency fine; the timing varies note to note.
    Player,
}

// (the note check's own lines; since P38.4 the play-along words its result itself, `playcheck::notes_words`)
#[cfg(test)]
impl Diagnosis {
    /// The line it says.
    pub fn words(&self, bass: bool) -> String {
        let name = |m: f64| qrs_analysis::pitch::note_label(m);
        match self {
            Diagnosis::AllGood => "Every note heard, in tune and on time: quickRS hears you well.".into(),
            Diagnosis::Nothing => {
                "Nothing was heard: check the input (step 1) and play each note as it reaches \
                                   the line."
                    .into()
            }
            Diagnosis::Sensitivity => format!(
                "Played too softly for the note sensitivity: your {} was heard, just under it. Raise Note \
                 sensitivity (back at Your input settings, or Settings > Sound).",
                if bass { "bass" } else { "guitar" }
            ),
            Diagnosis::Tuning(e, h) => {
                let cents = ((h - h.round()) * 100.0).round();
                format!(
                    "Heard {} ({cents:+.0} cents) for {}: check the tuning or the string.",
                    name(h.round()),
                    name(*e as f64)
                )
            }
            Diagnosis::TooSensitive => {
                "Each note counted twice: the note sensitivity is too high, or the input \
                                        is noisy. Lower Note sensitivity a little."
                    .into()
            }
            // (it only reports: the Timing step after it measures the delay and sets it, D132)
            Diagnosis::Offset(o) => format!(
                "Your notes land {:.0} ms {} every time: that's your setup's delay, not you. The next step, \
                 Timing, measures it and sets {} delay.",
                (o * 1000.0).abs(),
                if *o > 0.0 { "late" } else { "early" },
                if bass { "Bass" } else { "Guitar" }
            ),
            Diagnosis::Player => "Detection and latency look fine; the timing varies note to note, which is \
                                  practice."
                .into(),
        }
    }
}

/// The diagnosis of a note check: the first that fits of nothing heard, too soft, doubles, a wrong pitch, a
/// steady offset (6 of 8 the same way, the median over 20 ms), a spread over 35 ms, else all good.
pub fn diagnose(notes: &[NoteResult]) -> Diagnosis {
    let played: Vec<&NoteResult> = notes.iter().filter(|n| n.plucks > 0).collect();
    if played.is_empty() && !notes.iter().any(|n| n.soft || n.heard.is_some()) {
        return Diagnosis::Nothing;
    }
    let missed_soft = notes.iter().filter(|n| n.plucks == 0 && n.soft).count();
    if missed_soft >= 2 || (played.is_empty() && missed_soft > 0) {
        return Diagnosis::Sensitivity;
    }
    if notes.iter().filter(|n| n.plucks >= 2).count() * 2 >= notes.len().max(1) {
        return Diagnosis::TooSensitive;
    }
    // a different note (over 40 cents off; an octave either way is the same note to the scorer)
    for n in notes {
        if let Some(h) = n.heard {
            let d = h - n.expected as f64;
            let d12 = d - 12.0 * (d / 12.0).round();
            if d12.abs() > 0.4 {
                return Diagnosis::Tuning(n.expected, h);
            }
        }
    }
    let dts: Vec<f64> = played.iter().filter_map(|n| n.dt).collect();
    if dts.len() >= 4 {
        let m = median(&dts);
        let same = dts.iter().filter(|d| d.signum() == m.signum()).count();
        let need = (notes.len() * 3).div_ceil(4).min(dts.len());
        if same >= need && m.abs() > 0.020 {
            return Diagnosis::Offset(m);
        }
        if spread(&dts, m) > 0.035 {
            return Diagnosis::Player;
        }
    }
    if played.len() < notes.len() {
        // (missed ones not soft: the player, most likely)
        return Diagnosis::Player;
    }
    Diagnosis::AllGood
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

    fn plucks(off: f64, sd: f64, seed: u64) -> Vec<f64> {
        let mut r = Rng(seed);
        clicks().iter().map(|c| c + off + r.normal(sd)).collect()
    }

    #[test]
    fn a_steady_late_strummer_is_measured() {
        for seed in 1..6 {
            let run = measure(&clicks(), &plucks(0.023, 0.012, seed), COUNT_IN);
            assert!(run.ok(), "{run:?}");
            assert!((run.fit.offset - 0.023).abs() < 0.008, "{}", run.fit.offset);
            assert_eq!(run.fit.n, SCORED);
            assert_eq!(run.strays, COUNT_IN); // (the count-in's strums don't count)
            assert_eq!(guitar_offset(run.fit.offset), ms_round(-run.fit.offset));
        }
        // no jitter: exact
        let run = measure(&clicks(), &plucks(-0.031, 0.0, 1), COUNT_IN);
        assert!(run.ok());
        assert!((run.fit.offset + 0.031).abs() < 1e-9);
        assert!(run.words().contains("31 ms early"));
    }

    #[test]
    fn a_scattered_strummer_is_told_why() {
        let run = measure(&clicks(), &plucks(0.0, 0.040, 7), COUNT_IN);
        assert_eq!(run.problem, Some(Problem::Scattered), "{run:?}");
        assert!(run.words().contains("spread"));
    }

    #[test]
    fn an_ordinary_human_spread_is_accepted() {
        // 20 ms apart is a steady player (a song's takes run 30-45 ms): it used to be turned away
        for seed in 1..8 {
            let run = measure(&clicks(), &plucks(-0.012, 0.020, seed), COUNT_IN);
            assert!(run.ok(), "seed {seed}: {run:?}");
            assert!(run.fit.ci <= MAX_CI);
            // the words say how sure it is
            assert!(
                run.words().contains("ms early") && run.words().contains('±'),
                "{}",
                run.words()
            );
        }
    }

    #[test]
    fn a_steady_but_enormous_offset_is_held_back_not_set() {
        // -116 ms from a steady player: not a device delay, so nothing is set
        let run = measure(&clicks(), &plucks(-0.116, 0.008, 3), COUNT_IN);
        assert_eq!(run.problem, Some(Problem::TooFar), "{run:?}");
        assert!(!run.ok());
        let w = run.words();
        assert!(
            w.contains(" ms ahead of the beat") && w.contains("about 11"),
            "{w}"
        );
        assert!(w.contains("left as it was"), "{w}");
        assert!(
            w.contains("rush a bare click") && w.contains("learns your real timing"),
            "{w}"
        );
        // just inside the limit is set; a run 48 ms ahead (another guitarist's, twice) is the player, not set
        assert!(measure(&clicks(), &plucks(0.035, 0.008, 3), COUNT_IN).ok());
        assert!(measure(&clicks(), &plucks(-0.035, 0.008, 3), COUNT_IN).ok());
        assert_eq!(
            measure(&clicks(), &plucks(-0.048, 0.008, 3), COUNT_IN).problem,
            Some(Problem::TooFar)
        );
        // behind: a slow setup could be why, so the words say what to do then
        let late = measure(&clicks(), &plucks(0.090, 0.008, 3), COUNT_IN).words();
        assert!(
            late.contains("behind the beat") && late.contains("Fine-tune"),
            "{late}"
        );
        // a slow output (Bluetooth) is allowed its real delay
        let slow = offset_limit("Guitar -> Headphones (WH-1000XM4 Hands-Free AG Audio) (WASAPI shared)");
        assert!(measure_for(&clicks(), &plucks(0.150, 0.008, 3), COUNT_IN, slow).ok());
        assert_eq!(
            offset_limit("Katana -> Speakers (Realtek(R) Audio) (WASAPI exclusive)"),
            SANE_OFFSET
        );
    }

    #[test]
    fn the_screen_run_never_talks_about_clicks() {
        // the screen run is silent: its words are about the dots, whatever went wrong
        for run in [
            measure(&clicks(), &plucks(0.0, 0.040, 7), COUNT_IN),
            measure(&clicks(), &plucks(0.012, 0.004, 3)[..10], COUNT_IN),
        ] {
            let w = run.words_for(true);
            assert!(!w.contains("click"), "{w}");
            assert!(w.contains("dot"), "{w}");
            // (and the guitar run's own words are as they were)
            assert!(run.words().contains("click"), "{}", run.words());
        }
        let w = screen_too_far_words(0.15);
        assert!(
            w.contains("150 ms behind the sound") && w.contains("silent"),
            "{w}"
        );
        assert!(!w.contains("listening") && !w.contains("drums"), "{w}");
        assert!(screen_too_far_words(-0.15).contains("ahead of the sound"));
    }

    /// A run of `strums` clicks played with `off` + `sd` jitter, `shift` added from strum `shift_at` on: the tracker
    /// after every click, until it says it is done. (The strums so far, what it said last, its verdict.)
    fn simulate(off: f64, sd: f64, seed: u64, shift: Option<(usize, f64)>) -> (usize, Say, Option<Verdict>) {
        let mut r = Rng(seed);
        let (mut res, mut hits) = (Vec::new(), Vec::new());
        let mut last = track(&res, &hits, 0);
        for j in 0..MAX_SCORED {
            let extra = shift.map_or(0.0, |(at, d)| if j >= at { d } else { 0.0 });
            res.push(off + extra + r.normal(sd));
            hits.push(j);
            last = track(&res, &hits, j + 1);
            if last.verdict.is_some() {
                return (j + 1, last.say, last.verdict);
            }
        }
        (MAX_SCORED, last.say, last.verdict)
    }

    #[test]
    fn a_run_goes_on_until_it_is_precise_enough_and_no_longer() {
        // a steady player is done at the minimum
        for seed in 1..9 {
            let (n, _, v) = simulate(-0.027, 0.012, seed, None);
            assert_eq!(v, Some(Verdict::Accept), "seed {seed}");
            assert!((SCORED..=SCORED + 4).contains(&n), "seed {seed}: {n} strums");
        }
        // the owner's 40 ms spread is accepted before the cap: the old fixed 16 turned it away
        for seed in 1..9 {
            let (n, _, v) = simulate(-0.015, 0.040, seed, None);
            assert_eq!(v, Some(Verdict::Accept), "seed {seed}: {n} strums");
            assert!(n <= MAX_SCORED, "seed {seed}: {n} strums");
        }
        // the estimate it ends with is the right one, for everyone it accepts
        let mut r = Rng(5);
        let (mut res, mut hits) = (Vec::new(), Vec::new());
        for j in 0..MAX_SCORED {
            res.push(0.031 + r.normal(0.035));
            hits.push(j);
            if track(&res, &hits, j + 1).verdict == Some(Verdict::Accept) {
                break;
            }
        }
        assert!((fit(&res).offset - 0.031).abs() < 0.025, "{}", fit(&res).offset);
    }

    #[test]
    fn a_hopeless_run_stops_early_and_says_so() {
        // 100 ms apart: no 42 clicks would make it precise: it ends at 12 strums, not 42
        for seed in 1..6 {
            let (n, say, v) = simulate(0.0, 0.100, seed, None);
            assert_eq!(v, Some(Verdict::Erratic), "seed {seed}");
            assert_eq!(say, Say::Erratic);
            assert!(n <= 16, "seed {seed}: {n} strums");
        }
        // 60 ms apart would need 55 strums: stopped at 16 instead of making the player strum 42
        let (n, _, v) = simulate(0.0, 0.065, 3, None);
        assert_eq!(v, Some(Verdict::Erratic));
        assert!(n <= 20, "{n}");
    }

    #[test]
    fn the_words_follow_the_strums_and_never_name_a_direction() {
        // the first strums: listening
        let t = track(&[0.01, -0.02, 0.0], &[0, 1, 2], 3);
        assert_eq!(t.say, Say::Listening);
        // nothing for three clicks
        let t = track(
            &[0.01, -0.02, 0.0, 0.01, 0.0, 0.02, 0.01],
            &[0, 1, 2, 3, 4, 5, 6],
            11,
        );
        assert_eq!(t.say, Say::Missing);
        // a drift: 14 steady strums, then six 60 ms later
        let mut res: Vec<f64> = (0..14).map(|k| if k % 2 == 0 { 0.008 } else { -0.008 }).collect();
        res.extend([0.060; 6]);
        let hits: Vec<usize> = (0..res.len()).collect();
        assert_eq!(track(&res, &hits, res.len()).say, Say::Drifting);
        // a first-half-versus-second-half jump in the simulated run shows up too
        let (_, say, _) = simulate(0.0, 0.010, 4, Some((10, 0.07)));
        assert!(
            matches!(
                say,
                Say::Drifting | Say::LockingIn | Say::Good(_) | Say::Uneven | Say::Erratic
            ),
            "{say:?}"
        );
        // good timing counts down
        let t = track(
            &[0.004, -0.006, 0.002, 0.0, -0.003, 0.005, -0.001],
            &[0, 1, 2, 3, 4, 5, 6],
            7,
        );
        assert!(matches!(t.say, Say::Good(m) if m >= 2), "{t:?}");
        // no wording says early or late
        for say in [
            Say::Listening,
            Say::Missing,
            Say::Good(5),
            Say::Good(1),
            Say::LockingIn,
            Say::Uneven,
            Say::Drifting,
            Say::Erratic,
        ] {
            for screen in [false, true] {
                let w = say.words(screen).to_lowercase();
                assert!(
                    !w.contains("early") && !w.contains("late") && !w.contains("ahead"),
                    "{w}"
                );
            }
        }
        // the silent run's words are about dots
        assert!(Say::Missing.words(true).contains("dot") && Say::Missing.words(false).contains("click"));
    }

    #[test]
    fn the_clicks_run_out_or_too_few_strums_end_it_as_it_stands() {
        // only a third of the clicks hit: out at 24 clicks, not 42
        let res = vec![0.0, 0.01, -0.01, 0.0, 0.005, 0.0, -0.01, 0.01];
        let hits: Vec<usize> = (0..8).map(|k| k * 3).collect();
        let t = track(&res, &hits, 24);
        assert_eq!(t.verdict, Some(Verdict::Out), "{t:?}");
        // the cap
        let t = track(
            &[
                0.0, 0.01, -0.01, 0.0, 0.005, 0.03, 0.04, 0.05, 0.06, 0.07, 0.0, 0.0,
            ],
            &(0..12).collect::<Vec<_>>(),
            MAX_SCORED,
        );
        assert_eq!(t.verdict, Some(Verdict::Out));
    }

    #[test]
    fn misses_doubles_and_strays_leave_the_estimate_alone() {
        let mut p = plucks(0.023, 0.004, 3);
        // 3 missed (scored clicks 5, 9, 13), 2 doubles 40 ms after their first, 1 stray 250 ms off a click
        for k in [COUNT_IN + 13, COUNT_IN + 9, COUNT_IN + 5] {
            p.remove(k);
        }
        p.push(clicks()[COUNT_IN + 2] + 0.063);
        p.push(clicks()[COUNT_IN + 7] + 0.063);
        p.push(clicks()[COUNT_IN + 10] + 0.29);
        let run = measure(&clicks(), &p, COUNT_IN);
        assert!(run.ok(), "{run:?}");
        assert!((run.fit.offset - 0.023).abs() < 0.003);
        assert_eq!(run.doubles, 2);
        assert_eq!(run.fit.n, SCORED - 3);
        // an outlier inside the window is dropped from the estimate
        let mut q = plucks(0.010, 0.003, 4);
        q[COUNT_IN + 4] += 0.15;
        let run = measure(&clicks(), &q, COUNT_IN);
        assert_eq!(run.fit.outliers, 1);
        assert!((run.fit.offset - 0.010).abs() < 0.003);
        // 6 missed: not enough
        let mut p = plucks(0.023, 0.004, 5);
        for k in (0..6).rev() {
            p.remove(COUNT_IN + 2 * k);
        }
        let run = measure(&clicks(), &p, COUNT_IN);
        assert_eq!(run.problem, Some(Problem::Missed));
        assert!(run.words().contains("10 of 16"));
    }

    #[test]
    fn a_big_offset_does_not_wrap_to_the_next_click() {
        // 0.28 s late at 0.6 s a click: never read as 0.32 s early (and a slow output's 250 ms is still in the window)
        let run = measure(&clicks(), &plucks(0.28, 0.0, 1), COUNT_IN);
        assert!(!run.ok());
        assert_eq!(run.problem, Some(Problem::Missed));
        assert!(run.fit.n == 0);
        assert!((window(period()) - GUITAR_RANGE.1).abs() < 1e-12);
    }

    #[test]
    fn the_suggestion_lines_plucks_up_whatever_the_chart_sync() {
        let m = 0.037;
        let io = guitar_offset(m);
        for av in [-0.05, 0.0, 0.05] {
            for click in [1.2, 7.8, 33.0] {
                // a note on the click's audio sits at chart time click - av
                let dt = chart_pluck(click + m, av, io) - (click - av);
                assert!(dt.abs() < 0.001, "{dt}");
            }
        }
        assert_eq!(guitar_offset(0.4), -0.25); // (clamped)
    }

    #[test]
    fn the_screen_offset_moves_the_picture_only() {
        let d = screen_offset(0.0, 0.042, 0.010);
        assert!((d - 0.032).abs() < 1e-9);
        // measured again with it in place: the screen run now lands where the guitar one does
        assert!((screen_offset(d, 0.010, 0.010) - 0.032).abs() < 1e-9);
        assert!((draw_now(10.0, 0.0, d) - 10.032).abs() < 1e-9);
        // the scoring doesn't change with it
        assert_eq!(chart_pluck(10.0, 0.0, 0.0), 10.0);
        assert_eq!(screen_offset(0.0, 0.9, 0.0), SCREEN_RANGE.1);
    }

    #[test]
    fn the_record_round_trips_and_a_route_change_is_stale() {
        let mut cfg = qrs_library::Config::default();
        assert!(Record::load(&cfg).is_none());
        let r = Record {
            route: route_of("NUX Audio", "Speakers (Realtek)", "WASAPI shared"),
            at: 1_762_300_000.0,
            guitar_ms: Some(18.0),
            spread_ms: Some(9.4),
            n: Some(15),
            screen_ms: Some(12.0),
        };
        r.save(&mut cfg);
        assert_eq!(Record::load(&cfg), Some(r.clone()));
        assert!(!timing_stale(&r.route, &r.route));
        assert!(timing_stale(
            &r.route,
            &route_of("NUX Audio", "Buds (Bluetooth)", "WASAPI shared")
        ));
        assert!(!timing_stale("", &r.route));
        assert!(slow_output("Headphones (WH-1000XM4 Hands-Free AG Audio)"));
        assert!(slow_output("LG TV (NVIDIA High Definition Audio)"));
        assert!(slow_output("Galaxy Buds2 Pro"));
        assert!(!slow_output("Speakers (Realtek(R) Audio)"));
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
        // past the limit only on a slow output
        let far = vec![run("a", 0.0, 40, -0.2, 0, 0.0), run("b", 0.0, 40, -0.2, 0, 0.0)];
        assert_eq!(
            learned_offer(&far, 0.0, learned_limit("Cable -> Speakers (WASAPI)")),
            None
        );
        assert!(
            learned_offer(
                &far,
                0.0,
                learned_limit("Cable -> TV (NVIDIA High Definition) (WASAPI)")
            )
            .is_some()
        );
    }

    #[test]
    fn auto_calibrate_sets_says_learning_or_stays_quiet() {
        // a first song 34 ms late: set at once, with words for the results card
        let late = vec![run("bib", 0.0, 40, 0.034, 0, 0.0)];
        match decide(&late, 0.0, TAKE_MAX, true) {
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
        assert_eq!(decide(&small, 0.0, TAKE_MAX, true), Some(TimingNote::Learning(1)));
        // two songs on time: nothing to say
        let fine = vec![
            run("a", 0.0, 40, 0.002, 0, 0.0),
            run("b", 0.0, 40, -0.003, 0, 0.0),
        ];
        assert_eq!(decide(&fine, 0.0, TAKE_MAX, true), None);
        // set by hand (Auto calibrate off): nothing set or said, however far off
        assert_eq!(decide(&late, 0.0, TAKE_MAX, false), None);
        // a chord-heavy first song with no strum gap known yet can't say anything
        let chords = vec![run("c", 0.0, 5, 0.0, 80, -0.060)];
        assert_eq!(decide(&chords, 0.0, TAKE_MAX, true), None);
        // an Undo forgets the runs
        let mut cfg = qrs_library::Config::default();
        let route = route_of("in", "out", "System");
        add_run(&mut cfg, &route, late[0].clone());
        clear_runs(&mut cfg);
        assert!(load_runs(&cfg, &route).is_empty());
        assert!(auto_on(&cfg));
    }

    #[test]
    fn runs_are_kept_per_route_the_last_five() {
        let mut cfg = qrs_library::Config::default();
        let route = route_of("KATANA", "Speakers", "System");
        for i in 0..7 {
            add_run(
                &mut cfg,
                &route,
                run(&format!("s{i}"), -0.022, 40, -0.0031, 60, -0.0409),
            );
        }
        let runs = load_runs(&cfg, &route);
        assert_eq!(runs.len(), RUNS_KEPT);
        assert_eq!(runs[0].song, "s2");
        let r = &runs[4];
        assert_eq!((r.song.as_str(), r.notes, r.chords), ("s6", 40, 60));
        // (kept to 0.1 ms)
        assert!(
            (r.io + 0.022).abs() < 1e-9
                && (r.note_med + 0.0031).abs() < 1e-9
                && (r.chord_med + 0.0409).abs() < 1e-9
        );
        // another route starts afresh
        assert!(load_runs(&cfg, &route_of("Cable", "Speakers", "System")).is_empty());
        assert_eq!(
            add_run(&mut cfg, "other", run("x", 0.0, 40, 0.0, 0, 0.0)).len(),
            1
        );
    }

    fn note(expected: i32, dt: Option<f64>) -> NoteResult {
        NoteResult {
            expected,
            dt,
            plucks: dt.is_some() as usize,
            heard: dt.map(|_| expected as f64 + 0.03),
            soft: false,
        }
    }
    const NOTES: [i32; 8] = [40, 45, 50, 55, 50, 62, 43, 45];

    #[test]
    fn the_note_check_says_whose_fault_a_miss_is() {
        // all +35 ms: the setup
        let late: Vec<_> = NOTES.iter().map(|&m| note(m, Some(0.035))).collect();
        match diagnose(&late) {
            Diagnosis::Offset(o) => assert!((o - 0.035).abs() < 1e-9),
            d => panic!("{d:?}"),
        }
        assert!(diagnose(&late).words(false).contains("35 ms late"));
        // one wrong pitch: tuning (D#3 for D3)
        let mut tune: Vec<_> = NOTES.iter().map(|&m| note(m, Some(0.004))).collect();
        tune[2].heard = Some(50.98);
        assert_eq!(diagnose(&tune), Diagnosis::Tuning(50, 50.98));
        assert!(
            diagnose(&tune).words(false).contains("for D3"),
            "{}",
            diagnose(&tune).words(false)
        );
        // an octave off isn't a wrong note
        tune[2].heard = Some(62.0);
        assert_eq!(diagnose(&tune), Diagnosis::AllGood);
        // under the threshold: sensitivity
        let mut soft: Vec<_> = NOTES.iter().map(|&m| note(m, Some(0.003))).collect();
        for n in &mut soft[..3] {
            *n = NoteResult {
                expected: n.expected,
                soft: true,
                ..Default::default()
            };
        }
        assert_eq!(diagnose(&soft), Diagnosis::Sensitivity);
        // scattered with the right pitches: the player
        let mut r = Rng(11);
        let wild: Vec<_> = NOTES
            .iter()
            .enumerate()
            .map(|(i, &m)| {
                note(
                    m,
                    Some(if i % 2 == 0 { 1.0 } else { -1.0 } * (0.03 + r.uniform() * 0.06)),
                )
            })
            .collect();
        assert_eq!(diagnose(&wild), Diagnosis::Player);
        // two plucks a note: too sensitive
        let doubles: Vec<_> = NOTES
            .iter()
            .map(|&m| NoteResult {
                plucks: 2,
                ..note(m, Some(0.0))
            })
            .collect();
        assert_eq!(diagnose(&doubles), Diagnosis::TooSensitive);
        // nothing at all
        let none: Vec<_> = NOTES.iter().map(|&m| note(m, None)).collect();
        assert_eq!(diagnose(&none), Diagnosis::Nothing);
        // good
        let good: Vec<_> = NOTES.iter().map(|&m| note(m, Some(0.006))).collect();
        assert_eq!(diagnose(&good), Diagnosis::AllGood);
    }
}
