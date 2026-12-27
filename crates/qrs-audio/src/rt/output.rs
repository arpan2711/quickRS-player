//! The output callback's work: the song transport, preview clips, the monitored guitar, a soft limiter, the song
//! clock. Times given to commands are song seconds at the original tempo; the playing buffer is either the song
//! itself or a slowed-down copy whose frame f plays song time f / rate * speed. The song fades in when it starts and
//! out when it's paused (DECLICK), so neither clicks (note by note pauses it at every note).

use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::beat::Beat;
use super::{Clip, Declick, Fader, OutCmd, PeakMeter, Ramp, Shared, StretchBuffer, Trash, discard};
use crate::clock::{SongClock, now_ns};
use crate::decode::{SONG_MAKEUP, SongBuffer};

/// Seconds the song fades over when it starts or is paused (at most a block: a shorter block fades over itself).
pub const DECLICK: f64 = 0.005;
/// How long the song's level (P57.15, D731) takes to glide its whole range (0 to 1): a 7 dB cut turned on or off
/// moves over about 30 ms, a level change with no step in it.
pub const LEVEL_GLIDE: f64 = 0.05;

/// Seconds the monitored guitar fades over when it's switched on or off (P58.7, D881).
pub const MONITOR_FADE: f32 = 0.005;
/// Seconds a jump in the guitar stream (stopped, started, skipped ahead) is bent back over (P58.7).
pub const GUITAR_DECLICK: f32 = 0.002;

/// Seconds the song crossfades over where it jumps while heard (P58.6, D880): a seek, a loop going round, a new stem
/// or synth mix, a new speed. The outgoing read position plays on under the new one and fades out (equal power: the
/// two places aren't correlated; equal gain for a new mix of the same moment, which is).
pub const XFADE: f64 = 0.008;

/// A buffer the song plays from.
enum Src {
    Song(Arc<SongBuffer>),
    Stretch(Arc<StretchBuffer>),
}

impl Src {
    fn into_trash(self) -> Trash {
        match self {
            Src::Song(s) => Trash::Song(s),
            Src::Stretch(s) => Trash::Stretch(s),
        }
    }
}

/// Where a crossfade is: `pos` of `len` frames, equal power or equal gain.
#[derive(Clone, Copy)]
struct Xf {
    pos: usize,
    len: usize,
    power: bool,
}

impl Xf {
    /// The incoming side's gain `i` frames into this block (the outgoing side's is `out`).
    #[inline]
    fn gain_in(&self, i: usize) -> f32 {
        let p = ((self.pos + i) as f32 / self.len.max(1) as f32).min(1.0);
        if self.power {
            (p * std::f32::consts::FRAC_PI_2).sin()
        } else {
            p
        }
    }

    #[inline]
    fn gain_out(&self, i: usize) -> f32 {
        let p = ((self.pos + i) as f32 / self.len.max(1) as f32).min(1.0);
        if self.power {
            (p * std::f32::consts::FRAC_PI_2).cos()
        } else {
            1.0 - p
        }
    }

    fn done(&self) -> bool {
        self.pos >= self.len
    }
}

/// The song's outgoing read position, fading out under the new one. Its buffer `Arc` leaves through the trash.
struct Tail {
    src: Src,
    frame: usize,
    xf: Xf,
    /// The level it was heard at when it started going (a jump during a crossfade).
    g0: f32,
}

/// Outgoing positions playing at once (a third jump inside one crossfade drops the quietest).
const TAILS: usize = 2;

/// Where the monitored guitar comes from.
pub enum MonitorSource {
    /// Handed to `process` by the duplex callback.
    Duplex,
    /// From another device's input callback, through a cushion kept at a steady fill.
    /// Boxed so a swap moves the Box in and out: nothing allocated or freed on the audio thread.
    Cushion(Box<Cushion>),
    None,
}

/// The guitar's cushion between two devices' clocks: kept at a steady fill; when the clocks drift apart, one
/// sample more or less is taken per block (and stretched to the block, inaudibly) instead of leaving gaps. After a
/// stall it skips ahead; when it runs dry it goes quiet for a block and refills.
pub struct Cushion {
    pub rx: rtrb::Consumer<f32>,
    /// Frames.
    pub target: usize,
    primed: bool,
    fill: f64,
    /// The last pull skipped ahead (a jump in the guitar, for the output's declick).
    skipped: bool,
    scratch: Vec<f32>,
}

impl Cushion {
    pub fn new(rx: rtrb::Consumer<f32>, target: usize, max_block: usize) -> Cushion {
        Cushion {
            rx,
            target,
            primed: false,
            fill: 0.0,
            skipped: false,
            scratch: vec![0.0; max_block + 8],
        }
    }

