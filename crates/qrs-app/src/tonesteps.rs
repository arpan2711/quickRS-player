//! Tone changes in a song, by ear (P61, D920): what `--tone-check` holds them to, and `quickrs --tone-steps DIR
//! [--songs N] [--artist NAME] [--also "TITLE|TITLE"] [--seed S] [--jobs J] [--part K/N] [--before] [--picked] [--bass]`, the survey alone. New code; dev builds only.
//!
//! Every part with tone changes is opened as the player opens it (`SongRig::new`): on captures, on our models, and with
//! the data folder's own changes to its tones. Each tone then plays all (up to 90 s) of what the chart plays on it, spread over
//! the song (`board::played::at_length`: its passages as they run, the rests out), picked normally (and
//! softly and hard, -6 / +6 dB, with `--picked`), through its limiter and gate: `levels-played.csv`. Since round 3 never on
//! the strings the levels were set with: on the generator's other voice (`board::played::judged`, fitted to another
//! pickup), or with `--strings FOLDER` on recorded single notes (`tonecurves::Strings`; nobody's recordings are in the
//! repo; `--own-strings`: on the strings the levels were set with after all). The loudness step of every tone change: `steps-played.csv`, `steps.md`. `--di`: how near the seconds levelled on come to the part. A long one runs in pieces: `--part`.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use qrs_audio::board::{self, Board, level, played};
use qrs_formats::Arrangement;
use qrs_library::UserData;

use crate::captures;
use crate::pedalboard::SongRig;

const RATE: u32 = 48000;
/// How hard it's picked (dB).
pub const PICKED: [f32; 3] = [-6.0, 0.0, 6.0];

/// A part of a song.
pub struct Part {
    pub song: String,
    pub sid: String,
    pub part: String,
    /// Its key ("lead"), as userdata.json names it.
    pub key: String,
    pub arr: Arc<Arrangement>,
}

/// How a tone was made. (With true: as before P61, on the reference DI with RS's volume added and own changes at their
/// kept level, to compare with: `--before`.)
pub type Made = (On, bool);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum On {
    Models,
    Captures,
    /// As the player keeps it: their own changes and sounds on it.
    Kept,
}

/// One tone, played.
#[derive(Clone, Debug)]
pub struct Heard {
    /// Loudness picked softly, normally and hard (LUFS).
    pub lufs: [f32; 3],
    /// The loudest 400 ms and the peak, picked normally.
    pub loudest: f32,
    pub peak: f32,
    /// What the board's limiter does, picked normally and hard.
    pub limited: [board::Held; 2],
    pub board: Board,
    pub edited: bool,
    pub by_hand: bool,
    /// The dry guitar it was played with (LUFS).
    pub dry: f32,
}

/// One tone change of a part.
#[derive(Clone, Debug)]
pub struct Step {
    pub part: usize,
    pub on: Made,
    pub from: usize,
    pub to: usize,
    /// How much louder the new tone is (LU), picked softly, normally and hard.
    pub lu: [f32; 3],
    /// Someone's own change is on one of the two; its level set by hand.
    pub edited: bool,
    pub by_hand: bool,
}

pub struct Survey {
    pub heard: HashMap<(usize, Made, usize), Heard>,
    pub steps: Vec<Step>,
}

/// The loudest 400 ms (LUFS).
fn loudest(x: &[f32]) -> f32 {
    let w = RATE as usize * 4 / 10;
    x.chunks_exact(w).map(level::lufs).fold(-70.0, f32::max)
}

fn hear(b: &Board, dry: &[f32], edited: bool, by_hand: bool) -> Heard {
    // (softly and hard only when asked: three times the work)
    let all = std::env::args().any(|a| a == "--picked");
    let mut lufs = [f32::NAN; 3];
    let mut limited = [board::Held::default(); 2];
    let (mut loud, mut peak) = (0.0, 0.0);
    for (k, db) in PICKED.iter().enumerate().filter(|(k, _)| all || *k == 1) {
        let g = 10f32.powf(db / 20.0);
        let x: Vec<f32> = dry.iter().map(|v| v * g).collect();
        let mut y = board::render_raw(b, RATE, &x);
        let l = board::limit(&mut y, RATE);
        lufs[k] = level::lufs(&y);
        if k > 0 {
            limited[k - 1] = l;
        }
        if k == 1 {
            loud = loudest(&y);
            peak = 20.0 * y.iter().fold(1e-6f32, |m, v| m.max(v.abs())).log10();
        }
    }
    Heard {
        lufs,
        loudest: loud,
        peak,
        limited,
        board: b.clone(),
        edited,
        by_hand,
        dry: level::lufs(dry),
    }
}

