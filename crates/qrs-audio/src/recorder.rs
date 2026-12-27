//! Recording what you hear (P23.9): the output's final mix (the song, the synth, your guitar through the
//! rig) streamed to a 16-bit stereo WAV for as long as you like. New for quickRS.
//!
//! The output audio thread copies each block into the engine's record tap (`rt::record`, 20 s, made by
//! `Engine::set_record`); a thread here drains it ten times a second into a buffered file, so nothing on the audio
//! thread allocates, locks or touches the disk, and a 30-minute (or 6-hour) take costs 20 s of memory. The WAV's
//! sizes are written every few seconds, so a crash leaves a file that plays up to then. Paused, the thread reads
//! on and throws the frames away. An output reopened at another rate gives a new tap: the thread follows it and
//! converts to the file's rate (linear, good enough for a device switched mid-take).
//!
//! With `Recorder::start_with_dry` (P63) the guitar as it came in is kept too, in a second WAV beside it (24-bit mono
//! at the input's rate, `dry_beside`): the same capture ring everything else hears the guitar from, read by sample
//! index, so nothing is added to any audio thread. One thread drains both, so a pause or a stop falls at the same moment
//! in both. The two run on their devices' own clocks: across two devices they drift by milliseconds over minutes. It's
//! for sending the take through another rig, not for mixing under the wet one.

use std::fs::File;
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Sender, bounded};

use crate::Engine;
use crate::rt::LinearResampler;
use crate::rt::record::RecordTap;

/// A RIFF file can't hold more than 4 GB: the recording stops a little before (6 h 12 min at 48 kHz).
const MAX_DATA_BYTES: u64 = 4_000_000_000;
/// How often the thread drains the tap, and how often the WAV's sizes are brought up to date.
const TICK: Duration = Duration::from_millis(100);
const HEADER_EVERY: Duration = Duration::from_secs(5);

/// What a finished recording left.
#[derive(Clone, Debug)]
pub struct Saved {
    pub path: PathBuf,
    /// Seconds in the file.
    pub seconds: f64,
    /// Seconds the thread fell behind and filled with silence (0 unless the machine stalled for 20 s).
    pub lost_seconds: f64,
    /// It stopped by itself at the WAV size limit.
    pub full: bool,
    /// The dry guitar's file, when one was asked for.
    pub dry: Option<Dry>,
}

/// The dry guitar kept beside a recording (P63).
#[derive(Clone, Debug)]
pub struct Dry {
    pub path: PathBuf,
    pub seconds: f64,
    /// Seconds the disk was so slow that the ring had moved on: silence in the file (0 unless it stalled for longer
    /// than the ring holds, 40 s at 48 kHz).
    pub lost_seconds: f64,
    /// The capture ring's index of its first sample.
    pub start: u64,
    /// It ended before the recording did (the disk, or the size limit), and why. What it has is whole.
    pub cut_short: Option<String>,
}

/// How far a file is.
#[derive(Default)]
struct Count {
    /// Frames in the file.
    frames: AtomicU64,
    lost: AtomicU64,
    rate: AtomicU32,
    full: AtomicBool,
}

impl Count {
    fn at(rate: u32) -> Count {
        Count {
            rate: AtomicU32::new(rate),
            ..Default::default()
        }
    }

    fn secs(&self, frames: &AtomicU64) -> f64 {
        frames.load(Ordering::Relaxed) as f64 / self.rate.load(Ordering::Relaxed).max(1) as f64
    }
}

struct State {
    paused: AtomicBool,
    wet: Count,
    dry: Count,
}

/// What the recorder's thread leaves: the recording's end, and the dry file's when there was one.
type Ends = (io::Result<()>, Option<io::Result<()>>);

pub struct Recorder {
    path: PathBuf,
    state: Arc<State>,
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<Ends>>,
    engine: Arc<Engine>,
    /// The dry file and the ring index it starts at.
    dry: Option<(PathBuf, u64)>,
}

impl Recorder {
    /// Start recording what the engine plays into a new WAV at `path` (its folder made if needed).
    pub fn start(engine: Arc<Engine>, path: PathBuf) -> io::Result<Recorder> {
        Recorder::begin(engine, path, None)
    }

    /// `start`, and the dry guitar into `dry_beside(path)`.
    pub fn start_with_dry(engine: Arc<Engine>, path: PathBuf) -> io::Result<Recorder> {
        let dry = dry_beside(&path);
        Recorder::begin(engine, path, Some(dry))
    }

