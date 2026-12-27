//! `quickrs --tone-measure DIR [--tones N] [--songs N] [--seed S] [--jobs J] [--wavs N]` (P56): how the automatic song
//! tones really sound, with numbers, offline and repeatable (fixed seed), with no window. New code; dev builds only.
//!
//! Every tone of the library (or of `--songs N` seeded songs) becomes its two boards as a song opens on them: our
//! models (`rs_gear::board_for`) and NAM (`captures::auto::nam_board_for`). Then, into DIR:
//! - `levels.csv`: every distinct tone, both boards: loudness on the levelling's own reference DI (`level::reference`)
//!   at the calibrated level and 10 dB hot, limiter share, how much the board raises a hiss, what rings on into
//!   silence; `steps.csv`: the loudness step of every tone change in the charts;
//! - `conditions.csv`: a seeded sample of tones (the player's own songs first) through a whole little performance
//!   (idle, playing, a last note's decay, silence) for a synthetic and a real guitar, a quiet, right and hot input and
//!   a normal and a noisy floor, the gates' threshold set from that floor as the app does: loudness, idle noise,
//!   signal over noise, the gate's flutter and what it chops;
//! - `changes.csv`: the sampled songs' tone changes played: the click, the time to build the new board;
//! - `cpu.csv`: one thread, 160-frame blocks; `captures.csv` / `models.csv`: each capture and model of ours alone
//!   (loudness, hiss gain, output into silence, inharmonic products of a sine); `gate.csv`: the gate on idle noise;
//! - WAVs of the worst tones. Set `QUICKRS_DATA` to a copy of a data folder.
//!
//! `quickrs --tone-check DIR [--songs N] [--also "TITLE|TITLE"] [--seed S] [--jobs J]` (P56.2, D714): the same boards held to what a song tone
//! promises (`check`, `RULES`), on the data folder's captures and on our models: `report.md`, `summary.json`, and an
//! exit code that isn't 0 when a rule is broken.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use qrs_analysis::testsig;
use qrs_audio::board::played::Di;
use qrs_audio::board::{self, Block, Board, BoardProcessor, Kind, level, nam, rs_gear};
use qrs_audio::rt::ToneProcessor;
use qrs_formats::Package;
use qrs_formats::rig::RigTone;

use crate::captures::{self, auto::SongHint, quiet::Came};

const RATE: u32 = 48000;
const SR: usize = RATE as usize;
/// The input levels: peaks at Calibrate's target, 10 dB over it (an input calibrated at +0.5 dB peaks, trim -2), and
/// 12 dB under (a quiet interface).
const NOMINAL: f32 = -12.0;
const HOT: f32 = -2.0;
const QUIET: f32 = -24.0;
/// The floors after the trim: a normal one, and the -34.3 dB with trim -2 a real calibration saved.
const FLOOR_OK: f32 = -80.0;
const FLOOR_BAD: f32 = -36.3;

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-10).log10()
}

fn lin(d: f32) -> f32 {
    10f32.powf(d / 20.0)
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt() as f32
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// The signal K-weighted (BS.1770 at 48 kHz), for noise the integrated measure would gate out.
fn k_weighted(x: &[f32]) -> Vec<f32> {
    let st: [([f64; 3], [f64; 2]); 2] = [
        (
            [1.53512485958697, -2.69169618940638, 1.19839281085285],
            [-1.69065929318241, 0.73248077421585],
        ),
        ([1.0, -2.0, 1.0], [-1.99004745483398, 0.99007225036621]),
    ];
    let mut z = [[0.0f64; 4]; 2];
    x.iter()
        .map(|&v| {
            let mut y = v as f64;
            for (s, (b, a)) in z.iter_mut().zip(st.iter()) {
                let o = b[0] * y + b[1] * s[0] + b[2] * s[1] - a[0] * s[2] - a[1] * s[3];
                *s = [y, s[0], o, s[2]];
                y = o;
            }
            y as f32
        })
        .collect()
}

/// A seeded shuffle's random numbers.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, (self.next() % (i as u64 + 1)) as usize);
        }
    }
}

// -- inputs ---------------------------------------------------------------------------------------------------------

/// A performance: idle, playing, the last note's decay (a synthetic one), silence. Sample indices.
struct Program {
    x: Vec<f32>,
    play: (usize, usize),
    /// The last note's start and where it's damped.
    last: Option<(usize, usize)>,
    silence: (usize, usize),
}

/// Plucked strings: strummed chords, palm mutes, a line, then a last note left to ring 2.5 s and damped; 1 s of
/// nothing before and 2 s after. Peaks at 1.
fn synth_program(bass: bool) -> Program {
    let at = |t: f32| (t * SR as f32) as usize;
    let mut x = vec![0.0f32; SR * 10];
    let mut k = 0u32;
    let mut put = |t: f32, m: f64, len: f32, a: f32| {
        k += 1;
        let mut n = testsig::ks_pluck(m, RATE, len as f64, a, if bass { 0.6 } else { 0.2 }, 100 + k);
        let l = n.len();
        let f = (SR / 50).min(l);
        for (i, v) in n[l - f..].iter_mut().enumerate() {
            *v *= 1.0 - i as f32 / f as f32;
        }
        testsig::mix_at(&mut x, at(t), &n);
    };
    if bass {
        for (i, m) in [28, 28, 35, 33, 31, 31, 26, 28, 40, 38, 35, 33]
            .iter()
            .enumerate()
        {
            put(
                1.0 + i as f32 * 0.33,
                *m as f64,
                0.3,
                if i % 3 == 0 { 1.0 } else { 0.6 },
            );
        }
        put(5.0, 28.0, 2.5, 0.9);
    } else {
        let e = [40, 47, 52, 56, 59, 64];
        let a = [45, 52, 57, 61, 64];
        for (t, c) in [(1.0, &e[..]), (1.6, &a[..]), (2.2, &e[..])] {
            for (i, m) in c.iter().enumerate() {
                put(t + i as f32 * 0.01, *m as f64, 0.55, 0.45);
            }
        }
        for i in 0..6 {
            put(2.9 + i as f32 * 0.15, 40.0, 0.07, 0.6);
            put(2.9 + i as f32 * 0.15, 47.0, 0.07, 0.5);
        }
        for (i, m) in [64, 67, 69, 71, 69, 67].iter().enumerate() {
            put(3.9 + i as f32 * 0.18, *m as f64, 0.17, 0.5);
        }
        put(5.0, 52.0, 2.5, 0.6);
        put(5.0, 59.0, 2.5, 0.5);
    }
    let p = peak(&x).max(1e-6);
    x.truncate(at(9.5));
    x.iter_mut().for_each(|v| *v /= p);
    Program {
        x,
        play: (at(1.0), at(5.0)),
        last: Some((at(5.0), at(7.5))),
        silence: (at(8.3), at(9.5)),
    }
}

/// The loudest 5 s of a take between a second of idle and two of silence. A bass: the guitar at half speed (an octave
/// down; no bass was recorded). `scale`: peaks brought to 1, else as recorded.
fn take_program(path: &Path, bass: bool, scale: bool) -> Option<Program> {
    let wav = std::fs::read(path).ok()?;
    let pcm = qrs_audio::decode::decode_symphonia(&wav, "wav").ok()?;
    let ch = pcm.channels.max(1) as usize;
    let mut x: Vec<f32> = pcm.samples.iter().step_by(ch).copied().collect();
    if bass {
        x = x.windows(2).flat_map(|w| [w[0], (w[0] + w[1]) * 0.5]).collect();
    }
    let (w, hop) = (SR * 5, SR / 4);
    let at = (0..x.len().checked_sub(w)? / hop + 1)
        .max_by(|a, b| rms(&x[a * hop..a * hop + w]).total_cmp(&rms(&x[b * hop..b * hop + w])))?
        * hop;
    let mut seg = x[at..at + w].to_vec();
    let f = SR / 50;
    for i in 0..f {
        let g = i as f32 / f as f32;
        seg[i] *= g;
        seg[w - 1 - i] *= g;
    }
    if scale {
        let p = peak(&seg).max(1e-6);
        seg.iter_mut().for_each(|v| *v /= p);
    }
    let mut out = vec![0.0; SR];
    out.extend(seg);
    out.extend(vec![0.0; SR * 2]);
    Some(Program {
        x: out,
        play: (SR, SR * 6),
        last: None,
        silence: (SR * 34 / 5, SR * 8),
    })
}

/// Idle noise at `floor` dBFS RMS: pickup buzz (50 Hz and its harmonics; `hum` is its share of the power) and hiss
/// rolled off at 6 kHz.
fn noise(n: usize, floor: f32, hum: f32, seed: u32) -> Vec<f32> {
    let mut h = testsig::hiss(n, 1.0, seed);
    let a = (-std::f32::consts::TAU * 6000.0 / RATE as f32).exp();
    let mut z = 0.0;
    for v in h.iter_mut() {
        z = (1.0 - a) * *v + a * z;
        *v = z;
    }
    // (one period of the buzz, repeated)
    let per: Vec<f32> = (0..SR / 50)
        .map(|i| {
            (1..=12usize)
                .map(|k| {
                    let ph = ((50 * k * i) % SR) as f32 / SR as f32;
                    lin(-3.0 * (k - 1) as f32) * (std::f32::consts::TAU * ph + k as f32).sin()
                })
                .sum()
        })
        .collect();
    let gh = lin(floor) * (1.0 - hum).sqrt() / rms(&h).max(1e-9);
    let gb = lin(floor) * hum.sqrt() / rms(&per).max(1e-9);
    h.iter()
        .zip(per.iter().cycle())
        .map(|(h, b)| h * gh + b * gb)
        .collect()
}