    /// Fill `out` (mono, `frames` samples); false when there's nothing to play this block.
    fn pull(&mut self, out: &mut [f32], gaps: &std::sync::atomic::AtomicU32) -> bool {
        let frames = out.len();
        let target = self.target;
        let mut avail = self.rx.slots();
        self.skipped = false;
        if avail > target + 8 * frames {
            // long stall on the output side: skip ahead to the target fill
            if let Ok(c) = self.rx.read_chunk(avail - target) {
                c.commit_all();
            }
            avail = target;
            self.skipped = true;
        }
        if !self.primed {
            if avail < target {
                return false; // still filling
            }
            self.primed = true;
            self.fill = avail as f64;
        }
        if avail < frames {
            self.primed = false;
            gaps.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        self.fill = self.fill * 0.995 + avail as f64 * 0.005;
        let mut take = frames;
        if self.fill > (target + 48) as f64 && avail > frames {
            take = frames + 1;
        } else if self.fill < target as f64 - 48.0 && frames > 1 {
            take = frames - 1;
        }
        let take = take.min(self.scratch.len());
        let Ok(chunk) = self.rx.read_chunk(take) else {
            return false;
        };
        let (a, b) = chunk.as_slices();
        self.scratch[..a.len()].copy_from_slice(a);
        self.scratch[a.len()..a.len() + b.len()].copy_from_slice(b);
        chunk.commit_all();
        let s = &self.scratch;
        if take == frames {
            out.copy_from_slice(&s[..frames]);
        } else {
            let scale = (take - 1) as f32 / (frames - 1).max(1) as f32;
            for (i, o) in out.iter_mut().enumerate() {
                let p = i as f32 * scale;
                let k = (p as usize).min(take - 1);
                let frac = p - k as f32;
                let k1 = (k + 1).min(take - 1);
                *o = s[k] + (s[k1] - s[k]) * frac;
            }
        }
        true
    }
}

struct Preview {
    clip: Arc<Clip>,
    pos: usize,
    /// A looped one has gone round.
    round: bool,
    gain: f32,
    target: f32,
    looped: bool,
    /// Seconds for a full fade in or out.
    fade: f32,
    id: u64,
}

/// Mix a clip into `mix` (stereo); true when it has finished (played out, or faded to nothing).
fn mix_clip(p: &mut Preview, mix: &mut [f32], frames: usize, rate: u32, sg: f32) -> bool {
    let clip_frames = p.clip.frames();
    let fade_step = frames as f32 / (rate as f32 * p.fade);
    let g0 = p.gain;
    let g1 = if p.target > g0 {
        (g0 + fade_step).min(p.target)
    } else {
        (g0 - fade_step).max(p.target)
    };
    let mut i = 0;
    while i < frames {
        if p.pos >= clip_frames {
            if p.looped && clip_frames > 0 {
                p.pos = 0;
                p.round = true;
            } else {
                break;
            }
        }
        let n = (frames - i).min(clip_frames - p.pos);
        // a looped clip dips to nothing at its ends over DECLICK, so going round doesn't click (P58.6)
        let edge = ((rate as f64 * DECLICK) as usize).clamp(1, (clip_frames / 4).max(1));
        for k in 0..n {
            let at = p.pos + k;
            let e = if p.looped {
                ((at + 1).min(clip_frames - at) as f32 / edge as f32).min(1.0)
            } else {
                1.0
            };
            let g = (g0 + (g1 - g0) * (i + k) as f32 / frames as f32) * sg * e;
            mix[2 * (i + k)] += p.clip.samples[2 * (p.pos + k)] * g;
            mix[2 * (i + k) + 1] += p.clip.samples[2 * (p.pos + k) + 1] * g;
        }
        p.pos += n;
        i += n;
    }
    p.gain = g1;
    (g1 <= 0.0 && p.target <= 0.0) || (!p.looped && p.pos >= clip_frames)
}

/// What the output side starts with (carried over when devices are reopened).
#[derive(Clone)]
pub struct OutputState {
    pub song: Option<Arc<SongBuffer>>,
    pub stretched: Option<Arc<StretchBuffer>>,
    pub speed: f64,
    /// Song seconds.
    pub position: f64,
    pub playing: bool,
    pub song_gain: f32,
    /// The song's even-level cut (P57.15, D731) as a gain (1: none), times `song_gain`.
    pub song_level: f32,
    pub guitar_gain: f32,
    /// The master volume (P57.14): scales what's heard, not what's recorded.
    pub master_gain: f32,
    pub monitor: bool,
}

impl Default for OutputState {
    fn default() -> Self {
        OutputState {
            song: None,
            stretched: None,
            speed: 1.0,
            position: 0.0,
            playing: false,
            song_gain: 0.8,
            song_level: 1.0,
            guitar_gain: 0.8,
            master_gain: 1.0,
            monitor: true,
        }
    }
}

pub struct OutputSide {
    pub rate: u32,
    shared: Arc<Shared>,
    commands: rtrb::Consumer<OutCmd>,
    trash: rtrb::Producer<Trash>,
    monitor: MonitorSource,
    song: Option<Arc<SongBuffer>>,
    stretched: Option<Arc<StretchBuffer>>,
    speed: f64,
    /// Frames into the playing buffer (the song, or the stretched copy).
    frame: usize,
    playing: bool,
    /// The song starts from silence in the next block it plays.
    fade_in: bool,
    /// Paused: the next block fades the song out, then it stops.
    fade_out: bool,
    /// The song coming in after a jump (P58.6): its crossfade with the tails.
    xin: Option<Xf>,
    /// Outgoing read positions fading out (P58.6).
    tails: [Option<Tail>; TAILS],
    song_gain: Ramp,
    /// The song's even-level cut (P57.15): glides over `LEVEL_GLIDE`, multiplied into the song's gain.
    song_level: Ramp,
    guitar_gain: Ramp,
    /// The guitar after its level (P58.3, D802): the board limits at -3 dBFS, but GUITAR up to 200 % put its peaks
    /// up to +3 dBFS into the mix's soft clip. This turns them down instead, from the board's own limit, so at 100 %
    /// and under a board's output passes as it was.
    guitar_limit: crate::board::dsp::Limiter,
    master_gain: Ramp,
    /// The monitored guitar's level as heard: glides when monitoring is switched (P58.7).
    monitor_fade: Fader,
    /// The guitar arrived last block (its stream stopping or starting is a jump to bend back).
    guitar_live: bool,
    /// Bends back jumps in the guitar.
    declick: Declick,
    preview: Option<Preview>,
    /// A clip that was replaced, fading out under the new one.
    preview_old: Option<Preview>,
    /// The newest preview id taken from the queue (published after the clip's state).
    preview_taken: u64,
    /// A seek mark taken from the queue, published with the next clock.
    mark: Option<u64>,
    /// Which output channels get the stereo mix (RS_ASIO's BaseChannel).
    pub base_channel: usize,
    /// Output latency beyond what the backend's timestamps include (seconds).
    pub extra_latency: f64,
    /// The click or the drum loop two Settings pages play.
    beat: Beat,
    /// The record tap (P23.9): what's heard, written after the limiter.
    record: Option<Arc<super::record::RecordTap>>,
    /// The click on the song's beats (P54.9).
    click: super::click::ClickPlayer,
    /// The output meter (P58.10).
    out_meter: PeakMeter,
    rec: Vec<f32>,
    mix: Vec<f32>,
    guitar: Vec<f32>,
}

impl OutputSide {
    pub fn new(
        rate: u32,
        state: OutputState,
        shared: Arc<Shared>,
        commands: rtrb::Consumer<OutCmd>,
        trash: rtrb::Producer<Trash>,
        monitor: MonitorSource,
        max_block: usize,
    ) -> OutputSide {
        let mut o = OutputSide {
            rate,
            shared,
            commands,
            trash,
            monitor,
            song: state.song,
            stretched: state.stretched,
            speed: state.speed,
            frame: 0,
            playing: state.playing,
            fade_in: state.playing,
            fade_out: false,
            xin: None,
            tails: [None, None],
            song_gain: Ramp::new(state.song_gain),
            song_level: Ramp::new(state.song_level),
            guitar_gain: Ramp::new(state.guitar_gain),
            guitar_limit: crate::board::dsp::Limiter::with_threshold(
                rate as f32,
                GUITAR_LIMIT_DB,
                GUITAR_LIMIT_ATTACK_MS,
            ),
            master_gain: Ramp::new(state.master_gain),
            monitor_fade: Fader::new(if state.monitor { 1.0 } else { 0.0 }, rate, MONITOR_FADE),
            guitar_live: false,
            declick: Declick::new(rate, GUITAR_DECLICK),
            preview: None,
            preview_old: None,
            preview_taken: 0,
            mark: None,
            base_channel: 0,
            extra_latency: 0.0,
            beat: Beat::new(rate),
            record: None,
            click: Default::default(),
            out_meter: PeakMeter::default(),
            rec: vec![0.0; max_block.max(64) * 2],
            mix: vec![0.0; max_block.max(64) * 2],
            guitar: vec![0.0; max_block.max(64)],
        };
        o.frame = o.frame_for(state.position);
        o.publish(now_ns(), 0);
        o
    }

    fn song_len(&self) -> usize {
        match (&self.stretched, &self.song) {
            (Some(s), _) => s.frames,
            (None, Some(s)) => s.frames(),
            _ => 0,
        }
    }

    fn duration(&self) -> f64 {
        self.song.as_ref().map(|s| s.duration()).unwrap_or(0.0)
    }

    fn frame_for(&self, t: f64) -> usize {
        let t = t.clamp(0.0, self.duration());
        (t / self.speed * self.rate as f64) as usize
    }

    fn time_of(&self, frame: usize) -> f64 {
        (frame as f64 / self.rate as f64 * self.speed).min(self.duration())
    }

    fn finished(&self) -> bool {
        self.song.is_none()
            || self.frame + (self.rate as usize / 20) >= self.song_len()
            || self.time_of(self.frame) >= self.duration() - 0.05
    }

    /// The buffer playing now (another reference to it: no allocation).
    fn playing_src(&self) -> Option<Src> {
        match (&self.stretched, &self.song) {
            (Some(s), _) => Some(Src::Stretch(s.clone())),
            (None, Some(s)) => Some(Src::Song(s.clone())),
            _ => None,
        }
    }

    /// The song is being heard now: a jump in it would be a click.
    fn heard(&self) -> bool {
        self.playing && !self.fade_in
    }

    /// The song jumps while heard (P58.6): what it was playing (`src` from `frame`) fades out over `XFADE` while the
    /// new place comes in. A pause on its way out stops at once instead (the tail is its fade).
    fn jump(&mut self, src: Src, frame: usize, power: bool) {
        let len = ((self.rate as f64 * XFADE) as usize).max(1);
        // heard at the level the incoming side had reached, if this lands inside another crossfade
        let g0 = match self.xin {
            Some(x) if !x.done() => x.gain_in(0),
            _ => 1.0,
        };
        let level = |t: &Option<Tail>| t.as_ref().map_or(-1.0, |t| t.g0 * t.xf.gain_out(0));
        let slot = match self.tails.iter().position(|t| t.is_none()) {
            Some(i) => i,
            None => {
                let i = if level(&self.tails[0]) <= level(&self.tails[1]) {
                    0
                } else {
                    1
                };
                if let Some(t) = self.tails[i].take() {
                    discard(&mut self.trash, t.src.into_trash());
                }
                i
            }
        };
        self.tails[slot] = Some(Tail {
            src,
            frame,
            xf: Xf { pos: 0, len, power },
            g0,
        });
        self.xin = Some(Xf { pos: 0, len, power });
        if self.fade_out {
            self.playing = false;
            self.fade_out = false;
        }
    }

    /// Mix the outgoing read positions (`g0`, `step`: the song's gain over the block).
    fn mix_tails(&mut self, frames: usize, g0: f32, step: f32) {
        let mix = &mut self.mix;
        for slot in self.tails.iter_mut() {
            let Some(t) = slot.as_mut() else { continue };
            let n = frames.min(t.xf.len.saturating_sub(t.xf.pos));
            match &t.src {
                Src::Song(s) => {
                    let len = s.frames();
                    for i in 0..n.min(len.saturating_sub(t.frame)) {
                        let f = t.frame + i;
                        let g = (g0 + step * i as f32) * t.g0 * t.xf.gain_out(i) / 32768.0;
                        mix[2 * i] += s.samples[2 * f] as f32 * g;
                        mix[2 * i + 1] += s.samples[2 * f + 1] as f32 * g;
                    }
                }
                Src::Stretch(s) => {
                    if s.is_ready(t.frame, t.frame + n) {
                        for i in 0..n.min(s.frames.saturating_sub(t.frame)) {
                            let f = t.frame + i;
                            let g = (g0 + step * i as f32) * t.g0 * t.xf.gain_out(i);
                            mix[2 * i] += s.sample(2 * f) * g;
                            mix[2 * i + 1] += s.sample(2 * f + 1) * g;
                        }
                    } else {
                        t.xf.pos = t.xf.len;
                    }
                }
            }
            t.frame += n;
            t.xf.pos += n;
            if t.xf.done()
                && let Some(t) = slot.take()
            {
                discard(&mut self.trash, t.src.into_trash());
            }
        }
    }