    fn begin(engine: Arc<Engine>, path: PathBuf, dry: Option<PathBuf>) -> io::Result<Recorder> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let file = File::create(&path)?;
        let dry_file = dry.as_ref().map(File::create).transpose()?;
        let tap = engine
            .set_record(true)
            .ok_or_else(|| io::Error::other("the engine has no record tap"))?;
        // (the guitar from this moment on, as the tap)
        let ring = engine.capture();
        let (start, dry_rate) = (ring.written(), ring.rate());
        let state = Arc::new(State {
            paused: AtomicBool::new(false),
            wet: Count::at(tap.rate),
            dry: Count::at(dry_rate),
        });
        let (tx, rx) = bounded::<()>(1);
        let (st, eng) = (state.clone(), engine.clone());
        let began = Track::new(file, Format::wet(tap.rate), Wet::new(engine.clone(), tap)).and_then(|wet| {
            let dry = dry_file
                .map(|f| Track::new(f, Format::dry(dry_rate), Guitar::new(eng, start, dry_rate)))
                .transpose()?;
            std::thread::Builder::new()
                .name("recorder".into())
                .spawn(move || drain(wet, dry, &st, &rx))
        });
        let thread = began.inspect_err(|_| {
            engine.set_record(false);
        })?;
        Ok(Recorder {
            path,
            state,
            stop: Some(tx),
            thread: Some(thread),
            engine,
            dry: dry.map(|p| (p, start)),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn set_paused(&self, paused: bool) {
        self.state.paused.store(paused, Ordering::Relaxed);
    }

    pub fn paused(&self) -> bool {
        self.state.paused.load(Ordering::Relaxed)
    }

    /// Seconds recorded so far (paused stretches left out).
    pub fn seconds(&self) -> f64 {
        self.state.wet.secs(&self.state.wet.frames)
    }

    /// It stopped by itself (the WAV size limit, or the disk failed): `stop` says which.
    pub fn ended(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| t.is_finished())
    }

    /// Stop: what's been played up to now written, the files closed.
    pub fn stop(mut self) -> io::Result<Saved> {
        let (wet, dry) = self.finish();
        wet?;
        let (w, d) = (&self.state.wet, &self.state.dry);
        Ok(Saved {
            path: self.path.clone(),
            seconds: w.secs(&w.frames),
            lost_seconds: w.secs(&w.lost),
            full: w.full.load(Ordering::Relaxed),
            dry: self.dry.take().map(|(path, start)| Dry {
                path,
                seconds: d.secs(&d.frames),
                lost_seconds: d.secs(&d.lost),
                start,
                cut_short: match dry {
                    Some(Err(e)) => Some(e.to_string()),
                    _ => d
                        .full
                        .load(Ordering::Relaxed)
                        .then(|| "a WAV can't be longer".into()),
                },
            }),
        })
    }

    fn finish(&mut self) -> Ends {
        if let Some(tx) = self.stop.take() {
            let _ = tx.try_send(());
        }
        let r = match self.thread.take() {
            Some(t) => t
                .join()
                .unwrap_or_else(|_| (Err(io::Error::other("the recorder's thread panicked")), None)),
            None => (Ok(()), None),
        };
        self.engine.set_record(false);
        r
    }
}

impl Drop for Recorder {
    /// (dropped without `stop`: the file is still finished properly)
    fn drop(&mut self) {
        if self.thread.is_some() {
            let _ = self.finish();
        }
    }
}

/// The PCM in a recorder's file.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Format {
    rate: u32,
    channels: u16,
    bits: u16,
}

impl Format {
    /// What's heard: 16-bit stereo.
    fn wet(rate: u32) -> Format {
        Format {
            rate,
            channels: 2,
            bits: 16,
        }
    }

    /// The dry guitar: 24-bit mono (it goes through a high-gain rig again: 16 bits' noise would be heard).
    fn dry(rate: u32) -> Format {
        Format {
            rate,
            channels: 1,
            bits: 24,
        }
    }

    /// Bytes a frame.
    fn frame(self) -> u64 {
        u64::from(self.channels * self.bits / 8)
    }
}

/// The 44-byte header of a PCM WAV with `data_bytes` of samples.
fn write_header(w: &mut impl Write, f: Format, data_bytes: u64) -> io::Result<()> {
    let data = data_bytes.min(u32::MAX as u64 - 36) as u32;
    let frame = f.frame() as u32;
    let mut h = Vec::with_capacity(44);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&(36 + data).to_le_bytes());
    h.extend_from_slice(b"WAVEfmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes()); // PCM
    h.extend_from_slice(&f.channels.to_le_bytes());
    h.extend_from_slice(&f.rate.to_le_bytes());
    h.extend_from_slice(&(f.rate * frame).to_le_bytes());
    h.extend_from_slice(&(frame as u16).to_le_bytes());
    h.extend_from_slice(&f.bits.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&data.to_le_bytes());
    w.write_all(&h)
}

