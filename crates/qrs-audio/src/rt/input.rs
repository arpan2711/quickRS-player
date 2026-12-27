//! The input callback's work: pick the guitar channel, meter every channel, record the guitar into the capture
//! ring, find plucks, and shape the sound for monitoring (the tone), handing it to the output side.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::onset::{Onset, OnsetDetector};
use super::{
    Fader, InCmd, LinearResampler, MAX_IN_CHANNELS, PEAK_HOLD, PEAK_RELEASE_DB, PeakMeter, Ramp, RiffAt,
    Shared, ToneFade, ToneProcessor, Trash, discard,
};
use crate::board::{BoardCmd, MAX_BLOCKS};
use crate::clock::now_ns;
use crate::riff::Riff;

/// Where the monitored guitar goes.
pub enum MonitorSink {
    /// Same callback as the output (duplex): returned from `process`.
    Duplex,
    /// Another device: through this queue (the output's cushion), resampled when the rates differ.
    Queue {
        tx: rtrb::Producer<f32>,
        resampler: LinearResampler,
    },
    None,
}

/// Seconds a change of guitar channel crossfades over (P58.7, D881).
pub const CHANNEL_FADE: f32 = 0.01;

/// A tone changed away from rings out (P58.9, D883) until its output has stayed under this (-90 dBFS) for
/// `RING_QUIET` seconds, or for `RING_MAX` seconds at most (a self-oscillating echo), the last `RING_FADE` faded.
const RING_FLOOR: f32 = 3.2e-5;
const RING_QUIET: f32 = 0.5;
const RING_MAX: f32 = 10.0;
const RING_FADE: f32 = 1.0;

/// The live guitar and a held riff take each other's place over this (s, P63).
const RIFF_FADE: f32 = 0.01;
/// A pluck this far under the riff's own picking (-20 dB) isn't you playing: a riff doesn't step aside for a bump.
const RIFF_YIELDS: f32 = 0.1;

/// A riff going round (P63), and how much of it the rig hears.
struct Held {
    riff: Arc<Riff>,
    at: usize,
    gain: Fader,
}

/// The tone before a change, ringing out.
struct Ringing {
    tone: Box<dyn ToneProcessor>,
    /// Samples it has been quiet, and played.
    quiet: usize,
    age: usize,
}

pub struct InputSide {
    pub rate: u32,
    shared: Arc<Shared>,
    commands: rtrb::Consumer<InCmd>,
    trash: rtrb::Producer<Trash>,
    onsets: rtrb::Producer<Onset>,
    sink: MonitorSink,
    channel: i32,
    /// The channel before the last change, faded out over `CHANNEL_FADE` (`ch_fade` frames to go).
    old_channel: i32,
    ch_fade: usize,
    monitor: bool,
    /// Hand the guitar on even with monitoring off (for a recording).
    feed: bool,
    /// The guitar handed on fades in when a stream starts and out when monitoring and the feed stop (P58.7).
    hand_on: Fader,
    input_gain: Ramp,
    tone: Option<Box<dyn ToneProcessor>>,
    /// The tone being faded out after a swap (`Some(None)`: fading out from the dry guitar, or from silence when
    /// `from_silence`), and how far.
    fading: Option<Option<Box<dyn ToneProcessor>>>,
    from_silence: bool,
    /// The tone before the last change, its delays and reverbs ringing out (P58.9), and its block.
    ringing: Option<Ringing>,
    ring_buf: Vec<f32>,
    /// The fade under way: its law, how far it is (0 to 1) and how far it goes a sample.
    fade: ToneFade,
    fade_at: f32,
    fade_step: f32,
    /// A tone that came while another was still coming in: it waits for that fade's end (P63: it took over at once,
    /// and what was still fading out was cut mid-wave, a click on every rig flicked past).
    waiting: Option<(Option<Box<dyn ToneProcessor>>, ToneFade)>,
    /// The fading tone's own copy of the block.
    faded: Vec<f32>,
    /// The toned guitar's peak (the board's output meter).
    tone_peak: PeakMeter,
    /// How far the board's limiter turns down (dB), falling back with the peaks (held, then 20 dB a second).
    tone_limit: f32,
    tone_limit_held: f32,
    /// The board's input trim (dB): given to each new board before it plays.
    board_trim_db: f32,
    detector: OnsetDetector,
    /// Device latency to add on top of the block timing the backend reports (seconds).
    pub extra_latency: f64,
    mono: Vec<f32>,
    /// The DC blocker: its coefficient and the last input and output (a one-pole high-pass at 5 Hz, below a
    /// bass's low B at 31 Hz: an interface's offset doesn't skew the meters, the pluck threshold or the monitor).
    dc_r: f32,
    dc_x1: f32,
    dc_y1: f32,
    shaped: Vec<f32>,
    /// The riff held in place of the live guitar, and the one before it, fading out.
    held: Option<Held>,
    let_go: Option<Held>,
    /// It was asked to step aside; it does so by itself when you play, for this long (s); how long it still does.
    riff_aside: bool,
    riff_gives_way: f32,
    riff_yields: f32,
    /// What the rig hears when that isn't just the live guitar, and its level.
    fed: Vec<f32>,
    fed_level: f32,
    /// The pieces' meters, by uid.
    pieces: [(u32, PeakMeter); MAX_BLOCKS],
    /// The guitar before the tone (a tone ringing out plays on from it).
    dry: Vec<f32>,
    resampled: Vec<f32>,
    peaks: [PeakMeter; MAX_IN_CHANNELS],
    level: f32,
    peak: PeakMeter,
}

pub struct InputConfig {
    pub rate: u32,
    pub channel: i32,
    pub monitor: bool,
    pub feed: bool,
    pub input_gain: f32,
    /// Gain (dB) in front of a board (`BoardCmd::InputTrim`).
    pub board_trim_db: f32,
    pub onset_floor: f32,
    pub onset_bass: bool,
    pub max_block: usize,
}

impl InputSide {
    pub fn new(
        cfg: InputConfig,
        shared: Arc<Shared>,
        commands: rtrb::Consumer<InCmd>,
        trash: rtrb::Producer<Trash>,
        onsets: rtrb::Producer<Onset>,
        sink: MonitorSink,
        mut tone: Option<Box<dyn ToneProcessor>>,
    ) -> InputSide {
        if let Some(t) = tone.as_mut() {
            t.board(BoardCmd::InputTrim(cfg.board_trim_db));
        }
        let mut detector = OnsetDetector::new(cfg.rate);
        detector.min_energy = cfg.onset_floor;
        detector.bass = cfg.onset_bass;
        shared.capture.set_rate(cfg.rate);
        let cap = cfg.max_block.max(64);
        InputSide {
            rate: cfg.rate,
            shared,
            commands,
            trash,
            onsets,
            sink,
            channel: cfg.channel,
            old_channel: cfg.channel,
            ch_fade: 0,
            monitor: cfg.monitor,
            feed: cfg.feed,
            hand_on: {
                // (from silence when the stream starts: a device opened or swapped comes in without a pop)
                let mut f = Fader::new(0.0, cfg.rate, super::output::MONITOR_FADE);
                f.target = if cfg.monitor || cfg.feed { 1.0 } else { 0.0 };
                f
            },
            input_gain: Ramp::new(cfg.input_gain),
            tone,
            fading: None,
            from_silence: false,
            ringing: None,
            ring_buf: vec![0.0; cap],
            fade: ToneFade::Edit,
            fade_at: 0.0,
            fade_step: 1.0,
            waiting: None,
            faded: vec![0.0; cap],
            tone_peak: PeakMeter::default(),
            tone_limit: 0.0,
            tone_limit_held: 0.0,
            board_trim_db: cfg.board_trim_db,
            detector,
            extra_latency: 0.0,
            mono: vec![0.0; cap],
            dc_r: 1.0 - 2.0 * std::f32::consts::PI * 5.0 / cfg.rate.max(1) as f32,
            dc_x1: 0.0,
            dc_y1: 0.0,
            shaped: vec![0.0; cap],
            held: None,
            let_go: None,
            riff_aside: false,
            riff_gives_way: 0.0,
            riff_yields: 0.0,
            fed: vec![0.0; cap],
            fed_level: 0.0,
            pieces: [(0, PeakMeter::default()); MAX_BLOCKS],
            dry: vec![0.0; cap],
            // (44.1 kHz in to 192 kHz out is 4.4 times as many)
            resampled: vec![0.0; cap * 5 + 16],
            peaks: [PeakMeter::default(); MAX_IN_CHANNELS],
            level: 0.0,
            peak: PeakMeter::default(),
        }
    }