/// The part's tones as versions before P61 played them.
fn old_rig(p: &Part, ud: &UserData) -> Option<SongRig> {
    let mut arr = (*p.arr).clone();
    arr.rig.iter_mut().for_each(|t| t.played = None);
    let none = UserData::default();
    let mut rig = SongRig::measured(&arr, &p.sid, &p.key, &none)?;
    for t in &mut rig.tones {
        t.board.level_db = (t.board.level_db + level::old_trim(t.volume_db)).clamp(-24.0, 12.0);
        if let Some(v) = crate::soundlinks::entry(ud, "rigs", &p.sid, &p.key, &t.key) {
            t.board = crate::soundlinks::kept_board(v);
            captures::heal(&mut t.board);
            t.edited = true;
        }
    }
    Some(rig)
}

/// Every part with a tone change opened and played; `before`: as before P61 too. `own`: on the strings the levels were
/// set with (what the levelling alone does), not on others (what a player hears).
pub fn survey(parts: &[Part], ud: &UserData, jobs: usize, before: bool, own: bool) -> Survey {
    let none = UserData::default();
    let mut heard = HashMap::new();
    let mut steps = Vec::new();
    let using = captures::songs_use_nam();
    let strings = crate::tonecurves::list("--strings");
    let strings = strings
        .first()
        .and_then(|d| crate::tonecurves::Strings::open(Path::new(d)));
    let strings = strings.as_ref();
    let all = [On::Models, On::Captures, On::Kept];
    let made = [true, false].into_iter().filter(|b| before || !b);
    for (on, old) in made.flat_map(|b| all.map(|o| (o, b))) {
        captures::set_songs_use_nam(using && on != On::Models);
        let ud = if on == On::Kept { ud } else { &none };
        let todo: Vec<(usize, &Part)> = parts
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.arr.tones.is_empty() && p.arr.rig.len() > 1)
            .collect();
        let got = super::tonemeasure::each(jobs, &todo, |(i, p)| {
            let mut tones: HashMap<usize, Heard> = HashMap::new();
            let mut steps: Vec<Step> = Vec::new();
            let Some(rig) = (if old {
                old_rig(p, ud)
            } else {
                SongRig::measured(&p.arr, &p.sid, &p.key, ud)
            }) else {
                return (*i, tones, steps);
            };
            if on == On::Kept && rig.tones.iter().all(|t| !t.edited && t.sound.is_none()) {
                return (*i, tones, steps);
            }
            // (a tone nothing is played on doesn't step: the next one with notes does)
            // (round 3: never on the strings the levels were set with, which can't show what other strings do. Recorded
            // notes when a folder of them is given, else the generator's other voice)
            let dry: Vec<Option<Vec<f32>>> = (0..rig.tones.len())
                .map(|k| {
                    let d = played::at_length(&p.arr, k, 9, 10.0)?;
                    Some(match strings {
                        _ if own => played::Di::Played(Arc::new(d)).samples().to_vec(),
                        Some(s) if !d.bass => {
                            let g = 10f32.powf(level::hand_db() / 20.0);
                            s.play(&d, 1 + k as u64, 1.5).into_iter().map(|v| v * g).collect()
                        }
                        _ => played::judged(&d),
                    })
                })
                .collect();
            let seq = std::iter::once(rig.base).chain(rig.changes.iter().map(|c| c.1));
            let seq: Vec<usize> = seq.filter(|&k| dry[k].is_some()).collect();
            for &k in &seq {
                let t = &rig.tones[k];
                tones.entry(k).or_insert_with(|| {
                    hear(
                        &t.board,
                        dry[k].as_ref().expect("played"),
                        t.edited || t.sound.is_some(),
                        t.level_app.is_none(),
                    )
                });
            }
            for w in seq.windows(2) {
                let (a, b) = (w[0], w[1]);
                if a == b || steps.iter().any(|s| (s.from, s.to) == (a, b)) {
                    continue;
                }
                let (x, y) = (&tones[&a], &tones[&b]);
                steps.push(Step {
                    part: *i,
                    on: (on, old),
                    from: a,
                    to: b,
                    lu: std::array::from_fn(|k| y.lufs[k] - x.lufs[k]),
                    edited: x.edited || y.edited,
                    by_hand: x.by_hand || y.by_hand,
                });
            }
            (*i, tones, steps)
        });
        for (i, t, s) in got {
            heard.extend(t.into_iter().map(|(k, h)| ((i, (on, old), k), h)));
            steps.extend(s);
        }
    }
    captures::set_songs_use_nam(using);
    Survey { heard, steps }
}

