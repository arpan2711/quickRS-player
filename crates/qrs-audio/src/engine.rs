//! The engine the app talks to: song transport, volumes, monitoring, the tone, preview clips, the guitar capture,
//! onsets and meters, and which devices it runs on.
//!
//! A control thread owns the device streams (some backends' streams can't move between threads). It opens a route
//! (one duplex device, or an input and an output on their own clocks), reopens a side that fails (unplugged,
//! driver reset) every 1.5 s until it comes back, and frees whatever the audio threads hand back. With no output
//! device the song plays on a silent timer, so the clock (and the chart, and scoring) keeps going.
//!
//! Everything the app sets is also kept here, so a reopened stream starts exactly where the old one was.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::{Condvar, Mutex};

use crate::backend::{self, Backend, BufferSize, DeviceId, InputRequest, OutputRequest, Stream, StreamInfo};
use crate::beat::{BeatParams, Kit};
use crate::clock::now_ns;
use crate::decode::{SongBuffer, resample};
use crate::riff::{self, Riff};
use crate::rt::beat::BeatCmd;
use crate::rt::input::{InputConfig, InputSide, MonitorSink};
use crate::rt::onset::Onset;
use crate::rt::output::{Cushion, MonitorSource, OutputSide, OutputState};
use crate::rt::record::RecordTap;
use crate::rt::{
    Clip, Duplex, InCmd, LinearResampler, OutCmd, RiffAt, Shared, StretchBuffer, ToneFade, ToneProcessor,
    Trash,
};
use crate::tone::{ToneSpec, make_tone};

/// Where the engine runs.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub input: Option<InputRoute>,
    /// None: no sound card (the song plays on a silent timer).
    pub output: Option<DeviceId>,
    /// WASAPI exclusive mode where possible (lowest latency; other apps go quiet).
    pub exclusive: bool,
    pub buffer: BufferSize,
    /// Output channels for the stereo mix (RS_ASIO's BaseChannel).
    pub base_channel: usize,
}

impl Default for Route {
    fn default() -> Self {
        Route {
            input: None,
            output: None,
            exclusive: false,
            buffer: BufferSize::Default,
            base_channel: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct InputRoute {
    pub device: DeviceId,
    /// Guitar channel (0-based; -1 mixes all).
    pub channel: i32,
}

/// What the engine is running on right now.
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub route: Route,
    pub input: Option<StreamInfo>,
    pub output: Option<StreamInfo>,
    pub duplex: bool,
    /// Why the input / output isn't running (couldn't open, unplugged and retrying).
    pub input_error: Option<String>,
    pub output_error: Option<String>,
    /// The output is the silent timer (no device, or the device is gone).
    pub silent_output: bool,
}

/// Something the app may want to tell the user about.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    InputLost(String),
    InputBack(String),
    OutputLost(String),
    OutputBack(String),
    /// The route changed (opened, or a side failed over).
    Changed,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Meters {
    /// Guitar channel peak and level (RMS), 0..1.
    pub peak: f32,
    pub level: f32,
    /// Peak of every input channel (for picking the guitar channel).
    pub channels: [f32; crate::rt::MAX_IN_CHANNELS],
    pub channel_count: usize,
    pub output_peak: f32,
    /// The guitar's peak after the tone (the pedalboard's output).
    pub tone_peak: f32,
    /// How far the board's limiter is turning the guitar down (dB, 0 or more; the largest of the last moments).
    pub limit_db: f32,
    /// The level (RMS) going into the rig: `level`, or the held riff's (P63).
    pub fed: f32,
    /// Input callbacks that clipped so far (the interface's gain too high); it only counts up.
    pub clips: u32,
    /// Output samples that went into the soft clip's knee so far (the mix too loud, P58.10); only counts up.
    pub output_clips: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub dropouts: u32,
    /// Output callbacks that took longer than the audio they made (D638).
    pub late: u32,
    pub monitor_gaps: u32,
    pub max_work_ns: u64,
    pub in_callbacks: u64,
    pub out_callbacks: u64,
}

impl Stats {
    /// Everything heard as a glitch: the device's dropouts, the callbacks that were late (D638), and the guitar's
    /// cushion running dry between two devices (a hole in the guitar, P58.11: it wasn't counted).
    pub fn glitches(&self) -> u32 {
        self.dropouts
            .saturating_add(self.late)
            .saturating_add(self.monitor_gaps)
    }
}

/// What the app set, kept to rebuild a reopened stream.
#[derive(Clone)]
struct Persist {
    song: Option<Arc<SongBuffer>>,
    stretched: Option<Arc<StretchBuffer>>,
    speed: f64,
    song_gain: f32,
    song_level: f32,
    guitar_gain: f32,
    master_gain: f32,
    monitor: bool,
    channel: i32,
    input_gain: f32,
    board_trim_db: f32,
    onset_floor: f32,
    onset_bass: bool,
    tone: ToneSpec,
    /// The click or the drum loop playing (`beat.rs`), and its sounds once one has.
    beat: Option<BeatParams>,
    kit: Option<Arc<Kit>>,
    /// The record tap while a recording runs (P23.9).
    record: Option<Arc<RecordTap>>,
    /// The click on the song's beats (P54.9).
    song_click: Option<Arc<crate::rt::click::SongClick>>,
    /// The riff held (P63), at the rate it was played at; stepped aside; and giving way to your playing, for how long.
    riff: Option<Arc<Riff>>,
    riff_aside: bool,
    riff_gives_way: f32,
}

impl Default for Persist {
    fn default() -> Self {
        Persist {
            song: None,
            stretched: None,
            speed: 1.0,
            song_gain: 0.8,
            song_level: 1.0,
            guitar_gain: 0.8,
            master_gain: 1.0,
            monitor: true,
            channel: 0,
            input_gain: 1.0,
            board_trim_db: 0.0,
            onset_floor: 0.004,
            onset_bass: false,
            tone: ToneSpec::AsIs,
            beat: None,
            kit: None,
            record: None,
            song_click: None,
            riff: None,
            riff_aside: false,
            riff_gives_way: 0.0,
        }
    }
}

impl Persist {
    /// The guitar goes to the output even unmonitored (a recording wants it).
    fn feed(&self) -> bool {
        self.record.is_some()
    }
}

struct Ctl {
    /// The input of the last route asked for (`Engine::open`), and of the one the control thread opened last.
    input_asked: Option<DeviceId>,
    input_open: Option<DeviceId>,
    /// The input monitoring was allowed for (P61.9b). None: the app never said, any input. Some(None): no input.
    monitor_for: Option<Option<DeviceId>>,
    out_tx: Option<rtrb::Producer<OutCmd>>,
    in_tx: Option<rtrb::Producer<InCmd>>,
    onsets_rx: Option<rtrb::Consumer<Onset>>,
    /// The running input's rate, and how many inputs have opened or closed (a tone built for one isn't for the next).
    in_rate: u32,
    in_count: u64,
    /// The tone the running input was last sent (P63): `persist.tone` once what's asked for is on its way. Every tone
    /// is built against this one, whichever way it was asked for.
    sent: ToneSpec,
    /// How a tone asked for and not yet sent comes in, and the number of the one in `persist.tone` (`Later::asked`).
    fade: ToneFade,
    tone_no: u64,
    persist: Persist,
    status: Status,
    /// Output rate the RT side runs at (song buffers must match).
    rate: u32,
    /// The id of the newest preview clip sent.
    preview_issued: u64,
    /// After a crash (`Engine::silence`): nothing brings the sound back, whatever saving the pages asks for.
    silenced: bool,
}

impl Ctl {
    /// Send to the output, if one is open (false: not sent).
    fn send(&mut self, cmd: OutCmd) -> bool {
        self.out_tx.as_mut().is_some_and(|tx| tx.push(cmd).is_ok())
    }

    /// Whether the guitar may be heard now: monitoring is on, and allowed for the input that's open (P61.9b: a
    /// device that took another's place stays quiet until the app has said so for it, frames or no frames).
    fn heard(&self) -> bool {
        !self.silenced
            && self.persist.monitor
            && self.monitor_for.as_ref().is_none_or(|d| *d == self.input_open)
    }

    fn mix(&self) -> Mix {
        let p = &self.persist;
        Mix {
            monitor: p.monitor,
            heard: self.heard(),
            channel: p.channel,
            song_gain: p.song_gain,
            guitar_gain: p.guitar_gain,
            master_gain: p.master_gain,
            input_gain: p.input_gain,
            board_trim_db: p.board_trim_db,
        }
    }

    /// An input has opened, made with `persist` as it is. A riff held goes on from where it was.
    fn input_opened(
        &mut self,
        shared: &Shared,
        tx: Option<rtrb::Producer<InCmd>>,
        onsets: Option<rtrb::Consumer<Onset>>,
        rate: u32,
    ) {
        self.in_tx = tx;
        self.onsets_rx = onsets;
        self.in_rate = rate;
        self.in_count += 1;
        self.tone_sent();
        if self.persist.riff.is_some() {
            self.send_riff(RiffAt::unpack(shared.riff_at.load(Ordering::Relaxed)));
        }
    }

    /// The riff held, at the input's rate and from the place `was` (a share of the way round, at whatever rate).
    fn send_riff(&mut self, was: Option<RiffAt>) {
        let p = &self.persist;
        let (aside, way) = (p.riff_aside, p.riff_gives_way);
        let riff = p.riff.as_ref().and_then(|r| {
            if r.rate == self.in_rate {
                Some(r.clone())
            } else {
                r.at_rate(self.in_rate).map(Arc::new)
            }
        });
        let at = match (&riff, was) {
            (Some(r), Some(w)) => (w.at as u64 * r.samples.len() as u64 / w.len.max(1) as u64) as usize,
            _ => 0,
        };
        if let Some(tx) = self.in_tx.as_mut() {
            let _ = tx.push(InCmd::RiffAside(aside));
            let _ = tx.push(InCmd::RiffGivesWay(way));
            let _ = tx.push(InCmd::Riff(riff, at));
        }
    }

    fn input_closed(&mut self) {
        self.in_tx = None;
        self.in_count += 1;
    }

    /// The input has the tone asked for (or there is none, and the next one starts with it).
    fn tone_sent(&mut self) {
        self.sent = self.persist.tone.clone();
        self.fade = ToneFade::Edit;
    }

    /// The output's command queue is being replaced: previews sent to the old one will never start.
    fn set_out_tx(&mut self, shared: &Shared, tx: Option<rtrb::Producer<OutCmd>>) {
        shared
            .preview_started
            .fetch_max(self.preview_issued, Ordering::Relaxed);
        self.out_tx = tx;
        if self.out_tx.is_some() {
            self.resend_beat();
            // the song's click, its sounds made again at a new rate
            if let Some(c) = self.persist.song_click.clone() {
                let c = if c.rate == self.rate {
                    c
                } else {
                    let c = Arc::new(crate::rt::click::SongClick::new(self.rate, c.beats.clone()));
                    self.persist.song_click = Some(c.clone());
                    c
                };
                if let Some(tx) = self.out_tx.as_mut() {
                    let _ = tx.push(OutCmd::SongClick(Some(c)));
                }
            }
        }
    }

    /// The beat's sounds at the output's rate (made the first time one plays).
    fn kit(&mut self) -> Arc<Kit> {
        match self.persist.kit.as_ref().filter(|k| k.rate == self.rate) {
            Some(k) => k.clone(),
            None => {
                let k = Arc::new(Kit::new(self.rate));
                self.persist.kit = Some(k.clone());
                k
            }
        }
    }

    /// A new output side starts with nothing: the beat that was playing starts again, and a recording goes on.
    fn resend_beat(&mut self) {
        let rate = self.rate;
        if let Some(p) = self.persist.beat {
            let kit = self.kit();
            self.send(OutCmd::Beat(BeatCmd::Kit(kit)));
            self.send(OutCmd::Beat(BeatCmd::Start(p)));
        }
        if let Some(tap) = self.persist.record.clone() {
            // (a new rate: a new tap, which the recorder notices and follows)
            let tap = if tap.rate == rate {
                tap
            } else {
                let t = Arc::new(RecordTap::new(rate, RECORD_TAP_SECONDS));
                self.persist.record = Some(t.clone());
                t
            };
            self.send(OutCmd::Record(Some(tap)));
        }
    }
}

/// The capture ring holds 2^21 samples (P63; it was 2^18): 43 s at 48 kHz, 21 s at 96, so the last phrase played is
/// still there when you want it. 8 MB.
const CAPTURE_BITS: u32 = 21;

/// Seconds the record tap holds: how long the recorder's thread may stall before frames are lost.
pub const RECORD_TAP_SECONDS: f64 = 20.0;

struct Inner {
    shared: Arc<Shared>,
    ctl: Mutex<Ctl>,
    tx: Sender<Msg>,
    /// Routes sent to the control thread, and routes it has finished opening (`settle` waits for them to meet).
    opens_sent: AtomicU64,
    opens_done: AtomicU64,
    /// The captures registry's generation the running board's file blocks were last built at (B11).
    files_gen: AtomicU64,
    /// Whoever builds a tone holds this from what was sent last to the new one sent: one at a time (P63, E3). Taken
    /// before `ctl`, never inside it.
    turn: Mutex<()>,
    /// Tones for the builder thread, and the bell for it and for who waits for it. Never held with another lock.
    later: Mutex<Later>,
    later_bell: Condvar,
    events: Receiver<Event>,
    last_pos: Mutex<PosGuard>,
    /// What the UI last read of `ctl` (P27.4), given back when the control thread holds `ctl` longer than
    /// `READ_WAIT` (it holds it while a device opens: a driver can take seconds).
    seen: Mutex<Seen>,
}

/// Tones asked for with `Engine::set_tone_later` (P63, E3).
#[derive(Default)]
struct Later {
    /// The newest, until `persist` has it. One it replaces was never heard.
    next: Option<Asked>,
    /// Tones asked for so far, by either way in: a higher number is a newer tone.
    asked: u64,
    /// A tone in `persist` still has to be sent (the input's queue was full).
    again: bool,
    /// The builder is at one.
    busy: bool,
    stop: bool,
}

#[derive(Clone)]
struct Asked {
    tone: ToneSpec,
    fade: ToneFade,
    no: u64,
}

/// The last values the UI read of the control state (P27.4).
#[derive(Default)]
struct Seen {
    status: Option<Status>,
    rate: Option<u32>,
    speed: Option<f64>,
    tone: Option<ToneSpec>,
    mix: Option<Mix>,
    /// The last read gave up waiting: the next ones don't wait at all, or a frame with a dozen of them waits a dozen
    /// times.
    held: bool,
}

/// The switches and levels the pages draw every frame.
#[derive(Clone, Copy)]
struct Mix {
    monitor: bool,
    heard: bool,
    channel: i32,
    song_gain: f32,
    guitar_gain: f32,
    master_gain: f32,
    input_gain: f32,
    board_trim_db: f32,
}

/// How long a UI read waits for the control state before it takes the last value seen (P27.4): far longer than the
/// lock is ever held in the ordinary way (microseconds), far shorter than a device opening.
const READ_WAIT: Duration = Duration::from_millis(3);

/// The lock within `wait`, or None. Not parking_lot's `try_lock_for`: on Windows its timed park overshoots by tens
/// to hundreds of ms (measured 40-130 ms for 3 ms, and 585 ms with the control thread parked on the same lock, which
/// then handed the lock over at the holder's end), so every UI read during a device opening stalled the frame (P37.4:
/// `ui_reads_dont_wait_on_a_device_opening` failing). A try-lock and a yield until the deadline is exact.
fn try_lock_within<T>(m: &Mutex<T>, wait: Duration) -> Option<parking_lot::MutexGuard<'_, T>> {
    let t0 = Instant::now();
    loop {
        if let Some(g) = m.try_lock() {
            return Some(g);
        }
        if t0.elapsed() >= wait {
            return None;
        }
        std::thread::yield_now();
    }
}

/// What `Engine::position` remembers between reads.
#[derive(Clone, Copy)]
struct PosGuard {
    /// The last position given out (it never steps backwards while playing).
    last: f64,
    /// The newest seek or play-from sent (its `OutCmd::Mark`), and when.
    sent: u64,
    sent_at: Option<Instant>,
}

impl PosGuard {
    /// A jump the transport was told to make: the position is `t` from now on.
    fn jump(&mut self, t: f64, mark: Option<u64>) {
        self.last = t;
        if let Some(n) = mark {
            self.sent = n;
            self.sent_at = Some(Instant::now());
        }
    }
}

/// How long a seek may wait for the audio thread before the clock is believed again (a lost queue, no device).
const SEEK_WAIT: Duration = Duration::from_millis(300);

enum Msg {
    Open(Route),
    Shutdown,
}

/// Where a preview clip is (see `Engine::preview_state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewState {
    /// Sent, not playing yet.
    Pending,
    Playing,
    /// Finished, stopped or replaced.
    Over,
}