/// One of this recorder's files, looked at (its header and its length: nothing of its sound is read).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wav {
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
}

impl Wav {
    pub fn seconds(self) -> f64 {
        self.frames as f64 / self.rate.max(1) as f64
    }
}

/// The header of a file this recorder made (44 bytes; the mix or the dry guitar), the bytes of sound it says there are,
/// and those that are there.
fn read_header(f: &mut File) -> io::Result<(Format, u64, u64)> {
    use std::io::Read;
    let len = f.metadata()?.len();
    let mut h = [0u8; 44];
    if len < 44 || f.read_exact(&mut h).is_err() {
        return Err(io::Error::other("too short to be a recording"));
    }
    if &h[0..4] != b"RIFF" || &h[8..16] != b"WAVEfmt " || &h[36..40] != b"data" {
        return Err(io::Error::other("not a quickRS recording"));
    }
    let long = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
    let rate = long(24);
    if rate == 0 {
        return Err(io::Error::other("no sample rate in the header"));
    }
    let shape = (
        u16::from_le_bytes([h[22], h[23]]),
        u16::from_le_bytes([h[34], h[35]]),
    );
    let fmt = [Format::wet(rate), Format::dry(rate)]
        .into_iter()
        .find(|f| (f.channels, f.bits) == shape)
        .ok_or_else(|| io::Error::other("not a quickRS recording"))?;
    Ok((fmt, long(40).into(), len - 44))
}

/// Make a recording left behind (the app crashed or was killed while it ran) whole: the header's sizes set from
/// what's in the file (the last patch may be up to 5 s old, or never made), a half frame at the end cut off.
/// Returns the seconds it holds. Only for this recorder's own files.
pub fn repair_wav(path: &Path) -> io::Result<f64> {
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
    let (fmt, _, there) = read_header(&mut f)?;
    let data = (there / fmt.frame() * fmt.frame()).min(MAX_DATA_BYTES);
    f.seek(SeekFrom::Start(0))?;
    write_header(&mut f, fmt, data)?;
    f.set_len(44 + data)?;
    f.sync_all()?;
    Ok((data / fmt.frame()) as f64 / fmt.rate as f64)
}

/// What a recorder's own finished file is (P63.9: the list of takes).
pub fn look(path: &Path) -> io::Result<Wav> {
    open_wav(path).map(|(_, fmt, frames)| Wav {
        rate: fmt.rate,
        channels: fmt.channels,
        frames,
    })
}

fn open_wav(path: &Path) -> io::Result<(File, Format, u64)> {
    let mut f = File::open(path)?;
    let (fmt, said, there) = read_header(&mut f)?;
    Ok((f, fmt, said.min(there) / fmt.frame()))
}

/// `secs` of a recorder's own file from `from` (s) on, interleaved, as far as it goes; the rest of it isn't read (a take
/// may be hours long).
pub fn read_part(path: &Path, from: f64, secs: f64) -> io::Result<(Wav, Vec<f32>)> {
    use std::io::Read;
    let (mut f, fmt, frames) = open_wav(path)?;
    let at = |s: f64| ((s.max(0.0) * fmt.rate as f64).round() as u64).min(frames);
    let (a, b) = (at(from), at(from.max(0.0) + secs.max(0.0)));
    f.seek(SeekFrom::Start(44 + a * fmt.frame()))?;
    let mut bytes = Vec::new();
    f.take((b - a) * fmt.frame()).read_to_end(&mut bytes)?;
    let samples: Vec<f32> = if fmt.bits == 24 {
        let v = |c: &[u8]| (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8) as f32 / 8_388_608.0;
        bytes.chunks_exact(3).map(v).collect()
    } else {
        let v = |c: &[u8]| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0;
        bytes.chunks_exact(2).map(v).collect()
    };
    let wav = Wav {
        rate: fmt.rate,
        channels: fmt.channels,
        frames: samples.len() as u64 / u64::from(fmt.channels),
    };
    Ok((wav, samples))
}