/// n, and how big the steps are: median, 95%, the biggest, and the shares over 1 and 2 LU.
pub fn spread(v: impl Iterator<Item = f32>) -> String {
    let mut v: Vec<f32> = v.map(f32::abs).filter(|x| x.is_finite()).collect();
    v.sort_by(f32::total_cmp);
    if v.is_empty() {
        return "0 | - | - | - | - | -".into();
    }
    let at = |p: usize| v[(v.len() - 1) * p / 100];
    let over = |l: f32| v.iter().filter(|x| **x > l).count() as f32 / v.len() as f32 * 100.0;
    format!(
        "{} | {:.2} | {:.2} | {:.2} | {:.1}% | {:.1}%",
        v.len(),
        at(50),
        at(95),
        at(100),
        over(1.0),
        over(2.0)
    )
}

fn held(h: &board::Held) -> String {
    let [a, b, c] = h.over;
    format!(
        "{:.2},{:.2},{a:.2},{b:.2},{c:.2},{:.2}",
        h.max_db, h.p99_db, h.longest
    )
}

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "'"))
}

/// `tones.csv` and `steps.csv` into `out`, and the tables in words.
pub fn write(out: &Path, parts: &[Part], s: &Survey) -> std::io::Result<String> {
    let mut csv = String::from(
        "song,part,tone,bass,on,edited,dry_lufs,soft,normal,hard,loudest_400ms,peak_db,\
         held_max,held_p99,over1_pct,over2_pct,over3_pct,longest2_s,\
         hard_max,hard_p99,hard_over1_pct,hard_over2_pct,hard_over3_pct,hard_longest2_s,level_db,\
         rs_volume,lead,chain\n",
    );
    let made = |m: Made| format!("{:?}{}", m.0, if m.1 { "-before" } else { "" });
    let mut keys: Vec<&(usize, Made, usize)> = s.heard.keys().collect();
    keys.sort_by_key(|k| (k.0, k.1.1, k.1.0 as u8, k.2));
    for k in keys {
        let (h, p) = (&s.heard[k], &parts[k.0]);
        let t = &p.arr.rig[k.2];
        let _ = writeln!(
            csv,
            "{},{},{},{},{},{},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{},{},{:.2},{:.1},{},{}",
            q(&p.song),
            q(&p.part),
            q(&t.key),
            p.arr.is_bass as u8,
            made(k.1),
            h.edited as u8,
            h.dry,
            h.lufs[0],
            h.lufs[1],
            h.lufs[2],
            h.loudest,
            h.peak,
            held(&h.limited[0]),
            held(&h.limited[1]),
            h.board.level_db,
            t.volume_db,
            t.has("LEAD") as u8,
            q(&super::tonemeasure::chain(&h.board)),
        );
    }
    std::fs::write(out.join("levels-played.csv"), csv)?;
    let mut csv = String::from("song,part,bass,on,edited,by_hand,from,to,soft,normal,hard\n");
    for x in &s.steps {
        let p = &parts[x.part];
        let _ = writeln!(
            csv,
            "{},{},{},{},{},{},{},{},{:.2},{:.2},{:.2}",
            q(&p.song),
            q(&p.part),
            p.arr.is_bass as u8,
            made(x.on),
            x.edited as u8,
            x.by_hand as u8,
            q(&p.arr.rig[x.from].key),
            q(&p.arr.rig[x.to].key),
            x.lu[0],
            x.lu[1],
            x.lu[2]
        );
    }
    std::fs::write(out.join("steps-played.csv"), csv)?;
    let mut md = String::from(
        "| tone changes | n | median | 95% | max | over 1 LU | over 2 LU |\n|---|---|---|---|---|---|---|\n",
    );
    let old = s.steps.iter().any(|x| x.on.1);
    for (name, on) in [true, false].into_iter().filter(|b| old || !b).flat_map(|b| {
        let t = if b { "before: " } else { "" };
        [
            (format!("{t}our models"), (On::Models, b)),
            (format!("{t}captures"), (On::Captures, b)),
            (format!("{t}with own changes"), (On::Kept, b)),
        ]
    }) {
        for bass in [false, true] {
            for (k, how) in ["softly", "normally", "hard"].iter().enumerate() {
                let v = s
                    .steps
                    .iter()
                    .filter(|x| x.on == on && parts[x.part].arr.is_bass == bass)
                    .map(|x| x.lu[k]);
                let _ = writeln!(
                    md,
                    "| {name}, {}, picked {how} | {} |",
                    if bass { "bass" } else { "guitar" },
                    spread(v)
                );
            }
        }
    }
    Ok(md)
}