    fn apply_commands(&mut self) {
        while let Ok(cmd) = self.commands.pop() {
            match cmd {
                InCmd::Channel(c) => {
                    if c != self.channel {
                        self.old_channel = self.channel;
                        self.channel = c;
                        self.ch_fade = (self.rate as f32 * CHANNEL_FADE) as usize;
                    }
                }
                InCmd::Tone(mut t, fade) => {
                    if let Some(t) = t.as_mut() {
                        t.board(BoardCmd::InputTrim(self.board_trim_db));
                    }
                    if self.hand_on.silent() {
                        // (nobody hears it: it's simply there)
                        self.start_tone(t, fade);
                        self.end_fade();
                        continue;
                    }
                    if self.fading.is_none() {
                        self.start_tone(t, fade);
                        continue;
                    }
                    // (the fade under way is hurried, so the newest tone is at most 30 ms off; one that was waiting
                    // is never heard)
                    let hurry = (1.0 - self.fade_at) / (ToneFade::Edit.secs() * self.rate as f32);
                    self.fade_step = self.fade_step.max(hurry);
                    if let Some((Some(gone), _)) = self.waiting.replace((t, fade)) {
                        discard(&mut self.trash, Trash::Tone(gone));
                    }
                }
                InCmd::Board(c) => {
                    if let BoardCmd::InputTrim(db) = c {
                        self.board_trim_db = db;
                    }
                    // (the input trim is the guitar's, not a tone's: the one still playing has it too)
                    if let (BoardCmd::InputTrim(db), Some(_), Some(t)) =
                        (&c, &self.waiting, self.tone.as_mut())
                    {
                        t.board(BoardCmd::InputTrim(*db));
                    }
                    let spare = match self.newest() {
                        Some(t) => t.board(c),
                        None => c.into_pedal(),
                    };
                    if let Some(p) = spare {
                        discard(&mut self.trash, Trash::Pedal(p));
                    }
                }
                InCmd::ToneParams(p) => {
                    if let Some(t) = self.newest() {
                        t.set_params(&p);
                    }
                }
                InCmd::Monitor(m) => self.monitor = m,
                InCmd::Feed(f) => self.feed = f,
                InCmd::Riff(r, at) => self.hold(r, at),
                InCmd::RiffAside(a) => self.riff_aside = a,
                InCmd::RiffGivesWay(s) => {
                    self.riff_gives_way = s;
                    self.riff_yields = self.riff_yields.min(s);
                }
                InCmd::InputGain(g) => self.input_gain.target = g,
                InCmd::OnsetFloor(f) => self.detector.min_energy = f,
                InCmd::OnsetBass(b) => self.detector.bass = b,
            }
        }
    }

    /// The tone that was sent last: what a change to the running tone is for.
    fn newest(&mut self) -> Option<&mut Box<dyn ToneProcessor>> {
        match self.waiting.as_mut() {
            Some((t, _)) => t.as_mut(),
            None => self.tone.as_mut(),
        }
    }

    /// Hold `riff` from sample `at` on, or let go. The one held fades out as this one (or the live guitar) fades in.
    fn hold(&mut self, riff: Option<Arc<Riff>>, at: usize) {
        let next = riff.filter(|r| !r.samples.is_empty()).map(|riff| Held {
            at: at % riff.samples.len(),
            riff,
            gain: Fader::new(0.0, self.rate, RIFF_FADE),
        });
        let mut old = std::mem::replace(&mut self.held, next);
        if let Some(h) = old.as_mut() {
            h.gain.target = 0.0;
        }
        self.riff_yields = 0.0;
        if self.held.is_none() {
            self.shared.riff_at.store(0, Ordering::Relaxed);
        }
        for gone in [std::mem::replace(&mut self.let_go, old)].into_iter().flatten() {
            discard(&mut self.trash, Trash::Riff(gone.riff));
        }
    }

    /// What the rig hears this block, into `fed`: the live guitar (`mono`), the riff held, or one fading into the other.
    /// False when it's the live guitar alone, and nothing was done.
    fn feed_riff(&mut self, frames: usize) -> bool {
        if self.held.is_none() && self.let_go.is_none() {
            return false;
        }
        let fed = &mut self.fed[..frames];
        fed.copy_from_slice(&self.mono[..frames]);
        // (the live guitar has what the riffs leave: the three always add up to one)
        let mut both = [self.held.as_mut(), self.let_go.as_mut()];
        for (i, v) in fed.iter_mut().enumerate() {
            let (mut riff, mut live) = (0.0, 1.0);
            for h in both.iter_mut().flatten() {
                if h.gain.silent() {
                    continue;
                }
                let g = h.gain.tick();
                riff += h.riff.samples[h.at] * g;
                live -= g;
                h.at += 1;
                if h.at == h.riff.samples.len() {
                    h.at = 0;
                }
            }
            *v = self.mono[i] * live.max(0.0) + riff;
        }
        if let Some(h) = self.let_go.take_if(|h| h.gain.silent()) {
            discard(&mut self.trash, Trash::Riff(h.riff));
        }
        true
    }

    /// Whether the held riff plays or steps aside, after a block of `secs` with a pluck of `pluck` in it (0: none).
    /// It comes back at the start of the note it stepped aside in: the place is kept, and what's heard first is a
    /// pick, not the middle of a chord.
    fn turn_riff(&mut self, pluck: f32, secs: f32) {
        let Some(h) = self.held.as_mut() else { return };
        if self.riff_gives_way > 0.0 && pluck > h.riff.level * RIFF_YIELDS {
            self.riff_yields = self.riff_gives_way;
        } else {
            self.riff_yields = (self.riff_yields - secs).max(0.0);
        }
        let aside = self.riff_aside || self.riff_yields > 0.0;
        if !aside && h.gain.silent() {
            h.at = h.riff.note_at(h.at);
        }
        h.gain.target = if aside { 0.0 } else { 1.0 };
        let at = RiffAt {
            at: h.at,
            len: h.riff.samples.len(),
            aside,
        };
        self.shared.riff_at.store(at.pack(), Ordering::Relaxed);
    }

    /// `t` takes over from the tone playing, which is faded out over `fade`. One with delays or reverbs playing rings
    /// out instead (P58.9): it fades the guitar out of them itself and plays on beside the new one, which comes in
    /// from silence (the one ringing before it is crossfaded out in its place). Only while nothing is fading.
    fn start_tone(&mut self, t: Option<Box<dyn ToneProcessor>>, fade: ToneFade) {
        let mut old = std::mem::replace(&mut self.tone, t);
        self.from_silence = false;
        let outgoing = match old.as_mut().map(|o| o.spill()) {
            Some(true) => {
                let ring = old.take().map(|tone| Ringing {
                    tone,
                    quiet: 0,
                    age: 0,
                });
                self.from_silence = true;
                std::mem::replace(&mut self.ringing, ring).map(|r| r.tone)
            }
            _ => old,
        };
        self.fading = Some(outgoing);
        self.fade = fade;
        self.fade_at = 0.0;
        self.fade_step = 1.0 / (fade.secs() * self.rate as f32).max(1.0);
    }

    /// The fade is over: the tone that went is let go, and one that waited takes its turn.
    fn end_fade(&mut self) {
        if let Some(Some(gone)) = self.fading.take() {
            discard(&mut self.trash, Trash::Tone(gone));
        }
        if let Some((t, fade)) = self.waiting.take() {
            self.start_tone(t, fade);
        }
    }

    /// The device reported lost or glitched input.
    pub fn note_dropout(&self) {
        self.shared.dropouts.fetch_add(1, Ordering::Relaxed);
    }

    /// Longest block handled in one go (longer ones are split).
    pub fn max_block(&self) -> usize {
        self.mono.len()
    }

