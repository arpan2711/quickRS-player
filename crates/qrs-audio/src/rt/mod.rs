//! The real-time core: what runs inside the audio callbacks, independent of any device API.
//!
//! - `InputSide` (input callback): channel pick, meters, the capture ring, onset detection, the tone, and the
//!   guitar handed to the output for monitoring.
//! - `OutputSide` (output callback): the song transport (normal or slowed-down buffer), preview clips, the guitar
//!   monitor (same callback in duplex mode, or through a drift-corrected cushion from another device), a soft
//!   limiter, and the song clock.
//!
//! Rules: no allocation, no locks, no I/O, no logging. Commands come in through lock-free queues; buffers that are
//! replaced leave through a "trash" queue so they're freed elsewhere. State for other threads is published in
//! `Shared` (atomics, a seqlock for the clock, the capture ring).

pub mod beat;
pub mod click;
pub mod input;
pub mod onset;
pub mod output;
pub mod record;
pub mod ring;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::clock::{AtomicF32, ClockCell};
use crate::decode::SongBuffer;
use crate::riff::Riff;
pub use onset::Onset;
pub use ring::CaptureRing;

/// One device doing input and output in the same callback (ASIO duplex): the guitar goes from input to output
/// with no buffering in between.
pub struct Duplex {
    pub input: input::InputSide,
    pub output: output::OutputSide,
}

impl Duplex {
    /// `inp`/`out` interleaved with `in_ch`/`out_ch` channels; the first input frame was captured at `capture_ns`,
    /// the first output frame will be heard at `play_ns`.
    pub fn process(
        &mut self,
        inp: &[f32],
        in_ch: usize,
        out: &mut [f32],
        out_ch: usize,
        capture_ns: u64,
        play_ns: u64,
    ) {
        let t0 = crate::clock::now_ns();
        let (in_ch, out_ch) = (in_ch.max(1), out_ch.max(1));
        let frames = (inp.len() / in_ch).min(out.len() / out_ch);
        let max = self.input.max_block().min(self.output.max_block());
        let rate = self.output.rate as f64;
        let mut f = 0;
        while f < frames {
            let n = (frames - f).min(max);
            let dt = (f as f64 / rate * 1e9) as u64;
            let guitar = self
                .input
                .process_block(&inp[f * in_ch..(f + n) * in_ch], in_ch, capture_ns + dt);
            self.output.process_block(
                &mut out[f * out_ch..(f + n) * out_ch],
                out_ch,
                play_ns + dt,
                Some(guitar),
            );
            f += n;
        }
        out[frames * out_ch..].fill(0.0);
        // (the whole callback, the board included: duplex never went through `OutputSide::process`, so its late
        // callbacks weren't counted, P54.41, D651)
        self.output.note_if_late(t0, frames);
    }
}

/// Input channels metered individually (the rest are ignored).
pub const MAX_IN_CHANNELS: usize = 16;