/// Where a recording's dry guitar goes: `Name.wav` and `Name (dry).wav`.
pub fn dry_beside(wet: &Path) -> PathBuf {
    let stem = wet.file_stem().unwrap_or_default().to_string_lossy();
    wet.with_file_name(format!("{stem}{DRY}.wav"))
}

const DRY: &str = " (dry)";

/// Whether `path` is a recording's dry guitar (it goes where its recording goes).
pub fn is_dry(path: &Path) -> bool {
    path.file_stem()
        .is_some_and(|s| s.to_string_lossy().ends_with(DRY))
}

/// Move a closed recording and the dry guitar beside it (if there is one) as one, on one drive: both arrive, or both
/// stay where they were and the error says why.
pub fn move_both(from: &Path, to: &Path) -> io::Result<()> {
    let (dry, dry_to) = (dry_beside(from), dry_beside(to));
    let has_dry = dry.is_file();
    if has_dry {
        std::fs::rename(&dry, &dry_to)?;
    }
    std::fs::rename(from, to).inspect_err(|_| {
        if has_dry {
            let _ = std::fs::rename(&dry_to, &dry);
        }
    })
}

/// `repair_wav` for a recording and the dry guitar beside it: the seconds in each. A dry file that can't be made whole
/// (nothing had reached it) is deleted, the recording kept.
pub fn repair_both(path: &Path) -> io::Result<(f64, Option<f64>)> {
    let secs = repair_wav(path)?;
    let dry = dry_beside(path);
    let dry_secs = dry.is_file().then(|| repair_wav(&dry).unwrap_or(0.0));
    if dry_secs == Some(0.0) {
        let _ = std::fs::remove_file(&dry);
        return Ok((secs, None));
    }
    Ok((secs, dry_secs))
}

/// Bring the header's sizes up to date (then carry on appending).
fn patch_header(w: &mut BufWriter<File>, fmt: Format, data_bytes: u64) -> io::Result<()> {
    w.flush()?;
    let f = w.get_mut();
    f.seek(SeekFrom::Start(0))?;
    write_header(f, fmt, data_bytes)?;
    f.seek(SeekFrom::End(0))?;
    Ok(())
}

/// A sample as 24-bit PCM: to the bit what a 24-bit interface gave.
fn i24(v: f32) -> [u8; 3] {
    let i = (v as f64 * 8_388_608.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32;
    let b = i.to_le_bytes();
    [b[0], b[1], b[2]]
}

/// A whole dry recording at once (a riff's file).
pub(crate) fn write_dry(path: &Path, rate: u32, x: &[f32]) -> io::Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    write_header(&mut w, Format::dry(rate), 3 * x.len() as u64)?;
    for v in x {
        w.write_all(&i24(*v))?;
    }
    w.into_inner().map_err(|e| e.into_error())?.sync_all()
}

/// Linear conversion from a tap at another rate to the file's (only after an output reopened at a new rate).
struct Convert {
    step: f64,
    pos: f64,
    last: [f32; 2],
}

impl Convert {
    fn run(&mut self, input: &[i16], out: &mut Vec<i16>) {
        let n = input.len() / 2;
        let at = |i: isize, c: usize, last: &[f32; 2]| -> f32 {
            if i < 0 {
                last[c]
            } else {
                input[2 * i as usize + c] as f32
            }
        };
        // positions in this block's frames (-1 = the last frame of the block before, `last`)
        while self.pos < n as f64 - 1.0 {
            let i = self.pos.floor() as isize;
            let t = (self.pos - i as f64) as f32;
            for c in 0..2 {
                let (a, b) = (at(i, c, &self.last), at(i + 1, c, &self.last));
                out.push((a + (b - a) * t).round() as i16);
            }
            self.pos += self.step;
        }
        if n > 0 {
            self.last = [input[2 * (n - 1)] as f32, input[2 * (n - 1) + 1] as f32];
            self.pos -= n as f64;
        }
    }
}

/// What a file is recorded from.
trait Source: Send {
    /// What came since the last call, as the file's bytes, onto `out`. Returns the frames before it that were gone
    /// already (the thread fell behind further than the source remembers).
    fn pull(&mut self, out: &mut Vec<u8>) -> u64;
}

/// What the output plays: its record tap.
struct Wet {
    engine: Arc<Engine>,
    tap: Arc<RecordTap>,
    cur: u64,
    rate: u32,
    buf: Vec<i16>,
    conv: Option<Convert>,
    conv_out: Vec<i16>,
}