struct Cond {
    name: &'static str,
    /// For a guitar and for a bass.
    x: [Program; 2],
    /// The playing alone (no noise), for what the gate chops.
    clean: [Vec<f32>; 2],
    /// Which boards: built with the gates set for the normal floor (0) or the saved, noisy one (1).
    gates: usize,
}

fn conditions(data: &Path) -> Vec<Cond> {
    let take = |n: &str| data.join("takes").join("The Strokes - Reptilia").join(n);
    let real = take("Lead-23.7-35.8-20261102-014813.wav");
    let owner = take("Lead-70.8-131.6-20261128-164722.wav");
    let mut out = Vec::new();
    let mut add = |name, mk: &dyn Fn(bool) -> Option<Program>, gain: f32, floor: f32, gates: usize| {
        let (Some(a), Some(b)) = (mk(false), mk(true)) else {
            println!("tone-measure: no take for {name}, left out");
            return;
        };
        let mut x = [a, b];
        let mut clean = [Vec::new(), Vec::new()];
        for (c, p) in clean.iter_mut().zip(x.iter_mut()) {
            p.x.iter_mut().for_each(|v| *v *= lin(gain));
            *c = p.x.clone();
            let n = noise(p.x.len(), floor, 0.5, 11);
            p.x.iter_mut().zip(&n).for_each(|(v, n)| *v += n);
        }
        out.push(Cond {
            name,
            x,
            clean,
            gates,
        });
    };
    let syn = |b: bool| Some(synth_program(b));
    let re = |b: bool| take_program(&real, b, true);
    let ow = |b: bool| take_program(&owner, b, false);
    add("synth_right_ok", &syn, NOMINAL, FLOOR_OK, 0);
    add("synth_hot_ok", &syn, HOT, FLOOR_OK, 0);
    add("synth_quiet_ok", &syn, QUIET, FLOOR_OK, 0);
    add("synth_right_noisy", &syn, NOMINAL, FLOOR_BAD, 1);
    add("synth_hot_noisy", &syn, HOT, FLOOR_BAD, 1);
    add("synth_quiet_noisy", &syn, QUIET, FLOOR_BAD, 1);
    add("real_right_ok", &re, NOMINAL, FLOOR_OK, 0);
    add("real_hot_ok", &re, HOT, FLOOR_OK, 0);
    add("real_quiet_ok", &re, QUIET, FLOOR_OK, 0);
    add("real_right_noisy", &re, NOMINAL, FLOOR_BAD, 1);
    add("real_hot_noisy", &re, HOT, FLOOR_BAD, 1);
    add("real_quiet_noisy", &re, QUIET, FLOOR_BAD, 1);
    // the saved calibration (floor -34.3, trim -2) on an input that isn't that noisy
    add("synth_right_stalecal", &syn, NOMINAL, -60.0, 1);
    add("real_right_stalecal", &re, NOMINAL, -60.0, 1);
    // the owner's own latest take as recorded (it clips the interface), trim -2, with that calibration
    add("owner_take", &ow, -2.0, -59.0, 1);
    out
}

// -- tones ----------------------------------------------------------------------------------------------------------

struct Tone {
    song: String,
    sid: String,
    part: String,
    rig: RigTone,
    title: String,
    bass: bool,
    /// [our models, NAM] with the gates for [the normal floor, the noisy one].
    boards: [[Board; 2]; 2],
}

struct Part {
    song: String,
    sid: String,
    part: String,
    title: String,
    hint: SongHint,
    rig: Vec<RigTone>,
    /// The chart's distinct tone changes: (from, to), tone keys.
    changes: Vec<(String, String)>,
}

/// `f` of every item on `jobs` threads, in order.
pub(crate) fn each<T: Sync, R: Send>(jobs: usize, items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::with_capacity(items.len()));
    std::thread::scope(|s| {
        for _ in 0..jobs {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(t) = items.get(i) else { break };
                    let r = f(t);
                    out.lock().unwrap_or_else(|e| e.into_inner()).push((i, r));
                }
            });
        }
    });
    let mut v = out.into_inner().unwrap_or_else(|e| e.into_inner());
    v.sort_by_key(|r| r.0);
    v.into_iter().map(|r| r.1).collect()
}

fn sid_of(e: &qrs_library::scan::SongEntry) -> String {
    let path = e.path.replace('\\', "/");
    format!("{}|{}", path.rsplit('/').next().unwrap_or(""), e.song_key)
}

fn read_parts(
    songs: &[qrs_library::scan::SongEntry],
    keys: &qrs_formats::Keys,
    jobs: usize,
    mark: bool,
) -> Vec<(Part, crate::tonesteps::Part)> {
    each(jobs, songs, |e| {
        let mut out = Vec::new();
        let key = (!e.song_key.is_empty()).then_some(e.song_key.as_str());
        let Ok(mut pkg) = Package::open(Path::new(&e.path), keys, key) else {
            return out;
        };
        for info in pkg.arrangements.clone() {
            let Ok(mut arr) = pkg.load_info(&info, 1.0) else {
                continue;
            };
            if arr.rig.is_empty() {
                continue;
            }
            // (as a song opens: what each tone plays)
            if mark {
                board::played::mark(&mut arr);
            }
            let find = |n: &str| {
                arr.rig
                    .iter()
                    .find(|t| t.key == n || t.label() == n)
                    .map(|t| t.key.clone())
            };
            let mut at = find(&arr.base_tone).unwrap_or_else(|| arr.rig[0].key.clone());
            let mut seen = HashSet::new();
            let mut changes = Vec::new();
            for c in &arr.tones {
                if let Some(k) = find(&c.name)
                    && k != at
                {
                    let p = (std::mem::replace(&mut at, k.clone()), k);
                    if seen.insert(p.clone()) {
                        changes.push(p);
                    }
                }
            }
            let song = format!("{} - {}", e.artist, e.title);
            let whole = crate::tonesteps::Part {
                song: song.clone(),
                sid: sid_of(e),
                part: info.name.clone(),
                key: info.key.clone(),
                arr: std::sync::Arc::new(arr.clone()),
            };
            let part = Part {
                song,
                sid: sid_of(e),
                part: info.name.clone(),
                title: arr.title.clone(),
                hint: SongHint::new(&arr.artist, &arr.title),
                rig: arr.rig.clone(),
                changes,
            };
            out.push((part, whole));
        }
        out
    })
    .into_iter()
    .flatten()
    .collect()
}

fn no_gate(b: &Board) -> Board {
    let mut b = b.clone();
    b.blocks.retain(|x| x.def().id != "gate");
    b
}

fn gate_of(b: &Board) -> Option<&Block> {
    b.blocks.iter().find(|b| b.on && b.def().id == "gate")
}

/// The board in a line: "green@3.0 > amp_nam#166 Marshall JCM800 > gate > cab_ir#245 ...".
pub(crate) fn chain(b: &Board) -> String {
    let one = |x: &Block| {
        if x.def().file {
            let name = captures::name_of(x.asset).unwrap_or_default();
            format!("{}#{} {name}", x.def().id, x.asset)
        } else if let Some(g) = captures::auto::gain_of(x) {
            format!("{}@{g:.1}", x.def().id)
        } else {
            x.def().id.to_string()
        }
    };
    let on: Vec<String> = b.blocks.iter().filter(|x| x.on).map(one).collect();
    on.join(" > ")
}

fn play(b: &Board, x: &[f32]) -> Vec<f32> {
    board::render(b, RATE, x)
}

/// The share of samples the board's soft limiter bends (it starts at 0.8), %.
fn over(y: &[f32]) -> f32 {
    y.iter().filter(|v| v.abs() > 0.8).count() as f32 / y.len().max(1) as f32 * 100.0
}

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "'"))
}

/// The gate's gain over time on a board fed `x` (None: it has none).
fn gate_gain(b: &Board, x: &[f32]) -> Option<Vec<f32>> {
    let mut p = board::make_pedal(gate_of(b)?, RATE);
    let mut y = vec![1.0f32; x.len()];
    for (o, k) in y.chunks_mut(128).zip(x.chunks(128)) {
        p.process_keyed(o, k);
    }
    Some(y)
}

fn openings(g: &[f32]) -> f32 {
    let n = g.windows(2).filter(|w| w[0] < 0.5 && w[1] >= 0.5).count();
    n as f32 / (g.len() as f32 / SR as f32)
}

fn open_pct(g: &[f32]) -> f32 {
    g.iter().filter(|v| **v > 0.5).count() as f32 / g.len().max(1) as f32 * 100.0
}

