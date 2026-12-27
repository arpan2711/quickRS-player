//! `quickrs --nam-check DIR [N]`: the NAM picker checked end to end on the owner's library (P33.7, D82), with no
//! window. N songs spread across the library (default 60): each tone of each part becomes its board twice, ours
//! (`rs_gear::board_for`) and the NAM one (`captures::auto::nam_board`, what a song opens on), and a riff (a
//! guitar's or a bass's, at our input's level: peaks near -12 dBFS) is played through each by the board the engine
//! runs (`BoardProcessor`). Written to DIR: report.md (what was picked for each piece of gear, the level, peak and
//! brightness of both boards, CPU per board, and the tones that stand out: clipping, silence, far louder or
//! quieter than ours), picks.csv, and WAVs of the first tones (ours and NAM, for listening).

use std::collections::HashSet;
#[cfg(feature = "shots")]
use std::fmt::Write as _;
#[cfg(feature = "shots")]
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
#[cfg(feature = "shots")]
use std::time::Instant;

use qrs_audio::board::{Block, Board, level, loudness, nam};
#[cfg(feature = "shots")]
use qrs_audio::board::{BoardProcessor, Kind, rs_gear};
#[cfg(feature = "shots")]
use qrs_audio::rt::ToneProcessor;
#[cfg(feature = "shots")]
use qrs_formats::Package;
use serde_json::Value;

use crate::captures::{self, Item, Kind as CKind};

const RATE: u32 = 48000;

/// Plucked notes (a decaying saw and sine), at about a guitar's level after our input trim.
fn riff(bass: bool) -> Vec<f32> {
    let notes: [i32; 8] = if bass {
        [28, 28, 35, 33, 31, 31, 26, 28]
    } else {
        [40, 47, 52, 55, 52, 47, 43, 45]
    };
    let step = RATE as usize / 4;
    let mut out = vec![0.0f32; step * notes.len() + RATE as usize];
    for (k, &m) in notes.iter().enumerate() {
        let f = 440.0 * 2f32.powf((m as f32 - 69.0) / 12.0);
        for i in 0..RATE as usize {
            let t = i as f32 / RATE as f32;
            let env = (-t * 3.0).exp() * 0.25;
            let ph = (t * f).fract();
            out[k * step + i] += env * (ph * 2.0 - 1.0 + 0.5 * (std::f32::consts::TAU * f * t).sin());
        }
    }
    out
}

#[cfg(feature = "shots")]
struct Played {
    rms_db: f32,
    peak_db: f32,
    /// The share of the energy above 2 kHz (dB under the total): brighter is nearer 0.
    bright_db: f32,
    /// CPU: seconds of work per second of audio.
    cpu: f32,
    audio: Vec<f32>,
}

#[cfg(feature = "shots")]
fn hear(board: &Board, x: &[f32]) -> Played {
    let mut p = BoardProcessor::new(board, RATE);
    let mut y = x.to_vec();
    let t = Instant::now();
    for c in y.chunks_mut(256) {
        p.process(c);
    }
    let cpu = t.elapsed().as_secs_f32() / (x.len() as f32 / RATE as f32);
    let e = y.iter().map(|v| v * v).sum::<f32>() / y.len().max(1) as f32;
    let peak = y.iter().fold(0.0f32, |a, v| a.max(v.abs()));
    // a one-pole high-pass at 2 kHz for the bright share
    let k = (-std::f32::consts::TAU * 2000.0 / RATE as f32).exp();
    let (mut lp, mut eh) = (0.0f32, 0.0f32);
    for v in &y {
        lp = k * lp + (1.0 - k) * v;
        eh += (v - lp) * (v - lp);
    }
    let db = |v: f32| 10.0 * v.max(1e-12).log10();
    Played {
        rms_db: db(e),
        peak_db: 20.0 * peak.max(1e-6).log10(),
        bright_db: db(eh / y.len().max(1) as f32) - db(e),
        cpu,
        audio: y,
    }
}

#[cfg(feature = "shots")]
fn wav(path: &Path, y: &[f32]) {
    let pcm: Vec<i16> = y.iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
    let _ = qrs_audio::decode::write_wav_i16(path, RATE, 1, &pcm);
}