    fn apply_commands(&mut self) {
        while let Ok(cmd) = self.commands.pop() {
            match cmd {
                OutCmd::Song(s) => {
                    // (a song heard when another loads fades out under it, P58.6)
                    if self.heard()
                        && let Some(src) = self.playing_src()
                    {
                        self.jump(src, self.frame, true);
                    }
                    if let Some(old) = std::mem::replace(&mut self.song, s) {
                        discard(&mut self.trash, Trash::Song(old));
                    }
                    if let Some(old) = self.stretched.take() {
                        discard(&mut self.trash, Trash::Stretch(old));
                    }
                    self.xin = None;
                    self.speed = 1.0;
                    self.frame = 0;
                    self.playing = false;
                    self.fade_in = false;
                    self.fade_out = false;
                }
                OutCmd::Replace(s) => {
                    // the new mix of the same moment comes in under the old one (equal gain: they're correlated)
                    let heard = self.heard() && self.stretched.is_none();
                    if let Some(old) = self.song.replace(s) {
                        if heard {
                            self.jump(Src::Song(old), self.frame, false);
                        } else {
                            discard(&mut self.trash, Trash::Song(old));
                        }
                    }
                    self.frame = self.frame.min(self.song_len());
                }
                OutCmd::Play(from) => {
                    if self.song.is_some() {
                        if let Some(t) = from {
                            let to = self.frame_for(t);
                            if self.heard()
                                && to != self.frame
                                && let Some(src) = self.playing_src()
                            {
                                // playing on from somewhere else: a crossfade, not a stop and a fade in
                                self.jump(src, self.frame, true);
                                self.playing = true;
                            }
                            self.frame = to;
                        } else if self.finished() {
                            self.frame = 0;
                        }
                        // from silence; or, if a pause hasn't faded it out yet, it just carries on
                        self.fade_in = !self.playing;
                        self.fade_out = false;
                        self.playing = true;
                    }
                }
                OutCmd::Pause => {
                    self.fade_out = self.playing;
                    self.fade_in = false;
                }
                OutCmd::Seek(t) => {
                    let to = self.frame_for(t);
                    if self.heard()
                        && to != self.frame
                        && let Some(src) = self.playing_src()
                    {
                        self.jump(src, self.frame, true);
                    }
                    self.frame = to;
                }
                OutCmd::Mark(n) => self.mark = Some(n),
                OutCmd::Speed(speed, buf) => {
                    let t = self.time_of(self.frame);
                    let (heard, from) = (self.heard(), self.frame);
                    let old = match std::mem::replace(&mut self.stretched, buf) {
                        Some(o) => Some(Src::Stretch(o)),
                        None if heard => self.song.clone().map(Src::Song),
                        None => None,
                    };
                    self.speed = if self.stretched.is_some() { speed } else { 1.0 };
                    self.frame = self.frame_for(t);
                    if let Some(src) = old {
                        if heard {
                            // the old speed fades out under the new one (or under silence while it's made)
                            self.jump(src, from, true);
                            self.playing = true;
                        } else {
                            discard(&mut self.trash, src.into_trash());
                        }
                    }
                }
                OutCmd::SongGain(g) => self.song_gain.target = g,
                OutCmd::SongLevel(g, glide) => {
                    self.song_level.target = g;
                    if !glide {
                        self.song_level.value = g;
                    }
                }
                OutCmd::GuitarGain(g) => self.guitar_gain.target = g,
                OutCmd::MasterGain(g) => self.master_gain.target = g,
                OutCmd::Monitor(m) => self.monitor_fade.target = if m { 1.0 } else { 0.0 },
                OutCmd::Preview {
                    clip,
                    fade,
                    looped,
                    id,
                } => {
                    let p = Preview {
                        clip,
                        pos: 0,
                        round: false,
                        gain: if fade { 0.0 } else { 1.0 },
                        target: 1.0,
                        looped,
                        fade: 0.25,
                        id,
                    };
                    self.preview_taken = id;
                    if let Some(mut old) = self.preview.replace(p) {
                        // the clip being replaced fades out quickly under the new one (no pop on restart)
                        old.target = 0.0;
                        old.fade = 0.02;
                        if let Some(older) = self.preview_old.replace(old) {
                            discard(&mut self.trash, Trash::Clip(older.clip));
                        }
                    }
                }
                OutCmd::Cushion(c) => {
                    let new = match c {
                        Some(c) => MonitorSource::Cushion(c),
                        None => MonitorSource::None,
                    };
                    if let MonitorSource::Cushion(old) = std::mem::replace(&mut self.monitor, new) {
                        discard(&mut self.trash, Trash::Cushion(old));
                    }
                }
                OutCmd::Beat(c) => self.beat.command(c, &mut self.trash),
                OutCmd::SongClick(c) => self.click.set(c, &mut self.trash),
                OutCmd::Record(t) => {
                    if let Some(old) = std::mem::replace(&mut self.record, t) {
                        discard(&mut self.trash, Trash::Record(old));
                    }
                }
                OutCmd::StopPreview { now } => {
                    if now {
                        for old in [self.preview.take(), self.preview_old.take()]
                            .into_iter()
                            .flatten()
                        {
                            discard(&mut self.trash, Trash::Clip(old.clip));
                        }
                    } else if let Some(p) = self.preview.as_mut() {
                        p.target = 0.0;
                    }
                }
            }
        }
    }

    /// Mix the song into the stereo scratch; returns false while the slowed-down audio here isn't ready. Fades it
    /// in on the block it starts and out on the block it's paused in (stopping where the fade ends).
    fn mix_song(&mut self, frames: usize, g0: f32, step: f32) -> bool {
        if !self.playing {
            return true;
        }
        let len = self.song_len();
        let start = self.frame.min(len);
        let mut n = frames.min(len.saturating_sub(start));
        let fade = ((self.rate as f64 * DECLICK) as usize).clamp(1, frames.max(1));
        let (fade_in, fade_out) = (self.fade_in, self.fade_out);
        if fade_out {
            n = n.min(fade);
        }
        // stopping for slowed-down audio that isn't made yet: this block fades out, the next fades in (P58.6)
        let stall = !fade_out
            && start + frames < len
            && self.stretched.as_ref().is_some_and(|st| {
                st.is_ready(start, start + frames) && !st.is_ready(start + frames, start + 2 * frames)
            });
        let xin = self.xin;
        // the fade's gain at frame i of the block
        let env = |i: usize| -> f32 {
            let e = if fade_out {
                (1.0 - (i + 1) as f32 / fade as f32).max(0.0)
            } else if fade_in {
                ((i + 1) as f32 / fade as f32).min(1.0)
            } else if stall {
                ((frames - i - 1) as f32 / fade as f32).min(1.0)
            } else {
                1.0
            };
            e * xin.map_or(1.0, |x| x.gain_in(i))
        };
        if let Some(st) = &self.stretched {
            if !st.is_ready(start, start + frames) {
                if fade_out {
                    // nothing is being heard: stop now
                    self.playing = false;
                    self.fade_out = false;
                    return true;
                }
                // (it comes back from silence)
                self.fade_in = true;
                self.xin = None;
                return false;
            }
            for i in 0..n {
                let g = (g0 + step * i as f32) * env(i);
                self.mix[2 * i] += st.sample(2 * (start + i)) * g;
                self.mix[2 * i + 1] += st.sample(2 * (start + i) + 1) * g;
            }
        } else if let Some(song) = &self.song {
            let s = &song.samples[2 * start..2 * (start + n)];
            for i in 0..n {
                let g = (g0 + step * i as f32) * env(i) / 32768.0;
                self.mix[2 * i] += s[2 * i] as f32 * g;
                self.mix[2 * i + 1] += s[2 * i + 1] as f32 * g;
            }
        }
        self.fade_in = stall;
        if let Some(x) = self.xin.as_mut() {
            x.pos += frames;
            if x.done() {
                self.xin = None;
            }
        }
        if fade_out {
            self.frame = start + n;
            self.playing = false;
            self.fade_out = false;
            return true;
        }
        self.frame = start + frames;
        if self.frame >= len {
            self.frame = len;
            self.playing = false;
        }
        true
    }

    /// The even level's (start, end) over a block of `frames`, gliding toward its target (`LEVEL_GLIDE`).
    fn level_block(&mut self, frames: usize) -> (f32, f32) {
        let start = self.song_level.value;
        let max = frames as f32 / (self.rate as f32 * LEVEL_GLIDE as f32);
        let end = start + (self.song_level.target - start).clamp(-max, max);
        self.song_level.value = end;
        (start, end)
    }

    fn mix_preview(&mut self, frames: usize) {
        let sg = self.song_gain.value;
        if let Some(p) = self.preview_old.as_mut()
            && mix_clip(p, &mut self.mix, frames, self.rate, sg)
            && let Some(old) = self.preview_old.take()
        {
            discard(&mut self.trash, Trash::Clip(old.clip));
        }
        let Some(p) = self.preview.as_mut() else { return };
        let done = mix_clip(p, &mut self.mix, frames, self.rate, sg);
        self.shared
            .preview_len
            .store(p.clip.frames() as u64, Ordering::Relaxed);
        if done && let Some(old) = self.preview.take() {
            discard(&mut self.trash, Trash::Clip(old.clip));
        }
    }