    /// A block of interleaved input (`channels` per frame) whose first frame was captured at `capture_ns`, of any
    /// length (split into pieces of at most `max_block` frames).
    pub fn process(&mut self, data: &[f32], channels: usize, capture_ns: u64) {
        let t0 = now_ns();
        let channels = channels.max(1);
        let frames = data.len() / channels;
        let max = self.max_block();
        let mut f = 0;
        while f < frames {
            let n = (frames - f).min(max);
            let t = capture_ns + (f as f64 / self.rate as f64 * 1e9) as u64;
            self.process_block(&data[f * channels..(f + n) * channels], channels, t);
            f += n;
        }
        // (the board runs here when the guitar has its own device: a callback that took longer than its audio is
        // a glitch as the output's are, D638; it was never counted, P54.41, D651)
        if now_ns().saturating_sub(t0) > frames as u64 * 1_000_000_000 / self.rate.max(1) as u64 {
            self.shared.late.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// One block of at most `max_block` frames. Returns the guitar for duplex mode (mono, through the tone),
    /// empty otherwise.
    pub fn process_block(&mut self, data: &[f32], channels: usize, capture_ns: u64) -> &[f32] {
        let t0 = now_ns();
        self.apply_commands();
        if self.fading.is_some() && self.fade_at >= 1.0 {
            self.end_fade();
        }
        let channels = channels.max(1);
        let frames = (data.len() / channels).min(self.mono.len());
        let sh = &self.shared;
        sh.in_callbacks.fetch_add(1, Ordering::Relaxed);
        sh.in_channels.store(channels as u32, Ordering::Relaxed);

        // meters per channel, and the guitar channel (or all of them mixed)
        let nmeter = channels.min(MAX_IN_CHANNELS);
        let mut blk_peaks = [0.0f32; MAX_IN_CHANNELS];
        let pick_of = |ch: i32| {
            if ch >= 0 && (ch as usize) < channels {
                Some(ch as usize)
            } else {
                None
            }
        };
        // (a driver's NaN or infinity would stay in the DC blocker and every filter after it until a reopen: silence
        // instead, P61)
        let take = |frame: &[f32], p: Option<usize>| match p {
            Some(c) => clean(frame[c]),
            None => frame.iter().map(|&s| clean(s)).sum::<f32>() / channels as f32,
        };
        let pick = pick_of(self.channel);
        let old_pick = pick_of(self.old_channel);
        let fade_len = ((self.rate as f32 * CHANNEL_FADE) as usize).max(1);
        for f in 0..frames {
            let frame = &data[f * channels..f * channels + channels];
            for (c, s) in frame.iter().take(nmeter).enumerate() {
                blk_peaks[c] = blk_peaks[c].max(clean(*s).abs());
            }
            let v = take(frame, pick);
            self.mono[f] = if self.ch_fade > 0 && old_pick != pick {
                // another channel: crossfaded, not switched mid-wave (P58.7)
                let w = 1.0 - self.ch_fade as f32 / fade_len as f32;
                self.ch_fade -= 1;
                let o = take(frame, old_pick);
                o + (v - o) * w
            } else {
                v
            };
        }
        // (the meters' ballistics in time, not callbacks, P58.10)
        let secs = frames as f32 / self.rate.max(1) as f32;
        let fall = PeakMeter::fall(secs);
        for c in 0..nmeter {
            sh.ch_peaks[c].set(self.peaks[c].feed(blk_peaks[c], secs, fall));
        }
        // the interface clipping: the guitar's raw samples at full scale (before the DC blocker moves them)
        let raw = match pick {
            Some(c) if c < nmeter => blk_peaks[c],
            _ => blk_peaks[..nmeter].iter().fold(0.0f32, |m, &p| m.max(p)),
        };
        if raw >= 0.999 {
            sh.in_clips.fetch_add(1, Ordering::Relaxed);
        }
        let (r, mut x1, mut y1) = (self.dc_r, self.dc_x1, self.dc_y1);
        for s in &mut self.mono[..frames] {
            let y = *s - x1 + r * y1;
            x1 = *s;
            // (flush denormals as the output decays to nothing)
            y1 = if y.abs() < 1e-20 { 0.0 } else { y };
            *s = y1;
        }
        self.dc_x1 = x1;
        self.dc_y1 = y1;
        let x = &self.mono[..frames];

        // record, meter, find plucks
        let start_idx = sh.capture.written();
        sh.capture.write(x);
        let (mut sum, mut pk) = (0.0f32, 0.0f32);
        for s in x {
            sum += s * s;
            pk = pk.max(s.abs());
        }
        let rms = if frames > 0 {
            (sum / frames as f32).sqrt()
        } else {
            0.0
        };
        // (a 45 ms time constant: what 0.2 a callback was at 10 ms callbacks)
        let a = 1.0 - (-secs / 0.045).exp();
        self.level += (rms - self.level) * a;
        sh.in_level.set(self.level);
        sh.in_peak.set(self.peak.feed(pk, secs, fall));

        let rate = self.rate as f64;
        let base_ns = capture_ns as f64 - self.extra_latency * 1e9;
        let clock = sh.clock.load();
        let onsets = &mut self.onsets;
        let mut pluck = 0.0f32;
        self.detector.feed(x, start_idx, |idx, energy| {
            pluck = pluck.max(energy);
            let wall = base_ns + (idx as f64 - start_idx as f64) / rate * 1e9;
            let wall = wall.max(0.0) as u64;
            let song_time = (clock.playing && clock.rate > 0.0).then(|| clock.at(wall));
            let _ = onsets.push(Onset {
                index: idx,
                wall_ns: wall,
                song_time,
                energy,
            });
        });

        // the guitar to hear
        let mut out_len = 0;
        self.turn_riff(pluck, secs);
        self.hand_on.target = if self.monitor || self.feed { 1.0 } else { 0.0 };
        self.fed_level = if !self.hand_on.silent() && self.feed_riff(frames) {
            let sum: f32 = self.fed[..frames].iter().map(|v| v * v).sum();
            self.fed_level + ((sum / frames.max(1) as f32).sqrt() - self.fed_level) * a
        } else {
            self.level
        };
        if self.hand_on.silent() && self.pieces[0].0 != 0 {
            // (nothing goes through the rig now)
            self.pieces = Default::default();
            self.shared.clear_pieces();
        }
        let sh = &self.shared;
        sh.fed_level.set(self.fed_level);
        if !self.hand_on.silent() {
            let x = if self.held.is_some() || self.let_go.is_some() {
                &self.fed[..frames]
            } else {
                &self.mono[..frames]
            };
            // (the gain glides, P58.7)
            let (g0, gstep) = self.input_gain.block(frames);
            for (i, ((o, d), s)) in self.shaped[..frames]
                .iter_mut()
                .zip(self.dry[..frames].iter_mut())
                .zip(x)
                .enumerate()
            {
                *o = s * (g0 + gstep * i as f32);
                *d = *o;
            }
            if self.fading.is_some() {
                self.faded[..frames].copy_from_slice(&self.shaped[..frames]);
                match self.fading.as_mut() {
                    Some(Some(old)) => old.process(&mut self.faded[..frames]),
                    _ if self.from_silence => self.faded[..frames].fill(0.0),
                    _ => {}
                }
            }
            if let Some(t) = self.tone.as_mut() {
                t.process(&mut self.shaped[..frames]);
                while let Some(p) = t.trash() {
                    discard(&mut self.trash, Trash::Pedal(p));
                }
            }
            if self.fading.is_some() {
                for (i, (o, f)) in self.shaped[..frames]
                    .iter_mut()
                    .zip(&self.faded[..frames])
                    .enumerate()
                {
                    let (going, coming) = self
                        .fade
                        .gains((self.fade_at + self.fade_step * i as f32).min(1.0));
                    *o = *f * going + *o * coming;
                }
                self.fade_at += self.fade_step * frames as f32;
            }
            // the tone before, ringing out beside this one
            if let Some(r) = self.ringing.as_mut() {
                let ring = &mut self.ring_buf[..frames];
                ring.copy_from_slice(&self.dry[..frames]);
                r.tone.process(ring);
                while let Some(p) = r.tone.trash() {
                    discard(&mut self.trash, Trash::Pedal(p));
                }
                let rate = self.rate as f32;
                let (max, fade) = ((RING_MAX * rate) as usize, (RING_FADE * rate) as usize);
                let mut pk = 0.0f32;
                for (i, (o, v)) in self.shaped[..frames].iter_mut().zip(ring.iter()).enumerate() {
                    let left = (max + fade).saturating_sub(r.age + i);
                    let g = (left as f32 / fade as f32).min(1.0);
                    *o += v * g;
                    pk = pk.max(v.abs());
                }
                r.age += frames;
                r.quiet = if pk < RING_FLOOR { r.quiet + frames } else { 0 };
                if (r.quiet as f32 >= RING_QUIET * rate || r.age >= max + fade)
                    && let Some(r) = self.ringing.take()
                {
                    discard(&mut self.trash, Trash::Tone(r.tone));
                }
            }
            // switched on or off: faded, after the tone (an amp would squash a fade before it)
            if !(self.hand_on.settled() && self.hand_on.value == 1.0) {
                for o in self.shaped[..frames].iter_mut() {
                    *o *= self.hand_on.tick();
                }
            }
            let lim = self.tone.as_mut().map_or(0.0, |t| t.limited_db());
            if lim >= self.tone_limit {
                self.tone_limit = lim;
                self.tone_limit_held = PEAK_HOLD;
            } else if self.tone_limit_held > 0.0 {
                self.tone_limit_held -= secs;
            } else {
                self.tone_limit = (self.tone_limit - PEAK_RELEASE_DB * secs).max(lim);
            }
            sh.tone_limit.set(self.tone_limit);
            let mut out = [(0, 0.0); MAX_BLOCKS];
            let n = self.tone.as_mut().map_or(0, |t| t.pieces(&mut out));
            for (k, (uid, pk)) in out.into_iter().enumerate() {
                let m = &mut self.pieces[k];
                if m.0 != uid {
                    *m = (uid, PeakMeter::default());
                }
                let v = if k < n { m.1.feed(pk, secs, fall) } else { 0.0 };
                sh.pieces[k].store(u64::from(uid) << 32 | u64::from(v.to_bits()), Ordering::Relaxed);
            }
            let pk = self.shaped[..frames].iter().fold(0.0f32, |m, s| m.max(s.abs()));
            sh.tone_peak.set(self.tone_peak.feed(pk, secs, fall));
            match &mut self.sink {
                MonitorSink::Duplex => out_len = frames,
                MonitorSink::Queue { tx, resampler } => {
                    let toned: &[f32] = if resampler.is_identity() {
                        &self.shaped[..frames]
                    } else {
                        let n = resampler.process(&self.shaped[..frames], &mut self.resampled);
                        &self.resampled[..n]
                    };
                    // a full queue (the output stalled) drops the newest guitar; the cushion catches up
                    let room = tx.slots().min(toned.len());
                    if let Ok(chunk) = tx.write_chunk_uninit(room) {
                        chunk.fill_from_iter(toned[..room].iter().copied());
                    }
                }
                MonitorSink::None => {}
            }
        }
        sh.note_work(now_ns().saturating_sub(t0));
        &self.shaped[..out_len]
    }
}

/// An input sample that can be worked with: finite (else silence), and not so big that sums overflow.
#[inline]
fn clean(s: f32) -> f32 {
    if s.is_finite() { s.clamp(-32.0, 32.0) } else { 0.0 }
}

#[cfg(test)]
mod dc_tests {
    #[test]
    fn the_dc_blocker_removes_an_offset_and_keeps_a_low_b() {
        let rate = 48000.0f32;
        let r = 1.0 - 2.0 * std::f32::consts::PI * 5.0 / rate;
        let (mut x1, mut y1) = (0.0f32, 0.0f32);
        let mut out = Vec::new();
        for n in 0..96000 {
            let x = 0.2 + 0.5 * (2.0 * std::f32::consts::PI * 30.87 * n as f32 / rate).sin();
            let y = x - x1 + r * y1;
            x1 = x;
            y1 = y;
            out.push(y);
        }
        let tail = &out[48000..];
        let mean = tail.iter().sum::<f32>() / tail.len() as f32;
        let peak = tail.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        assert!(mean.abs() < 0.01, "offset left: {mean}");
        assert!(peak > 0.48, "the low B kept: {peak}");
    }
}

#[cfg(test)]
mod fade_tests {
    use super::*;

    /// P58.7 (D881): a guitar channel changed (Auto locking on), the input gain moved, and monitoring switched off
    /// and on: each was a step in what goes to the amp (up to the guitar's full swing); now they glide, and none of
    /// it allocates. A stream starting comes in from silence.
    #[test]
    fn channel_gain_and_monitor_changes_glide() {
        let rate = 48000u32;
        let shared = Arc::new(Shared::new(14));
        let (mut ctx, crx) = rtrb::RingBuffer::new(16);
        let (ttx, _trx) = rtrb::RingBuffer::new(16);
        let (otx, _orx) = rtrb::RingBuffer::new(256);
        let mut inp = InputSide::new(
            InputConfig {
                rate,
                channel: -1,
                monitor: true,
                feed: false,
                input_gain: 1.0,
                board_trim_db: 0.0,
                onset_floor: 0.0,
                onset_bass: false,
                max_block: 256,
            },
            shared,
            crx,
            ttx,
            otx,
            MonitorSink::Duplex,
            None,
        );
        // the guitar on channel 2 of 2, the other input quiet but for a different hum
        let w = |f: f32, n: usize| (std::f32::consts::TAU * f * n as f32 / rate as f32).sin();
        let mut heard = Vec::new();
        let mut n = 0;
        let mut data = vec![0.0f32; 2 * 256];
        for k in 0..60 {
            match k {
                10 => drop(ctx.push(InCmd::Channel(1))),
                20 => drop(ctx.push(InCmd::InputGain(2.5))),
                30 => drop(ctx.push(InCmd::Monitor(false))),
                40 => drop(ctx.push(InCmd::Monitor(true))),
                _ => {}
            }
            for (i, f) in data.chunks_mut(2).enumerate() {
                f[0] = 0.05 * w(60.0, n + i);
                f[1] = 0.3 * w(196.0, n + i);
            }
            n += 256;
            crate::alloc_count::watch();
            let wet = inp.process_block(&data, 2, 0);
            let mut got = [0.0f32; 256];
            got[..wet.len()].copy_from_slice(wet);
            assert_eq!(
                crate::alloc_count::calls(),
                0,
                "allocator calls on the audio thread"
            );
            heard.extend_from_slice(&got);
        }
        let step = heard.windows(2).fold(0f32, |m, w| m.max((w[1] - w[0]).abs()));
        // the steepest the guitar itself goes, at 2.5x
        let own = 2.5 * 0.3 * std::f32::consts::TAU * 196.0 / rate as f32;
        println!("largest step {step:.4}; the guitar's own {own:.4}");
        assert!(heard[0].abs() < 1e-3, "a stream starts from silence");
        assert!(step < own * 1.1, "a step of {step}");
    }

    /// P61: one NaN or infinite sample from a driver used to stay in the DC blocker until the device was reopened,
    /// and the guitar (and scoring's capture) with it.
    #[test]
    fn a_broken_sample_does_not_poison_the_input() {
        let shared = Arc::new(Shared::new(14));
        let (_ctx, crx) = rtrb::RingBuffer::new(16);
        let (ttx, _trx) = rtrb::RingBuffer::new(16);
        let (otx, _orx) = rtrb::RingBuffer::new(256);
        let mut inp = InputSide::new(
            InputConfig {
                rate: 48000,
                channel: 0,
                monitor: true,
                feed: false,
                input_gain: 1.0,
                board_trim_db: 0.0,
                onset_floor: 0.0,
                onset_bass: false,
                max_block: 256,
            },
            shared.clone(),
            crx,
            ttx,
            otx,
            MonitorSink::Duplex,
            None,
        );
        let mut data = [0.1f32; 256];
        data[10] = f32::NAN;
        data[20] = f32::INFINITY;
        data[30] = f32::MAX;
        for k in 0..40 {
            if k == 1 {
                data = std::array::from_fn(|i| 0.2 * (i as f32 * 0.05).sin());
            }
            let wet = inp.process_block(&data, 1, 0);
            assert!(wet.iter().all(|v| v.is_finite()), "block {k}");
            if k == 39 {
                assert!(wet.iter().any(|v| v.abs() > 0.05), "the guitar is back");
            }
        }
        assert!(shared.ch_peaks[0].get().is_finite() && shared.in_level.get().is_finite());
    }

    /// A tone as it was before P58.9: it can't ring out (crossfaded out over 30 ms, its tails cut).
    struct NoSpill(Box<dyn ToneProcessor>);

    impl ToneProcessor for NoSpill {
        fn process(&mut self, x: &mut [f32]) {
            self.0.process(x)
        }
        fn reset(&mut self) {
            self.0.reset()
        }
    }

    /// P58.9 (D883): a mid-song tone change from a board with a delay and a plate lets their tails ring out (the
    /// review: cut in 30 ms, 11.4 dB of the tail's energy lost), runs only them while they ring, lets the old board
    /// go once it's quiet, and allocates nothing on the audio thread.
    #[test]
    fn a_tone_change_lets_the_delay_and_reverb_ring_out() {
        use crate::board::{Block, Board, catalog, make_board};
        let rate = 48000u32;
        let block = |id: &str, knobs: &[(&str, f32)]| {
            let mut b = Block::new(catalog::find(id).unwrap());
            for (k, v) in knobs {
                let i = b.def().knob_index(k).unwrap();
                b.v[i] = *v;
            }
            b
        };
        let verse = Board::new(vec![
            block("amp_clean", &[]),
            block("cab_4x12", &[]),
            block(
                "digital_delay",
                &[("time", 300.0), ("repeats", 5.0), ("mix", 40.0)],
            ),
            block("plate", &[("time", 2.5), ("mix", 30.0)]),
        ]);
        let chorus = Board::new(vec![block("amp_clean", &[]), block("cab_4x12", &[])]);
        // a note, let ring for 0.3 s, then the strings muted; the tone changes at 0.5 s
        let note: Vec<f32> = (0..rate as usize * 7)
            .map(|n| {
                let t = n as f32 / rate as f32;
                if t < 0.3 {
                    0.3 * (std::f32::consts::TAU * 220.0 * t).sin() * (-t * 4.0).exp()
                } else {
                    0.0
                }
            })
            .collect();
        // what's heard; `change`: the new tone (wrapped or not) at 0.5 s; and the old board once it went
        let play = |change: Option<bool>| -> (Vec<f32>, usize) {
            let shared = Arc::new(Shared::new(14));
            let (mut ctx, crx) = rtrb::RingBuffer::new(16);
            let (ttx, mut trx) = rtrb::RingBuffer::new(64);
            let (otx, _orx) = rtrb::RingBuffer::new(256);
            let first = make_board(&verse, rate);
            let mut inp = InputSide::new(
                InputConfig {
                    rate,
                    channel: 0,
                    monitor: true,
                    feed: false,
                    input_gain: 1.0,
                    board_trim_db: 0.0,
                    onset_floor: 0.0,
                    onset_bass: false,
                    max_block: 128,
                },
                shared,
                crx,
                ttx,
                otx,
                MonitorSink::Duplex,
                Some(match change {
                    Some(false) => Box::new(NoSpill(first)),
                    _ => first,
                }),
            );
            let mut heard = Vec::with_capacity(note.len());
            for (k, c) in note.chunks(128).enumerate() {
                if k == (rate as usize / 2) / 128 && change.is_some() {
                    let _ = ctx.push(InCmd::Tone(Some(make_board(&chorus, rate)), ToneFade::Edit));
                }
                crate::alloc_count::watch();
                let wet = inp.process_block(c, 1, 0);
                let mut got = [0.0f32; 128];
                got[..wet.len()].copy_from_slice(wet);
                assert_eq!(
                    crate::alloc_count::calls(),
                    0,
                    "allocator calls on the audio thread"
                );
                heard.extend_from_slice(&got);
            }
            let mut gone = 0;
            while let Ok(t) = trx.pop() {
                if matches!(t, Trash::Tone(_)) {
                    gone += 1;
                }
            }
            (heard, gone)
        };
        let energy = |y: &[f32]| {
            y[(0.55 * rate as f32) as usize..]
                .iter()
                .map(|v| v * v)
                .sum::<f32>()
        };
        let (kept, _) = play(None);
        let (rung, gone) = play(Some(true));
        let (cut, _) = play(Some(false));
        let db = |y: &[f32]| 10.0 * (energy(y) / energy(&kept)).max(1e-12).log10();
        println!(
            "the tail after the change, against the old tone left on: rung out {:+.2} dB, cut {:+.1} dB",
            db(&rung),
            db(&cut)
        );
        assert!(db(&rung).abs() < 0.5, "rung out: {:+.2} dB", db(&rung));
        assert!(db(&cut) < -10.0, "the old way cut it ({:+.1} dB)", db(&cut));
        assert_eq!(gone, 1, "the old board let go once it was quiet");
    }

    /// P58.10 (D884): the input meter reads a pick the same whatever the buffer: a UI frame (16.7 ms) after it, it
    /// still shows it (it fell 5% a callback: 5.3 dB low at 64 frames), and a second on it has fallen about 20 dB at
    /// 64 frames and at 480 alike (it was 167 dB against 22).
    #[test]
    fn the_input_meter_falls_in_time_not_callbacks() {
        let rate = 48000u32;
        let read = |block: usize, after: f32| -> f32 {
            let shared = Arc::new(Shared::new(14));
            let (_ctx, crx) = rtrb::RingBuffer::new(16);
            let (ttx, _trx) = rtrb::RingBuffer::new(16);
            let (otx, _orx) = rtrb::RingBuffer::new(256);
            let mut inp = InputSide::new(
                InputConfig {
                    rate,
                    channel: 0,
                    monitor: false,
                    feed: false,
                    input_gain: 1.0,
                    board_trim_db: 0.0,
                    onset_floor: 0.0,
                    onset_bass: false,
                    max_block: block,
                },
                shared.clone(),
                crx,
                ttx,
                otx,
                MonitorSink::None,
                None,
            );
            let mut x = vec![0.0f32; block];
            x[block / 2] = 0.5;
            inp.process_block(&x, 1, 0);
            x.fill(0.0);
            let n = ((after * rate as f32) as usize).div_ceil(block);
            for _ in 0..n {
                inp.process_block(&x, 1, 0);
            }
            20.0 * (shared.in_peak.get() / 0.5).max(1e-9).log10()
        };
        let frame = [read(64, 1.0 / 60.0), read(480, 1.0 / 60.0)];
        let second = [read(64, 1.0), read(480, 1.0)];
        println!("a UI frame on: {frame:?} dB; a second on: {second:?} dB");
        assert!(frame.iter().all(|d| *d > -0.5), "{frame:?}");
        assert!(second.iter().all(|d| (*d + 19.0).abs() < 1.5), "{second:?}");
    }

    /// An input side of blocks of 64 with `tone`, its queue, and its trash.
    fn side(
        tone: Option<Box<dyn ToneProcessor>>,
    ) -> (
        InputSide,
        rtrb::Producer<InCmd>,
        rtrb::Consumer<Trash>,
        Arc<Shared>,
    ) {
        let shared = Arc::new(Shared::new(18));
        let (ctx, crx) = rtrb::RingBuffer::new(64);
        let (ttx, trx) = rtrb::RingBuffer::new(256);
        let (otx, _orx) = rtrb::RingBuffer::new(4096);
        let side = InputSide::new(
            InputConfig {
                rate: 48000,
                channel: 0,
                monitor: true,
                feed: false,
                input_gain: 1.0,
                board_trim_db: 0.0,
                onset_floor: 0.004,
                onset_bass: false,
                max_block: 64,
            },
            shared.clone(),
            crx,
            ttx,
            otx,
            MonitorSink::Duplex,
            tone,
        );
        (side, ctx, trx, shared)
    }

    /// What's heard of `x`, `at` called before each block with its number; no allocator call inside the input side.
    fn play(side: &mut InputSide, x: &[f32], mut at: impl FnMut(usize)) -> Vec<f32> {
        let mut heard = Vec::with_capacity(x.len());
        for (k, b) in x.chunks(64).enumerate() {
            at(k);
            crate::alloc_count::watch();
            let wet = side.process_block(b, 1, 0);
            let mut got = [0.0f32; 64];
            got[..wet.len()].copy_from_slice(wet);
            assert_eq!(
                crate::alloc_count::calls(),
                0,
                "allocator calls on the audio thread"
            );
            heard.extend_from_slice(&got[..b.len()]);
        }
        heard
    }

    /// What's heard of `x` with no rig and nothing going on.
    fn plain(x: &[f32]) -> Vec<f32> {
        play(&mut side(None).0, x, |_| {})
    }

    fn biggest_step(y: &[f32]) -> f32 {
        y.windows(2).fold(0.0, |m, w| m.max((w[1] - w[0]).abs()))
    }

    /// Plays a sine of its own (or the guitar at a gain, `hz` 0) whatever comes in.
    struct Sine {
        hz: f32,
        gain: f32,
        n: usize,
    }

    impl ToneProcessor for Sine {
        fn process(&mut self, x: &mut [f32]) {
            for v in x {
                *v = if self.hz == 0.0 {
                    *v * self.gain
                } else {
                    self.gain * (std::f32::consts::TAU * self.hz * self.n as f32 / 48000.0).sin()
                };
                self.n += 1;
            }
        }
        fn reset(&mut self) {}
    }

    fn sine(hz: f32, gain: f32) -> Option<Box<dyn ToneProcessor>> {
        Some(Box::new(Sine { hz, gain, n: 0 }))
    }

    /// P63 (E3, i): another rig comes in over 120 ms, and the loudness stays within 1.5 dB of the two all the way,
    /// whether they sound alike (they'd swell) or nothing alike (they'd dip); an edit's 30 ms is as it was.
    #[test]
    fn a_rig_change_over_120_ms_stays_within_1_5_db() {
        let x = vec![0.0f32; 48000];
        // (sines at one level: 1 kHz and 1.1 kHz beat every 10 ms, so a 10 ms window is their energies added)
        for (from, to) in [(1000.0, 1100.0), (1000.0, 1000.0)] {
            for (fade, ms) in [(ToneFade::Rig, 120), (ToneFade::Edit, 30)] {
                let (mut s, mut ctx, mut trash, _) = side(sine(from, 0.2));
                let y = play(&mut s, &x, |k| {
                    if k == 375 {
                        let _ = ctx.push(InCmd::Tone(
                            Some(Box::new(Sine {
                                hz: to,
                                gain: 0.2,
                                // (in step with the first, to the sample)
                                n: 375 * 64,
                            })),
                            fade,
                        ));
                    }
                });
                let db: Vec<f32> = y[12000..36000]
                    .chunks_exact(480)
                    .map(|w| {
                        10.0 * (w.iter().map(|v| v * v).sum::<f32>() / 480.0 / 0.02)
                            .max(1e-9)
                            .log10()
                    })
                    .collect();
                let (lo, hi) = db
                    .iter()
                    .fold((0.0f32, 0.0f32), |(l, h), d| (l.min(*d), h.max(*d)));
                let moved = db.iter().filter(|d| d.abs() > 0.05).count() * 10;
                println!(
                    "{from} to {to} Hz, {fade:?}: {lo:+.2} to {hi:+.2} dB, off the level for {moved} ms"
                );
                if fade == ToneFade::Rig {
                    assert!(lo > -1.55 && hi < 1.55, "{lo} {hi}");
                    assert!((60..=130).contains(&moved), "{moved} of {ms} ms");
                } else {
                    assert!(lo > -3.1 && hi < 0.05 && moved <= 40);
                }
                assert!(matches!(trash.pop(), Ok(Trash::Tone(_))), "the old one is let go");
            }
        }
    }

    /// The same on real rigs, playing. Two rigs hear one guitar, so where their phases fight a crossfade of any law
    /// dips: less than a cut or a hole would, and the rig fade no deeper than the edit's.
    #[test]
    fn a_rig_change_while_playing_leaves_no_hole() {
        use crate::board::{Block, Board, make_board};
        let board = |ids: &[&str]| Board::new(ids.iter().map(|i| Block::of(i).unwrap()).collect());
        let a = board(&["amp_clean", "cab_4x12"]);
        let x: Vec<f32> = (0..96000)
            .map(|n| {
                let t = n as f32 / 48000.0;
                (1..6)
                    .map(|h| {
                        0.15 / h as f32 * (std::f32::consts::TAU * 110.0 * h as f32 * t + h as f32).sin()
                    })
                    .sum()
            })
            .collect();
        let run = |first: &Board, change: Option<(&Board, ToneFade)>| {
            let (mut s, mut ctx, _t, _) = side(Some(make_board(first, 48000)));
            play(&mut s, &x, |k| {
                if let Some((b, fade)) = change
                    && k == 750
                {
                    let _ = ctx.push(InCmd::Tone(Some(make_board(b, 48000)), fade));
                }
            })
        };
        let db = |y: &[f32], at: usize| {
            10.0 * (y[at..at + 960].iter().map(|v| v * v).sum::<f32>() / 960.0).log10()
        };
        let ya = run(&a, None);
        for ids in [
            &["green", "amp_clean", "cab_4x12"][..],
            &["amp_lead", "cab_4x12"],
            &["amp_crunch", "cab_1x12"],
        ] {
            let b = board(ids);
            let yb = run(&b, None);
            let outside = |fade| {
                let y = run(&a, Some((&b, fade)));
                (47040..60000)
                    .step_by(480)
                    .fold((0.0f32, 0.0f32), |(lo, hi), at| {
                        let (p, q, d) = (db(&ya, at), db(&yb, at), db(&y, at));
                        (lo.min(d - p.min(q)), hi.max(d - p.max(q)))
                    })
            };
            let (rig, edit) = (outside(ToneFade::Rig), outside(ToneFade::Edit));
            println!(
                "clean to {ids:?}: {rig:.1?} dB outside the two rigs' own levels; an edit's fade {edit:.1?}"
            );
            assert!(rig.0 > -4.0 && rig.1 < 1.5, "to {ids:?}: {rig:?}");
        }
    }

    /// P63 (E1): our amp and cab for a capture that has its cab in it. What's above 4 kHz never jumps out.
    #[test]
    fn changing_to_a_capture_with_its_cab_makes_no_burst() {
        use crate::board::dsp::{Biquad, Filter};
        use crate::board::{Block, Board, make_board, nam};
        let json = nam::tests::tiny_capture(r#", "sample_rate": 48000"#);
        nam::register_nam(9041, &json).unwrap();
        let ours = Board::new(vec![
            Block::of("amp_lead").unwrap(),
            Block::of("cab_4x12").unwrap(),
        ]);
        let mut capture = Block::of("amp_nam").unwrap();
        capture.set_asset(9041);
        let theirs = Board::new(vec![capture]);
        let x = crate::board::tests_zipper::chord(2.0);
        let run = |first: &Board, then: Option<&Board>| -> Vec<f32> {
            let (mut s, mut ctx, _t, _) = side(Some(make_board(first, 48000)));
            let y = play(&mut s, &x, |k| {
                if let Some(b) = then
                    && k == 750
                {
                    let _ = ctx.push(InCmd::Tone(Some(make_board(b, 48000)), ToneFade::Rig));
                }
            });
            let high = |q| Biquad::new(48000.0, Filter::HighPass { f: 4000.0, q });
            let mut f = [high(0.54), high(1.31)];
            let y: Vec<f32> = y
                .iter()
                .map(|&v| {
                    let v = f[0].tick(v);
                    f[1].tick(v)
                })
                .collect();
            y.chunks(128)
                .map(|c| 10.0 * (c.iter().map(|v| v * v).sum::<f32>() / 128.0 + 1e-12).log10())
                .collect()
        };
        // (a second in: block 375 of 128)
        let most = |y: &[f32]| y[250..750].iter().fold(f32::MIN, |m, &v| m.max(v));
        for (name, a, b) in [
            ("ours to a capture", &ours, &theirs),
            ("a capture to ours", &theirs, &ours),
        ] {
            let (ya, yb, y) = (most(&run(a, None)), most(&run(b, None)), most(&run(a, Some(b))));
            println!("{name}: above 4 kHz {ya:.1} and {yb:.1} dB, {y:.1} at the most across the change");
            assert!(y < ya.max(yb) + 3.0, "{name}: {y} dB");
        }
        nam::unregister(9041);
    }

    /// P63: rigs flicked past faster than they fade in. Each used to cut the one still going out mid-wave.
    #[test]
    fn rigs_flicked_past_never_click_and_the_last_one_stays() {
        // the guitar as it is, or upside down: the biggest jump a cut can make
        let x: Vec<f32> = (0..96000)
            .map(|n| 0.5 * (std::f32::consts::TAU * 196.0 * n as f32 / 48000.0).sin())
            .collect();
        let own = biggest_step(&x);
        for every in [1, 4, 25] {
            let (mut s, mut ctx, mut trash, _) = side(sine(0.0, 1.0));
            let mut sent = 0;
            // (boxed before the blocks are counted: `play` watches the input side only)
            let y = play(&mut s, &x, |k| {
                if (300..700).contains(&k) && (k - 300).is_multiple_of(every) {
                    let g = if sent % 2 == 0 { -1.0 } else { 1.0 };
                    let fade = if sent % 3 == 0 {
                        ToneFade::Edit
                    } else {
                        ToneFade::Rig
                    };
                    let _ = ctx.push(InCmd::Tone(sine(0.0, g), fade));
                    sent += 1;
                    while trash.pop().is_ok() {}
                }
            });
            let last = if sent % 2 == 0 { 1.0 } else { -1.0 };
            let (step, end) = (biggest_step(&y[1000..]), y.len() - 100);
            println!(
                "{sent} rigs, one every {} ms: step {step:.4}, the guitar's own {own:.4}",
                every as f32 * 4.0 / 3.0
            );
            // (two the same way up swell by 1.5 dB as they cross, and so does the steepest of the guitar)
            assert!(step < own * 1.25, "a step of {step} in {own}");
            assert!(
                (y[end] - last * plain(&x)[end]).abs() < 1e-4,
                "the last one plays"
            );
            assert!(s.waiting.is_none() && s.fading.is_none());
        }
    }

    // -- a riff held (P63) -------------------------------------------------------------------------------------------

    /// The last phrase of a player who stopped, cut as the engine cuts it.
    fn riff() -> Arc<Riff> {
        let ring = super::super::CaptureRing::new(21);
        let mut x = vec![0.0f32; 48000 * 8];
        for (i, v) in x.iter_mut().enumerate() {
            *v = 0.0004 * ((i * 7919 % 1000) as f32 / 500.0 - 1.0);
        }
        let y = crate::riff::test_phrase(48000);
        let n = 48000 * 5 / 2;
        for (i, (o, v)) in x[48000 * 3..].iter_mut().zip(&y[..n]).enumerate() {
            *o += v * ((n - i) as f32 / 960.0).min(1.0);
        }
        ring.write(&x);
        Arc::new(crate::riff::last_phrase(&ring, false, 0.004).unwrap())
    }

    fn hold(ctx: &mut rtrb::Producer<InCmd>, r: Option<&Arc<Riff>>) {
        assert!(ctx.push(InCmd::Riff(r.cloned(), 0)).is_ok());
    }

    fn level_db(y: &[f32]) -> f32 {
        10.0 * (y.iter().map(|v| v * v).sum::<f32>() / y.len() as f32)
            .max(1e-12)
            .log10()
    }

    #[test]
    fn a_held_riff_loops_without_a_click_at_the_seam() {
        let r = riff();
        let own = biggest_step(&r.samples);
        let (mut s, mut ctx, _trash, shared) = side(None);
        hold(&mut ctx, Some(&r));
        let n = r.samples.len();
        let y = play(&mut s, &vec![0.0; 4 * n], |_| {});
        // (past the first 10 ms, where it fades in: the riff over and over, to the bit)
        assert!((480..4 * n).all(|i| y[i] == r.samples[i % n]));
        let seams: Vec<f32> = (1..4)
            .map(|k| biggest_step(&y[k * n - 480..k * n + 480]))
            .collect();
        // (the join itself, before the first pick comes in again)
        let joins: Vec<f32> = (1..4)
            .map(|k| biggest_step(&y[k * n - 960..k * n + 300]))
            .collect();
        println!(
            "round every {:.2} s; steps with the pick after it {seams:.4?}, at the join {joins:.4?}, the riff's own {own:.4}",
            r.seconds()
        );
        assert!(joins.iter().all(|j| *j < own * 0.02));
        assert!(biggest_step(&y) <= own, "{} in {own}", biggest_step(&y));
        let at = RiffAt::unpack(shared.riff_at.load(Ordering::Relaxed)).unwrap();
        assert_eq!((at.len, at.aside), (n, false));
        assert!(at.at < n);
        // through a driven rig it is no worse: the rig never hears a break
        let rig = crate::board::Board::new(vec![crate::board::Block::of("amp_lead").unwrap()]);
        let (mut s, mut ctx, _trash, _) = side(Some(crate::board::make_board(&rig, 48000)));
        hold(&mut ctx, Some(&r));
        let y = play(&mut s, &vec![0.0; 3 * n], |_| {});
        let (seam, own) = (
            biggest_step(&y[2 * n - 960..2 * n + 100]),
            biggest_step(&y[4800..2 * n - 960]),
        );
        println!("on a lead amp: {seam:.4} at the seam, {own:.4} in the playing");
        assert!(seam < own);
    }

    #[test]
    fn holding_and_letting_go_fade_and_never_allocate() {
        let live: Vec<f32> = (0..48000 * 3)
            .map(|n| 0.3 * (std::f32::consts::TAU * 196.0 * n as f32 / 48000.0).sin())
            .collect();
        // (two riffs that never rest: every change is met mid-wave)
        let ring = |hz: f32| {
            Arc::new(Riff {
                rate: 48000,
                samples: (0..48000)
                    .map(|n| 0.3 * (std::f32::consts::TAU * hz * n as f32 / 48000.0).cos())
                    .collect(),
                starts: vec![0],
                level: 0.2,
            })
        };
        let (a, b) = (ring(110.0), ring(147.0));
        let (mut s, mut ctx, mut trash, shared) = side(None);
        let y = play(&mut s, &live, |k| match k {
            300 => hold(&mut ctx, Some(&a)),
            600 => hold(&mut ctx, Some(&b)),
            900 => hold(&mut ctx, None),
            1200 => hold(&mut ctx, Some(&a)),
            1201 => hold(&mut ctx, None),
            1300 => drop(ctx.push(InCmd::RiffAside(true))),
            1301 => hold(&mut ctx, Some(&a)),
            1500 => drop(ctx.push(InCmd::RiffAside(false))),
            1800 => hold(&mut ctx, None),
            _ => {}
        });
        // the steepest any of them goes, and a full swing's share of a fade's sample
        let most = biggest_step(&live) + 0.6 / 480.0;
        let step = biggest_step(&y);
        println!("largest step {step:.4}; allowed {most:.4}");
        assert!(step < most);
        for (k, what) in [
            (300, "held"),
            (600, "another"),
            (900, "let go"),
            (1500, "back"),
            (1800, "let go"),
        ] {
            let at = k * 64;
            let db: Vec<f32> = (0..4)
                .map(|w| level_db(&y[at + w * 480..at + (w + 1) * 480]) - level_db(&live[..4800]))
                .collect();
            println!("{what}: {db:.1?} dB in the 10 ms steps from there");
            assert!(db.iter().all(|d| (-5.5..2.5).contains(d)), "no hole, no bump");
        }
        let alone = plain(&live);
        assert!(
            (y.len() - 4800..y.len()).all(|i| y[i] == alone[i]),
            "the guitar again"
        );
        assert_eq!(shared.riff_at.load(Ordering::Relaxed), 0);
        let mut back = 0;
        while let Ok(t) = trash.pop() {
            back += matches!(t, Trash::Riff(_)) as usize;
        }
        assert_eq!(
            (back, Arc::strong_count(&a), Arc::strong_count(&b)),
            (4, 1, 1),
            "all handed back"
        );
    }

    /// Everything that listens to the player hears the same with a riff held as without one.
    #[test]
    fn the_tuner_and_plucks_hear_the_live_guitar_while_a_riff_is_held() {
        let live: Vec<f32> = (0..48000 * 2)
            .map(|n| {
                let t = (n % 24000) as f32 / 48000.0;
                0.3 * (-4.0 * t).exp() * (std::f32::consts::TAU * 146.8 * t).sin()
            })
            .collect();
        let r = riff();
        let run = |held: bool| {
            let shared = Arc::new(Shared::new(18));
            let (mut ctx, crx) = rtrb::RingBuffer::new(16);
            let (ttx, _trx) = rtrb::RingBuffer::new(16);
            let (otx, mut orx) = rtrb::RingBuffer::new(256);
            let cfg = InputConfig {
                rate: 48000,
                channel: 0,
                monitor: true,
                feed: false,
                input_gain: 1.0,
                board_trim_db: 0.0,
                onset_floor: 0.004,
                onset_bass: false,
                max_block: 64,
            };
            let mut s = InputSide::new(cfg, shared.clone(), crx, ttx, otx, MonitorSink::Duplex, None);
            if held {
                hold(&mut ctx, Some(&r));
            }
            let mut meters = Vec::new();
            let y = play(&mut s, &live, |_| {
                meters.push((
                    shared.in_level.get(),
                    shared.in_peak.get(),
                    shared.ch_peaks[0].get(),
                ));
            });
            let mut heard = vec![0.0; live.len()];
            assert!(shared.capture.read(0, &mut heard));
            let plucks: Vec<(u64, f32)> = std::iter::from_fn(|| orx.pop().ok())
                .map(|o| (o.index, o.energy))
                .collect();
            (
                heard,
                plucks,
                meters,
                y,
                shared.fed_level.get(),
                shared.in_level.get(),
            )
        };
        let (a, b) = (run(false), run(true));
        assert!(a.1.len() >= 4, "{:?}", a.1);
        assert!(
            a.0 == b.0 && a.1 == b.1 && a.2 == b.2,
            "the ring, the plucks and the meters"
        );
        assert_ne!(a.3, b.3, "but what's heard is the riff");
        assert_eq!(a.4, a.5, "no riff: the rig is fed the guitar");
        assert_ne!(b.4, b.5, "a riff: the line shows it");
    }

    #[test]
    fn a_paused_loop_lets_the_live_guitar_through_and_comes_back() {
        let live: Vec<f32> = (0..48000 * 6)
            .map(|n| 0.01 * (std::f32::consts::TAU * 330.0 * n as f32 / 48000.0).sin())
            .collect();
        let r = riff();
        let (mut s, mut ctx, _trash, shared) = side(None);
        hold(&mut ctx, Some(&r));
        let at = |v: &Arc<Shared>| RiffAt::unpack(v.riff_at.load(Ordering::Relaxed)).unwrap();
        let mut seen = Vec::new();
        let y = play(&mut s, &live, |k| {
            match k {
                // (1 s in: 0.25 s a note, so in the fifth note)
                800 => drop(ctx.push(InCmd::RiffAside(true))),
                2250 => drop(ctx.push(InCmd::RiffAside(false))),
                _ => {}
            }
            if [799, 1000, 2249].contains(&k) {
                seen.push(at(&shared));
            }
        });
        let alone = plain(&live);
        assert!(
            (800 * 64 + 480..2250 * 64).all(|i| y[i] == alone[i]),
            "the guitar"
        );
        assert!(
            !seen[0].aside && seen[1].aside && seen[1].at == seen[2].at,
            "it stands still: {seen:?}"
        );
        // back at the start of the note it stopped in
        let note = r.note_at(seen[1].at);
        assert!(note > 0 && seen[1].at - note < 12_500, "{note} {seen:?}");
        let back = 2250 * 64;
        assert!(
            (480..9600).all(|i| y[back + i] == r.samples[note + i]),
            "from its pick on"
        );
        assert!(biggest_step(&y) <= biggest_step(&r.samples) + 0.01);
    }

    /// The riff steps aside in the block your pluck is found in, stays so while you play, and comes back that long after
    /// your last note. A bump far under its own picking doesn't stop it.
    #[test]
    fn a_riff_gives_way_the_moment_you_play() {
        let r = riff();
        let mut live = vec![0.0f32; 48000 * 6];
        let pluck = |live: &mut [f32], at: f32, gain: f32| {
            for (i, v) in live[(at * 48000.0) as usize..].iter_mut().take(24000).enumerate() {
                let t = i as f32 / 48000.0;
                *v += gain * (-8.0 * t).exp() * (std::f32::consts::TAU * 196.0 * t).sin();
            }
        };
        pluck(&mut live, 0.5, r.level * 0.05);
        for at in [1.0, 1.6, 2.2] {
            pluck(&mut live, at, 0.2);
        }
        let (mut s, mut ctx, _trash, shared) = side(None);
        hold(&mut ctx, Some(&r));
        let _ = ctx.push(InCmd::RiffGivesWay(1.0));
        let mut aside = Vec::new();
        play(&mut s, &live, |k| {
            let v = RiffAt::unpack(shared.riff_at.load(Ordering::Relaxed)).is_some_and(|a| a.aside);
            if aside.last().map_or(v, |&(_, was)| was != v) {
                aside.push((k as f32 * 64.0 / 48000.0, v));
            }
        });
        println!("aside at {aside:.3?}");
        let [(from, true), (to, false)] = aside[..] else {
            panic!("{aside:?}")
        };
        assert!((1.0..1.02).contains(&from), "within 20 ms of the pick");
        assert!((3.2..3.23).contains(&to), "1 s after the last note");
    }

    /// P63 (f2): each piece's level by its uid, at 0 when it's off, and nothing left when the rig goes.
    #[test]
    fn each_piece_reports_its_level() {
        use crate::board::{Block, Board, make_board};
        let board = |ids: &[&str]| Board::new(ids.iter().map(|i| Block::of(i).unwrap()).collect());
        let b = board(&["green", "amp_clean", "cab_4x12", "digital_delay"]);
        let uid = |k: usize| b.blocks[k].uid;
        let (mut s, mut ctx, _t, shared) = side(Some(make_board(&b, 48000)));
        let read = || -> Vec<(u32, f32)> {
            let v = shared.pieces.iter().map(|p| p.load(Ordering::Relaxed));
            v.filter(|v| *v != 0)
                .map(|v| ((v >> 32) as u32, f32::from_bits(v as u32)))
                .collect()
        };
        let x: Vec<f32> = (0..24000)
            .map(|n| 0.2 * (std::f32::consts::TAU * 196.0 * n as f32 / 48000.0).sin())
            .collect();
        // (until the echoes have settled)
        for _ in 0..7 {
            play(&mut s, &x, |_| {});
        }
        let y = play(&mut s, &x, |_| {});
        let v = read();
        assert_eq!(
            v.iter().map(|p| p.0).collect::<Vec<_>>(),
            (0..4).map(uid).collect::<Vec<_>>()
        );
        assert!(v.iter().all(|p| p.1 > 0.01), "{v:?}");
        // the last piece's is what comes out, before the rig's level and limiter (both out of the way here)
        let out = y[y.len() - 2400..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        println!("{v:.3?}, out {out:.3}");
        assert!((v[3].1 / out - 1.0).abs() < 0.1, "{v:?} {out}");
        // one off: down to nothing as the meters fall; the rest play on
        let _ = ctx.push(InCmd::Board(BoardCmd::Bypass {
            uid: uid(0),
            on: false,
        }));
        for _ in 0..8 {
            play(&mut s, &x, |_| {});
        }
        let v = read();
        assert!(v[0].1 < 1e-3 && v[1].1 > 0.01, "{v:?}");
        // another rig: its pieces only; not heard: none
        let c = board(&["amp_lead"]);
        let _ = ctx.push(InCmd::Tone(Some(make_board(&c, 48000)), ToneFade::Rig));
        play(&mut s, &x, |_| {});
        assert_eq!(read().iter().map(|p| p.0).collect::<Vec<_>>(), [c.blocks[0].uid]);
        let _ = ctx.push(InCmd::Monitor(false));
        play(&mut s, &x, |_| {});
        assert!(read().is_empty());
    }
}