pub struct Engine {
    inner: Arc<Inner>,
    thread: Option<JoinHandle<()>>,
    builder: Option<JoinHandle<()>>,
}

impl Engine {
    /// Start the engine with no devices (the silent timer); call `open` with a route.
    pub fn new() -> Engine {
        let shared = Arc::new(Shared::new(CAPTURE_BITS));
        let (tx, rx) = unbounded();
        let (ev_tx, ev_rx) = unbounded();
        let inner = Arc::new(Inner {
            shared,
            ctl: Mutex::new(Ctl {
                out_tx: None,
                in_tx: None,
                onsets_rx: None,
                in_rate: 48000,
                in_count: 0,
                sent: ToneSpec::default(),
                fade: ToneFade::Edit,
                tone_no: 0,
                input_asked: None,
                input_open: None,
                monitor_for: None,
                persist: Persist::default(),
                status: Status::default(),
                rate: 48000,
                preview_issued: 0,
                silenced: false,
            }),
            tx,
            opens_sent: AtomicU64::new(0),
            opens_done: AtomicU64::new(0),
            files_gen: AtomicU64::new(0),
            turn: Mutex::new(()),
            later: Mutex::new(Later::default()),
            later_bell: Condvar::new(),
            events: ev_rx,
            last_pos: Mutex::new(PosGuard {
                last: 0.0,
                sent: 0,
                sent_at: None,
            }),
            seen: Mutex::new(Seen::default()),
        });
        let worker = inner.clone();
        let thread = std::thread::Builder::new()
            .name("qrs-audio-control".into())
            .spawn(move || control_loop(worker, rx, ev_tx))
            .expect("spawn audio control thread");
        let worker = inner.clone();
        let builder = std::thread::Builder::new()
            .name("qrs-tone-builder".into())
            .spawn(move || builder_loop(&worker))
            .expect("spawn tone builder thread");
        let e = Engine {
            inner,
            thread: Some(thread),
            builder: Some(builder),
        };
        e.open(Route::default());
        e
    }

    /// Run on these devices (closing whatever ran before), listening to the route's guitar channel.
    pub fn open(&self, route: Route) {
        {
            let mut c = self.inner.ctl.lock();
            c.input_asked = route.input.as_ref().map(|i| i.device.clone());
            if let Some(i) = &route.input {
                c.persist.channel = i.channel;
            }
        }
        self.inner.opens_sent.fetch_add(1, Ordering::AcqRel);
        let _ = self.inner.tx.send(Msg::Open(route));
    }

    /// Wait until the control thread has applied everything sent so far (tests, the CLI).
    pub fn settle(&self, timeout: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            // every route sent has been opened (the queue being empty isn't enough: the last one may be opening)
            let opened = self.inner.opens_done.load(Ordering::Acquire)
                >= self.inner.opens_sent.load(Ordering::Acquire);
            if opened && self.inner.tx.is_empty() && self.inner.ctl.lock().out_tx.is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    /// A value of the control state for the UI (P27.4): read live, and remembered in `slot`; if the control thread
    /// is holding the state (opening a device) for longer than `READ_WAIT`, the value remembered (the first read of
    /// all waits, as before). The UI reads several of these every frame.
    fn read<T: Clone>(&self, get: impl Fn(&Ctl) -> T, slot: impl Fn(&mut Seen) -> &mut Option<T>) -> T {
        let wait = if self.inner.seen.lock().held {
            Duration::ZERO
        } else {
            READ_WAIT
        };
        if let Some(c) = try_lock_within(&self.inner.ctl, wait) {
            let v = get(&c);
            drop(c);
            let mut seen = self.inner.seen.lock();
            seen.held = false;
            *slot(&mut seen) = Some(v.clone());
            return v;
        }
        let mut seen = self.inner.seen.lock();
        seen.held = true;
        let v = slot(&mut seen).clone();
        drop(seen);
        if let Some(v) = v {
            return v;
        }
        // nothing seen yet: wait this once, and remember it (else every read during the opening waits too, P37.4)
        let v = get(&self.inner.ctl.lock());
        let mut seen = self.inner.seen.lock();
        seen.held = false;
        *slot(&mut seen) = Some(v.clone());
        v
    }

    fn mix(&self) -> Mix {
        self.read(Ctl::mix, |s| &mut s.mix)
    }

    /// Change the control state, and what the pages read of it: a level just set never shows as it was, though a
    /// device begins to open in between.
    fn set(&self, f: impl FnOnce(&mut Ctl)) {
        let mut c = self.inner.ctl.lock();
        f(&mut c);
        let mix = c.mix();
        drop(c);
        self.inner.seen.lock().mix = Some(mix);
    }

    pub fn status(&self) -> Status {
        self.read(|c| c.status.clone(), |s| &mut s.status)
    }

    /// The rate songs and clips play at (the output stream's).
    pub fn rate(&self) -> u32 {
        self.read(|c| c.rate, |s| &mut s.rate)
    }

    pub fn events(&self) -> Vec<Event> {
        self.inner.events.try_iter().collect()
    }

    fn out(&self, cmd: OutCmd) -> bool {
        let mut c = self.inner.ctl.lock();
        match c.out_tx.as_mut() {
            Some(tx) => tx.push(cmd).is_ok(),
            None => false,
        }
    }

    /// After a seek or play-from: a mark the audio thread hands back once it has applied it, so `position` holds
    /// at the new time until the clock shows it (None: nothing will hand it back).
    fn mark(&self) -> Option<u64> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        self.out(OutCmd::Mark(n)).then_some(n)
    }