impl Wet {
    fn new(engine: Arc<Engine>, tap: Arc<RecordTap>) -> Wet {
        Wet {
            engine,
            cur: tap.written(),
            rate: tap.rate,
            tap,
            buf: Vec::new(),
            conv: None,
            conv_out: Vec::new(),
        }
    }
}

impl Source for Wet {
    fn pull(&mut self, out: &mut Vec<u8>) -> u64 {
        // the output reopened: follow its new tap from its start
        if let Some(t) = self.engine.record_tap()
            && !Arc::ptr_eq(&t, &self.tap)
        {
            self.tap = t;
            self.cur = 0;
            self.conv = (self.tap.rate != self.rate).then(|| Convert {
                step: self.tap.rate as f64 / self.rate as f64,
                pos: 0.0,
                last: [0.0; 2],
            });
        }
        let gone = self.tap.oldest().saturating_sub(self.cur);
        self.cur += gone;
        let now = self.tap.written();
        self.buf.clear();
        if now > self.cur && self.tap.read_into(self.cur, now, &mut self.buf) {
            self.cur = now;
            let samples: &[i16] = match self.conv.as_mut() {
                Some(c) => {
                    self.conv_out.clear();
                    c.run(&self.buf, &mut self.conv_out);
                    &self.conv_out
                }
                None => &self.buf,
            };
            out.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        }
        gone
    }
}

/// The guitar as it came in: the capture ring, by sample index.
struct Guitar<R> {
    ring: R,
    cur: u64,
    /// The file's rate, and the rate of what's being read.
    rate: u32,
    now_rate: u32,
    conv: Option<LinearResampler>,
    buf: Vec<f32>,
    conv_out: Vec<f32>,
}

impl<R> Guitar<R> {
    fn new(ring: R, start: u64, rate: u32) -> Guitar<R> {
        Guitar {
            ring,
            cur: start,
            rate,
            now_rate: rate,
            conv: None,
            buf: Vec::new(),
            conv_out: Vec::new(),
        }
    }
}

/// Whoever has the capture ring.
trait HasRing: Send {
    fn ring(&self) -> &crate::rt::CaptureRing;
}

impl HasRing for Arc<Engine> {
    fn ring(&self) -> &crate::rt::CaptureRing {
        self.capture()
    }
}

impl<R: HasRing> Source for Guitar<R> {
    fn pull(&mut self, out: &mut Vec<u8>) -> u64 {
        let ring = self.ring.ring();
        let now = ring.written();
        let mut gone = now.saturating_sub(ring.window()).saturating_sub(self.cur);
        self.cur += gone;
        while self.cur < now {
            let (since, rate) = ring.era();
            if rate != self.now_rate && self.cur >= since {
                // (the input reopened at another rate: brought to the file's)
                self.now_rate = rate;
                self.conv = (rate != self.rate).then(|| LinearResampler::new(rate, self.rate));
            }
            let end = if rate != self.now_rate { since } else { now };
            let n = (end - self.cur).min(1 << 16) as usize;
            self.buf.resize(n, 0.0);
            if !ring.read(self.cur, &mut self.buf) {
                // (overtaken while it was copied: silence, and said)
                self.buf.fill(0.0);
                gone += n as u64;
                self.cur += n as u64;
                out.extend(std::iter::repeat_n(0u8, 3 * n));
                continue;
            }
            self.cur += n as u64;
            let samples: &[f32] = match self.conv.as_mut() {
                Some(c) => {
                    let most = n as u64 * self.rate as u64 / self.now_rate.max(1) as u64;
                    self.conv_out.resize(most as usize + 16, 0.0);
                    let k = c.process(&self.buf, &mut self.conv_out);
                    &self.conv_out[..k]
                }
                None => &self.buf,
            };
            out.extend(samples.iter().flat_map(|v| i24(*v)));
        }
        gone
    }
}

/// A file being recorded, and where from.
struct Track<S> {
    source: S,
    w: BufWriter<File>,
    fmt: Format,
    bytes: u64,
    buf: Vec<u8>,
}

impl<S: Source> Track<S> {
    fn new(file: File, fmt: Format, source: S) -> io::Result<Track<S>> {
        let mut w = BufWriter::with_capacity(1 << 20, file);
        write_header(&mut w, fmt, 0)?;
        Ok(Track {
            source,
            w,
            fmt,
            bytes: 0,
            buf: Vec::new(),
        })
    }

    /// Take what came. Returns the frames gone before it (counted, filled with silence by `write`).
    fn pull(&mut self, n: &Count) -> u64 {
        self.buf.clear();
        let gone = self.source.pull(&mut self.buf);
        n.lost.fetch_add(gone, Ordering::Relaxed);
        gone
    }