/// State published by the audio threads for everyone else.
pub struct Shared {
    pub clock: ClockCell,
    pub capture: CaptureRing,
    pub in_peak: AtomicF32,
    pub in_level: AtomicF32,
    pub ch_peaks: [AtomicF32; MAX_IN_CHANNELS],
    pub in_channels: AtomicU32,
    pub out_peak: AtomicF32,
    /// The level (RMS) of what goes into the rig: the live guitar, or the riff held in its place (P63).
    pub fed_level: AtomicF32,
    /// The riff held: 0 when there is none, else `RiffAt` packed.
    pub riff_at: AtomicU64,
    /// The pieces of the running board and how loud each comes out: `uid << 32 | peak` (an f32's bits), 0 for none.
    pub pieces: [AtomicU64; crate::board::MAX_BLOCKS],
    /// The guitar's peak after the tone (the pedalboard's output meter).
    pub tone_peak: AtomicF32,
    /// How far the board's limiter turns the guitar down (dB, 0 or more), falling back as the peaks do.
    pub tone_limit: AtomicF32,
    /// Input callbacks whose guitar channel reached full scale (the interface clipping), counted up.
    pub in_clips: AtomicU32,
    /// Output samples that went into the soft clip's knee (the mix clipping, P58.10), counted up.
    pub out_clips: AtomicU32,
    /// Frames into the playing buffer.
    pub frame: AtomicU64,
    pub playing: AtomicBool,
    pub finished: AtomicBool,
    /// Playing, but the slowed-down audio for this spot isn't ready yet.
    pub buffering: AtomicBool,
    pub previewing: AtomicBool,
    /// Seconds into the preview clip as heard: on past its length once a looped one has gone round (the reader
    /// takes the clip's length off).
    pub preview_clock: ClockCell,
    pub preview_len: AtomicU64,
    /// The id of the clip playing (0 = none).
    pub preview_id: AtomicU64,
    /// The newest clip id the output side has taken (or that was lost with an old output).
    pub preview_started: AtomicU64,
    /// Blocks the device reported as dropped / glitched.
    pub dropouts: AtomicU32,
    /// Output callbacks whose work took longer than the audio they made (the device can't have been fed in time:
    /// a glitch on any backend, P54.39f, D638).
    pub late: AtomicU32,
    /// Times the monitor cushion ran dry (two-device mode).
    pub mon_gaps: AtomicU32,
    /// Callback counts: a stream that stops calling back has died.
    pub in_callbacks: AtomicU64,
    pub out_callbacks: AtomicU64,
    /// Worst callback work time (ns) since the last reset, for the bench and the status page.
    pub max_work_ns: AtomicU64,
    /// The newest `OutCmd::Mark` the output has applied, stored after the clock that shows it (Release).
    pub seek_mark: AtomicU64,
    /// The beat (`beat.rs`) as a clock: `song_time` is the beat heard at `wall_ns`.
    pub beat: ClockCell,
}

impl Shared {
    pub fn new(capture_bits: u32) -> Shared {
        Shared {
            clock: ClockCell::default(),
            capture: CaptureRing::new(capture_bits),
            in_peak: AtomicF32::default(),
            in_level: AtomicF32::default(),
            ch_peaks: Default::default(),
            in_channels: AtomicU32::new(0),
            out_peak: AtomicF32::default(),
            fed_level: AtomicF32::default(),
            riff_at: AtomicU64::new(0),
            pieces: Default::default(),
            tone_peak: AtomicF32::default(),
            tone_limit: AtomicF32::default(),
            in_clips: AtomicU32::new(0),
            out_clips: AtomicU32::new(0),
            frame: AtomicU64::new(0),
            playing: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            buffering: AtomicBool::new(false),
            previewing: AtomicBool::new(false),
            preview_clock: ClockCell::default(),
            preview_len: AtomicU64::new(0),
            preview_id: AtomicU64::new(0),
            preview_started: AtomicU64::new(0),
            dropouts: AtomicU32::new(0),
            mon_gaps: AtomicU32::new(0),
            in_callbacks: AtomicU64::new(0),
            out_callbacks: AtomicU64::new(0),
            max_work_ns: AtomicU64::new(0),
            late: AtomicU32::new(0),
            seek_mark: AtomicU64::new(0),
            beat: ClockCell::default(),
        }
    }

    pub(crate) fn clear_pieces(&self) {
        for p in &self.pieces {
            p.store(0, Ordering::Relaxed);
        }
    }

    /// The input is closed: no callback writes these now, and their last values would stand (the tuner would go on
    /// reading a level).
    pub(crate) fn input_gone(&self) {
        self.in_level.set(0.0);
        self.fed_level.set(0.0);
        self.clear_pieces();
    }

    pub(crate) fn note_work(&self, ns: u64) {
        self.max_work_ns.fetch_max(ns, Ordering::Relaxed);
    }
}

/// Where a held riff is (P63), in samples at the input's rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RiffAt {
    pub at: usize,
    pub len: usize,
    /// The live guitar goes to the rig for now.
    pub aside: bool,
}

