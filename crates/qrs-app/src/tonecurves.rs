//! How loud every song tone is against how hard it's picked, on real strings (P61 round 3): `quickrs --tone-curves DIR
//! [--strings FOLDER ...] [--takes FOLDER] [--gains "-6,-3,0,3"] [--secs 40] [--vel-seed N]` and `--tone-steps`' own
//! choice of songs (`--songs`, `--seed`, `--also`, `--artist`, `--part`). New code; dev builds only.
//!
//! `--tone-steps` plays the chart on the strings the levels are set with, so it can't see what real strings do (the round 3
//! review: 98% of changes within 1 LU on those, 47% on recorded ones). Here each tone also plays the same notes on recorded
//! single notes (`--strings`: a folder of mono 48 kHz WAVs named `<string>-<fret>.wav`, string 1 the high E, as EGFxSet
//! lays its clean DI notes out) and on whole recorded takes (`--takes`: any dry guitar WAVs, each brought to hard strums
//! at -12 dBFS). Nobody's recordings are in the repo: the folders are the caller's.
//!
//! `curves.csv`: one line for a tone, a DI and a picking strength: the board's loudness at its level 0 (`lufs0`), and as it
//! plays (`heard`, its level and limiter on). `ex`: the seconds it's levelled on; `gen`: more of the part on the same
//! generated strings; `s:<folder>`: on recorded notes; `t:<file>`: a take; `ref`, `refo`: the reference, and as it was before
//! round 3; `exo`, `geno`: `ex` and `gen` on the strings of before.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use qrs_audio::board::{self, level, played};
use qrs_formats::model::Techs;
use qrs_formats::rig::Played;
use qrs_library::UserData;

use crate::captures;
use crate::pedalboard::SongRig;
use crate::tonesteps::On;

const RATE: u32 = 48000;