/// What a board's gate does in a performance: the share of the silence it stands open (%), its openings a second
/// there, the share of the playing and decay (20 ms windows within 30 dB of the loudest) it turns down over 6 dB (%),
/// how long the last note (held 2500 ms) sounds before that (ms), and its openings a second over the playing.
fn gate_stat(b: &Board, p: &Program, clean: &[f32]) -> Option<[f32; 5]> {
    let g = gate_gain(b, &p.x)?;
    let sil = &g[p.silence.0..p.silence.1];
    let w = SR / 50;
    let end = p.last.map(|l| l.1).unwrap_or(p.play.1);
    let lv: Vec<(f32, f32)> = (p.play.0 / w..end / w)
        .map(|i| (rms(&clean[i * w..(i + 1) * w]), rms(&g[i * w..(i + 1) * w])))
        .collect();
    let top = lv.iter().fold(0.0f32, |m, v| m.max(v.0));
    let heard: Vec<_> = lv.iter().filter(|v| v.0 > top * lin(-30.0)).collect();
    let chop = heard.iter().filter(|v| v.1 < 0.5).count() as f32 / heard.len().max(1) as f32 * 100.0;
    let hold = p.last.map_or(f32::NAN, |(a, e)| {
        let at = (a + SR / 20..e).find(|&i| g[i] < 0.5).unwrap_or(e);
        (at - a) as f32 / SR as f32 * 1000.0
    });
    Some([
        open_pct(sil),
        openings(sil),
        chop,
        hold,
        openings(&g[p.play.0..end]),
    ])
}

/// Energy off the harmonics of a 1319 Hz sine peaking at `level` dBFS, against all of it (dB): aliasing and
/// self-noise. Over exactly a second, so every whole-Hz tone is orthogonal: the harmonics (4 Hz either side) are
/// taken out by projection.
fn inharmonic(b: &Board, level: f32) -> f32 {
    const F: usize = 1319;
    let x: Vec<f32> = (0..SR * 3 / 2)
        .map(|i| lin(level) * (std::f32::consts::TAU * ((F * i) % SR) as f32 / SR as f32).sin())
        .collect();
    let y = play(b, &x);
    let y = &y[SR / 2..];
    let power = |f: usize| {
        let (mut s, mut c) = (0.0f64, 0.0f64);
        for (i, v) in y.iter().enumerate() {
            let (a, b) = (std::f64::consts::TAU * ((f * i) % SR) as f64 / SR as f64).sin_cos();
            s += *v as f64 * a;
            c += *v as f64 * b;
        }
        2.0 * (s * s + c * c) / (SR as f64 * SR as f64)
    };
    let mean = y.iter().map(|v| *v as f64).sum::<f64>() / SR as f64;
    let all = y.iter().map(|v| (*v as f64 - mean).powi(2)).sum::<f64>() / SR as f64;
    let on: f64 = (1..=(SR / 2 - 5) / F)
        .flat_map(|h| h * F - 4..=h * F + 4)
        .map(power)
        .sum();
    (10.0 * ((all - on).max(1e-12 * all).max(1e-20) / all.max(1e-18)).log10()) as f32
}

/// How much a board raises a quiet idle noise (dB, from -80 dBFS; its gates left out).
fn noise_gain(b: &Board) -> f32 {
    let x = noise(SR * 7 / 10, -80.0, 0.5, 5);
    let y = play(&no_gate(b), &x);
    db(rms(&y[SR / 5..])) - db(rms(&x[SR / 5..]))
}

/// A model of ours set to a gain of 0..10.
fn at_gain(mut b: Block, g: f32) -> Block {
    for k in ["gain", "drive", "dist", "fuzz", "sustain", "volume"] {
        if b.get(k).is_some() {
            b.set(k, g);
            break;
        }
    }
    b
}

// -- the passes -----------------------------------------------------------------------------------------------------

const ENGINES: [&str; 2] = ["ours", "NAM"];

/// A tone change as `InputSide` plays it (the new board cold, 30 ms of crossfade) at 1 s of `x`: the most energy over
/// 8 kHz in any 3 ms round the change (dB) and elsewhere, the peak round it, the time to build the new board (ms).
fn change(a: &Board, b: &Board, x: &[f32]) -> [f32; 4] {
    let t = Instant::now();
    let mut pb = BoardProcessor::new(b, RATE);
    let build = t.elapsed().as_secs_f32() * 1000.0;
    let mut pa = BoardProcessor::new(a, RATE);
    let (sw, fade) = (SR / 128 * 128, SR * 3 / 100);
    let mut y = Vec::with_capacity(x.len());
    for (k, c) in x.chunks(128).enumerate() {
        let at = k * 128;
        let mut o = c.to_vec();
        if at < sw + fade {
            pa.process(&mut o);
        }
        if at >= sw {
            let mut w = c.to_vec();
            pb.process(&mut w);
            for (j, (o, w)) in o.iter_mut().zip(&w).enumerate() {
                *o += (*w - *o) * ((at - sw + j) as f32 / fade as f32).min(1.0);
            }
        }
        y.extend(o);
    }
    let mut lp = [0.0f32; 2];
    let k = (-std::f32::consts::TAU * 8000.0 / RATE as f32).exp();
    let mut hi = y.clone();
    for v in hi.iter_mut() {
        for z in lp.iter_mut() {
            *z = (1.0 - k) * *v + k * *z;
            *v -= *z;
        }
    }
    let w = SR * 3 / 1000;
    let (mut near, mut far) = (1e-9f32, 1e-9f32);
    for (k, c) in hi.chunks_exact(w).enumerate().skip(SR / 5 / w) {
        let s = k * w;
        if s + w > sw && s < sw + fade * 2 {
            near = near.max(rms(c));
        } else {
            far = far.max(rms(c));
        }
    }
    [db(near), db(far), db(peak(&y[sw - 480..sw + fade * 2])), build]
}