impl RiffAt {
    /// One word, so a reader never sees one riff's place in another's length.
    pub fn pack(self) -> u64 {
        u64::from(self.aside) << 63 | (self.len as u64 & 0x7fff_ffff) << 32 | self.at as u64 & 0xffff_ffff
    }

    pub fn unpack(v: u64) -> Option<RiffAt> {
        (v != 0).then_some(RiffAt {
            at: (v & 0xffff_ffff) as usize,
            len: (v >> 32 & 0x7fff_ffff) as usize,
            aside: v >> 63 == 1,
        })
    }
}

/// A short stereo clip at the engine rate (a preview, a synth render).
#[derive(Debug, Default)]
pub struct Clip {
    pub rate: u32,
    /// Interleaved stereo.
    pub samples: Vec<f32>,
}

impl Clip {
    pub fn frames(&self) -> usize {
        self.samples.len() / 2
    }
}

/// The song slowed down (pitch kept), filled in pieces by worker threads while the audio thread plays the pieces
/// that are ready. Samples are atomics so writing and reading other pieces at the same time is data-race free.
pub struct StretchBuffer {
    pub rate: u32,
    /// Song seconds per stretched second (0.5 = half speed).
    pub speed: f64,
    pub frames: usize,
    pub chunk_frames: usize,
    samples: Box<[AtomicU32]>,
    ready: Box<[AtomicBool]>,
}

impl StretchBuffer {
    pub fn new(rate: u32, speed: f64, frames: usize, chunk_frames: usize) -> StretchBuffer {
        let chunks = frames.div_ceil(chunk_frames.max(1));
        StretchBuffer {
            rate,
            speed,
            frames,
            chunk_frames: chunk_frames.max(1),
            samples: (0..frames * 2).map(|_| AtomicU32::new(0)).collect(),
            ready: (0..chunks).map(|_| AtomicBool::new(false)).collect(),
        }
    }

    pub fn chunks(&self) -> usize {
        self.ready.len()
    }

    /// Worker side: store interleaved stereo frames starting at `frame` and mark the chunks it completes ready
    /// (`complete` lists which chunk indices are now fully written).
    pub fn write(&self, frame: usize, stereo: &[f32]) {
        for (i, s) in stereo.iter().enumerate() {
            if let Some(slot) = self.samples.get(frame * 2 + i) {
                slot.store(s.to_bits(), Ordering::Relaxed);
            }
        }
    }

    pub fn mark_ready(&self, chunk: usize) {
        if let Some(r) = self.ready.get(chunk) {
            r.store(true, Ordering::Release);
        }
    }

    pub fn chunk_ready(&self, chunk: usize) -> bool {
        self.ready
            .get(chunk)
            .map(|r| r.load(Ordering::Acquire))
            .unwrap_or(true)
    }

    /// Whether frames [a, b) can be played.
    pub fn is_ready(&self, a: usize, b: usize) -> bool {
        let b = b.min(self.frames);
        if a >= b {
            return true;
        }
        (a / self.chunk_frames..=(b - 1) / self.chunk_frames).all(|c| self.chunk_ready(c))
    }

    pub fn progress(&self) -> f64 {
        let n = self.ready.iter().filter(|r| r.load(Ordering::Relaxed)).count();
        n as f64 / self.ready.len().max(1) as f64
    }

    #[inline]
    pub fn sample(&self, i: usize) -> f32 {
        f32::from_bits(self.samples[i].load(Ordering::Relaxed))
    }
}