#[cfg(feature = "shots")]
pub fn run(out: &Path, n: usize) -> anyhow::Result<()> {
    std::fs::create_dir_all(out)?;
    let data = qrs_library::paths::DataDir::locate();
    let config = qrs_library::Config::load(data.config());
    let exe_dir: Vec<std::path::PathBuf> = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
        .into_iter()
        .collect();
    let (keys, _) = crate::keyfile::load(&crate::keyfile::candidates(&data.root, &exe_dir));
    crate::captures::init_quiet(&data.root, &config);
    crate::captures::ready();
    let lib_n = crate::captures::with(|l| l.items.len());
    let mut songs: Vec<qrs_library::scan::SongEntry> = qrs_library::scan::load_index(&data.index())
        .into_values()
        .flatten()
        .filter(|e| e.error.is_empty() && !e.needs_keys)
        .collect();
    songs.sort_by(|a, b| a.artist.cmp(&b.artist).then(a.title.cmp(&b.title)));
    songs.dedup_by(|a, b| a.path == b.path && a.song_key == b.song_key);
    let step = (songs.len() / n.max(1)).max(1);
    let picked: Vec<&qrs_library::scan::SongEntry> = songs.iter().step_by(step).take(n).collect();
    println!(
        "nam-check: {} captures in the library, {} songs of {}",
        lib_n,
        picked.len(),
        songs.len()
    );
    let mut md = String::new();
    let mut csv = String::from("song,part,tone,gear key,our model,capture\n");
    let _ = writeln!(
        md,
        "# NAM check\n\n{} captures; {} songs of {}.\n",
        lib_n,
        picked.len(),
        songs.len()
    );
    let _ = writeln!(
        md,
        "| song | part | tone | ours dB | NAM dB | NAM peak | bright ours / NAM | CPU NAM | captures |\n|---|---|---|---|---|---|---|---|---|"
    );
    let (mut tones, mut swapped, mut outliers) = (0usize, 0usize, Vec::new());
    let (mut cpu_max, mut cpu_sum) = (0.0f32, 0.0f32);
    let mut level_diffs: Vec<f32> = Vec::new();
    let mut wavs = 0;
    let gtr = riff(false);
    let bass_riff = riff(true);
    for e in picked {
        let key = (!e.song_key.is_empty()).then_some(e.song_key.as_str());
        let Ok(p) = Package::open(&e.path, &keys, key) else {
            continue;
        };
        let mut seen = std::collections::HashSet::new();
        for a in &p.arrangements {
            for t in &a.rig {
                if !seen.insert(t.key.clone()) {
                    continue;
                }
                tones += 1;
                let ours = rs_gear::board_for(t);
                let nam = captures::song_board_in(t, &Default::default());
                let bass = rs_gear::is_bass_tone(t);
                let x = if bass { &bass_riff } else { &gtr };
                let ho = hear(&ours, x);
                let hn = hear(&nam, x);
                let (_, gear_keys) = rs_gear::board_keyed(t);
                let caps: Vec<String> = nam
                    .blocks
                    .iter()
                    .filter(|b| b.def().file)
                    .map(|b| crate::captures::name_of(b.asset).unwrap_or_else(|| format!("#{}", b.asset)))
                    .collect();
                if !caps.is_empty() {
                    swapped += 1;
                }
                // which gear became which capture (by position: the NAM board keeps our board's order, minus a cab)
                for (b, k) in ours.blocks.iter().zip(gear_keys.iter()) {
                    if matches!(b.def().kind, Kind::Amp | Kind::Cab | Kind::Drive | Kind::Fuzz) {
                        let cap = crate::captures::with(|l| {
                            crate::captures::auto::pick(l, b, k.as_deref(), bass).map(|i| i.name.clone())
                        });
                        let _ = writeln!(
                            csv,
                            "\"{}\",{},{},{},{},\"{}\"",
                            e.title.replace('"', "'"),
                            a.name,
                            t.key,
                            k.as_deref().unwrap_or("-"),
                            b.def().id,
                            cap.unwrap_or_else(|| "(ours)".into())
                        );
                    }
                }
                cpu_max = cpu_max.max(hn.cpu);
                cpu_sum += hn.cpu;
                let diff = hn.rms_db - ho.rms_db;
                level_diffs.push(diff);
                let mut why = Vec::new();
                if hn.peak_db > -0.3 {
                    why.push("clips");
                }
                if hn.rms_db < -45.0 {
                    why.push("near silent");
                }
                if diff.abs() > 8.0 {
                    why.push(if diff > 0.0 {
                        "much louder than ours"
                    } else {
                        "much quieter than ours"
                    });
                }
                if hn.cpu > 0.5 {
                    why.push("heavy on the CPU");
                }
                let name = format!("{} - {}", e.artist, e.title);
                if !why.is_empty() {
                    outliers.push(format!("{name} / {} / {}: {}", a.name, t.key, why.join(", ")));
                }
                let _ = writeln!(
                    md,
                    "| {} | {} | {} | {:.1} | {:.1} | {:.1} | {:.1} / {:.1} | {:.0}% | {} |",
                    name.replace('|', "/"),
                    a.name,
                    t.key,
                    ho.rms_db,
                    hn.rms_db,
                    hn.peak_db,
                    ho.bright_db,
                    hn.bright_db,
                    hn.cpu * 100.0,
                    if caps.is_empty() {
                        "(none: ours)".into()
                    } else {
                        caps.join(" + ")
                    }
                );
                if wavs < 24 && !caps.is_empty() {
                    wavs += 1;
                    let base = format!(
                        "{wavs:02} {}",
                        crate::captures::safe_name(&format!("{name} {} {}", a.name, t.key))
                    );
                    wav(&out.join(format!("{base} ours.wav")), &ho.audio);
                    wav(&out.join(format!("{base} NAM.wav")), &hn.audio);
                }
            }
        }
    }
    level_diffs.sort_by(f32::total_cmp);
    let med = level_diffs.get(level_diffs.len() / 2).copied().unwrap_or(0.0);
    let mut head = String::new();
    let _ = writeln!(
        head,
        "## Summary\n\n- tones: {tones}, with captures: {swapped}\n- NAM level minus ours: median {med:+.1} dB, \
         range {:+.1} to {:+.1} dB\n- CPU per NAM board: mean {:.0}%, max {:.0}% of one core\n- stand out: {}\n",
        level_diffs.first().copied().unwrap_or(0.0),
        level_diffs.last().copied().unwrap_or(0.0),
        cpu_sum / tones.max(1) as f32 * 100.0,
        cpu_max * 100.0,
        outliers.len()
    );
    for o in &outliers {
        let _ = writeln!(head, "  - {o}");
    }
    std::fs::write(out.join("report.md"), format!("{head}\n{md}"))?;
    std::fs::write(out.join("picks.csv"), csv)?;
    println!("{head}");
    Ok(())
}