/// `--di`: how near the seconds a tone is levelled on come to all it plays, on the dry guitar, a clean amp and a driven one
/// (LU off, one line a tone).
fn how_near(out: &Path, parts: &[Part], jobs: usize) -> anyhow::Result<()> {
    use qrs_audio::board::Block;
    let of = |v: &[(&str, f32)]| {
        let b = |(id, g): &(&str, f32)| {
            let b = Block::of(id).expect("a model");
            if *g > 0.0 { b.with("gain", *g) } else { b }
        };
        Board::new(v.iter().map(b).collect())
    };
    let amps = [
        of(&[("amp_clean", 3.0), ("cab_2x12", 0.0)]),
        of(&[("amp_modern", 7.0), ("cab_4x12", 0.0)]),
    ];
    let none = UserData::default();
    let rows = super::tonemeasure::each(jobs, parts, |p| {
        let mut s = String::new();
        let mut off = Vec::new();
        // (the tones' own boards, whatever level they were given)
        let own = SongRig::measured(&p.arr, &p.sid, &p.key, &none);
        for (k, t) in p.arr.rig.iter().enumerate() {
            let (Some(x), Some(w)) = (&t.played, played::at_length(&p.arr, k, 9, 10.0)) else {
                continue;
            };
            let l = |x: &[f32]| {
                let [a, b] = [0, 1].map(|i| level::lufs(&board::render_raw(&amps[i], RATE, x)));
                [level::lufs(x), a, b]
            };
            let a = l(&played::Di::Played(x.clone()).samples());
            let w = Arc::new(w);
            let b = l(&played::Di::Played(w.clone()).samples());
            let own = own.as_ref().map_or(f32::NAN, |r| {
                let on = |d: &Arc<qrs_formats::rig::Played>| {
                    board::finish::measure(&r.tones[k].board, &played::Di::Played(d.clone())).lufs
                };
                on(x) - on(&w)
            });
            let d: [f32; 4] = [a[0] - b[0], a[1] - b[1], a[2] - b[2], own];
            let _ = writeln!(
                s,
                "{},{},{},{:.2},{:.2},{:.2},{:.2},{:.2}",
                q(&p.song),
                q(&p.part),
                q(&t.key),
                b[0],
                d[0],
                d[1],
                d[2],
                d[3]
            );
            off.push(d);
        }
        (s, off)
    });
    let off: Vec<[f32; 4]> = rows.iter().flat_map(|r| r.1.clone()).collect();
    for (i, n) in ["dry", "clean amp", "driven amp", "its own board"]
        .iter()
        .enumerate()
    {
        println!("| {n} | {} |", spread(off.iter().map(|o| o[i])));
        println!(
            "  mean {:+.2}",
            off.iter().map(|o| o[i]).sum::<f32>() / off.len().max(1) as f32
        );
    }
    let csv: String = rows.into_iter().map(|r| r.0).collect();
    std::fs::write(
        out.join("di.csv"),
        format!("song,part,tone,whole_lufs,dry,clean,driven,own\n{csv}"),
    )?;
    Ok(())
}

/// The survey alone.
pub fn run(out: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(out)?;
    let t0 = std::time::Instant::now();
    let (mut o, jobs) = super::tonemeasure::for_steps();
    if std::env::args().any(|a| a == "--di") {
        return how_near(out, &o.whole, jobs);
    }
    let ud = UserData::load(o.data.userdata());
    if std::env::args().any(|a| a == "--bass") {
        o.whole.retain(|p| p.arr.is_bass);
    }
    let flag = |f: &str| std::env::args().any(|a| a == f);
    let s = survey(&o.whole, &ud, jobs, flag("--before"), flag("--own-strings"));
    let md = write(out, &o.whole, &s)?;
    std::fs::write(out.join("steps.md"), &md)?;
    println!("{md}\n{:.0} s -> {}", t0.elapsed().as_secs_f32(), out.display());
    Ok(())
}