    fn publish(&mut self, play_ns: u64, frames: usize) {
        let sh = &self.shared;
        let wall = (play_ns as f64 + self.extra_latency * 1e9).max(0.0) as u64;
        if let Some(p) = &self.preview {
            let rate = self.rate.max(1) as f64;
            let end = p.pos as f64 + if p.round { p.clip.frames() as f64 } else { 0.0 };
            sh.preview_clock.store(&SongClock {
                wall_ns: wall,
                song_time: (end - frames as f64) / rate,
                rate: 1.0,
                limit: end / rate,
                playing: true,
            });
        }
        let buffering = sh.buffering.load(Ordering::Relaxed);
        let start_time =
            self.time_of(
                self.frame
                    .saturating_sub(if self.playing && !buffering { frames } else { 0 }),
            );
        let clock = SongClock {
            wall_ns: wall,
            song_time: if self.playing && !buffering {
                start_time
            } else {
                self.time_of(self.frame)
            },
            rate: if self.playing && !buffering {
                self.speed
            } else {
                0.0
            },
            limit: self.time_of(self.frame),
            playing: self.playing,
        };
        sh.clock.store(&clock);
        if let Some(n) = self.mark.take() {
            sh.seek_mark.store(n, Ordering::Release);
        }
        sh.frame.store(self.frame as u64, Ordering::Relaxed);
        sh.playing.store(self.playing, Ordering::Relaxed);
        sh.finished.store(self.finished(), Ordering::Relaxed);
        let live = self.preview.as_ref().filter(|p| p.target > 0.0);
        sh.previewing.store(live.is_some(), Ordering::Relaxed);
        sh.preview_id
            .store(live.map(|p| p.id).unwrap_or(0), Ordering::Release);
        sh.preview_started
            .fetch_max(self.preview_taken, Ordering::Release);
    }

    /// The device ran dry (the output wasn't refilled in time).
    pub fn note_dropout(&self) {
        self.shared.dropouts.fetch_add(1, Ordering::Relaxed);
    }

    /// Longest block handled in one go (longer ones are split).
    pub fn max_block(&self) -> usize {
        self.guitar.len()
    }

    /// A block of output of any length (split into pieces of at most `max_block` frames): `out` is interleaved
    /// with `channels` per frame; its first frame will be heard at `play_ns`.
    pub fn process(&mut self, out: &mut [f32], channels: usize, play_ns: u64) {
        let t0 = now_ns();
        let channels = channels.max(1);
        let frames = out.len() / channels;
        let max = self.max_block();
        let mut f = 0;
        while f < frames {
            let n = (frames - f).min(max);
            let t = play_ns + (f as f64 / self.rate as f64 * 1e9) as u64;
            self.process_block(&mut out[f * channels..(f + n) * channels], channels, t, None);
            f += n;
        }
        self.note_if_late(t0, frames);
    }