/// `x` through these blocks, with nothing limited: the board's level all the way down, and the 24 dB put back after.
fn through(blocks: Vec<Block>, x: &[f32]) -> Vec<f32> {
    let mut b = Board::new(blocks);
    b.level_db = -24.0;
    let mut y = qrs_audio::board::render(&b, RATE, x);
    let up = 10f32.powf(24.0 / 20.0);
    y.iter_mut().for_each(|v| *v *= up);
    y
}

/// The level of `x` through these blocks (dB RMS).
fn level(blocks: Vec<Block>, x: &[f32]) -> f32 {
    let y = through(blocks, x);
    10.0 * (y.iter().map(|v| v * v).sum::<f32>() / y.len().max(1) as f32)
        .max(1e-12)
        .log10()
}

/// What measuring a capture found (`calibrate`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub id: u32,
    pub trim: f32,
    pub lufs: Option<f32>,
    pub drive: Option<f32>,
}

/// Where an amp capture that stands in for none of our amps is trimmed to (LUFS on the reference DI, through its cab
/// or ours): the middle of our amps' loudness at their defaults (`loudness::AMP_LUFS`).
const MIDDLE_LUFS: f32 = -21.5;

/// A capture alone (as captured), then the cab it needs: an amp without one gets the home cab of the amp it stands
/// in for, a pedal none.
fn alone(it: &Item) -> Option<Vec<Block>> {
    let mut cap = Block::of(it.kind.model())?;
    cap.asset = it.id;
    let cab_in = it
        .cab
        .or_else(|| nam::capture_info(it.id).and_then(|i| i.includes_cab));
    if it.kind != CKind::Nam || cab_in == Some(true) {
        return Some(vec![cap]);
    }
    let home = match it.skin.as_deref() {
        Some(s) => loudness::home_cab(s),
        None if it.bass => "cab_8x10",
        None => "cab_4x12",
    };
    Some(vec![cap, Block::of(home)?])
}

