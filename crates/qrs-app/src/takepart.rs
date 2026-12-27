//! A take while it's being recorded (P61, R3 L5, D1066): its guitar also goes to a file in the data folder's cache,
//! written by a thread of its own, so a kill or a power cut loses the last second or two and not the take. The file
//! goes once the take is written to its folder; one a dead quickRS left is written there at the next start
//! (`takesave::Takes::recover`). One line of JSON (what the take is of), then 16-bit samples as they came.

use std::fs::File;
use std::io::ErrorKind::{InvalidData, UnexpectedEof};
use std::io::{BufRead, BufReader, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use qrs_analysis::take::{TakeInput, TakeTiming};

/// Told to the disk itself this often (a power cut); a killed app loses only what `Part::push` still holds.
const SYNC: Duration = Duration::from_secs(1);

/// A take stopped before this much of its stretch had played (chart seconds) holds nothing to keep.
pub const SCRAP: f64 = 0.5;

/// No take is longer than this (bytes: 90 minutes at 48 kHz). A bigger file is no take of ours, and reading it could take
/// all the memory there is (R4 L3).
const MOST: u64 = 512 * 1024 * 1024;

/// What the take is of: the file's first line.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Head {
    pub artist: String,
    pub title: String,
    pub part: String,
    /// The stretch (chart seconds).
    pub from: f64,
    pub to: f64,
    pub speed: f64,
    pub rate: u32,
    /// Sample 0's chart time, as the first frame had it.
    pub t0: f64,
    /// When it started ("%Y%m%d-%H%M%S").
    pub stamp: String,
}

/// The file of a take under way, or of one a dead quickRS left. Dropped, it goes: what it held was written, or was
/// nothing to keep.
pub struct Part {
    path: PathBuf,
    tx: Option<Sender<Vec<f32>>>,
    thread: Option<JoinHandle<()>>,
    /// The writer deletes the file when it ends.
    gone: Arc<AtomicBool>,
    rate: u32,
    sent: usize,
}

impl Part {
    /// Start one in `dir`. The file is made on the writer's thread; a disk that won't have it costs only the safety.
    pub fn start(dir: &Path, head: Head) -> Part {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let name = format!(
            "{}-{}-{}.part",
            head.stamp,
            std::process::id(),
            N.fetch_add(1, SeqCst)
        );
        let path = dir.join(name);
        let (tx, rx) = channel();
        let gone = Arc::new(AtomicBool::new(false));
        let rate = head.rate;
        let (to, over) = (path.clone(), gone.clone());
        let thread = std::thread::Builder::new()
            .name("take-part".into())
            .spawn(move || {
                if let Err(e) = write(&to, &head, &rx) {
                    crate::applog::write(&format!("take: can't be kept safe while it's recorded ({e})"));
                }
                if over.load(SeqCst) {
                    let _ = std::fs::remove_file(&to);
                }
            });
        Part {
            path,
            tx: Some(tx),
            thread: thread.ok(),
            gone,
            rate,
            sent: 0,
        }
    }

    /// The take so far (all of it): what's new goes to the file, a quarter of a second at a time.
    pub fn push(&mut self, samples: &[f32]) {
        let new = samples.get(self.sent..).unwrap_or_default();
        if new.len() >= (self.rate / 4).max(1) as usize
            && let Some(tx) = &self.tx
        {
            let _ = tx.send(new.to_vec());
            self.sent = samples.len();
        }
    }

    /// The take is written: the file is gone when this returns (it waits for the disk: not on the window's thread).
    pub fn remove(mut self) {
        self.close();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let _ = std::fs::remove_file(&self.path);
    }

    /// The take couldn't be written: the file stays, for the next start.
    pub fn leave(mut self) {
        self.tx = None;
        self.path = PathBuf::new();
    }

    /// It can't be made a take of: never tried again, never deleted. (Beside the others, under another ending.)
    pub fn set_aside(self) {
        let to = self.path.with_extension("part-kept");
        crate::applog::write(&format!(
            "take: one can't be brought back, kept as {}",
            to.display()
        ));
        let _ = std::fs::rename(&self.path, to);
        self.leave();
    }