    /// A callback that began at `t0` and made `frames` frames: counted late if it took longer than they last
    /// (longer to make than to play: a glitch, D638). Two clock reads, no allocation. Duplex callbacks count here
    /// too, the board's work in them included (P54.41, D651).
    pub fn note_if_late(&self, t0: u64, frames: usize) {
        if now_ns().saturating_sub(t0) > frames as u64 * 1_000_000_000 / self.rate.max(1) as u64 {
            self.shared.late.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// One block of at most `max_block` frames. `duplex_guitar` is the monitored guitar from the same callback's
    /// input (duplex mode).
    pub fn process_block(
        &mut self,
        out: &mut [f32],
        channels: usize,
        play_ns: u64,
        duplex_guitar: Option<&[f32]>,
    ) {
        let t0 = now_ns();
        self.apply_commands();
        let channels = channels.max(1);
        let frames = (out.len() / channels).min(self.guitar.len());
        let sh = self.shared.clone();
        sh.out_callbacks.fetch_add(1, Ordering::Relaxed);
        self.mix[..2 * frames].fill(0.0);

        let was_playing = self.playing;
        let start = self.frame;
        let (s0, s_step) = self.song_gain.block(frames);
        let (l0, l1) = self.level_block(frames);
        // the knob times the even level (P57.15), and the decoder's headroom given back (P58.1, D800); the tails of
        // a jump get it too
        let g0 = s0 * l0 * SONG_MAKEUP;
        let g1 = (s0 + s_step * frames as f32) * l1 * SONG_MAKEUP;
        let step = if frames > 0 {
            (g1 - g0) / frames as f32
        } else {
            0.0
        };
        self.mix_tails(frames, g0, step);
        let ready = self.mix_song(frames, g0, step);
        sh.buffering.store(was_playing && !ready, Ordering::Relaxed);
        // the click on the beats the song just played (none when it didn't move)
        let played = if was_playing {
            self.frame.saturating_sub(start)
        } else {
            0
        };
        let song_t0 = start as f64 / self.rate as f64 * self.speed;
        self.click.mix(
            &mut self.mix[..2 * frames],
            frames,
            song_t0,
            self.speed / self.rate as f64,
            played,
        );
        self.mix_preview(frames);

        // the guitar
        let mut have_guitar = false;
        let mut skipped = false;
        match (&mut self.monitor, duplex_guitar) {
            (MonitorSource::Duplex, Some(g)) if !g.is_empty() => {
                let n = g.len().min(frames);
                self.guitar[..n].copy_from_slice(&g[..n]);
                self.guitar[n..frames].fill(0.0);
                have_guitar = true;
            }
            (MonitorSource::Cushion(c), _) => {
                have_guitar = c.pull(&mut self.guitar[..frames], &sh.mon_gaps);
                skipped = c.skipped;
            }
            _ => {}
        }
        // a guitar stream that stops, starts or skips (a cushion run dry, a device swapped, monitoring switched at
        // the input) bends to its new place instead of stepping (P58.7)
        if have_guitar != self.guitar_live || skipped {
            self.declick.jump();
        }
        self.guitar_live = have_guitar;
        if !have_guitar {
            self.guitar[..frames].fill(0.0);
        }
        if have_guitar || self.declick.active() {
            self.declick.process(&mut self.guitar[..frames]);
            have_guitar = true;
        }
        let wall = (play_ns as f64 + self.extra_latency * 1e9).max(0.0) as u64;
        self.beat
            .process(&mut self.mix[..2 * frames], frames, wall, &sh.beat);
        // the guitar at its level, its peaks over GUITAR_LIMIT_DB turned down (heard, and recorded when unheard)
        let (gg0, gstep) = self.guitar_gain.block(frames);
        if have_guitar {
            for i in 0..frames {
                let g = self.guitar[i] * (gg0 + gstep * i as f32);
                self.guitar[i] = g * self.guitar_limit.gain(g);
            }
        }
        // heard as the monitor fades (what isn't heard goes to a recording instead, below)
        if have_guitar && !self.monitor_fade.silent() {
            for i in 0..frames {
                let m = self.monitor_fade.tick();
                let g = self.guitar[i] * m;
                self.mix[2 * i] += g;
                self.mix[2 * i + 1] += g;
                // (what's left, for the recording)
                self.guitar[i] -= g;
            }
        } else if !have_guitar {
            // (the fade moves on whether or not there's a guitar)
            for _ in 0..frames {
                self.monitor_fade.tick();
            }
        }

        // the master (P57.14), then limit and write out; a recording takes the mix at unity (a take doesn't depend
        // on how loud you listened), plus the guitar when it isn't heard from here (it's monitored by the interface
        // or an amp modeller: what you hear is still your guitar). `guitar` now holds only that unheard part.
        let (m0, mstep) = self.master_gain.block(frames);
        let mut peak = 0.0f32;
        let mut knee = 0u32;
        out.fill(0.0);
        let unheard = have_guitar;
        for i in 0..frames {
            let m = m0 + mstep * i as f32;
            let (l, r) = (self.mix[2 * i] * m, self.mix[2 * i + 1] * m);
            // where the output really clips: into the soft clip's knee (P58.10)
            knee += (l.abs() > SOFT_KNEE || r.abs() > SOFT_KNEE) as u32;
            let (l, r) = (soft_clip(l), soft_clip(r));
            if self.record.is_some() {
                let g = if unheard { self.guitar[i] } else { 0.0 };
                let (a, b) = (soft_clip(self.mix[2 * i] + g), soft_clip(self.mix[2 * i + 1] + g));
                self.rec[2 * i] = a;
                self.rec[2 * i + 1] = b;
            }
            peak = peak.max(l.abs()).max(r.abs());
            let f = &mut out[i * channels..i * channels + channels];
            if channels == 1 {
                f[0] = 0.5 * (l + r);
            } else {
                let b = self.base_channel.min(channels - 2);
                f[b] = l;
                f[b + 1] = r;
            }
        }
        if let Some(tap) = &self.record {
            tap.write(&self.rec[..2 * frames]);
        }
        let secs = frames as f32 / self.rate.max(1) as f32;
        sh.out_peak
            .set(self.out_meter.feed(peak, secs, PeakMeter::fall(secs)));
        if knee > 0 {
            sh.out_clips.fetch_add(knee, Ordering::Relaxed);
        }
        self.publish(play_ns, frames);
        sh.note_work(now_ns().saturating_sub(t0));
    }
}

/// Where the guitar's limiter in the output starts (dBFS): the board's own limit, so a board's output at 100 % passes
/// as it is (only the overshoot of the board limiter's attack, already bent by its last knee, can be touched).
pub const GUITAR_LIMIT_DB: f32 = crate::board::dsp::LIMIT_DB;
/// Faster than the board's 0.2 ms: with the board's, a pick 6 dB over overshot into the mix's soft clip.
const GUITAR_LIMIT_ATTACK_MS: f32 = 0.05;

/// Where the output's soft clip starts bending (-1.4 dBFS): the output's real clip point.
pub const SOFT_KNEE: f32 = 0.85;

/// Transparent below 0.85, then a smooth knee that never exceeds 1.0 (instead of hard clipping). NaN and infinity
/// come out silent: nothing unplayable reaches the device (P61).
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    const K: f32 = SOFT_KNEE;
    if !x.is_finite() {
        return 0.0;
    }
    let a = x.abs();
    if a <= K {
        x
    } else {
        let y = K + (1.0 - K) * ((a - K) / (1.0 - K)).tanh();
        y.copysign(x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A song buffer's sample for a level heard at unity (the decoder stores songs `SONG_HEADROOM` under, P58.1).
    fn at(v: f32) -> i16 {
        (v * crate::decode::SONG_HEADROOM * 32768.0).round() as i16
    }

    /// The even level (P57.15) turned on and off while a loud steady song plays glides there: no step bigger than
    /// a 50 ms glide's, and it lands on the cut. Set while not playing, it's there from the first sample.
    #[test]
    fn the_even_level_glides() {
        let shared = Arc::new(Shared::new(12));
        let (mut tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
        let (trash, _trash_rx) = rtrb::RingBuffer::<Trash>::new(16);
        let song = SongBuffer {
            rate: 48000,
            samples: Arc::new(vec![at(0.5); 48000 * 4]),
        };
        let mut o = OutputSide::new(
            48000,
            OutputState {
                song: Some(Arc::new(song)),
                song_gain: 1.0,
                ..OutputState::default()
            },
            shared,
            rx,
            trash,
            MonitorSource::None,
            256,
        );
        let mut out = vec![0.0f32; 512];
        assert!(tx.push(OutCmd::Play(None)).is_ok());
        for _ in 0..4 {
            o.process(&mut out, 2, 0);
        }
        let cut = crate::songlevel::gain(-8.0);
        let mut prev = out[510];
        let mut worst = 0.0f32;
        for g in [cut, 1.0] {
            assert!(tx.push(OutCmd::SongLevel(g, true)).is_ok());
            // 30 blocks of 256: 160 ms, three times the glide
            for _ in 0..30 {
                o.process(&mut out, 2, 0);
                for f in out.chunks(2) {
                    worst = worst.max((f[0] - prev).abs());
                    prev = f[0];
                }
            }
            assert!((prev - 0.5 * g).abs() < 1e-3, "at {prev}, want {}", 0.5 * g);
        }
        // a glide over 50 ms of 0.5 per unit of gain: 0.5 / 2400 a sample
        assert!(worst < 0.5 / 2400.0 * 1.5, "step {worst}");
        // set while paused: no glide when it starts
        assert!(tx.push(OutCmd::Pause).is_ok());
        o.process(&mut out, 2, 0);
        assert!(tx.push(OutCmd::SongLevel(cut, false)).is_ok());
        assert!(tx.push(OutCmd::Play(None)).is_ok());
        o.process(&mut out, 2, 0);
        o.process(&mut out, 2, 0);
        assert!((out[0] - 0.5 * cut).abs() < 1e-3, "{}", out[0]);
    }

    /// P61: a song at another rate than the output's (loaded while a device was opening) could seek past its end
    /// and slice outside it on the audio thread.
    #[test]
    fn a_seek_past_the_end_of_a_short_song_does_not_panic() {
        let (mut tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
        let (trash, _trash_rx) = rtrb::RingBuffer::<Trash>::new(16);
        let mut o = OutputSide::new(
            48000,
            OutputState {
                song: Some(Arc::new(SongBuffer {
                    rate: 44100,
                    samples: Arc::new(vec![at(0.5); 2 * 44100]),
                })),
                song_gain: 1.0,
                ..Default::default()
            },
            Arc::new(Shared::new(12)),
            rx,
            trash,
            MonitorSource::None,
            256,
        );
        assert!(tx.push(OutCmd::Play(Some(0.999))).is_ok());
        let mut out = vec![0.0f32; 512];
        for _ in 0..4 {
            o.process(&mut out, 2, 0);
        }
        assert!(out.iter().all(|v| v.is_finite()));
        assert_eq!(soft_clip(f32::NAN), 0.0);
    }

    #[test]
    fn soft_clip_is_bounded_and_transparent() {
        assert_eq!(soft_clip(0.5), 0.5);
        assert!(soft_clip(10.0) <= 1.0 && soft_clip(10.0) > 0.99);
        assert!((soft_clip(-0.9) + soft_clip(0.9)).abs() < 1e-7);
    }

    /// A loud steady song paused and started again: no step in the output bigger than the fade's, and the pause
    /// lands within the fade of where it was asked for.
    #[test]
    fn pause_and_play_fade_the_song() {
        let shared = Arc::new(Shared::new(12));
        let (mut tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
        let (trash, _trash_rx) = rtrb::RingBuffer::<Trash>::new(16);
        let song = SongBuffer {
            rate: 48000,
            samples: Arc::new(vec![at(0.5); 48000 * 2]),
        };
        let mut o = OutputSide::new(
            48000,
            OutputState {
                song: Some(Arc::new(song)),
                song_gain: 1.0,
                ..OutputState::default()
            },
            shared.clone(),
            rx,
            trash,
            MonitorSource::None,
            256,
        );
        let mut out = vec![0.0f32; 512];
        let (mut prev, mut worst) = (0.0f32, 0.0f32);
        let run = |o: &mut OutputSide, out: &mut Vec<f32>, prev: &mut f32, worst: &mut f32| {
            o.process(out, 2, 0);
            for f in out.chunks(2) {
                *worst = worst.max((f[0] - *prev).abs());
                *prev = f[0];
            }
        };
        assert!(tx.push(OutCmd::Play(None)).is_ok());
        for _ in 0..4 {
            run(&mut o, &mut out, &mut prev, &mut worst);
        }
        assert!((prev - 0.5).abs() < 1e-3, "playing at {prev}");
        let at = o.frame;
        assert!(tx.push(OutCmd::Pause).is_ok());
        run(&mut o, &mut out, &mut prev, &mut worst);
        assert!(!o.playing && prev == 0.0, "paused");
        let fade = (48000.0 * DECLICK) as usize;
        assert!(o.frame - at <= fade, "stopped {} frames on", o.frame - at);
        assert!(tx.push(OutCmd::Play(None)).is_ok());
        for _ in 0..2 {
            run(&mut o, &mut out, &mut prev, &mut worst);
        }
        assert!((prev - 0.5).abs() < 1e-3, "playing again at {prev}");
        // a cut would be a step of 0.5; the fades are 240 frames long
        assert!(worst < 0.5 / 200.0, "largest step {worst}");
        // paused and played again before the fade-out was heard: it just carries on
        assert!(tx.push(OutCmd::Pause).is_ok());
        assert!(tx.push(OutCmd::Play(None)).is_ok());
        run(&mut o, &mut out, &mut prev, &mut worst);
        assert!(o.playing && (prev - 0.5).abs() < 1e-3);
        assert!(worst < 0.5 / 200.0, "largest step {worst}");
    }

    #[test]
    fn a_replaced_clip_fades_out_and_ids_are_reported() {
        use std::sync::atomic::Ordering::Relaxed;
        let shared = Arc::new(Shared::new(12));
        let (mut tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
        let (trash, _trash_rx) = rtrb::RingBuffer::<Trash>::new(16);
        let mut o = OutputSide::new(
            48000,
            OutputState::default(),
            shared.clone(),
            rx,
            trash,
            MonitorSource::None,
            256,
        );
        let dc = |v: f32| {
            Arc::new(Clip {
                rate: 48000,
                samples: vec![v; 48000 * 2],
            })
        };
        let preview = |clip, id| OutCmd::Preview {
            clip,
            fade: false,
            looped: true,
            id,
        };
        assert!(tx.push(preview(dc(0.5), 1)).is_ok());
        let mut out = vec![0.0f32; 512];
        o.process(&mut out, 2, 0);
        assert_eq!(shared.preview_id.load(Relaxed), 1);
        assert_eq!(shared.preview_started.load(Relaxed), 1);
        // the new clip starts from silence; the old one must not stop dead under it
        assert!(tx.push(preview(dc(0.0), 2)).is_ok());
        let mut prev = out[out.len() - 2];
        let mut worst = 0.0f32;
        for _ in 0..8 {
            o.process(&mut out, 2, 0);
            for f in out.chunks(2) {
                worst = worst.max((f[0] - prev).abs());
                prev = f[0];
            }
        }
        assert!(worst < 0.002, "largest step {worst}");
        assert_eq!(prev, 0.0, "the old clip has faded out");
        assert_eq!(shared.preview_id.load(Relaxed), 2);
        assert!(tx.push(OutCmd::StopPreview { now: true }).is_ok());
        o.process(&mut out, 2, 0);
        assert_eq!(shared.preview_id.load(Relaxed), 0);
        assert_eq!(shared.preview_started.load(Relaxed), 2);
    }

    /// A new stem mix replaces the song where it is: the playhead and play state stay, the old buffer goes to the
    /// trash (not freed here) once it has faded out under the new one, and what's heard is the new mix.
    #[test]
    fn a_replaced_song_keeps_its_place() {
        use std::sync::atomic::Ordering::Relaxed;
        let shared = Arc::new(Shared::new(12));
        let (mut tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
        let (trash, mut trash_rx) = rtrb::RingBuffer::<Trash>::new(16);
        let song = |v: i16| {
            Arc::new(SongBuffer {
                rate: 48000,
                samples: Arc::new(vec![v; 48000 * 2]),
            })
        };
        let mut o = OutputSide::new(
            48000,
            OutputState {
                song: Some(song(1000)),
                song_gain: 1.0,
                ..Default::default()
            },
            shared.clone(),
            rx,
            trash,
            MonitorSource::None,
            256,
        );
        assert!(tx.push(OutCmd::Play(Some(0.25))).is_ok());
        let mut out = vec![0.0f32; 512];
        o.process(&mut out, 2, 0);
        let before = shared.frame.load(Relaxed);
        assert!(tx.push(OutCmd::Replace(song(8000))).is_ok());
        o.process(&mut out, 2, 0);
        assert!(shared.playing.load(Relaxed));
        assert_eq!(shared.frame.load(Relaxed), before + 256);
        // (the old mix fades out under the new one over XFADE, P58.6)
        o.process(&mut out, 2, 0);
        assert!(
            (out[510] - 8000.0 / 32768.0 * SONG_MAKEUP).abs() < 0.01,
            "{}",
            out[510]
        );
        assert!(matches!(trash_rx.pop(), Ok(Trash::Song(_))));
    }

    /// A 440 + 880 Hz song (0.25 each), so any click shows as a step or a kink the tone itself never makes.
    fn tone_song(rate: u32, secs: usize, phase: f32) -> Arc<SongBuffer> {
        let w = |f: f32, n: usize| (std::f32::consts::TAU * f * n as f32 / rate as f32 + phase).sin();
        Arc::new(SongBuffer {
            rate,
            samples: Arc::new(
                (0..rate as usize * secs)
                    .flat_map(|n| {
                        let v = at(0.25 * w(440.0, n) + 0.25 * w(880.0, n));
                        [v, v]
                    })
                    .collect(),
            ),
        })
    }

    /// The largest step and kink (second difference) in a run of the left channel.
    fn roughness(x: &[f32]) -> (f32, f32) {
        let step = x.windows(2).fold(0f32, |m, w| m.max((w[1] - w[0]).abs()));
        let kink = x
            .windows(3)
            .fold(0f32, |m, w| m.max((w[2] - 2.0 * w[1] + w[0]).abs()));
        (step, kink)
    }

    /// P58.6 (D880): a seek, a loop going round, a play-from, a new stem mix and a new speed while the song is heard
    /// crossfade instead of cutting (each was a click of up to the song's full swing, the review's -20 dBFS above
    /// 3 kHz); slowed-down audio that isn't ready fades out and back in; none of it allocates. The test song is a
    /// tone, so its own largest step and kink are known: nothing may go more than a little over them.
    #[test]
    fn jumps_in_the_song_crossfade_without_clicks_or_allocating() {
        let rate = 48000u32;
        let shared = Arc::new(Shared::new(12));
        let (mut tx, rx) = rtrb::RingBuffer::<OutCmd>::new(64);
        let (trash, mut trash_rx) = rtrb::RingBuffer::<Trash>::new(64);
        let song = tone_song(rate, 4, 0.0);
        let mut o = OutputSide::new(
            rate,
            OutputState {
                song: Some(song),
                song_gain: 1.0,
                ..OutputState::default()
            },
            shared,
            rx,
            trash,
            MonitorSource::None,
            256,
        );
        // the slowed-down copies (made off the audio thread): one all ready, one with only its first second made
        let slow = |ready: usize| {
            let b = StretchBuffer::new(rate, 0.5, rate as usize * 8, rate as usize);
            let src = tone_song(rate, 8, 1.3);
            let f: Vec<f32> = src.samples.iter().map(|&v| v as f32 / 32768.0).collect();
            b.write(0, &f);
            for c in 0..ready {
                b.mark_ready(c);
            }
            Arc::new(b)
        };
        let (all, part) = (slow(8), slow(1));
        let mut heard: Vec<f32> = Vec::new();
        let mut out = vec![0.0f32; 2 * 256];
        let mut run = |o: &mut OutputSide, blocks: usize, heard: &mut Vec<f32>| {
            for _ in 0..blocks {
                crate::alloc_count::watch();
                o.process(&mut out, 2, 0);
                let calls = crate::alloc_count::calls();
                assert_eq!(calls, 0, "allocator calls on the audio thread");
                heard.extend(out.chunks(2).map(|f| f[0]));
            }
        };
        assert!(tx.push(OutCmd::Play(None)).is_ok());
        run(&mut o, 8, &mut heard);
        let tone = roughness(&heard[400..]);
        // what a cut would have been: the song's two places side by side
        let sample = |o: &OutputSide, t: f64| {
            let f = o.frame_for(t);
            o.song.as_ref().unwrap().samples[2 * f] as f32 / 32768.0 * SONG_MAKEUP
        };
        let mut cut = 0f32;
        let n0 = heard.len();
        for (k, t) in [0.6131, 0.2007, 1.0049, 0.5].into_iter().enumerate() {
            cut = cut.max((sample(&o, o.time_of(o.frame)) - sample(&o, t)).abs());
            if k == 2 {
                // a loop going round from the lead-in, as the player does it
                assert!(tx.push(OutCmd::Play(Some(t))).is_ok());
            } else {
                assert!(tx.push(OutCmd::Seek(t)).is_ok());
            }
            run(&mut o, 5, &mut heard);
        }
        // two seeks in one block (a lead-in seek, then the loop's start)
        assert!(tx.push(OutCmd::Seek(1.5)).is_ok());
        assert!(tx.push(OutCmd::Seek(1.5313)).is_ok());
        run(&mut o, 5, &mut heard);
        // a new mix of the same moment (another phase: the stems' sum isn't the mixdown)
        assert!(tx.push(OutCmd::Replace(tone_song(rate, 4, 2.0))).is_ok());
        run(&mut o, 5, &mut heard);
        let seeks = roughness(&heard[n0 - 1..]);
        // slowed down, and back
        let n1 = heard.len();
        assert!(tx.push(OutCmd::Speed(0.5, Some(all.clone()))).is_ok());
        run(&mut o, 8, &mut heard);
        assert!(tx.push(OutCmd::Speed(1.0, None)).is_ok());
        run(&mut o, 8, &mut heard);
        let speed = roughness(&heard[n1 - 1..]);
        // slowed down where only the first second is made: it plays it, fades out, waits, then fades back in
        let n2 = heard.len();
        assert!(tx.push(OutCmd::Seek(0.2)).is_ok());
        assert!(tx.push(OutCmd::Speed(0.5, Some(part.clone()))).is_ok());
        run(&mut o, 260, &mut heard);
        assert!(
            o.shared.buffering.load(Ordering::Relaxed),
            "waiting for the next piece"
        );
        for c in 1..8 {
            part.mark_ready(c);
        }
        run(&mut o, 8, &mut heard);
        assert!(!o.shared.buffering.load(Ordering::Relaxed));
        let stall = roughness(&heard[n2 - 1..]);
        println!(
            "tone: step {:.4} kink {:.4}; a cut would have stepped {cut:.3}; seeks/loop/replace: step {:.4} kink {:.4}; \
             speed: step {:.4} kink {:.4}; stall: step {:.4} kink {:.4}",
            tone.0, tone.1, seeks.0, seeks.1, speed.0, speed.1, stall.0, stall.1
        );
        assert!(cut > 0.3, "the jumps tested are real ones ({cut})");
        // (an equal-power crossfade of two places in phase swells by up to √2 for its middle: a swell, not a click)
        for (what, r) in [("seeks", seeks), ("speed", speed), ("stall", stall)] {
            assert!(
                r.0 < tone.0 * 1.5,
                "{what}: a step of {} (the tone's own {})",
                r.0,
                tone.0
            );
            assert!(
                r.1 < tone.1 * 2.0,
                "{what}: a kink of {} (the tone's own {})",
                r.1,
                tone.1
            );
        }
        // every outgoing buffer reference went to the trash, none was dropped here
        let mut binned = 0;
        while trash_rx.pop().is_ok() {
            binned += 1;
        }
        assert!(binned >= 8, "{binned} to the trash");
    }

    /// P58.6: a looped preview clip whose end doesn't meet its start (a phrase of a song) goes round without a step.
    #[test]
    fn a_looped_clip_goes_round_without_a_click() {
        let shared = Arc::new(Shared::new(12));
        let (mut tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
        let (trash, _trash_rx) = rtrb::RingBuffer::<Trash>::new(16);
        let mut o = OutputSide::new(
            48000,
            OutputState {
                song_gain: 1.0,
                ..OutputState::default()
            },
            shared,
            rx,
            trash,
            MonitorSource::None,
            256,
        );
        // 0.29 s of a 440 Hz tone: it ends mid-cycle, away from where it starts
        let clip = Arc::new(Clip {
            rate: 48000,
            samples: (0..14000)
                .flat_map(|n| {
                    let v = 0.5 * (std::f32::consts::TAU * 440.0 * n as f32 / 48000.0 + 0.4).sin();
                    [v, v]
                })
                .collect(),
        });
        let gap = (clip.samples[0] - clip.samples[clip.samples.len() - 2]).abs();
        assert!(
            tx.push(OutCmd::Preview {
                clip,
                fade: false,
                looped: true,
                id: 1,
            })
            .is_ok()
        );
        let mut out = vec![0.0f32; 2 * 256];
        let mut heard = Vec::new();
        for _ in 0..80 {
            o.process(&mut out, 2, 0);
            heard.extend(out.chunks(2).map(|f| f[0]));
        }
        let (step, _) = roughness(&heard[1..]);
        let own = 0.5 * std::f32::consts::TAU * 440.0 / 48000.0;
        println!("looped clip: a cut would step {gap:.3}; largest step {step:.4} (the tone's own {own:.4})");
        assert!(gap > 0.1 && step < own * 1.1, "a step of {step}");
    }

    /// The record tap (P23.9) gets exactly what's played, with no allocator call on the audio thread; a tap
    /// replaced or stopped leaves through the trash.
    #[test]
    fn the_record_tap_gets_what_is_heard_without_allocating() {
        use super::super::record::RecordTap;
        let shared = Arc::new(Shared::new(12));
        let (mut tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
        let (trash, mut trash_rx) = rtrb::RingBuffer::<Trash>::new(16);
        let song = SongBuffer {
            rate: 48000,
            samples: Arc::new(
                (0..48000 * 2)
                    .map(|i| if (i / 2) % 3 == 0 { 16384 } else { -8000 })
                    .collect(),
            ),
        };
        let mut o = OutputSide::new(
            48000,
            OutputState {
                song: Some(Arc::new(song)),
                song_gain: 1.0,
                ..OutputState::default()
            },
            shared,
            rx,
            trash,
            MonitorSource::None,
            256,
        );
        let tap = Arc::new(RecordTap::new(48000, 1.0));
        assert!(tx.push(OutCmd::Play(None)).is_ok());
        assert!(tx.push(OutCmd::Record(Some(tap.clone()))).is_ok());
        let mut out = vec![0.0f32; 2 * 300];
        let mut heard: Vec<f32> = Vec::new();
        crate::alloc_count::watch();
        for _ in 0..20 {
            o.process(&mut out, 2, 0);
            // (the first blocks only: `heard` grows, which the counter would see)
            if heard.len() < 2 * 300 {
                crate::alloc_count::calls();
                heard.extend_from_slice(&out);
                crate::alloc_count::watch();
            }
        }
        let calls = crate::alloc_count::calls();
        assert_eq!(calls, 0, "allocator calls on the audio thread");
        assert_eq!(tap.written(), 20 * 300);
        let mut got = Vec::new();
        assert!(tap.read_into(0, 300, &mut got));
        for (k, (g, h)) in got.iter().zip(&heard).enumerate() {
            let want = (h * 32767.0).round() as i16;
            assert!((g - want).abs() <= 1, "{k}: {g} vs {want}");
        }
        assert!(heard.iter().any(|v| v.abs() > 0.1), "the song played");
        assert!(tx.push(OutCmd::Record(None)).is_ok());
        o.process(&mut out, 2, 0);
        assert_eq!(tap.written(), 20 * 300, "nothing more once stopped");
        assert!(matches!(trash_rx.pop(), Ok(Trash::Record(_))));
    }

    /// The master (P57.14, D730): a ramp to a new level is heard without a step (no zipper), the recording keeps the
    /// unity mix, and none of it calls the allocator.
    #[test]
    fn the_master_ramps_what_is_heard_and_leaves_the_recording_alone() {
        use super::super::record::RecordTap;
        let shared = Arc::new(Shared::new(12));
        let (mut tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
        let (trash, _trash_rx) = rtrb::RingBuffer::<Trash>::new(16);
        // a constant song, so any step in the output is the gain's
        let song = SongBuffer {
            rate: 48000,
            samples: Arc::new(vec![at(0.5); 48000 * 2]),
        };
        let mut o = OutputSide::new(
            48000,
            OutputState {
                song: Some(Arc::new(song)),
                song_gain: 1.0,
                ..OutputState::default()
            },
            shared,
            rx,
            trash,
            MonitorSource::None,
            256,
        );
        let tap = Arc::new(RecordTap::new(48000, 1.0));
        assert!(tx.push(OutCmd::Play(None)).is_ok());
        assert!(tx.push(OutCmd::Record(Some(tap.clone()))).is_ok());
        let mut out = vec![0.0f32; 2 * 256];
        // past the song's fade-in
        for _ in 0..8 {
            o.process(&mut out, 2, 0);
        }
        assert!((out[510] - 0.5).abs() < 1e-3, "{}", out[510]);
        let mut prev = out[510];
        let mut worst = 0.0f32;
        crate::alloc_count::watch();
        assert!(tx.push(OutCmd::MasterGain(0.25)).is_ok());
        for _ in 0..4 {
            o.process(&mut out, 2, 0);
            for f in out.chunks(2) {
                worst = worst.max((f[0] - prev).abs());
                prev = f[0];
            }
        }
        let calls = crate::alloc_count::calls();
        assert_eq!(calls, 0, "allocator calls on the audio thread");
        // 0.5 down to 0.125 spread over a 256-frame block: about 0.0015 a sample, never one jump
        assert!(worst < 0.002, "a step of {worst}");
        assert!((out[510] - 0.125).abs() < 1e-3, "heard at 25 %: {}", out[510]);
        let mut got = Vec::new();
        let w = tap.written();
        assert!(tap.read_into(w - 256, w, &mut got));
        assert!(
            got.iter().all(|&v| (v - 16384).abs() <= 1),
            "recorded at unity: {:?}",
            &got[..4]
        );
    }

    /// The song click (P54.9) set, played over the song's beats, replaced and turned off: no allocator call on the
    /// audio thread, the old clicks leave through the trash, and it's heard (P54.13: the review's missing test).
    #[test]
    fn the_song_click_plays_and_swaps_without_allocating() {
        use super::super::click::SongClick;
        let shared = Arc::new(Shared::new(12));
        let (mut tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
        let (trash, mut trash_rx) = rtrb::RingBuffer::<Trash>::new(16);
        // a silent song, so what's heard is the click
        let song = SongBuffer {
            rate: 48000,
            samples: Arc::new(vec![0i16; 48000 * 2 * 2]),
        };
        let mut o = OutputSide::new(
            48000,
            OutputState {
                song: Some(Arc::new(song)),
                song_gain: 1.0,
                ..OutputState::default()
            },
            shared,
            rx,
            trash,
            MonitorSource::None,
            256,
        );
        // (made off the audio thread, as the engine does)
        let beats: Vec<(f64, bool)> = (0..8).map(|i| (i as f64 * 0.1, i % 4 == 0)).collect();
        let a = Arc::new(SongClick::new(48000, beats.clone()));
        let b = Arc::new(SongClick::new(48000, beats));
        assert!(tx.push(OutCmd::Play(None)).is_ok());
        assert!(tx.push(OutCmd::SongClick(Some(a))).is_ok());
        let mut out = vec![0.0f32; 2 * 256];
        let mut loudest = 0.0f32;
        crate::alloc_count::watch();
        for k in 0..60 {
            if k == 20 {
                let _ = tx.push(OutCmd::SongClick(Some(b.clone())));
            }
            if k == 50 {
                let _ = tx.push(OutCmd::SongClick(None));
            }
            o.process(&mut out, 2, 0);
            loudest = out.iter().fold(loudest, |m, v| m.max(v.abs()));
        }
        let calls = crate::alloc_count::calls();
        assert_eq!(calls, 0, "allocator calls on the audio thread");
        assert!(loudest > 0.01, "the click was heard ({loudest})");
        assert!(matches!(trash_rx.pop(), Ok(Trash::SongClick(_))));
        assert!(matches!(trash_rx.pop(), Ok(Trash::SongClick(_))));
    }

    /// P58.3 (D802): the Clean preset strummed at a -6 dBFS DI with GUITAR at 200 %: the board limits at -3 dBFS,
    /// and the doubled guitar used to reach +2.5 dBFS and go through the mix's soft clip. Now its peaks are turned
    /// down before the mix (no sample in the soft clip's knee), at 100 % it passes untouched, and none of it allocates.
    #[test]
    fn the_guitar_at_200_percent_stays_out_of_the_soft_clip() {
        let rate = 48000u32;
        let clean = crate::board::presets()
            .into_iter()
            .find(|(n, _)| *n == "Clean")
            .unwrap()
            .1;
        let di = crate::board::level::reference_old(false);
        let k = 10f32.powf(-6.0 / 20.0) / di.iter().fold(0f32, |m, v| m.max(v.abs()));
        let di: Vec<f32> = di.iter().map(|v| v * k).collect();
        let toned = crate::board::render(&clean, rate, &di);
        let peak = |v: &[f32]| v.iter().fold(0f32, |m, v| m.max(v.abs()));
        let play = |gain: f32| -> Vec<f32> {
            let shared = Arc::new(Shared::new(12));
            let (_tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
            let (trash, _trash_rx) = rtrb::RingBuffer::<Trash>::new(16);
            let mut o = OutputSide::new(
                rate,
                OutputState {
                    guitar_gain: gain,
                    ..OutputState::default()
                },
                shared,
                rx,
                trash,
                MonitorSource::Duplex,
                256,
            );
            let mut heard = Vec::with_capacity(toned.len());
            let mut out = vec![0.0f32; 2 * 256];
            crate::alloc_count::watch();
            for c in toned.chunks_exact(256) {
                o.process_block(&mut out, 2, 0, Some(c));
                let calls = crate::alloc_count::calls();
                heard.extend(out.chunks(2).map(|f| f[0]));
                assert_eq!(calls, 0, "allocator calls on the audio thread");
                crate::alloc_count::watch();
            }
            heard
        };
        let knee = |v: &[f32]| v.iter().filter(|s| s.abs() > 0.85).count();
        let board_peak = peak(&toned);
        let before = toned.iter().filter(|s| (2.0 * *s).abs() > 0.85).count();
        let at200 = play(2.0);
        println!(
            "board peak {:.1} dBFS; at 200 %: before {:.1} dBFS with {before} samples in the soft clip, now {:.1} dBFS \
             with {}",
            20.0 * board_peak.log10(),
            20.0 * (2.0 * board_peak).log10(),
            20.0 * peak(&at200).log10(),
            knee(&at200)
        );
        assert!(before > 100, "the old level drove the soft clip ({before})");
        assert_eq!(knee(&at200), 0, "samples in the soft clip at 200 %");
        // at 100 % the guitar passes as the board made it
        let at100 = play(1.0);
        // (after the stream's first GUITAR_DECLICK: a stream starting is bent up from silence, P58.7)
        let n = at100.len();
        let skip = (rate as f32 * GUITAR_DECLICK) as usize;
        assert!(
            at100[skip..].iter().zip(&toned[skip..n]).all(|(a, b)| a == b),
            "untouched at 100 %"
        );
    }

    /// P58.7 (D881): the monitored guitar switched off and on (M), and a cushion that runs dry, skips ahead and
    /// fills again, bend instead of stepping; none of it allocates. Before, each was a step of the guitar's full swing.
    #[test]
    fn the_monitored_guitar_fades_and_its_stream_never_steps() {
        let rate = 48000u32;
        let tone = |n: usize| 0.5 * (std::f32::consts::TAU * 220.0 * n as f32 / rate as f32 + 0.3).sin();
        let own = 0.5 * std::f32::consts::TAU * 220.0 / rate as f32;
        // duplex: M off and on again
        let shared = Arc::new(Shared::new(12));
        let (mut tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
        let (trash, _trash_rx) = rtrb::RingBuffer::<Trash>::new(16);
        let mut o = OutputSide::new(
            rate,
            OutputState {
                guitar_gain: 1.0,
                ..OutputState::default()
            },
            shared,
            rx,
            trash,
            MonitorSource::Duplex,
            256,
        );
        let mut out = vec![0.0f32; 2 * 256];
        let mut heard = Vec::new();
        let mut n = 0;
        for k in 0..40 {
            if k == 10 {
                assert!(tx.push(OutCmd::Monitor(false)).is_ok());
            }
            if k == 20 {
                assert!(tx.push(OutCmd::Monitor(true)).is_ok());
            }
            // (the input stops handing the guitar on once it's off: an empty block)
            let g: Vec<f32> = if (12..20).contains(&k) {
                Vec::new()
            } else {
                (n..n + 256).map(tone).collect()
            };
            n += 256;
            crate::alloc_count::watch();
            o.process_block(&mut out, 2, 0, Some(&g));
            assert_eq!(
                crate::alloc_count::calls(),
                0,
                "allocator calls on the audio thread"
            );
            heard.extend(out.chunks(2).map(|f| f[0]));
        }
        let (m_step, _) = roughness(&heard);
        assert!(heard[15 * 256..19 * 256].iter().all(|v| *v == 0.0), "off is off");
        // two devices: a cushion fed, starved for a while, then flooded (the output stalled) and fed again
        let shared = Arc::new(Shared::new(12));
        let (_tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
        let (trash, _trash_rx) = rtrb::RingBuffer::<Trash>::new(16);
        let (mut feed, c) = rtrb::RingBuffer::<f32>::new(1 << 16);
        let mut o = OutputSide::new(
            rate,
            OutputState {
                guitar_gain: 1.0,
                ..OutputState::default()
            },
            shared,
            rx,
            trash,
            MonitorSource::Cushion(Box::new(Cushion::new(c, 512, 256))),
            256,
        );
        let mut push = |from: usize, frames: usize| {
            for i in from..from + frames {
                let _ = feed.push(tone(i));
            }
        };
        let mut cushion = Vec::new();
        let mut at = 0;
        for k in 0..80 {
            match k {
                0..20 | 30..40 => {
                    push(at, 256);
                    at += 256;
                }
                // flooded: far more than the target waits, then it's skipped
                40 => {
                    push(at, 256 * 12);
                    at += 256 * 12;
                }
                41.. => {
                    push(at, 256);
                    at += 256;
                }
                _ => {} // starved
            }
            crate::alloc_count::watch();
            o.process(&mut out, 2, 0);
            assert_eq!(
                crate::alloc_count::calls(),
                0,
                "allocator calls on the audio thread"
            );
            cushion.extend(out.chunks(2).map(|f| f[0]));
        }
        let (c_step, _) = roughness(&cushion);
        println!(
            "guitar steps: M off/on {m_step:.4}, cushion dry/refill/skip {c_step:.4}; the tone's own {own:.4}, a cut up to 0.5"
        );
        assert!(o.shared.mon_gaps.load(Ordering::Relaxed) >= 1, "it did run dry");
        assert!(m_step < own * 1.2, "M: a step of {m_step}");
        // (a 2 ms bend of a jump up to the full swing: under twice the tone's own steepest)
        assert!(c_step < own * 2.5, "cushion: a step of {c_step}");
    }

    /// P58.10: output clips are counted where the output really clips, the soft clip's knee: a song at -0.5 dBFS
    /// counts, one at -3 dBFS doesn't.
    #[test]
    fn output_clips_count_at_the_knee() {
        let count = |level: f32| {
            let shared = Arc::new(Shared::new(12));
            let (mut tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
            let (trash, _t) = rtrb::RingBuffer::<Trash>::new(16);
            let song = SongBuffer {
                rate: 48000,
                samples: Arc::new(vec![at(level); 48000 * 2]),
            };
            let mut o = OutputSide::new(
                48000,
                OutputState {
                    song: Some(Arc::new(song)),
                    song_gain: 1.0,
                    ..OutputState::default()
                },
                shared.clone(),
                rx,
                trash,
                MonitorSource::None,
                256,
            );
            assert!(tx.push(OutCmd::Play(None)).is_ok());
            let mut out = vec![0.0f32; 512];
            for _ in 0..4 {
                o.process(&mut out, 2, 0);
            }
            shared.out_clips.load(Ordering::Relaxed)
        };
        assert!(count(0.944) > 500);
        assert_eq!(count(0.708), 0);
    }

    /// Switching cushion monitoring on, to another cushion and off moves the boxes in and out: no allocator
    /// call on the audio thread, and each old cushion leaves through the trash.
    #[test]
    fn swapping_the_cushion_does_not_allocate() {
        let shared = Arc::new(Shared::new(12));
        let (mut tx, rx) = rtrb::RingBuffer::<OutCmd>::new(16);
        let (trash, mut trash_rx) = rtrb::RingBuffer::<Trash>::new(16);
        let mut o = OutputSide::new(
            48000,
            OutputState::default(),
            shared,
            rx,
            trash,
            MonitorSource::None,
            256,
        );
        let cushion = || {
            let (_p, c) = rtrb::RingBuffer::<f32>::new(4096);
            Box::new(Cushion::new(c, 256, 256))
        };
        let mut out = vec![0.0f32; 2 * 256];
        for c in [Some(cushion()), Some(cushion()), None] {
            assert!(tx.push(OutCmd::Cushion(c)).is_ok());
            crate::alloc_count::watch();
            o.process(&mut out, 2, 0);
            assert_eq!(
                crate::alloc_count::calls(),
                0,
                "allocator calls on the audio thread"
            );
        }
        assert!(matches!(trash_rx.pop(), Ok(Trash::Cushion(_))));
        assert!(matches!(trash_rx.pop(), Ok(Trash::Cushion(_))));
        assert!(trash_rx.pop().is_err());
    }
}