/// A capture's trim (dB): to play as loud as the model of ours it stands in for, at the capture's gain: an amp or
/// pedal against our model alone, an IR against our cab after one of our amps (P33). One that stands in for nothing
/// (P56.2, D712): an amp to the middle of our amps' loudness, a pedal as a Tube Screamer of ours, an IR as our cab.
/// `now`: the trim in force. Returns the trim and the level it brings the capture to (our model's at the capture's
/// gain, dB; NaN with no model of ours to go by).
pub fn measure_trim(it: &Item, now: f32) -> Option<(f32, f32)> {
    let skin = it
        .skin
        .as_deref()
        .and_then(Block::of)
        .filter(|s| !s.def().file)
        .or_else(|| match it.kind {
            CKind::Nam => None,
            CKind::Pedal => Block::of("green"),
            CKind::Ir => Block::of(if it.bass { "cab_8x10" } else { "cab_4x12" }),
        });
    let Some(mut ours) = skin else {
        let l = level::lufs(&through(alone(it)?, level::reference(it.bass)));
        return (l.is_finite() && l > -69.0).then(|| ((now + MIDDLE_LUFS - l).clamp(-24.0, 24.0), f32::NAN));
    };
    if let Some(g) = it.gain {
        for k in ["gain", "drive", "dist", "fuzz", "sustain", "volume"] {
            if ours.get(k).is_some() {
                ours.set(k, g);
                break;
            }
        }
    }
    let mut cap = Block::of(it.kind.model())?;
    cap.asset = it.id;
    let x = riff(it.bass);
    let (a, b) = if it.kind == CKind::Ir {
        let amp = Block::of(if it.bass { "amp_bass" } else { "amp_crunch" })?;
        (level(vec![amp, ours], &x), level(vec![amp, cap], &x))
    } else {
        (level(vec![ours], &x), level(vec![cap], &x))
    };
    (a.is_finite() && b.is_finite() && b > -90.0).then(|| ((now + a - b).clamp(-24.0, 24.0), a))
}

/// A capture's loudness on the reference DI at trim 0 (`now`: the trim in force), and how hard it drives (P56.2).
fn describe(it: &Item, now: f32) -> Option<(f32, f32)> {
    let blocks = alone(it)?;
    let x = level::reference(it.bass);
    let loud = level::lufs(&through(blocks.clone(), x));
    let drive = drive_of(squash(blocks, x)?);
    (loud.is_finite() && loud > -69.0).then_some((loud - now, drive))
}

/// How much these blocks even out playing 20 dB apart (dB: 0 keeps the 20 dB, 20 plays both as loud).
pub fn squash(blocks: Vec<Block>, x: &[f32]) -> Option<f32> {
    let soft: Vec<f32> = x.iter().map(|v| v * 0.1).collect();
    // (over the loudness gate's floor: 40 dB up, so a clean amp's quiet playing counts)
    let lufs = |x: &[f32]| {
        let y: Vec<f32> = through(blocks.clone(), x).iter().map(|v| v * 100.0).collect();
        level::lufs(&y)
    };
    let (a, b) = (lufs(x), lufs(&soft));
    (a.is_finite() && b.is_finite() && b > -69.0).then_some(20.0 - (a - b))
}

/// A gain, 0-10, from `squash`: the middle of the curated captures at each gain (216 of them: the Twin's, Plexi's,
/// Recto's... own settings, December 2026).
pub fn drive_of(squash: f32) -> f32 {
    const AT: [(f32, f32); 9] = [
        (0.0, 1.0),
        (1.0, 2.5),
        (4.4, 4.0),
        (10.5, 5.0),
        (15.0, 6.0),
        (18.5, 7.0),
        (19.2, 8.0),
        (20.0, 9.0),
        (21.0, 10.0),
    ];
    let s = squash.clamp(AT[0].0, AT[8].0);
    AT.windows(2).find(|w| s <= w[1].0).map_or(10.0, |w| {
        w[0].1 + (w[1].1 - w[0].1) * (s - w[0].0) / (w[1].0 - w[0].0)
    })
}