/// Something that shapes the guitar sound (the amp sim). `None` is "as is".
pub trait ToneProcessor: Send {
    /// Process mono samples in place.
    fn process(&mut self, x: &mut [f32]);
    fn reset(&mut self);
    /// New knob values on the running processor (no allocation).
    fn set_params(&mut self, _p: &crate::tone::ToneParams) {}
    /// A change to a running pedalboard (no allocation). Returns a pedal it no longer needs, for the trash (a tone
    /// that isn't a board hands back the pedal the command carried).
    fn board(&mut self, cmd: crate::board::BoardCmd) -> Option<Box<dyn crate::board::Pedal>> {
        cmd.into_pedal()
    }
    /// The most a board's limiter turned down since this was last asked (dB, 0 or more).
    fn limited_db(&mut self) -> f32 {
        0.0
    }
    /// Each piece's uid and the peak it put out since this was last asked (P63); `MAX_BLOCKS` at most, the rest left as
    /// they are. How many there are.
    fn pieces(&mut self, _out: &mut [(u32, f32); crate::board::MAX_BLOCKS]) -> usize {
        0
    }
    /// A pedal the board let go of while processing (a removed block whose tail has died), for the trash.
    fn trash(&mut self) -> Option<Box<dyn crate::board::Pedal>> {
        None
    }
    /// Changed away from (P58.9): from now on fade the guitar out of the delays and reverbs over
    /// `board::SPILL_MS` and let them ring out, running only them. False (and nothing changes) when nothing would
    /// ring: then the tone is crossfaded out as it always was.
    fn spill(&mut self) -> bool {
        false
    }
}

/// Commands for the output side.
pub enum OutCmd {
    /// Load (Some) or unload (None) the song; resets the transport to the start, paused.
    Song(Option<Arc<SongBuffer>>),
    /// Another version of the same song (a new stem mix): the position, play state and slowed-down copy stay.
    Replace(Arc<SongBuffer>),
    /// Start playing, optionally from a song time (seconds).
    Play(Option<f64>),
    Pause,
    Seek(f64),
    /// The seeks and plays-from sent before this one are applied: publish `n` as `Shared::seek_mark` with the clock.
    Mark(u64),
    /// Play at `speed` of the original tempo from this stretched buffer (None = the original), keeping the position.
    Speed(f64, Option<Arc<StretchBuffer>>),
    SongGain(f32),
    /// The song's even-level cut (P57.15, D731) as a gain, times the song's gain: glides there (true) or jumps (false,
    /// for a song not playing yet).
    SongLevel(f32, bool),
    GuitarGain(f32),
    /// The master volume (P57.14, D730): what's heard, after the sum and before the soft clip; recordings are
    /// tapped before it.
    MasterGain(f32),
    Monitor(bool),
    Preview {
        clip: Arc<Clip>,
        fade: bool,
        looped: bool,
        id: u64,
    },
    StopPreview {
        now: bool,
    },
    /// The guitar from another device (two-device mode): its cushion, or None when that input went away.
    Cushion(Option<Box<output::Cushion>>),
    /// The click or the drum loop two Settings pages play.
    Beat(beat::BeatCmd),
    /// Copy what's played into this record tap (None: stop).
    Record(Option<Arc<record::RecordTap>>),
    /// The click on the song's beats (None: off).
    SongClick(Option<Arc<click::SongClick>>),
}

/// How a tone comes in for the one before it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ToneFade {
    /// The rig you're on, changed: 30 ms, straight across.
    #[default]
    Edit,
    /// Another rig put on (P63): 120 ms, each side at -4.5 dB half way, so two unlike rigs keep their loudness as they
    /// cross (straight across they dip up to 3 dB; at -3 dB two alike would swell by 3). Longer, two driven rigs smear.
    Rig,
}

impl ToneFade {
    pub fn secs(self) -> f32 {
        match self {
            ToneFade::Edit => 0.03,
            ToneFade::Rig => 0.12,
        }
    }

    /// The gains (going, coming) at `w` of the way (0 to 1).
    #[inline]
    pub fn gains(self, w: f32) -> (f32, f32) {
        // (x to the 3/4)
        let g = |x: f32| x.sqrt() * x.sqrt().sqrt();
        match self {
            ToneFade::Edit => (1.0 - w, w),
            ToneFade::Rig => (g(1.0 - w), g(w)),
        }
    }
}