/// A mono WAV (16 or 24 bit, or float) at 48 kHz: its loudest channel.
pub fn read_wav(path: &Path) -> Option<Vec<f32>> {
    let d = std::fs::read(path).ok()?;
    if d.len() < 12 || &d[..4] != b"RIFF" || &d[8..12] != b"WAVE" {
        return None;
    }
    let (mut pos, mut rate, mut ch, mut bits, mut float) = (12, 0u32, 0usize, 0usize, false);
    while pos + 8 <= d.len() {
        let size = u32::from_le_bytes(d[pos + 4..pos + 8].try_into().ok()?) as usize;
        let body = &d[pos + 8..(pos + 8 + size).min(d.len())];
        if &d[pos..pos + 4] == b"fmt " && body.len() >= 16 {
            float = u16::from_le_bytes([body[0], body[1]]) == 3;
            ch = u16::from_le_bytes([body[2], body[3]]) as usize;
            rate = u32::from_le_bytes(body[4..8].try_into().ok()?);
            bits = u16::from_le_bytes([body[14], body[15]]) as usize;
        } else if &d[pos..pos + 4] == b"data" {
            if rate != RATE || ch == 0 {
                return None;
            }
            let by = bits / 8;
            let all: Vec<f32> = body
                .chunks_exact(by)
                .map(|b| match (by, float) {
                    (2, _) => i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0,
                    (3, _) => (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0,
                    (4, true) => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                    (4, false) => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
                    _ => 0.0,
                })
                .collect();
            let power = |c: usize| all.iter().skip(c).step_by(ch).map(|v| v * v).sum::<f32>();
            let live = (0..ch).max_by(|a, b| power(*a).total_cmp(&power(*b)))?;
            return Some(all.into_iter().skip(live).step_by(ch).collect());
        }
        pos += 8 + size + (size & 1);
    }
    None
}

/// Recorded single notes of one guitar, by (string from the low E, fret).
pub struct Strings {
    pub name: String,
    notes: HashMap<(usize, i32), Vec<f32>>,
    /// What puts its strummed E chord's peak at the generated strings' (-10 dBFS).
    gain: f32,
}

const STD: [i32; 6] = [40, 45, 50, 55, 59, 64];

struct Rng(u64);
impl Rng {
    fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    /// About normal, sd 1.
    fn normal(&mut self) -> f64 {
        (0..12).map(|_| self.uniform()).sum::<f64>() - 6.0
    }
}

impl Strings {
    pub fn open(dir: &Path) -> Option<Strings> {
        let mut notes = HashMap::new();
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            let p = e.path();
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
            let Some((s, f)) = stem.split_once('-') else {
                continue;
            };
            let (Ok(s), Ok(f)) = (s.parse::<usize>(), f.parse::<i32>()) else {
                continue;
            };
            if !(1..=6).contains(&s) {
                continue;
            }
            let Some(x) = read_wav(&p) else { continue };
            // (from just before its attack)
            let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            let at = x.iter().position(|v| v.abs() > 0.1 * peak).unwrap_or(0);
            notes.insert((6 - s, f), x[at.saturating_sub(96)..].to_vec());
        }
        if notes.len() < 20 {
            return None;
        }
        let name = dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("strings")
            .to_string();
        let mut s = Strings {
            name,
            notes,
            gain: 1.0,
        };
        let chord = Played {
            onsets: 6,
            bass: false,
            opens: STD.to_vec(),
            seconds: 2.0,
            notes: [0, 2, 2, 1, 0, 0]
                .iter()
                .enumerate()
                .map(|(i, f)| qrs_formats::rig::PlayedNote {
                    t: 0.0,
                    string: i as i32,
                    fret: *f,
                    sus: 1.0,
                    tech: Techs::NONE,
                    in_chord: true,
                })
                .collect(),
        };
        let x = s.play(&chord, 0, 0.0);
        s.gain = 0.316 / x.iter().fold(1e-6f32, |m, v| m.max(v.abs()));
        Some(s)
    }

    /// The recorded note at a pitch, on the string nearest `string` that has it (else the nearest pitch, resampled).
    fn note(&self, midi: i32, string: usize) -> std::borrow::Cow<'_, [f32]> {
        let mut by: Vec<usize> = (0..6).collect();
        by.sort_by_key(|s| s.abs_diff(string.min(5)));
        for d in by {
            if let Some(x) = self.notes.get(&(d, midi - STD[d])) {
                return x.as_slice().into();
            }
        }
        let near = midi.clamp(40, 86);
        if near == midi {
            return Vec::new().into();
        }
        let x = self.note(near, if near < 45 { 0 } else { 5 });
        let r = 2f64.powf((midi - near) as f64 / 12.0);
        let n = (x.len().saturating_sub(1) as f64 / r) as usize;
        (0..n)
            .map(|i| {
                let p = i as f64 * r;
                let (k, f) = (p as usize, p.fract() as f32);
                x[k] + (x[k + 1] - x[k]) * f
            })
            .collect::<Vec<f32>>()
            .into()
    }

    /// `p` on these strings: every note picked `vel_db` (sd) apart, legato softer, accents harder, mutes short and dark.
    pub fn play(&self, p: &Played, seed: u64, vel_db: f64) -> Vec<f32> {
        let mut rng = Rng(0x2545_f491_4f6c_dd1d ^ (seed + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut out = vec![0.0f32; (p.seconds * RATE as f64) as usize];
        for n in &p.notes {
            if n.fret < 0 || n.string < 0 || n.string as usize >= p.opens.len() {
                continue;
            }
            let x = self.note(p.opens[n.string as usize] + n.fret, n.string as usize);
            let len = if n.sus > 0.05 { n.sus + 0.12 } else { 0.4 };
            let mut g = if n.in_chord { 0.7 } else { 1.0 };
            if n.tech.has(Techs::HAMMER_ON) || n.tech.has(Techs::PULL_OFF) || n.tech.has(Techs::TAP) {
                g *= 0.6;
            }
            if n.tech.has(Techs::ACCENT) {
                g *= 1.3;
            }
            g *= 10f64.powf(rng.normal() * vel_db / 20.0);
            let m = ((len * RATE as f64) as usize).min(x.len());
            let mut y: Vec<f32> = x[..m].iter().map(|v| v * g as f32 * self.gain).collect();
            if n.tech.has(Techs::FRET_HAND_MUTE) {
                for (i, v) in y.iter_mut().enumerate() {
                    *v *= 0.6 * (-(i as f32 / RATE as f32) / 0.02).exp();
                }
            } else if n.tech.has(Techs::PALM_MUTE) {
                let a = 1.0 - (-std::f32::consts::TAU * 1200.0 / RATE as f32).exp();
                let mut low = 0.0;
                for (i, v) in y.iter_mut().enumerate() {
                    low += a * (*v * (-(i as f32 / RATE as f32) / 0.08).exp() - low);
                    *v = low;
                }
            } else if n.tech.has(Techs::TREMOLO) {
                let k = (0.09 * RATE as f64) as usize;
                let hit: Vec<f32> = x[..k.min(x.len())].to_vec();
                let mut i = 0;
                while i < m && !hit.is_empty() {
                    let g = g * 10f64.powf(rng.normal() * vel_db / 20.0);
                    for (j, v) in hit.iter().enumerate().take(m - i) {
                        y[i + j] = v * g as f32 * self.gain;
                    }
                    i += hit.len();
                }
            }
            let q = y.len().min(960);
            let end = y.len();
            for (i, v) in y[end - q..].iter_mut().enumerate() {
                *v *= 1.0 - i as f32 / q as f32;
            }
            let at = ((n.t + if n.in_chord { n.string as f64 * 0.008 } else { 0.0 }) * RATE as f64) as usize;
            for (o, v) in out.iter_mut().skip(at).zip(&y) {
                *o += v;
            }
        }
        out
    }
}

/// A careless player's go at `p` (`--bad`): about 15% of the notes missed and 15% a fret or two off.
fn careless(p: &Played, seed: u64) -> Played {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ (seed + 7).wrapping_mul(0x2545_f491_4f6c_dd1d));
    let mut q = p.clone();
    q.notes = p
        .notes
        .iter()
        .filter_map(|n| {
            let u = rng.uniform();
            let mut n = *n;
            if u < 0.15 {
                return None;
            } else if u < 0.30 {
                let by = if rng.uniform() < 0.5 { 1 } else { 2 };
                n.fret = (n.fret + if rng.uniform() < 0.5 { -by } else { by }).max(0);
            }
            Some(n)
        })
        .collect();
    q
}