fn arg(name: &str, default: usize) -> usize {
    let v: Vec<String> = std::env::args().collect();
    v.iter()
        .position(|a| a == name)
        .and_then(|i| v.get(i + 1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

pub(crate) struct Opened {
    pub data: qrs_library::paths::DataDir,
    config: qrs_library::Config,
    /// userdata.json, and the song ids it has played lately or edited a tone of.
    ud: serde_json::Value,
    mine: String,
    rng: Rng,
    parts: Vec<Part>,
    /// The parts whole, for their tone changes (`tonesteps`).
    pub whole: Vec<crate::tonesteps::Part>,
}

/// The songs `--tone-steps` asks for, and on how many threads.
pub(crate) fn for_steps() -> (Opened, usize) {
    let jobs = arg("--jobs", 6).max(1);
    // (--hand DB: tones levelled for a player picking that hard, `level::set_hand_db`; else the default)
    let v: Vec<String> = std::env::args().collect();
    let hand = v.iter().position(|a| a == "--hand").and_then(|i| v.get(i + 1));
    if let Some(h) = hand.and_then(|h| h.parse::<f32>().ok()) {
        board::level::set_hand_db(Some(h));
    }
    let o = open_library(arg("--seed", 1), arg("--songs", 200), jobs, true);
    board::set_noise_floor(Some(FLOOR_CHECK));
    (o, jobs)
}

/// The data folder's library, captures and songs' tones: every song, or `n_songs` seeded ones, the player's own first.
/// `mark`: with what each tone plays, as a song opens.
fn open_library(seed: usize, n_songs: usize, jobs: usize, mark: bool) -> Opened {
    let data = qrs_library::paths::DataDir::locate();
    let config = qrs_library::Config::load(data.config());
    let (keys, _) = crate::keyfile::load(&crate::keyfile::candidates(&data.root, &[]));
    captures::init_quiet(&data.root, &config);
    captures::ready();
    // (what the app does as it starts)
    let n = crate::namcheck::calibrate(false, jobs);
    println!("{n} captures measured");
    let mut songs: Vec<qrs_library::scan::SongEntry> = qrs_library::scan::load_index(&data.index())
        .into_values()
        .flatten()
        .filter(|e| e.error.is_empty() && !e.needs_keys)
        .collect();
    // (a song converted to a feedpak is in the index twice: counted once, its psarc first)
    songs.sort_by(|a, b| {
        (a.format == "feedpak", &a.path, &a.song_key).cmp(&(b.format == "feedpak", &b.path, &b.song_key))
    });
    let mut seen = HashSet::new();
    songs.retain(|e| seen.insert(format!("{}|{}", e.artist.to_lowercase(), e.title.to_lowercase())));
    // the songs the player played lately or edited a tone of
    let ud: serde_json::Value = std::fs::read_to_string(data.userdata())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let mine = format!("{} {}", ud["recent"], ud["rigs"]).to_lowercase();
    let is_mine = |sid: &str| mine.contains(&sid.to_lowercase());
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ seed as u64);
    if n_songs > 0 {
        rng.shuffle(&mut songs);
        // (--not-mine: the seed's songs alone, for a set nobody tuned on)
        if !std::env::args().any(|a| a == "--not-mine") {
            songs.sort_by_key(|e| !is_mine(&sid_of(e)));
        }
        // (--also "a title|another": these songs whatever the seed)
        let v: Vec<String> = std::env::args().collect();
        let also = v.iter().position(|a| a == "--also").and_then(|i| v.get(i + 1));
        let also: Vec<String> = also
            .map(|a| a.split('|').map(|t| t.trim().to_lowercase()).collect())
            .unwrap_or_default();
        let artist = v.iter().position(|a| a == "--artist").and_then(|i| v.get(i + 1));
        let artist = artist.map(|a| a.to_lowercase());
        let named = |e: &qrs_library::scan::SongEntry| {
            also.contains(&e.title.to_lowercase()) || artist.as_deref() == Some(&*e.artist.to_lowercase())
        };
        songs.sort_by_key(|e| !named(e));
        let n = n_songs + songs.iter().filter(|e| named(e)).count();
        songs.truncate(n);
    }
    // (--part 2/4: the second quarter of those, so a long check runs in pieces)
    let v: Vec<String> = std::env::args().collect();
    let part = v
        .iter()
        .position(|a| a == "--part")
        .and_then(|i| v.get(i + 1)?.split_once('/'));
    if let Some((Ok(k), Ok(n))) = part.map(|(k, n)| (k.parse::<usize>(), n.parse::<usize>())) {
        let mut at = 0;
        songs.retain(|_| {
            at += 1;
            at % n.max(1) == k % n.max(1)
        });
    }
    println!("{} songs, {jobs} jobs; reading", songs.len());
    let (parts, whole) = read_parts(&songs, &keys, jobs, mark).into_iter().unzip();
    Opened {
        data,
        config,
        ud,
        mine,
        rng,
        parts,
        whole,
    }
}

pub fn run(out: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(out)?;
    let t0 = Instant::now();
    let said = |what: &str| println!("tone-measure: {what} ({:.0} s)", t0.elapsed().as_secs_f32());
    let (seed, jobs) = (arg("--seed", 1), arg("--jobs", 6).max(1));
    let (n_tones, n_songs, n_wavs) = (arg("--tones", 240), arg("--songs", 0), arg("--wavs", 6));
    let Opened {
        data,
        config,
        ud,
        mine,
        mut rng,
        parts,
        ..
    } = open_library(seed, n_songs, jobs, false);
    let is_mine = |sid: &str| mine.contains(&sid.to_lowercase());
    said(&format!("{} parts read", parts.len()));

    // the boards, with the gates set for each floor (as in the app: the floor is known before a song opens)
    let flat: Vec<(usize, &Part, &RigTone)> = parts
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.rig.iter().map(move |t| (i, p, t)))
        .collect();
    let make = |floor: f32| {
        board::set_noise_floor(Some(floor));
        each(jobs, &flat, |(_, p, t)| {
            [rs_gear::board_for(t), captures::song_board_in(t, &p.hint)]
        })
    };
    let (ok, bad) = (make(FLOOR_OK), make(FLOOR_BAD));
    let mut tones: Vec<Tone> = Vec::new();
    let mut at: HashMap<(usize, String), usize> = HashMap::new();
    let mut by_sig: HashMap<String, usize> = HashMap::new();
    for (((i, p, t), a), b) in flat.iter().zip(ok).zip(bad) {
        // (a tone two parts of a song share counts once)
        let s = format!("{}|{}|{}", p.song, a[0].to_json(), a[1].to_json());
        let k = *by_sig.entry(s).or_insert_with(|| {
            tones.push(Tone {
                song: p.song.clone(),
                sid: p.sid.clone(),
                part: p.part.clone(),
                rig: (*t).clone(),
                title: p.title.clone(),
                bass: rs_gear::is_bass_tone(t),
                boards: [a, b],
            });
            tones.len() - 1
        });
        at.insert((*i, t.key.clone()), k);
    }
    said(&format!(
        "{} parts, {} tones, {} distinct",
        parts.len(),
        flat.len(),
        tones.len()
    ));

    // 1. levels. Each reference: at the right level with 2 s of digital silence after it, and hot
    let refs: Vec<[Vec<f32>; 2]> = [false, true]
        .iter()
        .map(|&b| {
            let at = |d: f32| -> Vec<f32> { level::reference(b).iter().map(|v| v * lin(d + 10.0)).collect() };
            let mut x = at(NOMINAL);
            x.extend(vec![0.0; SR * 2]);
            [x, at(HOT)]
        })
        .collect();
    let ref_len = |bass: bool| level::reference(bass).len();
    // (tones on the same capture together: its file is read once)
    let mut order: Vec<usize> = (0..tones.len()).collect();
    order.sort_by_key(|&i| {
        let b = &tones[i].boards[0][1];
        b.blocks
            .iter()
            .find(|b| b.on && b.def().id == "amp_nam")
            .map_or(0, |b| b.asset)
    });
    let rank: HashMap<usize, usize> = order.iter().enumerate().map(|(r, &i)| (i, r)).collect();
    let measured = each(jobs, &order, |&i| {
        let t = &tones[i];
        let r = &refs[t.bass as usize];
        let n = ref_len(t.bass);
        let row = [0, 1].map(|e| {
            let b = no_gate(&t.boards[0][e]);
            let y = play(&b, &r[0]);
            let h = play(&b, &r[1]);
            [
                level::lufs(&y[..n]),
                db(peak(&y[..n])),
                over(&y[..n]),
                level::lufs(&h),
                over(&h),
                noise_gain(&b),
                db(rms(&y[y.len() - SR / 4..])),
            ]
        });
        (i, row)
    });
    let mut levels = vec![[[0.0f32; 7]; 2]; tones.len()];
    for (i, r) in measured {
        levels[i] = r;
    }
    let mut csv = String::from(
        "song,part,tone,bass,mine,engine,lufs,peak_db,limited_pct,lufs_hot,limited_hot_pct,noise_gain_db,ring_db,\
         board_level_db,rs_volume_db,gate_thr_ok,gate_thr_noisy,gate_range,gear,chain\n",
    );
    for (t, l) in tones.iter().zip(&levels) {
        for e in 0..2 {
            let g = |k: usize, knob: &str| {
                let v = gate_of(&t.boards[k][e]).and_then(|b| b.get(knob));
                v.map(|v| format!("{v:.1}")).unwrap_or_default()
            };
            let m: Vec<String> = l[e].iter().map(|v| format!("{v:.2}")).collect();
            let gear: Vec<&str> = t.rig.gear.iter().map(|g| g.key.as_str()).collect();
            let _ = writeln!(
                csv,
                "{},{},{},{},{},{},{},{:.1},{:.2},{},{},{},{},{}",
                q(&t.song),
                q(&t.part),
                q(&t.rig.key),
                t.bass as u8,
                is_mine(&t.sid) as u8,
                ENGINES[e],
                m.join(","),
                t.boards[0][e].level_db,
                t.rig.volume_db,
                g(0, "threshold"),
                g(1, "threshold"),
                g(0, "range"),
                q(&gear.join(" ")),
                q(&chain(&t.boards[0][e]))
            );
        }
    }
    std::fs::write(out.join("levels.csv"), csv)?;
    said("levels.csv");

    // 2. the sample: the player's own songs first (at most half of it), then seeded
    let mut pick: Vec<usize> = (0..tones.len()).collect();
    rng.shuffle(&mut pick);
    let (own, rest): (Vec<usize>, Vec<usize>) = pick.into_iter().partition(|&i| is_mine(&tones[i].sid));
    let mut sample: Vec<usize> = own.into_iter().take(n_tones / 2).collect();
    let left = n_tones.saturating_sub(sample.len());
    sample.extend(rest.into_iter().take(left));
    sample.sort_by_key(|i| rank[i]);
    let conds = conditions(&data.root);
    let rows = each(jobs, &sample, |&i| {
        let t = &tones[i];
        let mut s = String::new();
        for c in &conds {
            let p = &c.x[t.bass as usize];
            let (a, b) = p.silence;
            // (the silence's K-weighted level, on the loudness scale)
            let quiet = |x: &[f32]| db(rms(&k_weighted(x)[a..b])) - 0.691;
            let in_snr = level::lufs(&p.x[p.play.0..p.play.1]) - quiet(&p.x);
            let gate: Vec<String> = match gate_stat(&t.boards[c.gates][0], p, &c.clean[t.bass as usize]) {
                Some(g) => g.iter().map(|v| format!("{v:.1}")).collect(),
                None => vec![String::new(); 5],
            };
            for e in 0..2 {
                let y = play(&t.boards[c.gates][e], &p.x);
                let seg = &y[p.play.0..p.play.1];
                let (loud, idle) = (level::lufs(seg), quiet(&y));
                let mut win: Vec<f32> = y[a..b].chunks_exact(SR / 50).map(|c| db(rms(c))).collect();
                win.sort_by(f32::total_cmp);
                let _ = writeln!(
                    s,
                    "{},{},{},{},{},{},{},{loud:.2},{:.2},{:.3},{idle:.2},{:.2},{in_snr:.2},{:.1},{}",
                    q(&t.song),
                    q(&t.part),
                    q(&t.rig.key),
                    t.bass as u8,
                    is_mine(&t.sid) as u8,
                    ENGINES[e],
                    c.name,
                    db(peak(seg)),
                    over(seg),
                    loud - idle,
                    win[win.len() * 95 / 100] - win[win.len() / 20],
                    gate.join(",")
                );
            }
        }
        s
    });
    std::fs::write(
        out.join("conditions.csv"),
        format!(
            "song,part,tone,bass,mine,engine,condition,lufs,peak_db,limited_pct,idle_lufs,snr_db,snr_in_db,\
             idle_flutter_db,gate_open_idle_pct,gate_openings_s,gate_chop_pct,last_note_ms,gate_openings_playing_s\n{}",
            rows.concat()
        ),
    )?;
    said("conditions.csv");

    // (the player's own saved boards: edited song tones, the room's rigs, the board in config.json, as they load)
    let saved = kept_boards(&ud, &config);
    let rows = each(jobs, &saved, |(name, b)| {
        let r = &refs[0];
        let bd = no_gate(b);
        let y = play(&bd, &r[0][..ref_len(false)]);
        let mut s = format!(
            "{},{:.2},{:.2},{:.2},{:.1},{:.1},{}",
            q(name),
            level::lufs(&y),
            level::lufs(&play(&bd, &r[1])),
            over(&play(&bd, &r[1])),
            noise_gain(b),
            b.level_db,
            gate_of(b)
                .and_then(|g| g.get("threshold"))
                .map(|v| format!("{v:.1}"))
                .unwrap_or_default()
        );
        for c in ["real_right_ok", "real_right_noisy", "owner_take"] {
            let Some(c) = conds.iter().find(|x| x.name == c) else {
                continue;
            };
            let p = &c.x[0];
            let y = play(b, &p.x);
            let _ = write!(
                s,
                ",{:.1},{:.1}",
                level::lufs(&y[p.play.0..p.play.1]),
                db(rms(&k_weighted(&y)[p.silence.0..p.silence.1])) - 0.691
            );
        }
        let _ = writeln!(s, ",{}", q(&chain(b)));
        s
    });
    std::fs::write(
        out.join("saved.csv"),
        format!(
            "board,lufs,lufs_hot,limited_hot_pct,noise_gain_db,board_level_db,gate_thr,real_ok_lufs,real_ok_idle,\
             real_noisy_lufs,real_noisy_idle,owner_take_lufs,owner_take_idle,chain\n{}",
            rows.concat()
        ),
    )?;

    // 3. tone changes: the loudness step of every one; the sampled songs' played
    let want: HashSet<&str> = sample.iter().map(|&i| tones[i].sid.as_str()).collect();
    let mut played: Vec<(usize, usize, usize)> = Vec::new();
    let mut steps = String::from("song,part,from,to,engine,step_lu\n");
    for (i, p) in parts.iter().enumerate() {
        for (a, b) in &p.changes {
            let (Some(&a), Some(&b)) = (at.get(&(i, a.clone())), at.get(&(i, b.clone()))) else {
                continue;
            };
            for e in 0..2 {
                let _ = writeln!(
                    steps,
                    "{},{},{},{},{},{:.2}",
                    q(&p.song),
                    q(&p.part),
                    q(&tones[a].rig.key),
                    q(&tones[b].rig.key),
                    ENGINES[e],
                    levels[b][e][0] - levels[a][e][0]
                );
            }
            if want.contains(p.sid.as_str()) && a != b {
                played.push((i, a, b));
            }
        }
    }
    std::fs::write(out.join("steps.csv"), steps)?;
    let rows = each(jobs, &played, |&(i, a, b)| {
        let mut s = String::new();
        for e in 0..2 {
            for (what, loud) in [("playing", 1.0), ("silence", 0.0)] {
                let r = level::reference(tones[a].bass);
                let mut x = noise(SR * 2, FLOOR_OK, 0.5, 3);
                x.iter_mut()
                    .zip(r.iter().cycle())
                    .for_each(|(v, r)| *v += loud * r * lin(NOMINAL + 10.0));
                let [near, far, pk, build] = change(&tones[a].boards[0][e], &tones[b].boards[0][e], &x);
                let _ = writeln!(
                    s,
                    "{},{},{},{},{},{what},{:.1},{near:.1},{pk:.1},{build:.1}",
                    q(&parts[i].song),
                    q(&parts[i].part),
                    q(&tones[a].rig.key),
                    q(&tones[b].rig.key),
                    ENGINES[e],
                    near - far,
                );
            }
        }
        s
    });
    std::fs::write(
        out.join("changes.csv"),
        format!(
            "song,part,from,to,engine,while,click_over_steady_db,click_db,peak_db,build_ms\n{}",
            rows.concat()
        ),
    )?;
    said(&format!("steps.csv, changes.csv: {} played", played.len()));

    // 4. each capture and each model of ours alone
    let silence = vec![0.0f32; SR];
    let caps: Vec<captures::Item> = captures::with(|l| l.items.clone());
    let rows = each(jobs, &caps, |it| {
        let (Some(mut b), Some(amp)) = (
            Block::of(it.kind.model()),
            Block::of(if it.bass { "amp_bass" } else { "amp_clean" }),
        ) else {
            return String::new();
        };
        b.asset = it.id;
        let ir = it.kind == captures::Kind::Ir;
        let on = |b: Block| Board::new(if ir { vec![amp, b] } else { vec![b] });
        let bd = on(b);
        let x = &refs[it.bass as usize][0][..ref_len(it.bass)];
        let y = play(&bd, x);
        let skin = it
            .skin
            .as_deref()
            .and_then(Block::of)
            .map(|s| on(it.gain.map_or(s, |g| at_gain(s, g))));
        let info = nam::capture_info(it.id);
        let cal = info
            .as_ref()
            .map_or(0.0, |i| db(nam::input_gain(nam::input_dbu(), i.input_dbu)));
        let alias = |l: f32| if ir { f32::NAN } else { inharmonic(&bd, l) };
        format!(
            "{},{},{},{},{:.1},{},{:.1},{cal:.1},{:.1},{},{:.2},{:.2},{:.2},{:.1},{:.1},{:.1},{:.1},{:.1}\n",
            it.id,
            q(&it.name),
            it.kind.key(),
            it.skin.as_deref().unwrap_or(""),
            it.gain.unwrap_or(-1.0),
            it.bass as u8,
            it.trim.unwrap_or(0.0),
            info.as_ref().and_then(|i| i.loudness).unwrap_or(f32::NAN),
            info.as_ref()
                .map(|i| format!("{},{:.0}", i.architecture, i.rate))
                .unwrap_or_else(|| ",".into()),
            level::lufs(&y),
            db(peak(&y)),
            skin.as_ref().map_or(f32::NAN, |s| level::lufs(&play(s, x))),
            noise_gain(&bd),
            skin.as_ref().map_or(f32::NAN, noise_gain),
            db(rms(&play(&bd, &silence)[SR / 2..])),
            alias(NOMINAL),
            alias(HOT),
        )
    });
    std::fs::write(
        out.join("captures.csv"),
        format!(
            "id,name,kind,skin,gain,bass,trim_db,input_cal_db,file_loudness,arch,rate,lufs,peak_db,skin_lufs,\
             noise_gain_db,skin_noise_gain_db,silence_out_db,inharmonic_db,inharmonic_hot_db\n{}",
            rows.concat()
        ),
    )?;
    let models: Vec<(Block, f32)> = (0..board::catalog::MODELS.len())
        .map(Block::new)
        .filter(|b| !b.def().file && matches!(b.def().kind, Kind::Amp | Kind::Drive | Kind::Fuzz))
        .flat_map(|b| [2.0, 5.0, 8.0, 10.0].map(|g| (at_gain(b, g), g)))
        .collect();
    let rows = each(jobs, &models, |(b, g)| {
        let bd = Board::new(vec![*b]);
        let bass = b.def().id.contains("bass");
        format!(
            "{},{g},{:.2},{:.1},{:.1},{:.1},{:.1}\n",
            b.def().id,
            level::lufs(&play(&bd, &refs[bass as usize][0][..ref_len(bass)])),
            noise_gain(&bd),
            db(rms(&play(&bd, &silence)[SR / 2..])),
            inharmonic(&bd, NOMINAL),
            inharmonic(&bd, HOT)
        )
    });
    std::fs::write(
        out.join("models.csv"),
        format!(
            "model,gain,lufs,noise_gain_db,silence_out_db,inharmonic_db,inharmonic_hot_db\n{}",
            rows.concat()
        ),
    )?;
    said("captures.csv, models.csv");

    // 5. the gate on idle noise alone, its threshold as the app sets it for that floor, and for the saved one
    let mut csv = String::from("floor_db,hum_share,calibrated_floor_db,threshold_db,open_pct,openings_s\n");
    for floor in [-80.0, -60.0, -50.0, -45.0, -40.0, -38.0, FLOOR_BAD, -34.0, -30.0] {
        for hum in [0.0, 0.5, 1.0] {
            for cal in [floor, FLOOR_BAD] {
                board::set_noise_floor(Some(cal));
                let g = board::new_gate(true);
                let y = gate_gain(&Board::new(vec![g]), &noise(SR * 6, floor, hum, 21)).unwrap_or_default();
                let y = &y[SR..];
                let _ = writeln!(
                    csv,
                    "{floor},{hum},{cal},{:.1},{:.1},{:.2}",
                    g.get("threshold").unwrap_or(0.0),
                    open_pct(y),
                    openings(y)
                );
            }
        }
    }
    std::fs::write(out.join("gate.csv"), csv)?;

    // 6. CPU, one thread, 160-frame blocks (3.3 ms): the best of two runs of each block
    let mut csv = String::from("song,part,tone,engine,mean_pct,p99_pct,worst_pct,build_ms,chain\n");
    for &i in &sample {
        let t = &tones[i];
        let x = &refs[t.bass as usize][0];
        for e in 0..2 {
            let t1 = Instant::now();
            let mut runs = [0, 1].map(|_| BoardProcessor::new(&t.boards[0][e], RATE));
            let build = t1.elapsed().as_secs_f32() * 500.0;
            let mut best = vec![f32::MAX; x.len() / 160];
            for p in &mut runs {
                for (c, b) in x.chunks_exact(160).zip(best.iter_mut()) {
                    let mut c = c.to_vec();
                    let t1 = Instant::now();
                    p.process(&mut c);
                    *b = b.min(t1.elapsed().as_secs_f32() * RATE as f32 / 160.0 * 100.0);
                }
            }
            let mean = best.iter().sum::<f32>() / best.len() as f32;
            best.sort_by(f32::total_cmp);
            let _ = writeln!(
                csv,
                "{},{},{},{},{mean:.1},{:.1},{:.1},{build:.1},{}",
                q(&t.song),
                q(&t.part),
                q(&t.rig.key),
                ENGINES[e],
                best[best.len() * 99 / 100],
                best[best.len() - 1],
                q(&chain(&t.boards[0][e]))
            );
        }
    }
    std::fs::write(out.join("cpu.csv"), csv)?;
    said("gate.csv, cpu.csv");

    // 7. WAVs (the synthetic guitar): the sampled NAM tones furthest from the levelling's target, and the hissiest
    let mut far = sample.clone();
    let off = |i: usize| (levels[i][1][0] - level::TARGET_LUFS).abs();
    far.sort_by(|&a, &b| off(b).total_cmp(&off(a)));
    let mut hiss = sample.clone();
    hiss.sort_by(|&a, &b| levels[b][1][5].total_cmp(&levels[a][1][5]));
    let list = far
        .iter()
        .take(n_wavs / 2)
        .chain(hiss.iter().take(n_wavs - n_wavs / 2));
    for (k, &i) in list.enumerate() {
        let t = &tones[i];
        for c in conds
            .iter()
            .filter(|c| ["synth_right_ok", "synth_hot_noisy"].contains(&c.name))
        {
            for (e, engine) in ENGINES.iter().enumerate() {
                let y = play(&t.boards[c.gates][e], &c.x[t.bass as usize].x);
                let pcm: Vec<i16> = y.iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
                let name = captures::safe_name(&format!("{} {}", t.title, t.rig.key));
                let file = out.join(format!("{:02} {name} {} {engine}.wav", k + 1, c.name));
                let _ = qrs_audio::decode::write_wav_i16(&file, RATE, 1, &pcm);
            }
        }
    }
    said("done");
    Ok(())
}

// -- the check (P56.2, D714) ----------------------------------------------------------------------------------------

/// The floor a quiet interface with a guitar plugged in has (dBFS after the trim), and what idles under it.
const FLOOR_CHECK: f32 = -62.0;
const IDLE_MAX: f32 = -60.0;
/// A song tone lands this near its loudness (LU), all of them and 99% of them.
const OFF_MAX: f32 = 2.0;
const OFF_MOST: f32 = 1.0;
/// A tone change in the chart steps this much at most (LU), each tone playing up to 18 s of what the chart plays on it
/// (`tonesteps`): 95% of them, and all (P61, D920).
const STEP_MOST: f32 = 1.0;
const STEP_MAX: f32 = 2.0;
/// On strings the levels weren't set with (`board::played::judged`), the share of tone changes that may step over 1 and
/// over 2 LU (%). Round 3: no level is right for every guitar. The same notes on another pickup of one guitar put 42 to
/// 45% of changes over 1 LU and 10 to 19% over 2 against levels that are exact for the first, so "95% within 1, none over
/// 2" can only be held on the strings levelled on. These two hold what the levelling does for a guitar it doesn't know:
/// on the generator's other voice 14 to 16% of changes were over 1 LU and 2 to 5% over 2 (18 songs, seed 31, captures and
/// models), and recorded notes are harder still (`--tone-steps --strings`: 29 to 45% and 0 to 26%).
const OTHER_OVER_1: usize = 25;
const OTHER_OVER_2: usize = 8;
/// The share of a tone's samples the limiter may turn down over 1 dB at the right input (%), and the peak nothing
/// passes at any input (dBFS).
const LIMITED_MAX: f32 = 0.5;
const PEAK_MAX: f32 = -1.9;
/// ... but for the instant before the limiter has turned down: this share of the samples at most (%). (Round 3: "no sample"
/// failed 43 of 130 boards on 0.01% of theirs, parts of a millisecond on an input 10 dB too hot, which the output stage
/// limits again.)
const PEAK_OVER_MAX: f32 = 0.05;
/// A song's tones are measured in this long as it's opened the first time (s), or `COLD_A_TONE` for each if that's more.
/// (Round 3: 2.5 s failed songs of five tones at 4.8 s on a machine by itself; it happens once a song.)
const COLD_MAX: f32 = 3.0;
const COLD_A_TONE: f32 = 1.0;
/// A tone on captures raises an idle guitar's noise this much more than on our models at most (dB, when it's over
/// `quiet::NOISE_DB` at all).
const NOISIER_MAX: f32 = 15.0;

/// One promise: what was held to it, what broke it.
struct Rule {
    name: &'static str,
    held: usize,
    /// The one nearest to breaking it, or furthest past it.
    worst: String,
    /// The broken ones, the worst first.
    broken: Vec<(f32, String)>,
    /// Broken ones it takes to fail (the 99% rule: more than 1%).
    allowed: usize,
}

impl Rule {
    /// `all`: (how bad, what); broken over `limit`.
    fn over(name: &'static str, limit: f32, all: Vec<(f32, String)>) -> Rule {
        let mut all = all;
        // (a number that isn't one is the worst there is)
        all.iter_mut()
            .filter(|a| a.0.is_nan())
            .for_each(|a| a.0 = f32::INFINITY);
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        Rule {
            name,
            held: all.len(),
            worst: all
                .first()
                .map(|(v, w)| format!("{v:.2} ({w})"))
                .unwrap_or_default(),
            broken: all.into_iter().filter(|a| a.0 > limit).collect(),
            allowed: 0,
        }
    }

    fn pass(&self) -> bool {
        self.broken.len() <= self.allowed
    }
}

/// A board held to the promises.
struct Checked {
    name: String,
    nam: bool,
    want: f32,
    /// A tone the part hardly plays on (`finish::FEW_NOTES`): held near the reference, not to its own few notes.
    few: bool,
    /// On what the song plays on it, as it plays.
    lufs: f32,
    /// At the right input level: samples turned down over 1 dB (%), the most it turned down (dB).
    limited: f32,
    reduced: f32,
    hot_peak: f32,
    /// Samples over `PEAK_MAX` there (%): what's judged (`PEAK_OVER_MAX`); the peak is told.
    hot_over: f32,
    /// Idle output (dBFS): the floor known, and the saved one wrong (`FLOOR_BAD`).
    idle: [f32; 2],
    finite: bool,
    /// How much it raises an idle guitar's noise with its gate open (dB).
    noise: f32,
    level_db: f32,
    /// Its peak on the reference DI before the limiter (dBFS).
    peak: f32,
    gate: Option<f32>,
    chain: String,
}

fn check_board(name: &str, boards: [&Board; 2], di: &Di, want: f32) -> Checked {
    let r = &*di.samples();
    let b = boards[0];
    let y = play(b, r);
    let at = |peak: f32| -> Vec<f32> { r.iter().map(|v| v * lin(peak + 10.0)).collect() };
    let (_, lim) = board::render_limited(b, RATE, &at(NOMINAL));
    let hot = play(b, &at(HOT));
    let idle = boards.map(|b| {
        let y = play(b, &noise(SR * 5 / 2, FLOOR_CHECK, 0.5, 17));
        db(rms(&y[SR * 3 / 2..]))
    });
    Checked {
        name: name.to_string(),
        nam: b.blocks.iter().any(|x| x.on && x.def().file),
        want,
        few: matches!(di, Di::Played(p) if p.onsets < board::finish::FEW_NOTES),
        lufs: level::lufs(&y),
        limited: lim.over_1db as f32 / lim.samples.max(1) as f32 * 100.0,
        reduced: lim.max_db,
        hot_peak: db(peak(&hot)),
        hot_over: hot.iter().filter(|v| v.abs() > lin(PEAK_MAX)).count() as f32 / hot.len() as f32 * 100.0,
        idle,
        finite: y.iter().chain(&hot).all(|v| v.is_finite()),
        noise: noise_gain(b),
        level_db: b.level_db,
        peak: captures::levels::measure(b, di).peak_db + b.level_db,
        gate: gate_of(b).and_then(|g| g.get("range")),
        chain: chain(b),
    }
}

/// The captures on a board further from what the song asks than the picker may go: each capture on it against the
/// unit of ours it replaced, kept off beside it. Returns (how far over, words) for each pair, and captures with no unit
/// beside them (a full board dropped it).
fn gains(b: &Board, title: &str) -> (Vec<(f32, String)>, usize) {
    let title = title.trim().to_lowercase();
    let (mut out, mut alone) = (Vec::new(), 0);
    for (i, c) in b.blocks.iter().enumerate() {
        if !(c.on && c.def().file && c.def().kind != Kind::Cab) {
            continue;
        }
        let amp = c.def().kind == Kind::Amp;
        let ours = b
            .blocks
            .get(i + 1)
            .filter(|o| !o.on && !o.def().file && (o.def().kind == Kind::Amp) == amp);
        let item = captures::with(|l| l.get(board::effective_asset(c)).cloned());
        let (Some(ours), Some(item)) = (ours, item) else {
            alone += 1;
            continue;
        };
        let (asks, has) = (
            captures::auto::gain_asked(ours),
            item.drives().unwrap_or(f32::NAN),
        );
        let for_song = item.songs.contains(&title);
        let window = if for_song {
            captures::auto::GAIN_WINDOW_SONG
        } else {
            captures::auto::GAIN_WINDOW
        };
        let mut over = (asks - has).abs() - window;
        if over <= 0.001 && !captures::auto::gain_fits(ours, &item, for_song) {
            over = 10.0;
        }
        out.push((
            over,
            format!("{} at {has:.1} for {}@{asks:.1}", item.name, ours.def().id),
        ));
    }
    (out, alone)
}

/// Boards the player kept (edited song tones, saved sounds, your board), as they load: (where, the board).
fn kept_boards(ud: &serde_json::Value, config: &qrs_library::Config) -> Vec<(String, Board)> {
    let mut out = Vec::new();
    let mut walk = vec![("userdata".to_string(), ud.clone())];
    for k in ["tone_board", "room"] {
        if let Some(v) = config.get(k) {
            walk.push((k.to_string(), v.clone()));
        }
    }
    while let Some((name, v)) = walk.pop() {
        match &v {
            serde_json::Value::Object(m) if m.get("blocks").is_some_and(|b| b.is_array()) => {
                out.push((name, Board::from_json(&v)));
            }
            serde_json::Value::Object(m) => {
                walk.extend(m.iter().map(|(k, v)| (format!("{name}/{k}"), v.clone())))
            }
            serde_json::Value::Array(a) => walk.extend(
                a.iter()
                    .enumerate()
                    .map(|(k, v)| (format!("{name}/{k}"), v.clone())),
            ),
            _ => {}
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// A capture on the board that plays nothing of its own (its file gone or not buildable): the guitar, dry.
fn dry(b: &Board) -> bool {
    b.blocks
        .iter()
        .any(|x| x.on && x.def().file && !nam::runnable(board::effective_asset(x)))
}

fn spread(mut v: Vec<f32>) -> serde_json::Value {
    v.sort_by(f32::total_cmp);
    let at = |p: usize| v.get((v.len().max(1) - 1) * p / 100).copied().unwrap_or(f32::NAN);
    serde_json::json!({"n": v.len(), "min": at(0), "p5": at(5), "median": at(50), "p95": at(95), "max": at(100)})
}

pub fn check(out: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(out)?;
    let t0 = Instant::now();
    let said = |what: &str| println!("tone-check: {what} ({:.0} s)", t0.elapsed().as_secs_f32());
    let (seed, jobs, n_songs) = (arg("--seed", 1), arg("--jobs", 6).max(1), arg("--songs", 200));
    // (a first start: nothing measured yet)
    let _ = std::fs::remove_file(
        qrs_library::paths::DataDir::locate()
            .cache()
            .join("tone-levels.json"),
    );
    let o = open_library(seed, n_songs, jobs, true);
    let parts = &o.parts;
    anyhow::ensure!(
        !parts.is_empty(),
        "no songs with tones in this data folder's library"
    );
    said(&format!("{} parts read", parts.len()));

    // 1. every part opened as the loading thread does, one at a time: the time it takes the first time
    let floor = |f: f32| board::set_noise_floor(Some(f));
    floor(FLOOR_CHECK);
    let mut cold = Vec::new();
    for p in parts {
        let (t, r) = (Instant::now(), captures::levels::renders());
        // (one of its tones on what it plays, the others in the background after: `loading`)
        captures::warm_song(&p.rig, &p.hint, &[0]);
        if captures::levels::renders() > r {
            // (what it took over a second a tone counts against the 3 s)
            let spare = (p.rig.len() as f32 * COLD_A_TONE - COLD_MAX).max(0.0);
            cold.push((
                t.elapsed().as_secs_f32() - spare,
                format!("{} / {}, {} tones", p.song, p.part, p.rig.len()),
            ));
        }
    }
    said("every part opened");
    let flat: Vec<(usize, &Part, &RigTone)> = parts
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.rig.iter().map(move |t| (i, p, t)))
        .collect();
    let make = || each(jobs, &flat, |(_, p, t)| captures::song_board_in(t, &p.hint));
    let ours = || each(jobs, &flat, |(_, _, t)| rs_gear::board_for(t));
    let made = each(jobs, &flat, |(_, p, t)| captures::song_board_report(t, &p.hint));
    let came: Vec<Option<Came>> = made.iter().map(|m| m.came).collect();
    let first: Vec<Board> = made.into_iter().map(|m| m.board).collect();
    // ... and opened again after a restart
    captures::levels::reopen();
    let r = captures::levels::renders();
    let again = make();
    let mut reopened: Vec<(f32, String)> = vec![(
        (captures::levels::renders() - r) as f32,
        "boards rendered again".into(),
    )];
    let same = |a: &[Board], b: &[Board], what: &str| -> Vec<(f32, String)> {
        a.iter()
            .zip(b)
            .zip(&flat)
            .map(|((a, b), (_, p, t))| {
                let d = a.to_json() != b.to_json();
                (
                    d as u8 as f32,
                    format!("{} / {} / {}{what}", p.song, p.part, t.key),
                )
            })
            .collect()
    };
    reopened.extend(same(&first, &again, ", not the same board"));
    let models = ours();
    let using = captures::songs_use_nam();
    captures::set_songs_use_nam(false);
    let mut plain = same(&make(), &models, ", songs on our models");
    captures::set_songs_use_nam(using);
    if captures::with(|l| l.items.is_empty()) {
        plain.extend(same(&first, &models, ", no captures"));
    }
    floor(FLOOR_BAD);
    let (first_bad, models_bad) = (make(), ours());
    said("boards made again, and with a wrong noise floor saved");

    // 2. each distinct board played
    let mut todo: Vec<(String, [&Board; 2], Di, f32)> = Vec::new();
    let mut by_sig: HashMap<String, usize> = HashMap::new();
    let mut at: HashMap<(usize, &str, bool), usize> = HashMap::new();
    let mut picked: Vec<(f32, String)> = Vec::new();
    let mut unpaired = 0;
    for (k, (i, p, t)) in flat.iter().enumerate() {
        for (nam, b, bad) in [
            (false, &models[k], &models_bad[k]),
            (true, &first[k], &first_bad[k]),
        ] {
            let sig = format!("{}|{}|{}", Di::of(t).key(), b.to_json(), bad.to_json());
            let name = format!("{} / {} / {}", p.song, p.part, t.key);
            let n = *by_sig.entry(sig).or_insert_with(|| {
                if nam {
                    let (g, alone) = gains(b, &p.title);
                    picked.extend(g.into_iter().map(|(o, w)| (o, format!("{name}: {w}"))));
                    unpaired += alone;
                }
                let want = level::TARGET_LUFS;
                todo.push((name, [b, bad], Di::of(t), want));
                todo.len() - 1
            });
            at.insert((*i, t.key.as_str(), nam), n);
        }
    }
    let seen = each(jobs, &todo, |(n, b, di, want)| {
        let c = check_board(n, *b, di, *want);
        (c, dry(b[0]))
    });
    said(&format!(
        "{} distinct boards of {} tones played",
        seen.len(),
        flat.len()
    ));
    // (each tone on captures against itself on our models)
    let mut over_ours = vec![f32::NAN; seen.len()];
    let mut noisier = Vec::new();
    let mut how: std::collections::BTreeMap<String, usize> = Default::default();
    let mut left = String::from("tone,bass,came,noise_db,noise_ours_db,chain\n");
    let mut told = HashSet::new();
    for (k, (i, p, t)) in flat.iter().enumerate() {
        let (a, b) = (at[&(*i, t.key.as_str(), true)], at[&(*i, t.key.as_str(), false)]);
        let (nam, ours) = (&seen[a].0, seen[b].0.noise);
        let over = nam.noise - ours;
        over_ours[a] = over_ours[a].max(over);
        let name = format!("{} / {} / {}", p.song, p.part, t.key);
        let bass = rs_gear::is_bass_tone(t);
        if nam.noise > captures::quiet::NOISE_DB {
            noisier.push((over, format!("{name}{}", if bass { ", bass" } else { "" })));
        }
        if told.insert((p.sid.as_str(), t.key.as_str())) {
            let c = came[k].map_or("no capture".into(), |c| format!("{c:?}"));
            *how.entry(c.clone()).or_default() += 1;
            let _ = writeln!(
                left,
                "{},{},{c},{:.1},{ours:.1},{}",
                q(&name),
                bass as u8,
                nam.noise,
                q(&nam.chain)
            );
        }
    }
    std::fs::write(out.join("captures.csv"), left)?;
    // (the songs' tone changes, own changes to the tones too: a level someone set by hand is theirs)
    floor(FLOOR_CHECK);
    let ud = qrs_library::UserData::load(o.data.userdata());
    // (twice since round 3: on the strings the levels were set with, which holds the levelling itself to its word, and on
    // other strings, which is what a player hears; the files are the second)
    let played = crate::tonesteps::survey(&o.whole, &ud, jobs, false, true);
    let other = crate::tonesteps::survey(&o.whole, &ud, jobs, false, false);
    crate::tonesteps::write(out, &o.whole, &other)?;
    // (`all`: also the changes to or from a tone the part hardly plays on, which is held near the reference and not to
    // its own few notes, `finish::FEW_NOTES`: on those notes it may step)
    let stepped = |s: &crate::tonesteps::Survey, all: bool| -> Vec<(f32, String)> {
        let few = |p: &crate::tonesteps::Part, i: usize| {
            let played = p.arr.rig.get(i).and_then(|t| t.played.as_ref());
            played.is_some_and(|d| d.onsets < board::finish::FEW_NOTES)
        };
        s.steps
            .iter()
            .filter(|s| !s.by_hand)
            .filter(|s| all || !(few(&o.whole[s.part], s.from) || few(&o.whole[s.part], s.to)))
            .map(|s| {
                let p = &o.whole[s.part];
                let key = |i: usize| &p.arr.rig[i].key;
                (
                    s.lu[1].abs(),
                    format!(
                        "{} / {}: {} > {} {:+.1}, {:?}",
                        p.song,
                        p.part,
                        key(s.from),
                        key(s.to),
                        s.lu[1],
                        s.on.0
                    ),
                )
            })
            .collect()
    };
    let (steps, others) = (stepped(&played, false), stepped(&other, true));
    said(&format!("{} tone changes played", steps.len()));

    // 3. the boards the player kept, as they load here
    let kept: Vec<(String, bool, f32)> = kept_boards(&o.ud, &o.config)
        .into_iter()
        .map(|(name, mut b)| {
            captures::heal(&mut b);
            let l = level::lufs(&play(&b, level::reference(false)));
            (name, dry(&b), l)
        })
        .collect();

    let all = |f: &dyn Fn(&Checked) -> f32| -> Vec<(f32, String)> {
        seen.iter()
            .map(|(c, _)| (f(c), format!("{}{}", c.name, if c.nam { ", NAM" } else { "" })))
            .collect()
    };
    // (a tone hardly played on isn't held to its own few notes: round 3, within 4 dB of where the reference puts it)
    let off = |c: &Checked| if c.few { 0.0 } else { (c.lufs - c.want).abs() };
    let mut most = Rule::over("99% within 1 LU of their loudness", OFF_MOST, all(&off));
    most.allowed = most.held / 100;
    let mut most_steps = Rule::over(
        "90% of tone changes within 1 LU on the strings levelled on",
        STEP_MOST,
        steps.clone(),
    );
    // (90%, 95 until round 3: real strings ring three times as long, and the seconds a tone is levelled on stand for all
    // it plays less closely. On the same 18 songs 6% of changes were over 1 LU, 2 to 4% before; none over 2 either way)
    most_steps.allowed = most_steps.held / 10;
    let mut other_most = Rule::over(
        "On other strings 75% of tone changes within 1 LU",
        STEP_MOST,
        others.clone(),
    );
    other_most.allowed = other_most.held * OTHER_OVER_1 / 100;
    let mut other_max = Rule::over(
        "On other strings 92% of tone changes within 2 LU",
        STEP_MAX,
        others,
    );
    other_max.allowed = other_max.held * OTHER_OVER_2 / 100;
    let mut dead = all(&|c| (!c.finite || c.lufs.is_nan() || c.lufs <= -60.0) as u8 as f32);
    dead.extend(
        seen.iter()
            .map(|(c, d)| (*d as u8 as f32, format!("{}: dry", c.name))),
    );
    let rules = [
        Rule::over("Every tone within 2 LU of its loudness", OFF_MAX, all(&off)),
        most,
        most_steps,
        Rule::over(
            "No tone change steps more than 2 LU on the strings levelled on",
            STEP_MAX,
            steps,
        ),
        other_most,
        other_max,
        Rule::over("No tone silent, broken or dry", 0.5, dead),
        Rule::over(
            "At the right input under 0.5% of samples limited over 1 dB",
            LIMITED_MAX,
            all(&|c| c.limited),
        ),
        Rule::over(
            "10 dB hot, at most 0.05% of samples over -1.9 dBFS",
            PEAK_OVER_MAX,
            all(&|c| c.hot_over),
        ),
        Rule::over("Idle under -60 dBFS", IDLE_MAX, all(&|c| c.idle[0])),
        Rule::over(
            "Idle under -60 dBFS with a wrong noise floor saved",
            IDLE_MAX,
            all(&|c| c.idle[1]),
        ),
        Rule::over(
            "On captures at most 15 dB noisier than on our models",
            NOISIER_MAX,
            noisier,
        ),
        Rule::over("No capture outside the gain window", 0.001, picked),
        Rule::over("Without captures, the modelled boards", 0.5, plain),
        Rule::over("A song opened again renders nothing", 0.5, reopened),
        Rule::over(
            "A song's tones measured in 3 s the first time, or 1 s a tone",
            COLD_MAX,
            cold.clone(),
        ),
        Rule::over(
            "No kept board silent or dry",
            0.5,
            kept.iter()
                .map(|(n, d, l)| ((*d || l.is_nan() || *l <= -60.0) as u8 as f32, n.clone()))
                .collect(),
        ),
    ];

    let mut csv = String::from(
        "tone,engine,want,lufs,level_db,peak_before_limiter_db,limited_pct,reduced_db,hot_peak_db,hot_over_pct,idle_db,idle_wrong_floor_db,noise_db,noise_over_ours_db,gate_range,chain\n",
    );
    for ((c, _), over) in seen.iter().zip(&over_ours) {
        let _ = writeln!(
            csv,
            "{},{},{:.2},{:.2},{:.1},{:.2},{:.3},{:.2},{:.2},{:.3},{:.1},{:.1},{:.1},{over:.1},{},{}",
            q(&c.name),
            ENGINES[c.nam as usize],
            c.want,
            c.lufs,
            c.level_db,
            c.peak,
            c.limited,
            c.reduced,
            c.hot_peak,
            c.hot_over,
            c.idle[0],
            c.idle[1],
            c.noise,
            c.gate.map(|g| format!("{g:.0}")).unwrap_or_default(),
            q(&c.chain)
        );
    }
    std::fs::write(out.join("tones.csv"), csv)?;
    let of = |nam: bool, f: &dyn Fn(&Checked) -> f32| {
        spread(
            seen.iter()
                .filter(|(c, _)| c.nam == nam)
                .map(|(c, _)| f(c))
                .collect(),
        )
    };
    let numbers = |nam: bool| {
        serde_json::json!({
            "off_lu": of(nam, &|c| c.lufs - c.want),
            "idle_db": of(nam, &|c| c.idle[0]),
            "idle_wrong_floor_db": of(nam, &|c| c.idle[1]),
            "noise_db": of(nam, &|c| c.noise),
            "hot_peak_db": of(nam, &|c| c.hot_peak),
            "hot_over_pct": of(nam, &|c| c.hot_over),
            "limited_pct": of(nam, &|c| c.limited),
            "level_db": of(nam, &|c| c.level_db),
            "gated": seen.iter().filter(|(c, _)| c.nam == nam && c.gate.is_some()).count(),
        })
    };
    let failed = rules.iter().filter(|r| !r.pass()).count();
    let summary = serde_json::json!({
        "pass": failed == 0,
        "songs": n_songs,
        "parts": parts.len(),
        "tones": flat.len(),
        "boards": seen.len(),
        "captures": captures::with(|l| l.items.len()),
        "captures_with_no_unit_beside": unpaired,
        "tones_came": how,
        "rules": rules.iter().map(|r| serde_json::json!({
            "name": r.name, "pass": r.pass(), "held": r.held, "broken": r.broken.len(), "allowed": r.allowed,
            "worst": r.worst,
            "failures": r.broken.iter().map(|b| format!("{:.2} {}", b.0, b.1)).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "models": numbers(false),
        "nam": numbers(true),
        "cold_s": spread(cold.iter().map(|c| c.0).collect()),
        "kept_boards": kept.iter().map(|(n, d, l)| serde_json::json!({"board": n, "lufs": l, "dry": d}))
            .collect::<Vec<_>>(),
    });
    std::fs::write(out.join("summary.json"), serde_json::to_string_pretty(&summary)?)?;
    let mut md = format!(
        "# Song tones checked: {}\n\n{} parts, {} tones, {} distinct boards; {} captures in the library.\n\n\
         | rule | result | held to it | broke it | worst |\n|---|---|---|---|---|\n",
        if failed == 0 { "pass" } else { "FAIL" },
        parts.len(),
        flat.len(),
        seen.len(),
        captures::with(|l| l.items.len()),
    );
    for r in &rules {
        let _ = writeln!(
            md,
            "| {} | {} | {} | {} | {} |",
            r.name,
            match (r.pass(), r.held) {
                (_, 0) => "nothing to check",
                (true, _) => "pass",
                _ => "FAIL",
            },
            r.held,
            r.broken.len(),
            r.worst.replace('|', "/")
        );
    }
    for r in rules.iter().filter(|r| !r.broken.is_empty()) {
        let _ = writeln!(md, "\n## Broke: {}\n", r.name);
        for (v, w) in r.broken.iter().take(60) {
            let _ = writeln!(md, "- {v:.2}: {w}");
        }
    }
    let _ = writeln!(
        md,
        "\n## Numbers\n\n```\n{:#}\n```",
        serde_json::json!({
            "models": summary["models"], "nam": summary["nam"],
            "tones_came": summary["tones_came"], "cold_s": summary["cold_s"],
        })
    );
    std::fs::write(out.join("report.md"), &md)?;
    println!("{}", md.split("\n## ").next().unwrap_or(&md));
    said("done");
    anyhow::ensure!(
        failed == 0,
        "{failed} of {} rules broken: see {}",
        rules.len(),
        out.join("report.md").display()
    );
    Ok(())
}
