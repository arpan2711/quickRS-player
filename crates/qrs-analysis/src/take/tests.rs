//! A take's report on synthetic takes: a small plucked-string renderer plays a chart (or a changed copy of it,
//! the "student"), and the report is made from verdicts given by hand (what the live scorer would have judged). The
//! same takes played through the live scorer itself: qrs-audio's tests/take_live.rs.

use super::*;
use crate::detect::LiveGroup;
use qrs_formats::model::{Beat, Chord};

const RATE: u32 = 48000;

/// One played note: chart-time `t`, string, fret, and how it's played.
#[derive(Clone, Debug)]
struct Played {
    t: f64,
    string: i32,
    fret: i32,
    bend: f64,
    /// Plucked (false: a hammer-on, no attack).
    pick: bool,
    amp: f32,
}

fn p(t: f64, string: i32, fret: i32) -> Played {
    Played {
        t,
        string,
        fret,
        bend: 0.0,
        pick: true,
        amp: 0.25,
    }
}

/// Render played notes into a take that starts at chart time `t0`, at `speed`, `late` seconds late overall.
fn render(notes: &[Played], t0: f64, len: f64, speed: f64, late: f64) -> Vec<f32> {
    let opens = [40, 45, 50, 55, 59, 64];
    let n = (len / speed * RATE as f64) as usize + RATE as usize;
    let mut x = vec![0.0f32; n];
    let mut order: Vec<&Played> = notes.iter().collect();
    order.sort_by(|a, b| a.t.total_cmp(&b.t));
    for (k, nt) in order.iter().enumerate() {
        // a note rings until the next note on its string
        let end = order[k + 1..]
            .iter()
            .find(|o| o.string == nt.string && o.t > nt.t + 1e-6)
            .map_or(nt.t + 2.0, |o| o.t);
        let start = ((nt.t - t0) / speed + late) * RATE as f64;
        let stop = ((end - t0) / speed + late) * RATE as f64;
        if start < 0.0 {
            continue;
        }
        let (s0, s1) = (start as usize, (stop as usize).min(n));
        let f0 = midi_to_hz((opens[nt.string as usize] + nt.fret) as f64);
        let mut phase = [0.0f64; 8];
        let mut last = 0.0f64;
        for i in s0..s1 {
            let t = (i - s0) as f64 / RATE as f64;
            // a bend rises over 120 ms from 50 ms in
            let up = if nt.bend > 0.0 {
                nt.bend * ((t - 0.05) / 0.12).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let f = f0 * 2f64.powf(up / 12.0);
            let mut v = 0.0;
            for (h, ph) in phase.iter_mut().enumerate() {
                let hh = (h + 1) as f64;
                *ph += std::f64::consts::TAU * f * hh / RATE as f64;
                v += ph.sin() / hh * (-t * (2.0 + 1.5 * hh)).exp();
            }
            let attack = if nt.pick {
                (t / 0.001).min(1.0)
            } else {
                (t / 0.004).min(1.0) * 0.7
            };
            let fade = ((s1 - i) as f64 / (0.004 * RATE as f64)).min(1.0);
            last = v * attack * fade;
            x[i] += nt.amp * last as f32;
        }
        let _ = last;
    }
    x
}

fn grid(a: &mut Arrangement, secs: f64) {
    a.beats = (0..(secs * 2.0) as usize + 1)
        .map(|i| Beat {
            time: i as f64 * 0.5,
            measure: if i % 4 == 0 { (i / 4 + 1) as i32 } else { -1 },
        })
        .collect();
}

/// The chart from played notes (single notes, or chords where several share a time).
fn chart(notes: &[Played], secs: f64) -> Arrangement {
    let mut a = Arrangement::new("Lead");
    a.title = "Test".into();
    a.artist = "Synth".into();
    grid(&mut a, secs);
    let mut by_t: BTreeMap<i64, Vec<&Played>> = BTreeMap::new();
    for n in notes {
        by_t.entry((n.t * 1e6) as i64).or_default().push(n);
    }
    for v in by_t.values() {
        let mk = |n: &Played| Note {
            bend: n.bend,
            techniques: if !n.pick {
                Techs::HAMMER_ON
            } else if n.bend > 0.0 {
                Techs::BEND
            } else {
                Techs::NONE
            },
            sustain: if n.bend > 0.0 { 0.5 } else { 0.0 },
            ..Note::new(n.t, n.string, n.fret)
        };
        if v.len() == 1 {
            a.notes.push(mk(v[0]));
        } else {
            a.chords.push(Chord {
                time: v[0].t,
                chord_id: 0,
                name: String::new(),
                notes: v.iter().map(|n| mk(n)).collect(),
                techniques: Techs::NONE,
                sustain: 0.0,
                frets: vec![],
                fingers: vec![],
                high_density: false,
            });
        }
    }
    a
}

/// A strummed chord: low string first, 8 ms apart.
fn strum(t: f64, shape: &[(i32, i32)]) -> Vec<Played> {
    shape
        .iter()
        .enumerate()
        .map(|(k, &(s, f))| Played {
            t: t + 0.008 * k as f64,
            ..p(t, s, f)
        })
        .collect()
}

/// The scorer's verdicts given by hand: every chart group in [from, to) right, on time, at its own sample (the
/// take at `timing`), but for `change`d ones.
fn judged(input: &TakeInput, change: &[(usize, LiveGroup)]) -> LiveTake {
    let groups = build_groups(&input.arr);
    let mut live = LiveTake::default();
    for (gi, g) in groups.iter().enumerate() {
        if g.t < input.from - 1e-3 || g.t >= input.to {
            continue;
        }
        let k = live.groups.len();
        let mine = change.iter().find(|(i, _)| *i == k).map(|(_, g)| *g);
        live.groups.push(mine.unwrap_or(LiveGroup {
            gi,
            t: g.t,
            state: Judgement::Hit,
            dt: 0.0,
            sample: Some(input.timing.sample_at(g.t).round() as usize),
            refused_at: None,
        }));
    }
    live
}

fn report_of(input: &TakeInput, live: &LiveTake) -> TakeReport {
    report(input, live, &|_| {}, &AtomicBool::new(false)).unwrap()
}

/// A lick: eighth notes at 120 bpm over two bars on the top three strings.
fn lick() -> Vec<Played> {
    let frets = [
        (3, 5),
        (3, 7),
        (4, 5),
        (4, 8),
        (5, 5),
        (4, 8),
        (4, 5),
        (3, 7),
        (3, 5),
        (2, 7),
        (3, 5),
        (3, 7),
        (4, 5),
        (4, 6),
        (4, 5),
        (3, 7),
    ];
    frets
        .iter()
        .enumerate()
        .map(|(k, &(s, f))| p(0.5 + 0.25 * k as f64, s, f))
        .collect()
}

fn statuses(r: &TakeReport) -> Vec<Status> {
    r.events.iter().map(|e| e.status).collect()
}

#[test]
fn the_report_keeps_the_scorers_verdicts_and_describes_them() {
    let notes = lick();
    let a = chart(&notes, 6.0);
    let mut played = notes.clone();
    played[4].fret = 4; // high E fret 4 (G#4) instead of fret 5 (A4)
    played.remove(6); // the note at 2.0 not played
    played.push(p(3.375, 2, 9)); // an extra B3 between two notes
    let input = TakeInput {
        arr: a.clone(),
        from: 0.0,
        to: 5.0,
        samples: render(&played, 0.0, 5.0, 1.0, 0.0),
        timing: TakeTiming::linear(RATE, 0.0, 1.0),
    };
    let at = |t: f64| (t * RATE as f64).round() as usize;
    let g = |k: usize, state, dt: f64, sample, refused_at| {
        (
            k,
            LiveGroup {
                gi: k,
                t: notes[k].t,
                state,
                dt,
                sample,
                refused_at,
            },
        )
    };
    let live = LiveTake {
        strays: vec![at(3.375)],
        ..judged(
            &input,
            &[
                // (the scorer's verdicts, whatever the sound: a late note, a wrong one, a missed one, one right
                // without a pluck of its own)
                g(3, Judgement::Late, 0.12, Some(at(notes[3].t + 0.12)), None),
                g(4, Judgement::Miss, 0.0, None, Some(at(notes[4].t))),
                g(6, Judgement::Miss, 0.0, None, None),
                g(9, Judgement::Hit, 0.0, None, None),
            ],
        )
    };
    let r = report_of(&input, &live);
    let s = statuses(&r);
    assert_eq!(s.len(), 16);
    assert_eq!(s[4], Status::Wrong, "{}", r.text(100));
    assert_eq!(s[6], Status::Missed);
    assert_eq!(r.count(Status::Hit), 14);
    // late is right, its timing reported (wall ms)
    assert_eq!(s[3], Status::Hit);
    assert!((r.events[3].offset_ms.unwrap() - 120.0).abs() < 1.0);
    // the wrong note: what was played instead, from the take
    assert_eq!(
        r.events[4].played,
        vec![Pos {
            string: 5,
            fret: 4,
            midi: 68
        }]
    );
    // right with no pluck: no timing, a note
    assert_eq!(r.events[9].offset_ms, None);
    assert!(r.events[9].note.is_some());
    // the stray pluck is an extra note, with its pitch
    assert_eq!(r.extras.len(), 1, "{:?}", r.extras);
    assert_eq!(r.extras[0].played[0].midi, 59);
    let text = r.problems.join("\n");
    assert!(text.contains("you played Ab (high E string, fret 4)"), "{text}");
    assert!(text.contains("you missed"), "{text}");
    // the sound alone never overturns a verdict: the same take, every note judged right
    let r = report_of(&input, &judged(&input, &[]));
    assert_eq!(r.count(Status::Hit), 16, "{}", r.text(100));
}

#[test]
fn timing_maps_samples_to_chart_time_and_back() {
    let t = TakeTiming::linear(48000, 10.0, 0.5);
    assert!((t.chart_time(48000.0) - 10.5).abs() < 1e-9);
    assert!((t.sample_at(10.5) - 48000.0).abs() < 1e-6);
    // anchors: a pause (the song stood still for half a second) in the middle
    let t = TakeTiming {
        rate: 1000,
        speed: 1.0,
        anchors: vec![(0, 5.0), (1000, 6.0), (1500, 6.0), (2500, 7.0)],
    };
    assert!((t.chart_time(500.0) - 5.5).abs() < 1e-9);
    assert!((t.chart_time(1200.0) - 6.0).abs() < 1e-9);
    assert!((t.chart_time(3500.0) - 8.0).abs() < 1e-9);
    assert!((t.chart_time(-1000.0) - 4.0).abs() < 1e-9);
    assert!((t.sample_at(6.5) - 2000.0).abs() < 1e-9);
    assert!((t.sample_at(6.0) - 1000.0).abs() < 1e-9);
    assert!((t.sample_at(4.0) + 1000.0).abs() < 1e-9);
    let back = TakeTiming::from_json(&t.to_json()).unwrap();
    assert_eq!(back, t);
}

#[test]
fn string_and_fret_for_a_pitch() {
    let a = Arrangement::new("Lead");
    let neck = Neck::new(&a);
    assert_eq!(neck.labels, ["low E", "A", "D", "G", "B", "high E"]);
    // C4 (60) on the B string: fret 1
    assert_eq!(
        neck.place(60, Some(4), 2.0).unwrap(),
        Pos {
            string: 4,
            fret: 1,
            midi: 60
        }
    );
    // not on the preferred string (too low): nearest the hand at fret 5 -> G string fret 5
    assert_eq!(
        neck.place(60, Some(5), 5.0).unwrap(),
        Pos {
            string: 3,
            fret: 5,
            midi: 60
        }
    );
    // hand at fret 8: A string 15? D string 10? the D string's 10th is nearest
    assert_eq!(neck.place(60, None, 8.0).unwrap().string, 2);
    // open strings are near any low hand
    assert_eq!(
        neck.place(64, None, 1.0).unwrap(),
        Pos {
            string: 5,
            fret: 0,
            midi: 64
        }
    );
    assert_eq!(
        neck.describe(&Pos {
            string: 4,
            fret: 2,
            midi: 61
        }),
        "C# (B string, fret 2)"
    );
    assert_eq!(
        neck.describe(&Pos {
            string: 5,
            fret: 0,
            midi: 64
        }),
        "E (high E string, open)"
    );
    assert!(neck.place(30, None, 5.0).is_none(), "below the low E");
}

#[test]
fn no_next_step_text_has_two_spaces_in_a_row() {
    // (rustfmt once broke a long string literal into 17 spaces, P54.13)
    let src = include_str!("../take.rs");
    let body = &src[src.find("pub fn next_plan").unwrap()..src.find("// -- tabs as text").unwrap()];
    for lit in body.split('"').skip(1).step_by(2) {
        assert!(!lit.contains("  "), "{lit:?}");
    }
}

#[test]
fn multi_pitch_finds_a_chords_notes() {
    let mut x = vec![0.0f32; RATE as usize];
    let notes = strum(0.0, &[(0, 3), (1, 5), (2, 5)]); // G2 D3 G3
    x = {
        let r = render(&notes, 0.0, 0.5, 1.0, 0.0);
        x[..].copy_from_slice(&r[..RATE as usize]);
        x
    };
    let mut sp = Spectra::new();
    let w = &x[(0.04 * RATE as f64) as usize..(0.14 * RATE as f64) as usize];
    let found: Vec<i32> = pitches(&mut sp, w, RATE, 28, 90, 4).iter().map(|p| p.0).collect();
    assert!(found.contains(&43) && found.contains(&50), "{found:?}");
    let x2 = render(&[p(0.0, 4, 1)], 0.0, 0.5, 1.0, 0.0);
    let w = &x2[(0.02 * RATE as f64) as usize..(0.12 * RATE as f64) as usize];
    let found: Vec<i32> = pitches(&mut sp, w, RATE, 28, 90, 2).iter().map(|p| p.0).collect();
    assert_eq!(found[0], 60, "{found:?}");
}

#[test]
fn takes_are_saved_with_their_timing_and_only_the_last_ten_kept() {
    // (in a takes folder of your choosing, P23.9: listed and pruned there)
    let root = std::env::temp_dir().join(format!("qrs-take-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let notes = lick();
    let a = chart(&notes, 6.0);
    let input = TakeInput {
        arr: a,
        from: 0.0,
        to: 5.0,
        samples: render(&notes, 0.0, 5.0, 1.0, 0.0),
        timing: TakeTiming::linear(RATE, 0.0, 1.0),
    };
    let r = report_of(&input, &judged(&input, &[]));
    let takes = root.join("my takes");
    let mut last = None;
    for k in 0..12 {
        last = Some(save_take(&takes, &input, Some(&r), &format!("20261015-1200{k:02}")).unwrap());
    }
    let path = last.unwrap();
    assert!(
        path.ends_with("my takes/Synth - Test/Lead-0.0-5.0-20261015-120011.json"),
        "{path:?}"
    );
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(v["summary"]["hit"], 16);
    assert_eq!(TakeTiming::from_json(&v["timing"]).unwrap(), input.timing);
    let saved = saved_takes(&takes, "Synth", "Test");
    assert_eq!(saved.len(), KEEP_PER_STRETCH);
    assert_eq!(saved[0], path);
    // false starts (P61) are counted apart: they push no whole take out
    for k in 0..12 {
        save_take(&takes, &input, None, &format!("part-20261016-1200{k:02}")).unwrap();
    }
    let all = std::fs::read_dir(path.parent().unwrap()).unwrap().flatten();
    let names: Vec<String> = all
        .map(|f| f.file_name().to_string_lossy().into_owned())
        .collect();
    let jsons = |part: bool| {
        let n = names.iter().filter(|n| n.ends_with(".json"));
        n.filter(|n| n.contains("-part-") == part).count()
    };
    assert_eq!((jsons(false), jsons(true)), (KEEP_PER_STRETCH, KEEP_PER_STRETCH));
    let wav = path.with_extension("wav");
    assert_eq!(
        std::fs::metadata(&wav).unwrap().len(),
        44 + 2 * input.samples.len() as u64
    );
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(stamp_now().len(), 15);
}

/// R3 L4: a take that can't be finished leaves nothing under a take's name, and what a kill left half written is
/// tidied away (once it's old: a take being written now isn't touched).
#[test]
fn half_a_take_is_never_left_behind() {
    let root = std::env::temp_dir().join(format!("qrs-take-half-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let input = TakeInput {
        arr: chart(&lick(), 6.0),
        from: 0.0,
        to: 5.0,
        samples: vec![0.1; 1000],
        timing: TakeTiming::linear(RATE, 0.0, 1.0),
    };
    let (dir, stem) = take_place(&root, "Synth", "Test", "Lead", 0.0, 5.0, "20261015-120000");
    std::fs::create_dir_all(dir.join(format!("{stem}.json"))).unwrap(); // (in the way of the second half)
    assert!(save_take(&root, &input, None, "20261015-120000").is_err());
    let left = || {
        let mut n: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        n.sort();
        n
    };
    assert_eq!(left(), [format!("{stem}.json")]);
    std::fs::remove_dir(dir.join(format!("{stem}.json"))).unwrap();

    for (name, age) in [("old", 3600), ("new", 5)] {
        let f = std::fs::File::create(dir.join(format!("{name}-20261014-120000.wav.part"))).unwrap();
        f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age))
            .unwrap();
    }
    save_take(&root, &input, None, "20261015-120000").unwrap();
    assert_eq!(
        left(),
        [
            format!("{stem}.json"),
            format!("{stem}.wav"),
            "new-20261014-120000.wav.part".to_string()
        ]
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn takes_over_the_overall_cap_go_oldest_first() {
    let root = std::env::temp_dir().join(format!("qrs-take-cap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let take = |song: &str, stem: &str| {
        let dir = root.join(song);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{stem}.json")), [b'{'; 100]).unwrap();
        std::fs::write(dir.join(format!("{stem}.wav")), [0u8; 900]).unwrap();
        dir.join(format!("{stem}.json"))
    };
    // five takes of 1,000 bytes each over two songs, stamps out of folder order
    let a1 = take("A - One", "Lead-0.0-5.0-20261001-100000");
    let b1 = take("B - Two", "Rhythm-1.0-9.0-20261002-100000");
    let a2 = take("A - One", "Lead-0.0-5.0-20261003-100000");
    let b2 = take("B - Two", "Rhythm-1.0-9.0-20261004-100000");
    let a3 = take("A - One", "Lead-0.0-5.0-20261005-100000");
    // not takes: left alone and not counted
    std::fs::write(root.join("A - One/notes.json"), [b'x'; 5000]).unwrap();
    std::fs::write(root.join("A - One/other.wav"), [0u8; 5000]).unwrap();
    std::fs::write(root.join("loose-20260101-000000.json"), b"{}").unwrap();
    assert_eq!(prune_takes(&root, 5000, &a3), 0, "under the cap: nothing goes");
    // a cap of 2,500 bytes keeps the newest two; the oldest is the one just saved, so it stays and the next go
    assert_eq!(prune_takes(&root, 2500, &a1), 3);
    for (p, there) in [(&a1, true), (&b1, false), (&a2, false), (&b2, false), (&a3, true)] {
        assert_eq!(p.is_file(), there, "{p:?}");
        assert_eq!(p.with_extension("wav").is_file(), there, "{p:?}");
    }
    assert!(root.join("A - One/notes.json").is_file() && root.join("A - One/other.wav").is_file());
    assert!(root.join("loose-20260101-000000.json").is_file());
    // the second song's folder, emptied, is gone
    assert!(!root.join("B - Two").exists());
    assert_eq!(
        take_stamp("Lead-0.0-5.0-20261005-100000"),
        Some("20261005-100000")
    );
    assert_eq!(take_stamp("20261005-100000"), None);
    assert_eq!(take_stamp("Lead-2026100x-100000"), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_job_whose_thread_died_is_finished_without_a_report() {
    let (tx, rx) = std::sync::mpsc::channel::<Option<TakeReport>>();
    drop(tx);
    let mut job = TakeJob {
        progress: Arc::new(AtomicU32::new(0)),
        cancel: Arc::new(AtomicBool::new(false)),
        rx,
        result: None,
    };
    assert!(job.finished());
    assert!(job.failed());
    assert!(job.take().is_none());
}