    /// `silence` frames, then what was pulled. False once the file is full.
    fn write(&mut self, silence: u64, n: &Count) -> io::Result<bool> {
        let frame = self.fmt.frame();
        let room = MAX_DATA_BYTES.saturating_sub(self.bytes) / frame * frame;
        let quiet = (silence * frame).min(room);
        io::copy(&mut io::Read::take(io::repeat(0), quiet), &mut self.w)?;
        let sound = (self.buf.len() as u64).min(room - quiet);
        self.w.write_all(&self.buf[..sound as usize])?;
        self.bytes += quiet + sound;
        n.frames.store(self.bytes / frame, Ordering::Relaxed);
        let full = sound < self.buf.len() as u64;
        if full {
            n.full.store(true, Ordering::Relaxed);
        }
        Ok(!full)
    }

    fn patch(&mut self) -> io::Result<()> {
        patch_header(&mut self.w, self.fmt, self.bytes)
    }

    /// The header written last, whatever happened.
    fn close(mut self, r: io::Result<()>) -> io::Result<()> {
        let closed = self.patch().and_then(|_| self.w.flush());
        r.and(closed)
    }
}

/// An input gone for this long (s) leaves a hole of its length in the dry file, so the two still run side by side.
const HOLE: f64 = 0.3;

/// The dry guitar's file while a recording runs.
struct DryTrack<S> {
    track: Option<Track<S>>,
    /// Seconds of the recording since the guitar last came in.
    idle: f64,
    end: Option<io::Result<()>>,
}

impl<S: Source> DryTrack<S> {
    /// What came in, `wet_secs` of the recording having gone by. A dry file that fails or is full is closed, and the
    /// recording goes on without it.
    fn step(&mut self, keep: bool, wet_secs: f64, n: &Count) {
        let Some(t) = self.track.as_mut() else { return };
        let mut silence = t.pull(n);
        let r = if !keep {
            Ok(true)
        } else if t.buf.is_empty() {
            self.idle += wet_secs;
            Ok(true)
        } else {
            let idle = std::mem::take(&mut self.idle);
            if idle > HOLE {
                silence += (idle * t.fmt.rate as f64) as u64;
            }
            t.write(silence, n)
        };
        if !matches!(r, Ok(true)) {
            self.close(r.map(|_| ()));
        }
    }

    fn close(&mut self, r: io::Result<()>) {
        if let Some(t) = self.track.take() {
            self.end = Some(t.close(r));
        }
    }
}