/// A noisy input (`--bad`): mains hum at about -46 dBFS and hiss at about -56 under the playing.
fn noisy(x: &[f32], seed: u64) -> Vec<f32> {
    let mut rng = Rng(0x1234_5678_9abc_def1 ^ (seed + 3).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    x.iter()
        .enumerate()
        .map(|(i, v)| {
            let t = i as f32 / RATE as f32 * std::f32::consts::TAU * 50.0;
            v + 0.005 * (t.sin() + 0.6 * (2.0 * t).sin() + 0.4 * (3.0 * t).sin())
                + 0.0016 * rng.normal() as f32
        })
        .collect()
}

/// `p` on the strings tones were levelled on until round 3 (the synth's own voice), for comparing.
fn old_strings(p: &Played) -> Vec<f32> {
    use qrs_audio::synth::{self, SynthNote};
    let of = |n: &qrs_formats::rig::PlayedNote| SynthNote {
        t: n.t,
        string: n.string,
        fret: n.fret,
        sus: n.sus,
        tech: n.tech,
        slide_to: -1,
        bend: 0.0,
        in_chord: n.in_chord,
    };
    static SCALE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    let g = *SCALE.get_or_init(|| {
        let n: Vec<SynthNote> = [0, 2, 2, 1, 0, 0]
            .iter()
            .enumerate()
            .map(|(i, f)| SynthNote {
                t: 0.0,
                string: i as i32,
                fret: *f,
                sus: 0.5,
                tech: Techs::NONE,
                slide_to: -1,
                bend: 0.0,
                in_chord: true,
            })
            .collect();
        let x = synth::dry_mono(&n, &STD, 1.0, false, RATE);
        0.316 / x.iter().fold(1e-6f32, |m, v| m.max(v.abs()))
    });
    let notes: Vec<SynthNote> = p.notes.iter().map(of).collect();
    let mut x = synth::dry_mono(&notes, &p.opens, p.seconds, p.bass, RATE);
    x.iter_mut().for_each(|v| *v *= g);
    x
}

/// The 90th percentile of a take's 100 ms peaks while it plays (dBFS).
pub fn p90_db(x: &[f32]) -> f32 {
    let mut pk: Vec<f32> = x
        .chunks_exact(RATE as usize / 10)
        .map(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs())))
        .collect();
    let most = pk.iter().fold(0.0f32, |m, v| m.max(*v));
    pk.retain(|v| *v > (most * 0.01).max(1e-5));
    if pk.is_empty() {
        return -120.0;
    }
    pk.sort_by(f32::total_cmp);
    20.0 * pk[(pk.len() - 1) * 9 / 10].log10()
}