/// Commands for the input side.
pub enum InCmd {
    /// Which input channel is the guitar (-1 = mix all).
    Channel(i32),
    Tone(Option<Box<dyn ToneProcessor>>, ToneFade),
    /// New knob values for the running tone.
    ToneParams(crate::tone::ToneParams),
    /// A change to the running pedalboard.
    Board(crate::board::BoardCmd),
    Monitor(bool),
    /// Gain (linear) on the monitored guitar before the tone.
    InputGain(f32),
    /// Minimum onset energy (raised for microphones).
    OnsetFloor(f32),
    /// The input is a bass: its own pluck detector (D176).
    OnsetBass(bool),
    /// Hand the guitar to the output even with monitoring off (for a recording).
    Feed(bool),
    /// Hold a riff (P63), at this input's rate: the rig hears it, from this sample on, instead of the live guitar.
    /// None: let go.
    Riff(Option<Arc<Riff>>, usize),
    /// The riff steps aside (true) or comes back.
    RiffAside(bool),
    /// The riff steps aside by itself when you play, until this many seconds after your last note (0: it doesn't).
    RiffGivesWay(f32),
}

/// Buffers on their way out of an audio thread, to be freed by the control thread.
pub enum Trash {
    Song(Arc<SongBuffer>),
    Stretch(Arc<StretchBuffer>),
    Clip(Arc<Clip>),
    Tone(Box<dyn ToneProcessor>),
    Pedal(Box<dyn crate::board::Pedal>),
    Cushion(Box<output::Cushion>),
    Kit(Arc<crate::beat::Kit>),
    Record(Arc<record::RecordTap>),
    Riff(Arc<Riff>),
    SongClick(Arc<click::SongClick>),
}

/// Hand something to the trash queue without ever freeing it here (if the queue is full, leak it).
pub(crate) fn discard(trash: &mut rtrb::Producer<Trash>, t: Trash) {
    if let Err(rtrb::PushError::Full(t)) = trash.push(t) {
        std::mem::forget(t);
    }
}

/// A gain that glides to its target over a block (no zipper noise).
#[derive(Clone, Copy, Debug)]
pub struct Ramp {
    pub value: f32,
    pub target: f32,
}

impl Ramp {
    pub fn new(v: f32) -> Ramp {
        Ramp { value: v, target: v }
    }
    /// (start, step) for a block of n frames, and move on to the target.
    pub fn block(&mut self, n: usize) -> (f32, f32) {
        let start = self.value;
        let step = if n > 0 {
            (self.target - start) / n as f32
        } else {
            0.0
        };
        self.value = self.target;
        (start, step)
    }
}

/// A gain that glides to its target over a fixed time, sample by sample, whatever the block size (the monitored
/// guitar switched on or off, P58.7).
#[derive(Clone, Copy, Debug)]
pub struct Fader {
    pub value: f32,
    pub target: f32,
    step: f32,
}

impl Fader {
    /// At `v`, gliding a full step (0 to 1) in `secs`.
    pub fn new(v: f32, rate: u32, secs: f32) -> Fader {
        Fader {
            value: v,
            target: v,
            step: 1.0 / (rate.max(1) as f32 * secs).max(1.0),
        }
    }

    #[inline]
    pub fn tick(&mut self) -> f32 {
        let v = self.value;
        self.value = if v < self.target {
            (v + self.step).min(self.target)
        } else if v > self.target {
            (v - self.step).max(self.target)
        } else {
            v
        };
        v
    }

    /// At its target (and staying there).
    pub fn settled(&self) -> bool {
        self.value == self.target
    }

    /// Settled at nothing: whatever it scales can be skipped.
    pub fn silent(&self) -> bool {
        self.value == 0.0 && self.target == 0.0
    }
}

/// Takes the step out of a signal that jumps (a guitar stream that stops, starts or skips, P58.7): the difference
/// between the last sample out and the new first one is added back and glides to nothing over a couple of ms, so
/// the waveform bends instead of stepping. Nothing changes where the signal didn't jump.
#[derive(Clone, Copy, Debug)]
pub struct Declick {
    last: f32,
    offset: f32,
    step: f32,
    left: u32,
    len: u32,
    pending: bool,
}