    fn inp(&self, cmd: InCmd) {
        let mut c = self.inner.ctl.lock();
        if let Some(tx) = c.in_tx.as_mut() {
            let _ = tx.push(cmd);
        }
    }

    // -- song transport ----------------------------------------------------------------------------------
    /// Load a song (resampled to the engine rate if needed). Paused at the start.
    pub fn load_song(&self, song: SongBuffer) {
        let (mut c, song) = self.lock_at_rate(song);
        c.persist.song = Some(song.clone());
        c.persist.stretched = None;
        c.persist.speed = 1.0;
        self.inner.last_pos.lock().last = 0.0;
        c.send(OutCmd::Song(Some(song)));
    }

    /// Swap the song for another version of it (a new stem mix, the same length) without a jump: the position,
    /// whether it's playing, and any slowed-down copy stay as they are.
    pub fn replace_song(&self, song: SongBuffer) {
        let (mut c, song) = self.lock_at_rate(song);
        c.persist.song = Some(song.clone());
        c.send(OutCmd::Replace(song));
    }

    /// `song` at the output's rate, with the control state locked so the rate can't change before it's sent. The
    /// rate read without the lock may be old (a device opening, P27.4), so it's checked again under it (P61).
    fn lock_at_rate(&self, song: SongBuffer) -> (parking_lot::MutexGuard<'_, Ctl>, Arc<SongBuffer>) {
        let mut rate = self.rate();
        let original = Arc::new(song);
        loop {
            let fitted = if original.rate == rate {
                original.clone()
            } else {
                Arc::new(resample_song(&original, rate))
            };
            let c = self.inner.ctl.lock();
            if c.rate == fitted.rate {
                return (c, fitted);
            }
            rate = c.rate;
        }
    }

    /// The loaded song, at the output's rate.
    pub fn song(&self) -> Option<Arc<SongBuffer>> {
        self.inner.ctl.lock().persist.song.clone()
    }

    pub fn unload(&self) {
        {
            let mut c = self.inner.ctl.lock();
            c.persist.song = None;
            c.persist.stretched = None;
            c.persist.speed = 1.0;
        }
        self.out(OutCmd::Song(None));
        let _ = self.set_song_click(None);
    }

    /// A click on the song's beats (P54.9): `beats` are (song seconds, starts a bar); None turns it off. The click
    /// plays where the song plays, at its speed, and isn't under the song's volume. False when the output's queue
    /// was full and it didn't get there (send it again; with no output open it's kept and sent when one opens).
    pub fn set_song_click(&self, beats: Option<Vec<(f64, bool)>>) -> bool {
        let c = beats.map(|b| Arc::new(crate::rt::click::SongClick::new(self.rate(), b)));
        let mut ctl = self.inner.ctl.lock();
        ctl.persist.song_click = c.clone();
        match ctl.out_tx.as_mut() {
            Some(tx) => tx.push(OutCmd::SongClick(c)).is_ok(),
            None => true,
        }
    }

    pub fn duration(&self) -> f64 {
        self.inner
            .ctl
            .lock()
            .persist
            .song
            .as_ref()
            .map(|s| s.duration())
            .unwrap_or(0.0)
    }

    pub fn play(&self, from: Option<f64>) {
        if from.is_none() && self.finished() {
            self.inner.last_pos.lock().last = 0.0;
        }
        self.out(OutCmd::Play(from));
        if let Some(t) = from {
            let m = self.mark();
            self.inner.last_pos.lock().jump(t, m);
        }
        self.wait_applied(|s| s.playing.load(Ordering::Relaxed));
    }

    pub fn pause(&self) {
        self.out(OutCmd::Pause);
        self.wait_applied(|s| !s.playing.load(Ordering::Relaxed));
    }

    pub fn toggle(&self) {
        if self.playing() {
            self.pause()
        } else {
            self.play(if self.finished() { Some(0.0) } else { None })
        }
    }

    pub fn seek(&self, t: f64) {
        self.out(OutCmd::Seek(t.max(0.0)));
        let m = self.mark();
        self.inner.last_pos.lock().jump(t.max(0.0), m);
    }

    /// Commands reach the audio thread within a block; transport calls wait up to ~50 ms for it so the next
    /// position read is consistent.
    fn wait_applied(&self, done: impl Fn(&Shared) -> bool) {
        let start = Instant::now();
        while !done(&self.inner.shared) && start.elapsed() < Duration::from_millis(50) {
            std::thread::sleep(Duration::from_micros(500));
        }
    }

    pub fn playing(&self) -> bool {
        self.inner.shared.playing.load(Ordering::Relaxed)
    }

    pub fn finished(&self) -> bool {
        self.inner.shared.finished.load(Ordering::Relaxed)
    }

    pub fn buffering(&self) -> bool {
        self.inner.shared.buffering.load(Ordering::Relaxed)
    }

    /// The song time being heard now (seconds, original tempo). Never steps backwards while playing, except to a
    /// seek, which it shows at once (until the audio thread has applied it, the seek's time).
    pub fn position(&self) -> f64 {
        let applied = self.inner.shared.seek_mark.load(Ordering::Acquire);
        let c = self.inner.shared.clock.load();
        let t = c.at(now_ns());
        let mut g = self.inner.last_pos.lock();
        if let Some(at) = g.sent_at {
            if applied < g.sent && at.elapsed() < SEEK_WAIT {
                // the clock is still the one from before the seek
                return g.last;
            }
            g.sent_at = None;
            // the seek is heard: take the clock as it is, even if it's a hair before the seek's time
            g.last = t;
            return t;
        }
        if c.playing && c.rate > 0.0 {
            let t = t.max(g.last);
            g.last = t;
            t
        } else {
            g.last = t;
            t
        }
    }

    /// The song time heard at wall time `t_ns` (`clock::now_ns`), as the song clock has it: for drawing, which smooths
    /// it itself (`position` is for everything that acts on the time). Standing still while a seek is on its way.
    pub fn heard_at(&self, t_ns: f64) -> crate::clock::SongClock {
        let applied = self.inner.shared.seek_mark.load(Ordering::Acquire);
        let mut c = self.inner.shared.clock.load();
        let g = self.inner.last_pos.lock();
        if g.sent_at
            .is_some_and(|at| applied < g.sent && at.elapsed() < SEEK_WAIT)
        {
            c = crate::clock::SongClock {
                song_time: g.last,
                rate: 0.0,
                ..c
            };
        }
        c.song_time = c.at(t_ns.max(0.0) as u64);
        c.wall_ns = t_ns.max(0.0) as u64;
        c
    }

    /// Play at `speed` of the original tempo from a slowed-down buffer (None: back to the original). A buffer made
    /// at another rate than the output's would play at the wrong pitch: it's refused (false) and nothing changes
    /// (make it again from `song`).
    pub fn set_speed(&self, speed: f64, stretched: Option<Arc<StretchBuffer>>) -> bool {
        let mut c = self.inner.ctl.lock();
        if stretched.as_ref().is_some_and(|s| s.rate != c.rate) {
            return false;
        }
        c.persist.speed = if stretched.is_some() { speed } else { 1.0 };
        c.persist.stretched = stretched.clone();
        c.send(OutCmd::Speed(speed, stretched));
        true
    }

    pub fn speed(&self) -> f64 {
        self.read(|c| c.persist.speed, |s| &mut s.speed)
    }

    // -- levels and the guitar -----------------------------------------------------------------------------
    pub fn set_song_gain(&self, g: f32) {
        self.set(|c| c.persist.song_gain = g);
        self.out(OutCmd::SongGain(g));
    }

    pub fn song_gain(&self) -> f32 {
        self.mix().song_gain
    }

    /// The song's even-level cut (P57.15, D731) as a gain (1: none), multiplied into the song's level on the output:
    /// it glides there over `LEVEL_GLIDE` when `glide`, else is set at once (a song not playing yet).
    pub fn set_song_level(&self, g: f32, glide: bool) {
        let g = g.clamp(0.0, 1.0);
        self.inner.ctl.lock().persist.song_level = g;
        self.out(OutCmd::SongLevel(g, glide));
    }

    pub fn set_guitar_gain(&self, g: f32) {
        self.set(|c| c.persist.guitar_gain = g);
        self.out(OutCmd::GuitarGain(g));
    }

    pub fn guitar_gain(&self) -> f32 {
        self.mix().guitar_gain
    }

    /// The master volume (P57.14, D730), 0-1: scales the whole mix you hear, after the song and guitar levels and
    /// before the limiter. Recordings are taken before it.
    pub fn set_master_gain(&self, g: f32) {
        let g = g.clamp(0.0, 1.0);
        self.set(|c| {
            if !c.silenced {
                c.persist.master_gain = g;
                c.send(OutCmd::MasterGain(g));
            }
        });
    }

    pub fn master_gain(&self) -> f32 {
        self.mix().master_gain
    }

    /// Hear the guitar through the output (the input is listened to either way). It's said for the input asked for
    /// last: should another open in its place, that one is muted until this is called again (P61.9b). With no input
    /// asked for, the one it was said for last stays, unless it was off: turning it on then is about nothing that's
    /// plugged in, so no device is allowed (round 2 M1: a muted microphone came back heard).
    pub fn set_monitor(&self, on: bool) {
        self.set(|c| {
            let was_off = !std::mem::replace(&mut c.persist.monitor, on);
            if c.input_asked.is_some() {
                c.monitor_for = Some(c.input_asked.clone());
            } else if on && was_off {
                c.monitor_for = Some(None);
            } else {
                c.monitor_for.get_or_insert(None);
            }
            let heard = c.heard();
            c.send(OutCmd::Monitor(heard));
            if let Some(tx) = c.in_tx.as_mut() {
                let _ = tx.push(InCmd::Monitor(heard));
            }
        });
    }