/// `--takes`: up to `secs` seconds from the middle of every WAV in the folder, hard strums at -12 dBFS.
fn takes(dir: &Path, secs: f64) -> Vec<(String, Vec<f32>)> {
    let mut v = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    for p in files {
        let Some(x) = read_wav(&p) else { continue };
        let g = 10f32.powf((-12.0 - p90_db(&x)) / 20.0);
        let n = ((secs * RATE as f64) as usize).min(x.len());
        let from = (x.len() - n) / 2;
        let mut y: Vec<f32> = x[from..from + n].iter().map(|v| v * g).collect();
        let fade = 480.min(y.len());
        let end = y.len();
        for i in 0..fade {
            let w = i as f32 / fade as f32;
            y[i] *= w;
            y[end - 1 - i] *= w;
        }
        let name = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("take")
            .to_string();
        v.push((name, y));
    }
    v
}

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "'"))
}

pub fn list(name: &str) -> Vec<String> {
    let v: Vec<String> = std::env::args().collect();
    v.iter()
        .enumerate()
        .filter(|(_, a)| *a == name)
        .filter_map(|(i, _)| v.get(i + 1).cloned())
        .collect()
}

pub fn run(out: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(out)?;
    let t0 = std::time::Instant::now();
    let (o, jobs) = super::tonemeasure::for_steps();
    let ud = UserData::load(o.data.userdata());
    let none = UserData::default();
    let strings: Vec<Strings> = list("--strings")
        .iter()
        .filter_map(|d| Strings::open(Path::new(d)))
        .collect();
    let num = |n: &str, d: f64| list(n).first().and_then(|s| s.parse().ok()).unwrap_or(d);
    let secs = num("--secs", 40.0);
    let seed = num("--vel-seed", 1.0) as u64;
    let vel = num("--vel", 1.5);
    // (`--plays "1,2,3,4"`: every recorded string set played that many times, each with its own picking: `s:<folder>#<n>`;
    // `--bad`: also a careless go (`w:`) and a noisy input (`n:`) for each, at normal strength)
    let plays: Vec<u64> = list("--plays")
        .first()
        .map(|s| s.split(',').filter_map(|g| g.trim().parse().ok()).collect())
        .unwrap_or_default();
    let bad = std::env::args().any(|a| a == "--bad");
    let takes: Vec<(String, Vec<f32>)> = list("--takes")
        .iter()
        .flat_map(|d| takes(Path::new(d), 8.0))
        .collect();
    let gains: Vec<f32> = list("--gains")
        .first()
        .map(|s| s.split(',').filter_map(|g| g.trim().parse().ok()).collect())
        .unwrap_or_else(|| vec![-6.0, -3.0, 0.0, 3.0]);
    let models = std::env::args().any(|a| a == "--models");
    let no_bass = std::env::args().any(|a| a == "--no-bass");
    println!(
        "{} string sets, {} takes, gains {gains:?}",
        strings.len(),
        takes.len()
    );
    let using = captures::songs_use_nam();
    let mut csv = String::from(
        "song,part,bass,tone,index,on,edited,by_hand,level_db,onsets,changes,di,gain_db,dry_lufs,dry_p90,lufs0,heard,peak0,chain,volume_db,few,lim_over1,lim_over3,lim_max,lim_p99,lim_longest,lim_lost,lim_err_db\n",
    );
    let mut ons = vec![On::Captures, On::Kept];
    if models {
        ons.insert(0, On::Models);
    }
    for on in ons {
        captures::set_songs_use_nam(using && on != On::Models);
        let ud = if on == On::Kept { &ud } else { &none };
        let todo: Vec<&crate::tonesteps::Part> = o
            .whole
            .iter()
            .filter(|p| !p.arr.tones.is_empty() && p.arr.rig.len() > 1 && !(no_bass && p.arr.is_bass))
            .collect();
        let rows = super::tonemeasure::each(1, &todo, |p| {
            let mut s = String::new();
            let Some(rig) = SongRig::measured(&p.arr, &p.sid, &p.key, ud) else {
                return s;
            };
            if on == On::Kept && rig.tones.iter().all(|t| !t.edited && t.sound.is_none()) {
                return s;
            }
            // (the changes of the part, as "0>1 1>0")
            let seq: Vec<usize> = std::iter::once(rig.base)
                .chain(rig.changes.iter().map(|c| c.1))
                .collect();
            for (k, t) in rig.tones.iter().enumerate() {
                let chunks = (secs / 5.0).ceil().max(1.0) as usize;
                let Some(long) = played::at_length(&p.arr, k, chunks, 5.0) else {
                    continue;
                };
                let onsets = {
                    let mut ts: Vec<i64> = long.notes.iter().map(|n| (n.t * 1000.0) as i64).collect();
                    ts.dedup();
                    ts.len()
                };
                let seq: Vec<usize> = seq
                    .iter()
                    .copied()
                    .filter(|&i| played::at_length(&p.arr, i, 1, 5.0).is_some())
                    .collect();
                let mut ch: Vec<String> = Vec::new();
                for w in seq.windows(2) {
                    let c = format!("{}>{}", w[0], w[1]);
                    if w[0] != w[1] && (w[0] == k || w[1] == k) && !ch.contains(&c) {
                        ch.push(c);
                    }
                }
                let mut dis: Vec<(String, Arc<[f32]>)> = Vec::new();
                if matches!(t.di, played::Di::Played(_)) {
                    dis.push(("ex".into(), t.di.samples()));
                }
                dis.push(("ref".into(), played::Di::Reference(p.arr.is_bass).samples()));
                // (the reference as it was before round 3: what an old kept level was set with)
                dis.push(("refo".into(), played::Di::Old(p.arr.is_bass).samples()));
                if let played::Di::Played(e) = &t.di {
                    dis.push(("exo".into(), old_strings(e).into()));
                }
                let long = Arc::new(long);
                dis.push(("gen".into(), played::Di::Played(long.clone()).samples()));
                dis.push(("geno".into(), old_strings(&long).into()));
                if !p.arr.is_bass {
                    for st in &strings {
                        if plays.is_empty() {
                            dis.push((format!("s:{}", st.name), st.play(&long, seed, vel).into()));
                        }
                        for n in &plays {
                            let x = st.play(&long, *n, vel);
                            if bad {
                                dis.push((format!("n:{}#{n}", st.name), noisy(&x, *n).into()));
                                dis.push((
                                    format!("w:{}#{n}", st.name),
                                    st.play(&careless(&long, *n), *n, vel).into(),
                                ));
                            }
                            dis.push((format!("s:{}#{n}", st.name), x.into()));
                        }
                    }
                    for (n, x) in &takes {
                        dis.push((format!("t:{n}"), x.as_slice().into()));
                    }
                }
                let mut b0 = t.board.clone();
                b0.level_db = 0.0;
                let lev = 10f32.powf(t.board.level_db / 20.0);
                // (every DI at every strength at once: a part's tones one after the other)
                let mut work: Vec<(&String, &Arc<[f32]>, f32)> = Vec::new();
                for (name, x) in &dis {
                    for g in &gains {
                        // (the old strings and the reference only as levels were set with)
                        let once = ["ref", "refo", "exo", "geno"].contains(&name.as_str());
                        let bad = name.starts_with("w:") || name.starts_with("n:");
                        if (once && *g != 0.0)
                            || (bad && *g != 0.0)
                            || (name.starts_with("t:") && ![-6.0, 0.0].contains(g))
                        {
                            continue;
                        }
                        work.push((name, x, *g));
                    }
                }
                let lines = super::tonemeasure::each(jobs, &work, |(name, x, g)| {
                    let by = 10f32.powf(g / 20.0);
                    let x: Vec<f32> = x.iter().map(|v| v * by).collect();
                    let mut y = board::render_raw(&b0, RATE, &x);
                    let l0 = level::lufs(&y);
                    let peak = 20.0 * y.iter().fold(1e-6f32, |m, v| m.max(v.abs())).log10();
                    y.iter_mut().for_each(|v| *v *= lev);
                    // (the limiter: how far and how long it turns down, the loudness it costs, and what it leaves that
                    // isn't the unlimited signal at one gain, against the signal: its pumping and distortion together)
                    let free = y.clone();
                    let held = board::limit(&mut y, RATE);
                    let (mut ab, mut aa, mut bb) = (0.0f64, 0.0f64, 0.0f64);
                    for (a, b) in free.iter().zip(&y) {
                        ab += *a as f64 * *b as f64;
                        aa += *a as f64 * *a as f64;
                        bb += *b as f64 * *b as f64;
                    }
                    let c = ab / aa.max(1e-12);
                    let err = (bb - c * ab).max(1e-12) / bb.max(1e-12);
                    let lim = format!(
                        "{:.2},{:.2},{:.1},{:.1},{:.3},{:.2},{:.1}",
                        held.over[0],
                        held.over[2],
                        held.max_db,
                        held.p99_db,
                        held.longest,
                        level::lufs(&free) - level::lufs(&y),
                        10.0 * err.log10()
                    );
                    format!(
                        "{},{},{},{},{k},{:?},{},{},{:.2},{onsets},{},{name},{g},{:.2},{:.2},{:.2},{:.2},{:.2},{},{:.1},{},{lim}\n",
                        q(&p.song),
                        q(&p.part),
                        p.arr.is_bass as u8,
                        q(&t.key),
                        on,
                        (t.edited || t.sound.is_some()) as u8,
                        t.level_app.is_none() as u8,
                        t.board.level_db,
                        q(&ch.join(" ")),
                        level::lufs(&x),
                        p90_db(&x),
                        l0,
                        level::lufs(&y),
                        peak,
                        q(&super::tonemeasure::chain(&t.board)),
                        t.volume_db,
                        matches!(&t.di, played::Di::Played(e) if e.onsets < board::finish::FEW_NOTES) as u8,
                    )
                });
                lines.iter().for_each(|l| s.push_str(l));
            }
            s
        });
        rows.iter().for_each(|r| csv.push_str(r));
    }
    captures::set_songs_use_nam(using);
    std::fs::write(out.join("curves.csv"), csv)?;
    captures::levels::save();
    println!("{:.0} s -> {}", t0.elapsed().as_secs_f32(), out.display());
    Ok(())
}