impl Declick {
    pub fn new(rate: u32, secs: f32) -> Declick {
        Declick {
            last: 0.0,
            offset: 0.0,
            step: 0.0,
            left: 0,
            len: ((rate as f32 * secs) as u32).max(1),
            pending: false,
        }
    }

    /// The next sample processed doesn't follow on from the last.
    pub fn jump(&mut self) {
        self.pending = true;
    }

    /// Still bending a jump back.
    pub fn active(&self) -> bool {
        self.left > 0
    }

    pub fn process(&mut self, x: &mut [f32]) {
        let Some(&first) = x.first() else { return };
        if self.pending {
            self.pending = false;
            self.offset = self.last - first;
            self.left = self.len;
            self.step = self.offset / self.len as f32;
        }
        for v in x.iter_mut() {
            if self.left > 0 {
                *v += self.offset;
                self.offset -= self.step;
                self.left -= 1;
            }
            self.last = *v;
        }
        if self.left == 0 {
            self.offset = 0.0;
        }
    }
}

/// Peak meters fall this fast (dB a second) once their hold is over (P58.10, D884): the same whatever the buffer
/// (they fell 5% a callback, so at 64 frames a pick seen a UI frame later read 5 dB low; at 480, 1 dB).
pub const PEAK_RELEASE_DB: f32 = 20.0;
/// And hold a peak this long first (seconds): every UI frame sees it.
pub const PEAK_HOLD: f32 = 0.05;

/// A peak meter's ballistics (P58.10): instant attack, held `PEAK_HOLD`, then falling `PEAK_RELEASE_DB` a second,
/// counted in time rather than callbacks.
#[derive(Clone, Copy, Debug, Default)]
pub struct PeakMeter {
    pub value: f32,
    held: f32,
}

impl PeakMeter {
    /// The fall over a block of `secs` (computed once a block for all the meters).
    pub fn fall(secs: f32) -> f32 {
        10f32.powf(-PEAK_RELEASE_DB * secs / 20.0)
    }

    /// A block's peak, the block lasting `secs`, `fall` from `fall(secs)`; returns what to show.
    pub fn feed(&mut self, peak: f32, secs: f32, fall: f32) -> f32 {
        if peak >= self.value {
            self.value = peak;
            self.held = PEAK_HOLD;
        } else if self.held > 0.0 {
            self.held -= secs;
        } else {
            self.value = (self.value * fall).max(peak);
        }
        self.value
    }
}

thread_local! {
    /// The dither's noise generator, one per thread (no allocation, no lock).
    static DITHER: std::cell::Cell<u32> = const { std::cell::Cell::new(0x9E37_79B9) };
}

/// TPDF dither for a sample about to be cut to integers (P58.11, D885): the sum of two uniform noises, -1 to +1
/// of the last bit (`lsb`), so the rounding error no longer follows the signal (a fade's tail, a quiet take).
#[inline]
pub fn tpdf(lsb: f32) -> f32 {
    DITHER.with(|c| {
        let mut x = c.get();
        let mut next = || {
            // (xorshift32)
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as f32 / 4_294_967_296.0
        };
        let d = next() - next();
        c.set(x);
        d * lsb
    })
}

/// A streaming linear-interpolation resampler for the monitor path between two device rates (RT-safe).
pub struct LinearResampler {
    /// Input samples per output sample.
    step: f64,
    pos: f64,
    last: f32,
}

impl LinearResampler {
    pub fn new(from: u32, to: u32) -> LinearResampler {
        LinearResampler {
            step: from as f64 / to as f64,
            pos: 0.0,
            last: 0.0,
        }
    }

    pub fn is_identity(&self) -> bool {
        (self.step - 1.0).abs() < 1e-12
    }