    /// Quiet everything at once, after a crash and before its message box (round 2 M4): the song paused, nothing of
    /// the mix heard, the guitar not monitored. Never blocks for long (the engine may be what failed): false when it
    /// couldn't be told.
    pub fn silence(&self) -> bool {
        let Some(mut c) = try_lock_within(&self.inner.ctl, Duration::from_millis(500)) else {
            return false;
        };
        // (kept too: a device opened again while the box waits stays quiet; and for good: the amp room, left while
        // saving, asks for the monitor again, R3 L7)
        c.silenced = true;
        c.persist.master_gain = 0.0;
        c.persist.monitor = false;
        c.send(OutCmd::MasterGain(0.0));
        c.send(OutCmd::Pause);
        c.send(OutCmd::Monitor(false));
        if let Some(tx) = c.in_tx.as_mut() {
            let _ = tx.push(InCmd::Monitor(false));
        }
        let mix = c.mix();
        drop(c);
        self.inner.seen.lock().mix = Some(mix);
        true
    }

    pub fn monitor(&self) -> bool {
        self.mix().monitor
    }

    /// Whether the input that's open is heard: `monitor`, and allowed for that device.
    pub fn monitor_heard(&self) -> bool {
        self.mix().heard
    }

    /// The guitar channel (0-based; -1 mixes all), without reopening the input.
    pub fn set_channel(&self, ch: i32) {
        self.set(|c| {
            c.persist.channel = ch;
            if let Some(i) = c.status.route.input.as_mut() {
                i.channel = ch;
            }
        });
        self.inp(InCmd::Channel(ch));
    }

    pub fn channel(&self) -> i32 {
        self.mix().channel
    }

    /// The gain on the guitar before its tone (linear; `set_input_gain_db`): what a take's listen-back puts on its
    /// DI before the tone it was played through (P57.6).
    pub fn input_gain(&self) -> f32 {
        self.mix().input_gain
    }

    pub fn set_input_gain_db(&self, db: f32) {
        let g = 10f32.powf(db / 20.0);
        self.set(|c| c.persist.input_gain = g);
        self.inp(InCmd::InputGain(g));
    }

    /// Gain (dB) in front of the pedalboard only: plucks, scoring and the dry recording don't see it. It glides there,
    /// survives a tone change, and does nothing to a tone that isn't a board.
    pub fn set_board_trim_db(&self, db: f32) {
        use crate::board::{BoardCmd, TRIM_RANGE_DB};
        let db = if db.is_finite() {
            db.clamp(TRIM_RANGE_DB.0, TRIM_RANGE_DB.1)
        } else {
            0.0
        };
        let mut same = false;
        self.set(|c| {
            same = c.persist.board_trim_db == db;
            c.persist.board_trim_db = db;
        });
        if same {
            return;
        }
        self.inp(InCmd::Board(BoardCmd::InputTrim(db)));
    }

    pub fn board_trim_db(&self) -> f32 {
        self.mix().board_trim_db
    }

    /// Minimum pluck energy (raise for a microphone in a noisy room).
    /// The input is a bass: plucks come from the bass detector (D176). Only sent when it changes.
    pub fn set_onset_bass(&self, bass: bool) {
        let mut ctl = self.inner.ctl.lock();
        if ctl.persist.onset_bass != bass {
            ctl.persist.onset_bass = bass;
            drop(ctl);
            self.inp(InCmd::OnsetBass(bass));
        }
    }

    pub fn set_onset_floor(&self, f: f32) {
        self.inner.ctl.lock().persist.onset_floor = f;
        self.inp(InCmd::OnsetFloor(f));
    }

    /// Switch tone. Moving a knob within the same kind of tone updates the running chain (tails keep ringing). Built
    /// here, on the calling thread; newer than anything `set_tone_later` still had waiting (it waits for one being built
    /// now, so the two never interleave).
    pub fn set_tone(&self, tone: ToneSpec) {
        let no = {
            let mut l = self.inner.later.lock();
            l.next = None;
            l.asked += 1;
            l.asked
        };
        self.inner.want_tone(tone, ToneFade::Edit, no);
        if !self.inner.send_tone() {
            self.inner.later.lock().again = true;
            self.inner.later_bell.notify_all();
        }
    }

    /// `set_tone` without the wait (P63, E3): a tone on captures takes tens of milliseconds to build, so a thread
    /// builds it. Tones arrive in the order asked for; of those still waiting for the builder only the newest is built
    /// (a tone is the whole state, so nothing is lost with the ones between), and the last one always arrives.
    /// `ToneFade::Rig` is another rig put on: built whole and crossed over 120 ms, whatever pieces it shares with the
    /// one before; `Edit` is the rig you're on, changed in place. `tone()` says the new one at once.
    pub fn set_tone_later(&self, tone: ToneSpec, fade: ToneFade) {
        let mut l = self.inner.later.lock();
        l.asked += 1;
        // (an edit to a rig still on its way in: the rig comes in as a rig)
        let fade = l.next.as_ref().map_or(fade, |n| n.fade.max(fade));
        l.next = Some(Asked {
            tone,
            fade,
            no: l.asked,
        });
        drop(l);
        self.inner.later_bell.notify_all();
    }

    /// Wait until the tones asked for with `set_tone_later` have been sent (2 s at most: a device that is opening or
    /// hung holds them). True when they have.
    pub fn flush_tone(&self) -> bool {
        let until = Instant::now() + Duration::from_secs(2);
        let mut l = self.inner.later.lock();
        while l.next.is_some() || l.again || l.busy {
            if self.inner.later_bell.wait_until(&mut l, until).timed_out() {
                return false;
            }
        }
        true
    }

    /// Rebuild the running board's capture and IR blocks if captures were registered (or their trims measured)
    /// since they were built (AUDIT B11: a saved NAM rig set before the library opened played dry until its uid,
    /// model or asset changed). Cheap when nothing changed (an atomic load): the app calls it every frame.
    pub fn refresh_files(&self) {
        let generation = crate::board::nam::generation();
        if self.inner.files_gen.load(Ordering::Acquire) == generation {
            return;
        }
        // (a tone is being built: the next frame's call sees to it)
        let Some(_turn) = self.inner.turn.try_lock() else {
            return;
        };
        self.inner.files_gen.store(generation, Ordering::Release);
        let (tone, rate) = {
            let c = self.inner.ctl.lock();
            (c.sent.clone(), c.in_rate)
        };
        let Some(board) = tone.board() else { return };
        for b in board.blocks.iter().filter(|b| b.def().file && b.asset != 0) {
            let asset = crate::board::effective_asset(b);
            if crate::board::nam::is_registered(asset) {
                self.inp(InCmd::Board(crate::board::BoardCmd::Replace {
                    block: *b,
                    pedal: crate::board::make_pedal(b, rate),
                }));
            }
        }
        // (two IR cabs together: lined up again, now they're loaded)
        for c in crate::board::pair_cmds(board, rate) {
            self.inp(InCmd::Board(c));
        }
    }

    /// The tone asked for last (it may still be on its way: `set_tone_later`).
    pub fn tone(&self) -> ToneSpec {
        if let Some(n) = &self.inner.later.lock().next {
            return n.tone.clone();
        }
        self.read(|c| c.persist.tone.clone(), |s| &mut s.tone)
    }

    // -- a riff held (P63) -----------------------------------------------------------------------------------
    /// The last phrase played, from its first pick to where its last note has died away, ready to go round
    /// (`crate::riff`). None: nothing played that can still be found. Tens of milliseconds: call it on a thread.
    pub fn last_phrase(&self) -> Option<Riff> {
        let (bass, floor) = {
            let c = self.inner.ctl.lock();
            (c.persist.onset_bass, c.persist.onset_floor)
        };
        riff::last_phrase(&self.inner.shared.capture, bass, floor)
    }

    /// Hold `riff`: it goes round through the rig in place of the live guitar, from its start; None lets go. It is heard
    /// only while the guitar is (`set_monitor`), and stands still otherwise. The tuner, plucks, scoring, meters and a dry
    /// recording go on hearing the live guitar. It stays held when the input is opened again, at whatever rate.
    pub fn hold_riff(&self, riff: Option<Riff>) {
        let mut c = self.inner.ctl.lock();
        c.persist.riff = riff.map(Arc::new);
        c.persist.riff_aside = false;
        c.send_riff(None);
        if c.in_tx.is_none() {
            self.inner.shared.riff_at.store(0, Ordering::Relaxed);
        }
    }

    /// The riff held steps aside for the live guitar (true), or comes back, at the start of the note it stopped in.
    pub fn riff_aside(&self, aside: bool) {
        self.inner.ctl.lock().persist.riff_aside = aside;
        self.inp(InCmd::RiffAside(aside));
    }

    /// Whether the riff steps aside by itself the moment you play, until `secs` after your last note (0: it doesn't).
    /// The input side does it, in the block the pluck is found in; the page's own frames may be a quarter of a second
    /// apart.
    pub fn riff_gives_way(&self, secs: f32) {
        self.inner.ctl.lock().persist.riff_gives_way = secs;
        self.inp(InCmd::RiffGivesWay(secs));
    }

    /// Where the riff is, a block old at most (None: none held).
    pub fn riff_at(&self) -> Option<RiffAt> {
        RiffAt::unpack(self.inner.shared.riff_at.load(Ordering::Relaxed))
    }