    fn close(&mut self) {
        self.gone.store(true, SeqCst);
        self.tx = None;
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        if self.path.as_os_str().is_empty() {
            return;
        }
        self.close();
        if self.thread.as_ref().is_none_or(JoinHandle::is_finished) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn write(path: &Path, head: &Head, rx: &Receiver<Vec<f32>>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // (it gets its name once it's locked and has its head: `left_behind` in another copy, or on a busy PC, took one
    // still empty for a scrap and deleted it, P62.7)
    let new = path.with_extension("part-new");
    let mut f = File::create(&new)?;
    // (held while it's being recorded, let go by the system however quickRS ends: another copy leaves it alone)
    let _ = f.try_lock();
    let mut line = serde_json::to_vec(head)?;
    line.push(b'\n');
    if let Err(e) = f.write_all(&line).and_then(|()| std::fs::rename(&new, path)) {
        let _ = std::fs::remove_file(&new);
        return Err(e);
    }
    let mut synced = Instant::now();
    let mut buf = Vec::new();
    while let Ok(samples) = rx.recv() {
        buf.clear();
        for s in samples {
            buf.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
        }
        f.write_all(&buf)?;
        if synced.elapsed() >= SYNC {
            f.sync_data()?;
            synced = Instant::now();
        }
    }
    Ok(())
}

/// What a dead quickRS left in `dir`: each take, when it started, and its file. One stopped before `SCRAP`, or with no
/// guitar in it, is deleted; a damaged one is set aside; one still being recorded is left alone.
pub fn left_behind(dir: &Path) -> Vec<(TakeInput, String, Part)> {
    let Ok(files) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = files
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|x| x == "part"))
        .collect();
    paths.sort();
    let mut out = Vec::new();
    for path in paths {
        let Ok(f) = File::options().read(true).write(true).open(&path) else {
            continue;
        };
        if f.try_lock().is_err() {
            continue;
        }
        let part = Part {
            path,
            tx: None,
            thread: None,
            gone: Arc::default(),
            rate: 0,
            sent: 0,
        };
        match read(f) {
            // (dropping `part` deletes it)
            Ok((input, _)) if input.timing.chart_time(input.samples.len() as f64) < input.from + SCRAP => {}
            Ok((input, stamp)) => out.push((input, stamp, part)),
            // (a head of a few hundred bytes and nothing after it)
            Err(e) if matches!(e.kind(), InvalidData | UnexpectedEof) => {
                if std::fs::metadata(&part.path).is_ok_and(|m| m.len() > 4096) {
                    part.set_aside();
                }
            }
            Err(e) => {
                crate::applog::write(&format!("take: one left behind can't be read ({e})"));
                part.leave();
            }
        }
    }
    out
}

fn read(mut f: File) -> std::io::Result<(TakeInput, String)> {
    let bad = |what: &str| std::io::Error::new(InvalidData, what.to_string());
    if f.metadata()?.len() > MOST {
        return Err(bad("too long"));
    }
    f.rewind()?;
    let mut r = BufReader::new(f);
    let mut line = Vec::new();
    r.by_ref().take(64 * 1024).read_until(b'\n', &mut line)?;
    let h: Head = serde_json::from_slice(&line)?; // (InvalidData, or UnexpectedEof for a line cut short)
    let time = |t: f64| t.is_finite() && t.abs() < 1e5;
    if !(time(h.from) && time(h.to) && time(h.t0) && h.to > h.from && (0.05..=20.0).contains(&h.speed)) {
        return Err(bad("its times make no sense"));
    }
    if !(1000..=768_000).contains(&h.rate) {
        return Err(bad("its sample rate makes no sense"));
    }
    let mut bytes = Vec::new();
    r.read_to_end(&mut bytes)?;
    let samples = bytes
        .chunks_exact(2)
        .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32767.0)
        .collect();
    let mut arr = qrs_formats::Arrangement::new(&h.part);
    (arr.artist, arr.title) = (h.artist, h.title);
    Ok((
        TakeInput {
            arr,
            from: h.from,
            to: h.to,
            samples,
            timing: TakeTiming::linear(h.rate, h.t0, h.speed),
        },
        h.stamp,
    ))
}