    /// Resample `x` (continuing the previous call) into `out`; returns the number of samples written.
    pub fn process(&mut self, x: &[f32], out: &mut [f32]) -> usize {
        let mut n = 0;
        // positions are relative to x, with x[-1] = self.last
        while n < out.len() {
            let i = self.pos.floor();
            let frac = (self.pos - i) as f32;
            let i = i as isize;
            if i + 1 >= x.len() as isize {
                break;
            }
            let a = if i < 0 { self.last } else { x[i as usize] };
            let b = x[(i + 1) as usize];
            out[n] = a + (b - a) * frac;
            n += 1;
            self.pos += self.step;
        }
        if let Some(&l) = x.last() {
            self.last = l;
        }
        // (`out` too small for this block: the rest is dropped, rather than left to index before `x` next time)
        self.pos = (self.pos - x.len() as f64).max(-1.0);
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P61: a big block at a big ratio into too small an output used to leave the position before the input, and
    /// the next call indexed it (2048 frames, 44.1 to 192 kHz).
    #[test]
    fn a_full_output_does_not_break_the_next_block() {
        let mut r = LinearResampler::new(44100, 192000);
        let mut out = [0.0f32; 4112];
        for _ in 0..3 {
            assert_eq!(r.process(&[0.25; 2048], &mut out), out.len());
        }
        assert!(out.iter().all(|v| (v - 0.25).abs() < 1e-6));
    }

    #[test]
    fn stretch_buffer_readiness() {
        let b = StretchBuffer::new(48000, 0.5, 1000, 300);
        assert_eq!(b.chunks(), 4);
        assert!(!b.is_ready(0, 10));
        b.write(0, &[0.5; 600]);
        b.mark_ready(0);
        assert!(b.is_ready(0, 300));
        assert!(!b.is_ready(250, 350));
        assert_eq!(b.sample(1), 0.5);
        assert!(b.is_ready(1000, 1200), "past the end is ready (silence)");
    }

    #[test]
    fn linear_resampler_keeps_rate() {
        let mut r = LinearResampler::new(44100, 48000);
        let x: Vec<f32> = (0..44100)
            .map(|i| (i as f32 / 44100.0 * 440.0 * std::f32::consts::TAU).sin())
            .collect();
        let mut out = vec![0.0; 60000];
        let mut total = 0;
        for chunk in x.chunks(441) {
            let n = r.process(chunk, &mut out[total..]);
            total += n;
        }
        assert!((total as i64 - 48000).abs() <= 2, "{total}");
    }

    /// A tone that takes `ms` per block (a board heavier than the machine: a dozen NAM captures).
    struct Slow(u64);

    impl ToneProcessor for Slow {
        fn process(&mut self, _x: &mut [f32]) {
            std::thread::sleep(std::time::Duration::from_millis(self.0));
        }
        fn reset(&mut self) {}
    }

    fn sides(shared: &Arc<Shared>, ms: u64) -> (input::InputSide, output::OutputSide) {
        let (_ctx, crx) = rtrb::RingBuffer::new(16);
        let (ttx, _trx) = rtrb::RingBuffer::new(16);
        let (otx, _orx) = rtrb::RingBuffer::new(64);
        let inp = input::InputSide::new(
            input::InputConfig {
                rate: 48000,
                channel: 0,
                monitor: true,
                feed: false,
                input_gain: 1.0,
                board_trim_db: 0.0,
                onset_floor: 0.0,
                onset_bass: false,
                max_block: 4096,
            },
            shared.clone(),
            crx,
            ttx,
            otx,
            input::MonitorSink::Duplex,
            Some(Box::new(Slow(ms))),
        );
        let (_otx, orx) = rtrb::RingBuffer::<OutCmd>::new(16);
        let (trash, _t) = rtrb::RingBuffer::<Trash>::new(16);
        let out = output::OutputSide::new(
            48000,
            output::OutputState::default(),
            shared.clone(),
            orx,
            trash,
            output::MonitorSource::Duplex,
            4096,
        );
        (inp, out)
    }

    /// P54.41 (D651): a board too heavy for its callback is a glitch whichever side it runs on: in a duplex
    /// callback (ASIO) and on its own input device; it wasn't counted on either (only the output's own callbacks were).
    #[test]
    fn a_board_too_slow_for_its_callback_counts_as_late() {
        let shared = Arc::new(Shared::new(12));
        // 128 frames at 48 kHz last 2.7 ms: a 6 ms board is late, a no-time one isn't
        let (inp, out) = sides(&shared, 6);
        let mut d = Duplex {
            input: inp,
            output: out,
        };
        let (i, mut o) = (vec![0.1f32; 256], vec![0.0f32; 256]);
        d.process(&i, 2, &mut o, 2, 0, 0);
        assert_eq!(shared.late.load(Ordering::Relaxed), 1, "duplex");
        let (mut inp, _) = sides(&shared, 6);
        inp.process(&i, 2, 0);
        assert_eq!(
            shared.late.load(Ordering::Relaxed),
            2,
            "an input device of its own"
        );
        let (inp, out) = sides(&shared, 0);
        let mut d = Duplex {
            input: inp,
            output: out,
        };
        let big = vec![0.1f32; 2 * 4096];
        let mut ob = vec![0.0f32; 2 * 4096];
        d.process(&big, 2, &mut ob, 2, 0, 0); // 85 ms of audio: done in far less
        assert_eq!(shared.late.load(Ordering::Relaxed), 2, "a quick board isn't late");
    }

    /// P56.1: the board's input trim is heard through the board only, reaches each new tone before it plays, and the
    /// limiter's work shows in the meters.
    #[test]
    fn the_board_trim_outlives_a_tone_and_leaves_the_recording_alone() {
        use crate::board::{Board, BoardCmd, make_board};
        let shared = Arc::new(Shared::new(16));
        let (mut ctx, crx) = rtrb::RingBuffer::new(16);
        let (ttx, _trx) = rtrb::RingBuffer::new(16);
        let (otx, _orx) = rtrb::RingBuffer::new(64);
        let mut inp = input::InputSide::new(
            input::InputConfig {
                rate: 48000,
                channel: 0,
                monitor: true,
                feed: false,
                input_gain: 1.0,
                board_trim_db: -6.0,
                onset_floor: 0.0,
                onset_bass: false,
                max_block: 4096,
            },
            shared.clone(),
            crx,
            ttx,
            otx,
            input::MonitorSink::Duplex,
            Some(make_board(&Board::default(), 48000)),
        );
        let x: Vec<f32> = (0..4096).map(|i| 0.5 * (i as f32 * 0.2).sin()).collect();
        let peak = |v: &[f32]| v.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let wet = inp.process_block(&x, 1, 0);
        assert!((peak(wet) - 0.2506).abs() < 2e-3);
        assert_eq!(shared.tone_limit.get(), 0.0);
        // another tone (its crossfade over): still trimmed
        let _ = ctx.push(InCmd::Tone(
            Some(make_board(&Board::default(), 48000)),
            ToneFade::Edit,
        ));
        inp.process_block(&x, 1, 0);
        let wet = inp.process_block(&x, 1, 0);
        assert!((peak(wet) - 0.2506).abs() < 2e-3, "{}", peak(wet));
        // up by 12 dB: the limiter holds it, and says so
        let _ = ctx.push(InCmd::Board(BoardCmd::InputTrim(12.0)));
        for _ in 0..8 {
            inp.process_block(&x, 1, 0);
        }
        let wet = inp.process_block(&x, 1, 0);
        assert!(peak(wet) < 0.72, "{}", peak(wet));
        let lim = shared.tone_limit.get();
        assert!((lim - 9.0).abs() < 0.3, "{lim}");
        // what plucks and scoring hear never moved
        assert!((shared.in_peak.get() - 0.5).abs() < 3e-3);
    }

    #[test]
    fn ramp_glides() {
        let mut g = Ramp::new(0.0);
        g.target = 1.0;
        let (s, step) = g.block(10);
        assert_eq!(s, 0.0);
        assert!((step - 0.1).abs() < 1e-6);
        assert_eq!(g.value, 1.0);
    }
}