    /// Each piece of the running board (its uid) and the peak coming out of it, falling as the meters do; a piece
    /// that's off is at 0. No lock.
    pub fn piece_levels(&self) -> impl Iterator<Item = (u32, f32)> + '_ {
        self.inner.shared.pieces.iter().filter_map(|p| {
            let v = p.load(Ordering::Relaxed);
            (v >> 32 != 0).then_some(((v >> 32) as u32, f32::from_bits(v as u32)))
        })
    }

    // -- preview clips -------------------------------------------------------------------------------------
    /// Play a clip over everything (replacing any clip playing, which fades out under it). `fade` starts it
    /// with a 250 ms fade-in. Returns the clip's id for `preview_state`.
    pub fn play_preview(&self, clip: Clip, fade: bool, looped: bool) -> u64 {
        let rate = self.rate();
        let clip = if clip.rate == rate || clip.rate == 0 {
            clip
        } else {
            let s = resample(clip.samples, 2, clip.rate, rate).unwrap_or_default();
            Clip { rate, samples: s }
        };
        let mut c = self.inner.ctl.lock();
        c.preview_issued += 1;
        let id = c.preview_issued;
        let sent = match c.out_tx.as_mut() {
            Some(tx) => tx
                .push(OutCmd::Preview {
                    clip: Arc::new(clip),
                    fade,
                    looped,
                    id,
                })
                .is_ok(),
            None => false,
        };
        if !sent {
            self.inner.shared.preview_started.fetch_max(id, Ordering::Relaxed);
        }
        id
    }

    /// Whether the clip `play_preview` returned `id` for hasn't started yet, is playing, or is over (finished,
    /// stopped or replaced).
    pub fn preview_state(&self, id: u64) -> PreviewState {
        let s = &self.inner.shared;
        if s.preview_started.load(Ordering::Acquire) < id {
            PreviewState::Pending
        } else if s.preview_id.load(Ordering::Acquire) == id {
            PreviewState::Playing
        } else {
            PreviewState::Over
        }
    }

    pub fn stop_preview(&self, now: bool) {
        self.out(OutCmd::StopPreview { now });
    }

    pub fn previewing(&self) -> bool {
        self.inner.shared.previewing.load(Ordering::Relaxed)
    }

    /// (seconds into the clip, clip length in seconds).
    pub fn preview_position(&self) -> (f64, f64) {
        let (c, len) = self.preview_heard_at(now_ns() as f64);
        (c.song_time, len)
    }

    /// The preview clip's clock at wall time `t_ns` (seconds into the clip) and the clip's length. It runs on between
    /// the blocks of audio: read as the last block's end, a selection's cursor moved 100 times a second in steps
    /// under a picture drawn 144 times (P62.3).
    pub fn preview_heard_at(&self, t_ns: f64) -> (crate::clock::SongClock, f64) {
        let s = &self.inner.shared;
        let len = s.preview_len.load(Ordering::Relaxed) as f64 / self.rate() as f64;
        let mut c = s.preview_clock.load();
        let t = c.at(t_ns.max(0.0) as u64).max(0.0);
        // (once round a looped clip the clock is a clip's length on)
        let past = if t >= len && len > 0.0 && c.limit > len {
            len
        } else {
            0.0
        };
        c.song_time = t - past;
        c.limit = (c.limit - past).max(c.song_time);
        c.wall_ns = t_ns.max(0.0) as u64;
        (c, len)
    }

    // -- guitar capture ------------------------------------------------------------------------------------
    /// Plucks found since the last call.
    pub fn take_onsets(&self) -> Vec<Onset> {
        let mut out = Vec::new();
        // (a device opening: they wait in their queue for the next frame, P27.4)
        let Some(mut c) = try_lock_within(&self.inner.ctl, READ_WAIT) else {
            return out;
        };
        if let Some(rx) = c.onsets_rx.as_mut() {
            while let Ok(o) = rx.pop() {
                out.push(o);
            }
        }
        out
    }

    /// The guitar recording (the last few seconds, addressed by absolute sample index).
    pub fn capture(&self) -> &crate::rt::CaptureRing {
        &self.inner.shared.capture
    }

    pub fn meters(&self) -> Meters {
        let s = &self.inner.shared;
        let mut m = Meters {
            peak: s.in_peak.get(),
            level: s.in_level.get(),
            channel_count: s.in_channels.load(Ordering::Relaxed) as usize,
            output_peak: s.out_peak.get(),
            tone_peak: s.tone_peak.get(),
            fed: s.fed_level.get(),
            limit_db: s.tone_limit.get(),
            clips: s.in_clips.load(Ordering::Relaxed),
            output_clips: s.out_clips.load(Ordering::Relaxed),
            ..Default::default()
        };
        for (i, c) in s.ch_peaks.iter().enumerate() {
            m.channels[i] = c.get();
        }
        m
    }

    pub fn stats(&self) -> Stats {
        let s = &self.inner.shared;
        Stats {
            dropouts: s.dropouts.load(Ordering::Relaxed),
            late: s.late.load(Ordering::Relaxed),
            monitor_gaps: s.mon_gaps.load(Ordering::Relaxed),
            max_work_ns: s.max_work_ns.load(Ordering::Relaxed),
            in_callbacks: s.in_callbacks.load(Ordering::Relaxed),
            out_callbacks: s.out_callbacks.load(Ordering::Relaxed),
        }
    }

    pub fn reset_stats(&self) {
        let s = &self.inner.shared;
        s.dropouts.store(0, Ordering::Relaxed);
        s.late.store(0, Ordering::Relaxed);
        s.mon_gaps.store(0, Ordering::Relaxed);
        s.max_work_ns.store(0, Ordering::Relaxed);
    }

    // -- the click and the drum loop (`beat.rs`) -----------------------------------------------------------------

    /// Play a click or the drum loop, from beat 0.
    pub fn beat_play(&self, p: BeatParams) {
        let mut c = self.inner.ctl.lock();
        c.persist.beat = Some(p);
        let kit = c.kit();
        c.send(OutCmd::Beat(BeatCmd::Kit(kit)));
        c.send(OutCmd::Beat(BeatCmd::Start(p)));
    }

    pub fn beat_stop(&self) {
        let mut c = self.inner.ctl.lock();
        c.persist.beat = None;
        c.send(OutCmd::Beat(BeatCmd::Stop));
    }

    /// The beat's clock: `at(wall_ns)` is the beat heard at that wall time.
    pub fn beat_clock(&self) -> crate::clock::SongClock {
        self.inner.shared.beat.load()
    }

    // -- recording -------------------------------------------------------------------------------------------------

    /// Copy what the output plays into a record tap (on), or stop (off). The tap is made here (20 s of stereo
    /// 16-bit, 3.8 MB at 48 kHz); `crate::recorder::Recorder` drains it to a file. Turning it on while it's on
    /// keeps the tap there is.
    pub fn set_record(&self, on: bool) -> Option<Arc<RecordTap>> {
        let mut c = self.inner.ctl.lock();
        let had_feed = c.persist.feed();
        if on && let Some(t) = c.persist.record.clone() {
            return Some(t);
        }
        let tap = on.then(|| Arc::new(RecordTap::new(c.rate, RECORD_TAP_SECONDS)));
        c.persist.record = tap.clone();
        if let Some(tx) = c.out_tx.as_mut() {
            let _ = tx.push(OutCmd::Record(tap.clone()));
        }
        let feed = c.persist.feed();
        drop(c);
        if feed != had_feed {
            self.inp(InCmd::Feed(feed));
        }
        tap
    }

    /// The record tap while one is on (a new one after an output reopened at another rate).
    pub fn record_tap(&self) -> Option<Arc<RecordTap>> {
        self.inner.ctl.lock().persist.record.clone()
    }
}

impl Default for Engine {
    fn default() -> Self {
        Engine::new()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.inner.tx.send(Msg::Shutdown);
        self.inner.later.lock().stop = true;
        self.inner.later_bell.notify_all();
        for t in [self.thread.take(), self.builder.take()].into_iter().flatten() {
            let _ = t.join();
        }
    }
}

fn resample_song(song: &SongBuffer, rate: u32) -> SongBuffer {
    let f: Vec<f32> = song.samples.iter().map(|&s| s as f32 / 32768.0).collect();
    let r = resample(f, 2, song.rate, rate).unwrap_or_default();
    SongBuffer {
        rate,
        samples: Arc::new(r.iter().map(|&s| crate::decode::f32_to_i16(s)).collect()),
    }
}

// -- the tone builder (P63, E3) ----------------------------------------------------------------------------

/// The input's queue must have this much room before a tone is built for it: more than the commands of the biggest
/// change to a board.
const TONE_ROOM: usize = CMD_QUEUE / 2;

impl Inner {
    /// `tone` is what's asked for, unless a newer one already is.
    fn want_tone(&self, tone: ToneSpec, fade: ToneFade, no: u64) {
        let mut c = self.ctl.lock();
        if no > c.tone_no {
            c.persist.tone = tone;
            c.tone_no = no;
            c.fade = c.fade.max(fade);
        }
    }

    /// Build the tone asked for from the one last sent, and send it. False when the input's queue has no room (a
    /// device that has stopped calling): nothing sent, to be tried again.
    fn send_tone(&self) -> bool {
        let _turn = self.turn.lock();
        loop {
            let (old, new, fade, rate, count) = {
                let mut c = self.ctl.lock();
                if c.in_tx.is_none() || c.sent == c.persist.tone {
                    c.tone_sent();
                    return true;
                }
                if c.in_tx.as_ref().is_some_and(|tx| tx.slots() < TONE_ROOM) {
                    return false;
                }
                (
                    c.sent.clone(),
                    c.persist.tone.clone(),
                    c.fade,
                    c.in_rate,
                    c.in_count,
                )
            };
            // (its file blocks are built now, from the registry as it is)
            self.files_gen
                .store(crate::board::nam::generation(), Ordering::Release);
            let t0 = Instant::now();
            let cmds = tone_cmds(&old, &new, rate, fade);
            log::debug!("a tone built in {:.1} ms", t0.elapsed().as_secs_f64() * 1e3);
            let mut c = self.ctl.lock();
            if c.in_count != count {
                // (another input since: it was made with what was asked for then)
                continue;
            }
            let Some(tx) = c.in_tx.as_mut().filter(|tx| tx.slots() >= cmds.len()) else {
                return false;
            };
            for cmd in cmds {
                let _ = tx.push(cmd);
            }
            c.sent = new;
            c.fade = ToneFade::Edit;
            return true;
        }
    }
}

/// What turns the running tone `old` into `new`.
fn tone_cmds(old: &ToneSpec, new: &ToneSpec, rate: u32, fade: ToneFade) -> Vec<InCmd> {
    if fade == ToneFade::Edit {
        // a board edited in place: its blocks' changes go to the running board, so tails ring on
        if let (Some(a), Some(b)) = (old.board(), new.board())
            && let Some(cmds) = crate::board::diff(a, b, rate)
        {
            return cmds.into_iter().map(InCmd::Board).collect();
        }
        if let (Some(_), Some(p)) = (old.params(), new.params()) {
            return vec![InCmd::ToneParams(p)];
        }
    }
    let tone: Option<Box<dyn ToneProcessor>> = make_tone(new, rate);
    vec![InCmd::Tone(tone, fade)]
}