fn drain<S: Source, D: Source>(
    mut wet: Track<S>,
    dry: Option<Track<D>>,
    st: &State,
    stop: &crossbeam_channel::Receiver<()>,
) -> Ends {
    let mut dry = DryTrack {
        track: dry,
        idle: 0.0,
        end: None,
    };
    let mut header_at = Instant::now();
    let result = (|| -> io::Result<()> {
        loop {
            let stopping = !matches!(
                stop.recv_timeout(TICK),
                Err(crossbeam_channel::RecvTimeoutError::Timeout)
            );
            // (paused: both are read on, and thrown away)
            let keep = !st.paused.load(Ordering::Relaxed);
            let before = wet.bytes;
            // fell behind (a stall longer than the tap): silence where the frames were, so the time still adds up
            let gone = wet.pull(&st.wet);
            let going = !keep || wet.write(gone, &st.wet)?;
            let secs = ((wet.bytes - before) / wet.fmt.frame()) as f64 / wet.fmt.rate.max(1) as f64;
            dry.step(keep, secs, &st.dry);
            if !going {
                return Ok(());
            }
            if header_at.elapsed() >= HEADER_EVERY {
                header_at = Instant::now();
                wet.patch()?;
                if let Some(Err(e)) = dry.track.as_mut().map(Track::patch) {
                    dry.close(Err(e));
                }
            }
            if stopping {
                return Ok(());
            }
        }
    })();
    dry.close(Ok(()));
    (wet.close(result), dry.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_reads_back() {
        let mut h = Vec::new();
        write_header(&mut h, Format::wet(48000), 4 * 48000).unwrap();
        assert_eq!(h.len(), 44);
        let mut whole = h.clone();
        whole.extend(std::iter::repeat_n(0u8, 4 * 48000));
        let (rate, ch, s) = crate::decode::read_wav_i16(&whole).unwrap();
        assert_eq!((rate, ch, s.len()), (48000, 2, 2 * 48000));
    }

    #[test]
    fn a_left_behind_file_is_made_whole() {
        let dir = std::env::temp_dir().join(format!("qrs-repair-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("crashed.wav");
        // the header as written at the start (sizes 0), then 1.5 s and a half frame
        let mut bytes = Vec::new();
        write_header(&mut bytes, Format::wet(48000), 0).unwrap();
        bytes.extend(std::iter::repeat_n(7u8, 4 * 72000 + 2));
        std::fs::write(&path, &bytes).unwrap();
        let secs = repair_wav(&path).unwrap();
        assert!((secs - 1.5).abs() < 1e-9, "{secs}");
        let (rate, ch, s) = crate::decode::read_wav_i16(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!((rate, ch, s.len()), (48000, 2, 2 * 72000));
        // what isn't one of ours is left alone
        std::fs::write(
            dir.join("x.wav"),
            b"not a wav at all, not at all, no, not one bit",
        )
        .unwrap();
        assert!(repair_wav(&dir.join("x.wav")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn conversion_keeps_the_length_and_the_shape() {
        // 44.1 kHz in, 48 kHz out, in odd blocks
        let mut c = Convert {
            step: 44100.0 / 48000.0,
            pos: 0.0,
            last: [0.0; 2],
        };
        let sig = |i: usize| ((i as f64 * 0.01).sin() * 10000.0) as i16;
        let input: Vec<i16> = (0..44100).flat_map(|i| [sig(i), sig(i)]).collect();
        let mut out = Vec::new();
        for block in input.chunks(2 * 333) {
            c.run(block, &mut out);
        }
        let frames = out.len() / 2;
        assert!((frames as i64 - 48000).abs() < 4, "{frames}");
        // the frame at 48 kHz index k is the input at k * 44100 / 48000
        for k in [1000usize, 20000, 40000] {
            let t = k as f64 * 44100.0 / 48000.0;
            let want = (t * 0.01).sin() * 10000.0;
            assert!(
                (out[2 * k] as f64 - want).abs() < 30.0,
                "{k}: {} vs {want}",
                out[2 * k]
            );
        }
    }

    struct TestRing(Arc<crate::rt::CaptureRing>);

    impl HasRing for TestRing {
        fn ring(&self) -> &crate::rt::CaptureRing {
            &self.0
        }
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("qrs-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// P63: a disk so slow that the ring has gone past is silence of the same length, and said; a new input's rate is
    /// brought to the file's; an input that went away leaves a hole as long as it was gone.
    #[test]
    fn a_dry_take_says_what_it_lost_and_never_writes_rubbish() {
        let dir = folder("dry-lost");
        let path = dir.join("take.wav");
        // 4096 samples, 3072 of them readable
        let ring = Arc::new(crate::rt::CaptureRing::new(12));
        let sig = |i: u64| ((i % 1000) as f32 + 1.0) / 2000.0;
        let write = |n: u64| {
            let w = ring.written();
            ring.write(&(w..w + n).map(sig).collect::<Vec<_>>());
        };
        write(500);
        let n = Count::at(48000);
        let guitar = Guitar::new(TestRing(ring.clone()), 500, 48000);
        let mut t = DryTrack {
            track: Some(Track::new(File::create(&path).unwrap(), Format::dry(48000), guitar).unwrap()),
            idle: 0.0,
            end: None,
        };
        write(1000);
        t.step(true, 0.02, &n);
        // (a stall: 10,000 samples while nobody read)
        for _ in 0..10 {
            write(1000);
        }
        t.step(true, 0.2, &n);
        let lost = n.lost.load(Ordering::Relaxed);
        assert_eq!(lost, 10_000 - ring.window());
        // the input gone for half a second of the recording, then back at twice the rate
        for _ in 0..5 {
            t.step(true, 0.1, &n);
        }
        ring.set_rate(96000);
        write(2000);
        t.step(true, 0.1, &n);
        // paused: read and thrown away
        write(1000);
        t.step(false, 0.0, &n);
        t.close(Ok(()));
        assert!(t.end.unwrap().is_ok());
        let (x, rate) = crate::riff::read_mono(&path).unwrap();
        assert_eq!(rate, 48000);
        let frames = n.frames.load(Ordering::Relaxed) as usize;
        assert_eq!(x.len(), frames);
        let near = |k: usize, i: u64| (x[k] - sig(i)).abs() < 1e-6;
        assert!((0..1000).all(|k| near(k, 500 + k as u64)), "to the sample");
        assert!(
            (1000..1000 + lost as usize).all(|k| x[k] == 0.0),
            "silence where it's gone"
        );
        assert!((1000 + lost as usize..11_000).all(|k| near(k, 500 + k as u64)));
        assert!(
            (11_000..35_000).all(|k| x[k] == 0.0),
            "the input was gone for 0.5 s"
        );
        assert!((frames as i64 - 36_000).abs() <= 2, "2000 at 96 kHz: {frames}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dry_and_wet_takes_are_moved_and_recovered_together() {
        let dir = folder("dry-pair");
        let (from, to) = (dir.join("Crunch.wav"), dir.join("done").join("Crunch 2.wav"));
        std::fs::create_dir_all(dir.join("done")).unwrap();
        // as a crash leaves them: sizes 0, half a frame at the end
        let left = |p: &Path, f: Format, bytes: usize| {
            let mut b = Vec::new();
            write_header(&mut b, f, 0).unwrap();
            b.extend(std::iter::repeat_n(7u8, bytes));
            std::fs::write(p, &b).unwrap();
        };
        left(&from, Format::wet(48000), 4 * 72000 + 2);
        left(&dry_beside(&from), Format::dry(96000), 3 * 144_000 + 1);
        assert!(is_dry(&dry_beside(&from)) && !is_dry(&from));
        assert_eq!(repair_both(&from).unwrap(), (1.5, Some(1.5)));
        let (x, rate) = crate::riff::read_mono(&dry_beside(&from)).unwrap();
        assert_eq!((x.len(), rate), (144_000, 96000));
        // where they can't go, neither goes
        assert!(move_both(&from, &dir.join("nowhere").join("x.wav")).is_err());
        std::fs::create_dir_all(dir.join("blocked.wav").join("x")).unwrap();
        assert!(move_both(&from, &dir.join("blocked.wav")).is_err());
        assert!(from.is_file() && dry_beside(&from).is_file(), "both still here");
        assert!(!dry_beside(&dir.join("blocked.wav")).exists());
        move_both(&from, &to).unwrap();
        assert!(to.is_file() && dry_beside(&to).is_file());
        assert!(!from.exists() && !dry_beside(&from).exists());
        // one without a dry file, and one whose dry file never got a sample
        left(&from, Format::wet(48000), 4 * 48000);
        assert_eq!(repair_both(&from).unwrap(), (1.0, None));
        std::fs::write(dry_beside(&from), b"RIFF").unwrap();
        assert_eq!(repair_both(&from).unwrap(), (1.0, None));
        assert!(!dry_beside(&from).exists());
        move_both(&from, &dir.join("done").join("alone.wav")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// P63.9: a stretch of a take is read by itself, to the sample, in either format; past the end there is nothing.
    #[test]
    fn a_part_of_a_take_is_read_without_the_rest() {
        let dir = folder("part");
        let dry = dir.join("a (dry).wav");
        let x: Vec<f32> = (0..96_000).map(|i| (i % 1000) as f32 / 1000.0 - 0.5).collect();
        write_dry(&dry, 48000, &x).unwrap();
        let wav = look(&dry).unwrap();
        assert_eq!((wav.rate, wav.channels, wav.seconds()), (48000, 1, 2.0));
        let (part, y) = read_part(&dry, 0.5, 1.0).unwrap();
        assert_eq!((part.frames, y.len()), (48_000, 48_000));
        assert!(y.iter().zip(&x[24_000..]).all(|(a, b)| (a - b).abs() < 1e-6));
        assert_eq!(read_part(&dry, 1.5, 9.0).unwrap().1.len(), 24_000);
        assert!(read_part(&dry, 5.0, 1.0).unwrap().1.is_empty());
        // the mix: two channels, and a tag another program put after the sound isn't sound
        let wet = dir.join("a.wav");
        let mut b = Vec::new();
        write_header(&mut b, Format::wet(48000), 4 * 480).unwrap();
        for i in 0..480i16 {
            b.extend((i * 10).to_le_bytes());
            b.extend((-i * 10).to_le_bytes());
        }
        b.extend(b"LIST rubbish");
        std::fs::write(&wet, &b).unwrap();
        assert_eq!(look(&wet).unwrap().frames, 480);
        let (part, y) = read_part(&wet, 0.005, 1.0).unwrap();
        assert_eq!((part.channels, part.frames), (2, 240));
        assert_eq!((y[0], y[1]), (2400.0 / 32768.0, -2400.0 / 32768.0));
        assert!(look(&dir).is_err() && look(&dir.join("none.wav")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