/// A gain ladder's steps levelled against each other (P37.6c, D139): each capture trimmed to our model at its gain
/// made the steps jump as our model does (+4 to +8 LU across a Hot Rod's or an SVT's ladder); now the steps sit
/// round their mean level, rising 0.4 dB a gain point (a turned-up amp is a little louder), within 1.5 dB. `steps`:
/// (id, gain, trim, the level that trim reached). Returns (id, the new trim).
pub fn level_ladder(steps: &[(u32, f32, f32, f32)]) -> Vec<(u32, f32)> {
    if steps.len() < 2 {
        return steps.iter().map(|s| (s.0, s.2)).collect();
    }
    let n = steps.len() as f32;
    let (ml, mg) = (
        steps.iter().map(|s| s.3).sum::<f32>() / n,
        steps.iter().map(|s| s.1).sum::<f32>() / n,
    );
    steps
        .iter()
        .map(|&(id, g, t, l)| {
            let want = ml + (0.4 * (g - mg)).clamp(-1.5, 1.5);
            (id, (t + want - l).clamp(-24.0, 24.0))
        })
        .collect()
}

/// The captures on boards the player kept (edited song tones, saved sounds, your board), by id: their trims stay as
/// those boards were set with.
fn on_kept_boards() -> HashSet<u32> {
    fn walk(v: &Value, out: &mut HashSet<u32>) {
        match v {
            Value::Object(m) => {
                if let Some(a) = m.get("asset").and_then(Value::as_u64) {
                    out.insert(a as u32);
                }
                m.values().for_each(|v| walk(v, out));
            }
            Value::Array(a) => a.iter().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let data = qrs_library::paths::DataDir::locate();
    let mut out = HashSet::new();
    for p in [data.userdata(), data.config()] {
        if let Some(v) = std::fs::read(p)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
        {
            walk(&v, &mut out);
        }
    }
    out
}

/// Measure what the library lacks (or all, `every`) on `jobs` threads, keep it in captures.json, and put the trims in
/// force (one a song open now uses: from the next song): how many. A capture measured before keeps its trim unless it
/// stood in for nothing and so got none.
pub fn calibrate(every: bool, jobs: usize) -> usize {
    captures::ready();
    let ladder = |i: &Item| {
        (i.kind != CKind::Ir && i.gain.is_some())
            .then_some(i.tone_id)
            .flatten()
            .map(|t| (t, i.kind.key()))
    };
    let items: Vec<Item> = captures::with(|l| l.items.clone());
    let stale = |i: &Item| i.kind != CKind::Ir && i.trim_v < captures::TRIM_V;
    if !every && !items.iter().any(|i| i.trim.is_none() || stale(i)) {
        return 0;
    }
    let kept = on_kept_boards();
    // (a trim wanted, and every step of a ladder one of whose steps wants one: they're levelled together)
    let bare = |i: &Item| stale(i) && i.skin.is_none() && i.trim == Some(0.0) && !kept.contains(&i.id);
    let lacks = |i: &Item| every || i.trim.is_none() || (ladder(i).is_some() && i.trim_v < 2) || bare(i);
    let ladders: HashSet<_> = items.iter().filter(|i| lacks(i)).filter_map(ladder).collect();
    let trims = |i: &Item| lacks(i) || ladder(i).is_some_and(|k| ladders.contains(&k));
    let todo: Vec<&Item> = items.iter().filter(|i| trims(i) || stale(i)).collect();
    let next = AtomicUsize::new(0);
    let found: Mutex<Vec<(Heard, f32)>> = Mutex::new(Vec::with_capacity(todo.len()));
    std::thread::scope(|s| {
        for _ in 0..jobs.max(1) {
            s.spawn(|| {
                while let Some(it) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let now = captures::levels::trim_now(it.id);
                    let (t, lv) = if trims(it) {
                        measure_trim(it, now).unwrap_or((0.0, f32::NAN))
                    } else {
                        (it.trim.unwrap_or(0.0), f32::NAN)
                    };
                    let d = (it.kind != CKind::Ir).then(|| describe(it, now)).flatten();
                    let h = Heard {
                        id: it.id,
                        trim: t,
                        // (at trim 0 until the trims are settled)
                        lufs: d.map(|d| d.0),
                        drive: d.map(|d| d.1),
                    };
                    found.lock().unwrap_or_else(|e| e.into_inner()).push((h, lv));
                }
            });
        }
    });
    let mut done = found.into_inner().unwrap_or_else(|e| e.into_inner());
    done.sort_by_key(|d| d.0.id);
    // each ladder levelled
    for k in ladders {
        let steps: Vec<(u32, f32, f32, f32)> = done
            .iter()
            .filter(|d| d.1.is_finite())
            .filter_map(|(h, lv)| {
                let i = items.iter().find(|i| i.id == h.id && ladder(i) == Some(k))?;
                Some((h.id, i.gain?, h.trim, *lv))
            })
            .collect();
        for (id, t) in level_ladder(&steps) {
            if let Some(d) = done.iter_mut().find(|d| d.0.id == id) {
                d.0.trim = t;
            }
        }
    }
    let done: Vec<Heard> = done
        .into_iter()
        .map(|(mut h, _)| {
            // (as captures.json keeps it, so a board measured now has the same key after a restart)
            h.trim = (h.trim * 10.0).round() / 10.0;
            h.lufs = h.lufs.map(|l| l + h.trim);
            h
        })
        .collect();
    captures::with(|l| l.set_measured(&done));
    for h in &done {
        let was = items.iter().find(|i| i.id == h.id).and_then(|i| i.trim);
        captures::levels::set_trim(h.id, was.unwrap_or(0.0), h.trim);
    }
    done.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P56.2 (D712): a capture that stands in for nothing is trimmed too, whatever its file says of its loudness.
    #[test]
    fn a_capture_with_no_skin_plays_in_the_middle_of_our_amps() {
        for (id, up, md) in [
            (920_001, 0.1, ""),
            (920_002, 10.0, ""),
            (920_003, 1.0, r#""metadata": {"loudness": -30},"#),
        ] {
            let json = format!(
                r#"{{"version": "0.5.4", "architecture": "WaveNet", "sample_rate": 48000, {md}
                "config": {{"layers": [{{"input_size": 1, "condition_size": 1, "channels": 1, "head_size": 1,
                    "kernel_size": 1, "dilations": [1], "activation": "ReLU", "gated": false, "head_bias": false}}],
                    "head": null, "head_scale": 1.0}},
                "weights": [1.0, 2.0, 0.0, 0.0, 1.0, 0.0, 1.0, {up}]}}"#
            );
            nam::register_nam(id, &json).unwrap();
            let mut it = captures::blank(CKind::Nam);
            it.id = id;
            let (trim, _) = measure_trim(&it, 0.0).unwrap();
            let (lufs, drive) = describe(&it, 0.0).unwrap();
            assert!((lufs + trim - MIDDLE_LUFS).abs() < 0.1, "{id}: {lufs} {trim}");
            // (a straight line drives nothing)
            assert!(drive < 2.0, "{drive}");
            // measured again with the trim in force: the same
            nam::set_trim(id, trim);
            let (again, _) = measure_trim(&it, trim).unwrap();
            assert!((again - trim).abs() < 0.1, "{trim} {again}");
        }
    }

    #[test]
    fn a_ladders_steps_sit_round_their_mean() {
        // an SVT ladder: trimmed to our model, the steps reached -24, -20, -16 (an 8 LU jump)
        let steps = [(1, 2.0, 0.0, -24.0), (2, 5.0, 1.0, -20.0), (3, 8.0, 2.0, -16.0)];
        let out = level_ladder(&steps);
        let level = |id: u32| {
            let s = steps.iter().find(|s| s.0 == id).unwrap();
            let t = out.iter().find(|o| o.0 == id).unwrap().1;
            s.3 + (t - s.2)
        };
        assert!(level(3) - level(1) <= 3.0 + 1e-4, "{} {}", level(1), level(3));
        assert!(level(3) > level(1), "a higher step is still a little louder");
        assert_eq!(level_ladder(&steps[..1]), vec![(1, 0.0)]);
    }
}