fn builder_loop(inner: &Inner) {
    loop {
        let next = {
            let mut l = inner.later.lock();
            l.busy = false;
            if l.next.is_none() && !l.again {
                inner.later_bell.notify_all();
            }
            while l.next.is_none() && !l.again && !l.stop {
                inner.later_bell.wait(&mut l);
            }
            if l.stop {
                return;
            }
            l.busy = true;
            l.again = false;
            l.next.clone()
        };
        if let Some(n) = next {
            let no = n.no;
            inner.want_tone(n.tone, n.fade, no);
            let mut l = inner.later.lock();
            if l.next.as_ref().is_some_and(|n| n.no == no) {
                l.next = None;
            }
        }
        if !inner.send_tone() {
            inner.later.lock().again = true;
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

// -- the control thread ------------------------------------------------------------------------------------
const CMD_QUEUE: usize = 512;
/// Samples in the guitar's queue between two devices: (toned, dry) pairs.
const MONITOR_QUEUE: usize = 1 << 16;
/// Extra samples held in the guitar cushion between two clocks (measured clean at 128 on the owner's setup).
const CUSHION_MARGIN: usize = 128;
const RETRY: Duration = Duration::from_millis(1500);

/// How long a stream may go without a callback before it counts as dead (WASAPI watches its own, `DEAD_AFTER`).
const STALL_AFTER: Duration = Duration::from_secs(3);
/// And how long a stream just opened has to make its first one (some drivers are slow to start).
const START_AFTER: Duration = Duration::from_secs(8);

/// A stall watchdog for the streams that don't watch themselves (ASIO, CoreAudio, ALSA): a driver that stops calling
/// without an error left the song frozen (P61). Only the control thread's own steps are counted, at most half a
/// second each, so a computer that slept doesn't look like a driver that did. A paused song is no stall: the stream
/// keeps calling.
struct Watch {
    callbacks: u64,
    called: bool,
    quiet: Duration,
    looked: Instant,
}

impl Watch {
    fn new(callbacks: u64) -> Watch {
        Watch {
            callbacks,
            called: false,
            quiet: Duration::ZERO,
            looked: Instant::now(),
        }
    }

    fn stalled(&mut self, callbacks: u64, now: Instant) -> bool {
        let step = now.saturating_duration_since(self.looked);
        self.looked = now;
        if callbacks != self.callbacks {
            self.callbacks = callbacks;
            self.called = true;
            self.quiet = Duration::ZERO;
            return false;
        }
        self.quiet += step.min(Duration::from_millis(500));
        self.quiet >= if self.called { STALL_AFTER } else { START_AFTER }
    }
}

/// Why `s` is lost, if it is: what it said itself, or that it stopped calling.
fn lost(s: &dyn Stream, watch: &mut Watch, callbacks: u64) -> Option<String> {
    s.failure().or_else(|| {
        // (WASAPI has its own, on its stream's thread)
        (s.info().device.backend != Backend::Wasapi && watch.stalled(callbacks, Instant::now()))
            .then(|| "the device stopped responding".into())
    })
}

struct Running {
    out_watch: Watch,
    in_watch: Watch,
    route: Route,
    /// The duplex stream, or the output stream.
    output: Option<Box<dyn Stream>>,
    input: Option<Box<dyn Stream>>,
    duplex: bool,
    trash: Vec<rtrb::Consumer<Trash>>,
    input_failed_at: Option<Instant>,
    output_failed_at: Option<Instant>,
    silent: bool,
}

fn control_loop(inner: Arc<Inner>, rx: Receiver<Msg>, events: Sender<Event>) {
    #[cfg(windows)]
    crate::backend::wasapi::com_init();
    let mut run = Running {
        route: Route::default(),
        out_watch: Watch::new(0),
        in_watch: Watch::new(0),
        output: None,
        input: None,
        duplex: false,
        trash: Vec::new(),
        input_failed_at: None,
        output_failed_at: None,
        silent: true,
    };
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(Msg::Open(route)) => {
                close_all(&inner, &mut run);
                run.route = route;
                open_route(&inner, &mut run, &events);
                inner.opens_done.fetch_add(1, Ordering::AcqRel);
            }
            Ok(Msg::Shutdown) => {
                close_all(&inner, &mut run);
                drain_trash(&mut run);
                return;
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(_) => return,
        }
        drain_trash(&mut run);
        supervise(&inner, &mut run, &events);
    }
}

fn drain_trash(run: &mut Running) {
    for t in &mut run.trash {
        while let Ok(item) = t.pop() {
            drop(item);
        }
    }
    run.trash.retain(|t| !t.is_abandoned() || !t.is_empty());
}

fn close_all(inner: &Arc<Inner>, run: &mut Running) {
    // remember where the song was before the output goes away
    run.input = None;
    run.output = None;
    inner.shared.input_gone();
    let mut c = inner.ctl.lock();
    c.set_out_tx(&inner.shared, None);
    c.input_closed();
    c.onsets_rx = None;
}

fn output_state(inner: &Arc<Inner>, c: &Ctl) -> OutputState {
    let clock = inner.shared.clock.load();
    OutputState {
        song: c.persist.song.clone(),
        stretched: c.persist.stretched.clone(),
        speed: c.persist.speed,
        position: clock.at(now_ns()),
        playing: clock.playing,
        song_gain: c.persist.song_gain,
        song_level: c.persist.song_level,
        guitar_gain: c.persist.guitar_gain,
        master_gain: c.persist.master_gain,
        monitor: c.heard(),
    }
}

fn input_side(
    inner: &Arc<Inner>,
    persist: &Persist,
    monitor: bool,
    info: &StreamInfo,
    sink: MonitorSink,
    trash: &mut Vec<rtrb::Consumer<Trash>>,
    in_tx: &mut Option<rtrb::Producer<InCmd>>,
    onsets_rx: &mut Option<rtrb::Consumer<Onset>>,
) -> InputSide {
    let (ctx, crx) = rtrb::RingBuffer::new(CMD_QUEUE);
    let (ttx, trx) = rtrb::RingBuffer::new(CMD_QUEUE);
    let (otx, orx) = rtrb::RingBuffer::new(4096);
    trash.push(trx);
    *in_tx = Some(ctx);
    *onsets_rx = Some(orx);
    let mut side = InputSide::new(
        InputConfig {
            rate: info.rate,
            channel: persist.channel,
            monitor,
            feed: persist.feed(),
            input_gain: persist.input_gain,
            board_trim_db: persist.board_trim_db,
            onset_floor: persist.onset_floor,
            onset_bass: persist.onset_bass,
            max_block: info.max_block.max(info.block).max(4096),
        },
        inner.shared.clone(),
        crx,
        ttx,
        otx,
        sink,
        make_tone(&persist.tone, info.rate),
    );
    side.extra_latency = info.latency;
    side
}

fn output_side(
    inner: &Arc<Inner>,
    state: OutputState,
    info: &StreamInfo,
    monitor: MonitorSource,
    base_channel: usize,
    trash: &mut Vec<rtrb::Consumer<Trash>>,
    out_tx: &mut Option<rtrb::Producer<OutCmd>>,
) -> OutputSide {
    let (ctx, crx) = rtrb::RingBuffer::new(CMD_QUEUE);
    let (ttx, trx) = rtrb::RingBuffer::new(CMD_QUEUE);
    trash.push(trx);
    *out_tx = Some(ctx);
    let mut side = OutputSide::new(
        info.rate,
        state,
        inner.shared.clone(),
        crx,
        ttx,
        monitor,
        info.max_block.max(info.block).max(4096),
    );
    side.base_channel = base_channel;
    side.extra_latency = info.latency;
    side
}

/// Songs and stretched buffers must be at the output rate; resample (or drop the stretch) when it changed.
fn fit_to_rate(c: &mut Ctl, rate: u32) {
    if let Some(s) = &c.persist.song
        && s.rate != rate
    {
        c.persist.song = Some(Arc::new(resample_song(s, rate)));
    }
    if c.persist.stretched.as_ref().is_some_and(|s| s.rate != rate) {
        c.persist.stretched = None;
        c.persist.speed = 1.0;
    }
    c.rate = rate;
}

fn open_route(inner: &Arc<Inner>, run: &mut Running, events: &Sender<Event>) {
    let route = run.route.clone();
    let mut st = Status {
        route: route.clone(),
        ..Default::default()
    };
    run.duplex = false;
    run.input_failed_at = None;
    run.output_failed_at = None;
    inner.ctl.lock().input_open = route.input.as_ref().map(|i| i.device.clone());

    // one device both ways (ASIO): one callback, no cushion
    if let (Some(inp), Some(out)) = (&route.input, &route.output)
        && inp.device == *out
        && matches!(out.backend, Backend::Asio | Backend::Null)
    {
        let ireq = InputRequest {
            device: inp.device.clone(),
            buffer: route.buffer,
            exclusive: route.exclusive,
            rate: None,
        };
        let oreq = OutputRequest {
            device: out.clone(),
            buffer: route.buffer,
            exclusive: route.exclusive,
            rate: None,
        };
        let mut guard = inner.ctl.lock();
        let c = &mut *guard;
        let (mut out_tx, mut in_tx, mut onsets_rx) = (None, None, None);
        let mut trash = Vec::new();
        let result = backend::open_duplex(&ireq, &oreq, &mut |iinfo, oinfo| {
            fit_to_rate(c, oinfo.rate);
            let state = output_state(inner, c);
            let input = input_side(
                inner,
                &c.persist,
                state.monitor,
                iinfo,
                MonitorSink::Duplex,
                &mut trash,
                &mut in_tx,
                &mut onsets_rx,
            );
            let output = output_side(
                inner,
                state,
                oinfo,
                MonitorSource::Duplex,
                route.base_channel,
                &mut trash,
                &mut out_tx,
            );
            Duplex { input, output }
        });
        match result {
            Ok(stream) => {
                st.input = Some(stream.info().clone());
                st.output = Some(stream.info().clone());
                st.duplex = true;
                c.set_out_tx(&inner.shared, out_tx);
                c.input_opened(&inner.shared, in_tx, onsets_rx, inner.shared.capture.rate());
                c.status = st;
                run.trash.extend(trash);
                run.out_watch = Watch::new(inner.shared.out_callbacks.load(Ordering::Relaxed));
                run.output = Some(stream);
                run.duplex = true;
                run.silent = false;
                drop(guard);
                let _ = events.send(Event::Changed);
                return;
            }
            Err(e) => {
                st.input_error = Some(format!(
                    "couldn't open {} for input and output: {e}",
                    inp.device.id
                ));
                // fall through: open them separately (or the output alone)
            }
        }
    }

    let prev_err = st.input_error.clone();
    open_output(inner, run, &mut st);
    open_input(inner, run, &mut st);
    if st.input_error.is_none() {
        st.input_error = prev_err.filter(|_| run.input.is_none());
    }
    inner.ctl.lock().status = st;
    let _ = events.send(Event::Changed);
}

fn open_output(inner: &Arc<Inner>, run: &mut Running, st: &mut Status) {
    let route = run.route.clone();
    let mut guard = inner.ctl.lock();
    let c = &mut *guard;
    let mut out_tx = None;
    let mut trash = Vec::new();
    let try_open = |dev: &DeviceId,
                    c: &mut Ctl,
                    out_tx: &mut Option<rtrb::Producer<OutCmd>>,
                    trash: &mut Vec<rtrb::Consumer<Trash>>| {
        let req = OutputRequest {
            device: dev.clone(),
            buffer: route.buffer,
            exclusive: route.exclusive,
            rate: None,
        };
        backend::open_output(&req, &mut |info| {
            fit_to_rate(c, info.rate);
            let state = output_state(inner, c);
            output_side(
                inner,
                state,
                info,
                MonitorSource::None,
                route.base_channel,
                trash,
                out_tx,
            )
        })
    };
    let silent_dev = DeviceId {
        backend: Backend::Null,
        id: "null".into(),
    };
    let mut result = match &route.output {
        Some(dev) => try_open(dev, c, &mut out_tx, &mut trash).map_err(|e| e.to_string()),
        None => Err(String::new()),
    };
    run.silent = false;
    if let Err(e) = &result {
        if route.output.is_some() {
            st.output_error = Some(e.clone());
            run.output_failed_at = Some(Instant::now());
        }
        out_tx = None;
        result = try_open(&silent_dev, c, &mut out_tx, &mut trash).map_err(|e| e.to_string());
        run.silent = true;
    }
    if let Ok(stream) = result {
        st.output = Some(stream.info().clone());
        st.silent_output = run.silent;
        c.set_out_tx(&inner.shared, out_tx);
        run.trash.extend(trash);
        run.out_watch = Watch::new(inner.shared.out_callbacks.load(Ordering::Relaxed));
        run.output = Some(stream);
    }
}

fn open_input(inner: &Arc<Inner>, run: &mut Running, st: &mut Status) {
    let route = run.route.clone();
    let Some(inp) = &route.input else { return };
    let mut guard = inner.ctl.lock();
    let c = &mut *guard;
    let out_rate = c.rate;
    let out_block = st.output.as_ref().map(|o| o.block).unwrap_or(256);
    let (mon_tx, mon_rx) = rtrb::RingBuffer::<f32>::new(MONITOR_QUEUE);
    let (mut in_tx, mut onsets_rx) = (None, None);
    let mut trash = Vec::new();
    let mut in_block = 0usize;
    let req = InputRequest {
        device: inp.device.clone(),
        buffer: route.buffer,
        exclusive: route.exclusive,
        rate: Some(out_rate),
    };
    let mut mon_tx = Some(mon_tx);
    let result = backend::open_input(&req, &mut |info| {
        in_block = info.block;
        let sink = MonitorSink::Queue {
            tx: mon_tx.take().expect("one input side"),
            resampler: LinearResampler::new(info.rate, out_rate),
        };
        input_side(
            inner,
            &c.persist,
            c.heard(),
            info,
            sink,
            &mut trash,
            &mut in_tx,
            &mut onsets_rx,
        )
    });
    match result {
        Ok(stream) => {
            // hand the cushion to the output side, sized from the block the input really delivers
            let in_block = if stream.info().block > 0 {
                stream.info().block
            } else {
                in_block
            };
            let in_block_out =
                (in_block as f64 * out_rate as f64 / stream.info().rate as f64).ceil() as usize;
            let target = in_block_out + out_block + CUSHION_MARGIN;
            let cushion = Cushion::new(mon_rx, target, out_block.max(4096));
            if let Some(tx) = c.out_tx.as_mut() {
                let _ = tx.push(OutCmd::Cushion(Some(Box::new(cushion))));
            }
            st.input = Some(stream.info().clone());
            st.input_error = None;
            c.input_opened(&inner.shared, in_tx, onsets_rx, inner.shared.capture.rate());
            run.trash.extend(trash);
            run.in_watch = Watch::new(inner.shared.in_callbacks.load(Ordering::Relaxed));
            run.input = Some(stream);
        }
        Err(e) => {
            st.input_error = Some(e.to_string());
            run.input_failed_at = Some(Instant::now());
        }
    }
}

/// Watch for failed streams and bring them back.
fn supervise(inner: &Arc<Inner>, run: &mut Running, events: &Sender<Event>) {
    // a stream that reported failure
    let calls = |c: &AtomicU64| c.load(Ordering::Relaxed);
    if let Some(s) = &run.output
        && let Some(msg) = lost(s.as_ref(), &mut run.out_watch, calls(&inner.shared.out_callbacks))
    {
        let name = s.info().device_name.clone();
        run.output = None;
        if run.duplex {
            run.input = None;
        }
        let _ = events.send(Event::OutputLost(format!("{name}: {msg}")));
        if run.duplex {
            let _ = events.send(Event::InputLost(format!("{name}: {msg}")));
        }
        let mut st = inner.ctl.lock().status.clone();
        st.output_error = Some(msg);
        st.input = if run.duplex { None } else { st.input };
        open_output_fallback(inner, run, &mut st);
        inner.ctl.lock().status = st;
        run.output_failed_at = Some(Instant::now());
        if run.duplex {
            run.input_failed_at = Some(Instant::now());
        }
        let _ = events.send(Event::Changed);
    }
    if let Some(s) = &run.input
        && let Some(msg) = lost(s.as_ref(), &mut run.in_watch, calls(&inner.shared.in_callbacks))
    {
        let name = s.info().device_name.clone();
        run.input = None;
        inner.shared.input_gone();
        {
            let mut c = inner.ctl.lock();
            c.input_closed();
            if let Some(tx) = c.out_tx.as_mut() {
                let _ = tx.push(OutCmd::Cushion(None));
            }
            c.status.input = None;
            c.status.input_error = Some(msg.clone());
        }
        run.input_failed_at = Some(Instant::now());
        let _ = events.send(Event::InputLost(format!("{name}: {msg}")));
        let _ = events.send(Event::Changed);
    }
    // retry what's missing
    let now = Instant::now();
    let due = |t: Option<Instant>| t.map(|t| now.duration_since(t) >= RETRY).unwrap_or(false);
    if run.silent && run.route.output.is_some() && due(run.output_failed_at) {
        let mut st = inner.ctl.lock().status.clone();
        let had_input = run.input.is_some();
        if run.duplex || matches!(run.route.output.as_ref().map(|d| d.backend), Some(Backend::Asio)) {
            // a duplex route reopens as a whole
            let was_duplex = run.duplex;
            close_all(inner, run);
            open_route(inner, run, events);
            if !run.silent {
                let _ = events.send(Event::OutputBack(
                    st.output.map(|o| o.device_name).unwrap_or_default(),
                ));
                // (its input was said lost with it: say it's back too, P54.41)
                let input = inner.ctl.lock().status.input.clone();
                if was_duplex && let Some(i) = input {
                    let _ = events.send(Event::InputBack(i.device_name));
                }
            }
            return;
        }
        run.output = None;
        st.output_error = None;
        open_output(inner, run, &mut st);
        if !run.silent {
            // the new output side needs the guitar cushion again
            run.input = None;
            if had_input {
                open_input(inner, run, &mut st);
            }
            let _ = events.send(Event::OutputBack(
                st.output.clone().map(|o| o.device_name).unwrap_or_default(),
            ));
        } else {
            run.output_failed_at = Some(now);
        }
        inner.ctl.lock().status = st;
        let _ = events.send(Event::Changed);
    }
    if run.input.is_none() && run.route.input.is_some() && !run.duplex && due(run.input_failed_at) {
        let mut st = inner.ctl.lock().status.clone();
        open_input(inner, run, &mut st);
        if run.input.is_some() {
            let _ = events.send(Event::InputBack(
                st.input.clone().map(|i| i.device_name).unwrap_or_default(),
            ));
        } else {
            run.input_failed_at = Some(now);
        }
        inner.ctl.lock().status = st;
        let _ = events.send(Event::Changed);
    }
}

fn open_output_fallback(inner: &Arc<Inner>, run: &mut Running, st: &mut Status) {
    let real = run.route.output.take();
    open_output(inner, run, st);
    run.route.output = real;
    run.silent = true;
    st.silent_output = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P61: a stream counts as stalled after `STALL_AFTER` of the control thread's steps without a callback; a sleep
    /// (one huge step) doesn't count as one, and a stream that keeps calling never does.
    #[test]
    fn the_stall_watch_counts_only_its_own_steps() {
        let ms = Duration::from_millis;
        let mut w = Watch::new(0);
        let mut t = w.looked;
        let mut step = |w: &mut Watch, calls, d| {
            t += d;
            w.stalled(calls, t)
        };
        assert!(!step(&mut w, 1, ms(100)));
        for i in 2..100 {
            assert!(!step(&mut w, i, ms(100)), "calling");
        }
        assert!(!step(&mut w, 99, Duration::from_secs(3600)), "a sleep");
        for _ in 0..24 {
            assert!(!step(&mut w, 99, ms(100)));
        }
        assert!(step(&mut w, 99, ms(100)), "3 s without a callback");
        // a new stream gets longer for its first one
        let mut w = Watch::new(99);
        t = w.looked;
        for _ in 0..50 {
            t += ms(100);
            assert!(!w.stalled(99, t));
        }
    }

    /// P61: a slowed-down buffer made at another rate than the output's is refused (it would play at the wrong
    /// pitch), and a song loaded while the rate is changing comes out at the new one, though the rate read without
    /// the lock was the old one.
    #[test]
    fn songs_and_stretches_are_always_at_the_outputs_rate() {
        let e = Engine::new();
        // (its own opening sets the rate too: on a busy machine that landed after the 96000 below)
        assert!(e.settle(Duration::from_secs(30)));
        let rate = e.rate();
        let song = |rate: u32| SongBuffer {
            rate,
            samples: Arc::new(vec![0; rate as usize]),
        };
        e.load_song(song(44100));
        assert_eq!(e.song().unwrap().rate, rate);
        let stretch = |rate| Some(Arc::new(StretchBuffer::new(rate, 0.5, 1000, 300)));
        assert!(!e.set_speed(0.5, stretch(44100)));
        assert_eq!(e.speed(), 1.0);
        assert!(e.set_speed(0.5, stretch(rate)));
        assert_eq!(e.speed(), 0.5);

        let inner = e.inner.clone();
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let holder = std::thread::spawn(move || {
            let mut c = inner.ctl.lock();
            c.rate = 96000;
            held_tx.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(200));
        });
        held_rx.recv().unwrap();
        e.load_song(song(rate));
        holder.join().unwrap();
        assert_eq!(e.song().unwrap().rate, 96000);
    }

    /// P27.4: while the control thread holds the state (as it does opening a device), the UI's reads give the last
    /// values seen at once instead of waiting.
    #[test]
    fn ui_reads_dont_wait_on_a_device_opening() {
        let e = Engine::new();
        let first = e.status();
        let rate = e.rate();
        e.set_monitor(false);
        e.set_guitar_gain(0.31);
        let inner = e.inner.clone();
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let holder = std::thread::spawn(move || {
            let _c = inner.ctl.lock();
            held_tx.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(1000));
        });
        held_rx.recv().unwrap();
        let t0 = Instant::now();
        let st = e.status();
        let r = e.rate();
        let onsets = e.take_onsets();
        // (F7: the levels and switches the pages draw too, as they were just set)
        let mix = (e.monitor(), e.monitor_heard(), e.guitar_gain(), e.input_gain());
        let _ = (e.song_gain(), e.master_gain());
        let waited = t0.elapsed();
        // (3 ms each when the machine is quiet; the bound leaves room for a loaded one but not for waiting the hold
        // out, which is what parking_lot's `try_lock_for` did: 250-590 ms of the 500 held, P37.4)
        assert!(waited < Duration::from_millis(300), "waited {waited:?}");
        assert_eq!((st.route, r), (first.route, rate));
        assert!(onsets.is_empty());
        assert_eq!(mix, (false, false, 0.31, 1.0));
        holder.join().unwrap();
        // and live again once it's let go
        assert_eq!(e.rate(), rate);
    }

    /// P37.4: a first read that had to wait (the start-up opening held the state) is remembered too, so the next
    /// opening doesn't make the UI wait again. (This is why the test above failed when `Engine::new`'s own opening
    /// was slow: its `first` read waited and wasn't kept.)
    #[test]
    fn a_read_that_waited_is_remembered() {
        let e = Engine::new();
        let hold = |ms: u64| {
            let inner = e.inner.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            let h = std::thread::spawn(move || {
                let _c = inner.ctl.lock();
                tx.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(ms));
            });
            rx.recv().unwrap();
            h
        };
        // forget whatever was seen, then read while the state is held: this one waits
        *e.inner.seen.lock() = Seen::default();
        let h = hold(150);
        let _ = e.status();
        let _ = e.rate();
        h.join().unwrap();
        // held again: answered at once from what the waiting read saw
        let h = hold(1000);
        let t0 = Instant::now();
        let _ = e.status();
        let _ = e.rate();
        let waited = t0.elapsed();
        h.join().unwrap();
        assert!(waited < Duration::from_millis(300), "waited {waited:?}");
    }

    // -- tones built on the builder's thread (P63, E3) ---------------------------------------------------------------

    use crate::board::{Block, Board, BoardCmd};

    /// An engine whose input is the test's own queue: what would reach the audio thread.
    fn with_queue(room: usize) -> (Engine, rtrb::Consumer<InCmd>) {
        let e = Engine::new();
        assert!(e.settle(Duration::from_secs(30)));
        let (tx, rx) = rtrb::RingBuffer::new(room);
        e.inner
            .ctl
            .lock()
            .input_opened(&e.inner.shared, Some(tx), None, 48000);
        (e, rx)
    }

    fn rig(level_db: f32) -> Board {
        let mut b = Board::new(vec![Block::new(0)]);
        b.blocks[0].on = false;
        b.level_db = level_db;
        b
    }

    fn spec(board: &Board) -> ToneSpec {
        ToneSpec::Board { board: board.clone() }
    }

    /// The level (dB) of the rig the commands leave the input with, played; `tone` the one it had.
    fn heard(rx: &mut rtrb::Consumer<InCmd>, tone: &mut Option<Box<dyn ToneProcessor>>) -> f32 {
        while let Ok(c) = rx.pop() {
            match c {
                InCmd::Tone(t, _) => *tone = t,
                InCmd::Board(c) => drop(tone.as_mut().and_then(|t| t.board(c))),
                _ => {}
            }
        }
        let mut x = [0.01f32; 4800];
        if let Some(t) = tone {
            t.process(&mut x);
        }
        20.0 * (x[4799] / 0.01).log10()
    }

    #[test]
    fn tones_sent_later_arrive_in_order_and_the_last_one_wins() {
        let (e, mut rx) = with_queue(CMD_QUEUE);
        // one rig, its level turned up in small steps, some of them sent the old way: never a step back
        let mut b = rig(-20.0);
        e.set_tone_later(spec(&b), ToneFade::Rig);
        let mut levels = Vec::new();
        let mut tone = None;
        for k in 1..=300 {
            b.level_db = -20.0 + k as f32 * 0.1;
            if k % 7 == 0 {
                e.set_tone(spec(&b));
            } else {
                e.set_tone_later(spec(&b), ToneFade::Edit);
            }
            assert_eq!(e.tone(), spec(&b), "the tone asked for shows at once");
            if k % 40 == 0 {
                assert!(e.flush_tone());
                levels.push(heard(&mut rx, &mut tone));
                assert!((levels[levels.len() - 1] - b.level_db).abs() < 0.05, "{levels:?}");
            }
        }
        assert!(e.flush_tone());
        assert!((heard(&mut rx, &mut tone) - 10.0).abs() < 0.05);
        // whole rigs, faster than they can be built: those never begun are passed over, the last one is there
        let mut last = 0.0;
        for k in 0..60 {
            last = -20.0 + k as f32 * 0.5;
            e.set_tone_later(spec(&rig(last)), ToneFade::Rig);
        }
        assert!(e.flush_tone());
        assert!((heard(&mut rx, &mut tone) - last).abs() < 0.05);
        // and the old way after the new way is the newest, whatever still waited
        for k in 0..20 {
            e.set_tone_later(spec(&rig(-9.0)), ToneFade::Rig);
            last = -(k as f32) * 0.5;
            e.set_tone(spec(&rig(last)));
            assert!(e.flush_tone());
            assert!((heard(&mut rx, &mut tone) - last).abs() < 0.05, "{k}");
        }
    }

    /// E3: with a capture not yet read, and even with another tone being built or a device opening, the call returns at
    /// once.
    #[test]
    fn the_window_does_not_wait_for_a_capture() {
        let (e, mut rx) = with_queue(CMD_QUEUE);
        let inner = e.inner.clone();
        let (held_tx, held_rx) = std::sync::mpsc::channel();
        let slow = std::thread::spawn(move || {
            let _turn = inner.turn.lock();
            let _ctl = inner.ctl.lock();
            held_tx.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(400));
        });
        held_rx.recv().unwrap();
        let mut took = Duration::MAX;
        for k in 0..10 {
            let s = spec(&rig(k as f32));
            let t = Instant::now();
            e.set_tone_later(s, ToneFade::Rig);
            took = took.min(t.elapsed());
        }
        println!("asked for in {took:?}");
        assert!(took < Duration::from_millis(1), "{took:?}");
        assert!(!slow.is_finished(), "while the engine was busy");
        assert_eq!(e.tone().board().unwrap().level_db, 9.0);
        assert!(rx.pop().is_err(), "nothing sent yet");
        slow.join().unwrap();
        assert!(e.flush_tone());
        assert!((heard(&mut rx, &mut None) - 9.0).abs() < 0.05);
    }

    #[test]
    fn a_full_queue_or_a_new_input_never_loses_the_last_tone() {
        let (e, mut rx) = with_queue(300);
        let mut n = 0;
        while e.inner.ctl.lock().in_tx.as_mut().unwrap().slots() > 100 {
            e.set_onset_floor(0.004);
            n += 1;
        }
        assert!(n > 100);
        e.set_tone(spec(&rig(-3.0)));
        e.set_tone_later(spec(&rig(-5.0)), ToneFade::Rig);
        assert!(!e.flush_tone(), "no room for it");
        assert!((heard(&mut rx, &mut None) - 0.0).abs() < 0.01, "not sent");
        assert!(e.flush_tone());
        assert!((heard(&mut rx, &mut None) + 5.0).abs() < 0.05);
        // another input opens with the tone asked for: nothing more is sent to it
        let (tx, mut rx) = rtrb::RingBuffer::new(CMD_QUEUE);
        e.inner
            .ctl
            .lock()
            .input_opened(&e.inner.shared, Some(tx), None, 96000);
        e.set_tone_later(spec(&rig(-7.0)), ToneFade::Rig);
        assert!(e.flush_tone());
        assert!(matches!(rx.pop(), Ok(InCmd::Tone(Some(_), ToneFade::Rig))));
        assert!(rx.pop().is_err());
    }

    /// An edit to a rig that is still on its way in doesn't turn its fade into an edit's; the next edit is one.
    #[test]
    fn a_rig_comes_in_as_a_rig_though_it_was_edited_on_the_way() {
        let (e, mut rx) = with_queue(CMD_QUEUE);
        let mut b = rig(-6.0);
        {
            let _turn = e.inner.turn.lock();
            e.set_tone_later(spec(&b), ToneFade::Rig);
            b.level_db = -4.0;
            e.set_tone_later(spec(&b), ToneFade::Edit);
        }
        assert!(e.flush_tone());
        assert!(matches!(rx.pop(), Ok(InCmd::Tone(Some(_), ToneFade::Rig))));
        // (the builder may have had the rig in hand already: then the edit comes after it, on its own)
        if let Ok(c) = rx.pop() {
            assert!(matches!(c, InCmd::Board(BoardCmd::Level(l)) if l == -4.0));
        }
        assert!(rx.pop().is_err());
        b.level_db = -2.0;
        e.set_tone_later(spec(&b), ToneFade::Edit);
        assert!(e.flush_tone());
        assert!(matches!(rx.pop(), Ok(InCmd::Board(BoardCmd::Level(l))) if l == -2.0));
        assert!(rx.pop().is_err());
        // the same pieces put on as a rig: crossed over whole
        b.level_db = 0.0;
        e.set_tone_later(spec(&b), ToneFade::Rig);
        assert!(e.flush_tone());
        assert!(matches!(rx.pop(), Ok(InCmd::Tone(Some(_), ToneFade::Rig))));
    }

    /// The input opened again at twice the rate (another interface, a driver's setting): the riff held goes on from the
    /// note it was in, at the same pitch, and it's still the riff as it was played when it goes back.
    #[test]
    fn the_loop_survives_a_change_of_input_rate() {
        let (e, rx) = with_queue(CMD_QUEUE);
        let x = riff::test_phrase(48000);
        let r = Riff::of_take(&x, 48000).unwrap();
        e.hold_riff(Some(r.clone()));
        let play = |rx: rtrb::Consumer<InCmd>, rate: u32, secs: f32| -> Vec<f32> {
            let (ttx, _trx) = rtrb::RingBuffer::new(CMD_QUEUE);
            let (otx, _orx) = rtrb::RingBuffer::new(4096);
            let cfg = InputConfig {
                rate,
                channel: 0,
                monitor: true,
                feed: false,
                input_gain: 1.0,
                board_trim_db: 0.0,
                onset_floor: 0.004,
                onset_bass: false,
                max_block: 256,
            };
            let mut s = InputSide::new(
                cfg,
                e.inner.shared.clone(),
                rx,
                ttx,
                otx,
                MonitorSink::Duplex,
                None,
            );
            let quiet = [0.0f32; 256];
            (0..(secs * rate as f32) as usize / 256)
                .flat_map(|_| s.process_block(&quiet, 1, 0).to_vec())
                .collect()
        };
        let y = play(rx, 48000, 1.1);
        assert_eq!(y[9600..9700], r.samples[9600..9700]);
        let was = e.riff_at().unwrap();
        assert!((was.at as f32 / 48000.0 - 1.1).abs() < 0.02, "{was:?}");
        for rate in [96000u32, 44100, 48000] {
            let (tx, rx) = rtrb::RingBuffer::new(CMD_QUEUE);
            e.inner
                .ctl
                .lock()
                .input_opened(&e.inner.shared, Some(tx), None, rate);
            let was = e.riff_at().unwrap();
            let want = r.at_rate(rate).unwrap();
            let y = play(rx, rate, 0.2);
            let share = was.at as f64 / was.len as f64 * want.samples.len() as f64;
            let from = want.note_at(share as usize);
            assert!(from > 0, "not from the top");
            let (a, b) = (rate as usize / 50, rate as usize / 6);
            assert!(
                (a..b).all(|i| (y[i] - want.samples[from + i]).abs() < 1e-6),
                "{rate} Hz"
            );
            let now = e.riff_at().unwrap();
            assert_eq!(now.len, want.samples.len());
        }
        // let go with nothing open: gone
        e.inner.ctl.lock().input_closed();
        e.hold_riff(None);
        assert_eq!(e.riff_at(), None);
    }
}
