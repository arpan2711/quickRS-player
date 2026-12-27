//! A take's report on synthetic takes played through the live scorer (`qrs_audio::replay`, as the app judges a take
//! while it's played): a small plucked-string renderer plays a chart (or a changed copy of it, the "student"), and
//! the report has to show each change. Until 2026-12 these checked the take's own offline scorer (`take::analyse`,
//! removed): qrs-analysis's take/tests.rs.

use std::collections::BTreeMap;
use std::time::Instant;

use qrs_analysis::pitch::midi_to_hz;
use qrs_analysis::take::{
    EventKind, EventResult, Neck, Pos, Status, TakeInput, TakeJob, TakeReport, TakeTiming, Tendency,
    next_plan, next_step,
};
use qrs_audio::replay;
use qrs_formats::Arrangement;
use qrs_formats::model::{Beat, Chord, Note, Techs};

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

fn input(chart: &Arrangement, take: Vec<f32>, from: f64, to: f64, speed: f64) -> TakeInput {
    TakeInput {
        arr: chart.clone(),
        from,
        to,
        samples: take,
        timing: TakeTiming::linear(RATE, from, speed),
    }
}

fn run(chart: &Arrangement, take: Vec<f32>, from: f64, to: f64, speed: f64) -> TakeReport {
    replay::take_report(&input(chart, take, from, to, speed), &Default::default())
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
fn a_clean_take_is_all_right_and_on_time() {
    let notes = lick();
    let a = chart(&notes, 6.0);
    let r = run(&a, render(&notes, 0.0, 5.0, 1.0, 0.0), 0.0, 5.0, 1.0);
    assert_eq!(r.events.len(), 16);
    assert_eq!(r.count(Status::Hit), 16, "{}", r.text(100));
    assert!(r.extras.is_empty(), "{:?}", r.extras);
    assert!(r.timing.median_ms.abs() < 5.0, "{:?}", r.timing);
    assert_eq!(r.timing.tendency, Tendency::OnTime);
    assert!(r.passed(0.9));
    assert_eq!(r.problems, ["Clean take: every note right and in time."]);
    assert_eq!(
        next_step(&r),
        "Clean: two more clean takes in a row, then move on."
    );
    assert_eq!(r.bars.len(), 3);
    assert_eq!(r.bars[0].hits, 6);
}

#[test]
fn a_wrong_fret_is_reported_with_what_was_played() {
    let notes = lick();
    let a = chart(&notes, 6.0);
    let mut played = notes.clone();
    played[4].fret = 4; // high E fret 4 (G#4) instead of fret 5 (A4)
    played[9].fret = 8; // G string fret 8 instead of 7
    let r = run(&a, render(&played, 0.0, 5.0, 1.0, 0.0), 0.0, 5.0, 1.0);
    assert_eq!(r.count(Status::Hit), 14, "{}", r.text(100));
    let w: Vec<&EventResult> = r.events.iter().filter(|e| e.status == Status::Wrong).collect();
    assert_eq!(w.len(), 2);
    assert_eq!(
        w[0].played,
        vec![Pos {
            string: 5,
            fret: 4,
            midi: 68
        }]
    );
    assert_eq!(
        w[1].played,
        vec![Pos {
            string: 2,
            fret: 8,
            midi: 58
        }]
    );
    assert!((r.accuracy() - 14.0 / 16.0).abs() < 1e-9);
    let text = r.problems.join("\n");
    assert!(
        text.contains("you played Ab (high E string, fret 4) where the chart has A (high E string, fret 5)"),
        "{text}"
    );
    assert!(text.starts_with("Bar 1, beat "), "{text}");
    // what to do about it (P54.9): loop the bars that lost notes, a little slower
    let next = next_step(&r);
    assert!(
        next.starts_with("Loop bar") && next.contains("at 90% and watch the frets"),
        "{next}"
    );
    let slow = TakeReport {
        speed: 0.7,
        ..r.clone()
    };
    assert!(next_step(&slow).contains("at 60%"), "{}", next_step(&slow));
    // "Do it" (P54.13): the bars that lost notes, at that speed
    let plan = next_plan(&slow);
    assert_eq!(plan.speed, Some(0.6));
    let (a, b) = plan.stretch.expect("a stretch");
    assert!(a < b && a >= r.from - 1e-9 && b <= r.to + 1e-9, "{a} {b}");
    assert!(plan.doable() && !plan.click);
}

#[test]
fn dropped_and_added_notes() {
    let notes = lick();
    let a = chart(&notes, 6.0);
    let mut played = notes.clone();
    played.remove(6); // drop the note at 2.0
    played.push(Played {
        amp: 0.25,
        ..p(3.375, 2, 9)
    }); // an extra B3 between two notes
    let r = run(&a, render(&played, 0.0, 5.0, 1.0, 0.0), 0.0, 5.0, 1.0);
    assert_eq!(r.events[6].status, Status::Missed, "{}", r.text(100));
    // (a known limit of the live scorer, 2026-12: the extra B3, on the D string, still rings at the next note (the
    // B string's E at 3.5), and as the chart doesn't have it, its peaks are foreign there, so that right note is
    // refused; ~/Work/quickrs-detection FINDINGS, detection round 3)
    assert_eq!(r.events[12].status, Status::Wrong, "{}", r.text(100));
    assert_eq!(r.count(Status::Hit), 14, "{}", r.text(100));
    assert_eq!(r.extras.len(), 1, "{:?}", r.extras);
    assert_eq!(r.extras[0].played[0].midi, 59);
    assert!((r.extras[0].t - 3.375).abs() < 0.01);
    let text = r.problems.join("\n");
    assert!(text.contains("you missed"), "{text}");
    assert!(text.contains("1 extra note"), "{text}");
}

#[test]
fn timing_offsets_and_a_late_take() {
    let notes = lick();
    let a = chart(&notes, 6.0);
    // some notes 40 and 80 ms late, one 40 ms early
    let mut played = notes.clone();
    played[3].t += 0.04;
    played[8].t += 0.08;
    played[12].t -= 0.04;
    let r = run(&a, render(&played, 0.0, 5.0, 1.0, 0.0), 0.0, 5.0, 1.0);
    assert_eq!(r.count(Status::Hit), 16, "{}", r.text(100));
    let off = |i: usize| r.events[i].offset_ms.unwrap();
    assert!((off(3) - 40.0).abs() < 5.0, "{}", off(3));
    assert!((off(8) - 80.0).abs() < 5.0, "{}", off(8));
    assert!((off(12) + 40.0).abs() < 5.0, "{}", off(12));
    assert!(off(0).abs() < 5.0);
    // the whole take 30 ms late
    let r = run(&a, render(&notes, 0.0, 5.0, 1.0, 0.03), 0.0, 5.0, 1.0);
    assert_eq!(r.count(Status::Hit), 16);
    assert!((r.timing.median_ms - 30.0).abs() < 5.0, "{:?}", r.timing);
    assert_eq!(r.timing.tendency, Tendency::Dragging);
    assert!(
        r.problems[0].contains("ms late (dragging) overall"),
        "{:?}",
        r.problems
    );
    // 120 ms late: still right (the scorer's late window is 350 ms), and late
    let r = run(&a, render(&notes, 0.0, 5.0, 1.0, 0.12), 0.0, 5.0, 1.0);
    assert_eq!(r.count(Status::Hit), 16, "{}", r.text(100));
    assert!((r.timing.median_ms - 120.0).abs() < 8.0, "{:?}", r.timing);
}

#[test]
fn half_speed_takes_are_mapped_and_offsets_are_wall_ms() {
    let notes = lick();
    let a = chart(&notes, 6.0);
    let mut played = notes.clone();
    played[5].t += 0.02; // 20 ms of chart time = 40 ms at half speed
    let r = run(&a, render(&played, 0.0, 5.0, 0.5, 0.0), 0.0, 5.0, 0.5);
    assert_eq!(r.count(Status::Hit), 16, "{}", r.text(100));
    assert!((r.events[5].offset_ms.unwrap() - 40.0).abs() < 5.0);
}

#[test]
fn double_stops_and_chords() {
    let mut notes = Vec::new();
    // double stops (Chuck Berry style) on G+B, then power chords and an open G chord
    for k in 0..4 {
        notes.extend(strum(0.5 + 0.5 * k as f64, &[(3, 8), (4, 8)]));
    }
    notes.extend(strum(2.5, &[(0, 3), (1, 5), (2, 5)]));
    notes.extend(strum(3.0, &[(0, 5), (1, 7), (2, 7)]));
    notes.extend(strum(3.5, &[(0, 3), (1, 2), (2, 0), (3, 0), (4, 0), (5, 3)]));
    // the chart has the notes at the strum's start
    let chart_notes: Vec<Played> = notes
        .iter()
        .map(|n| Played {
            t: ((n.t - 0.5) / 0.5).floor() * 0.5 + 0.5,
            ..n.clone()
        })
        .collect();
    let a = chart(&chart_notes, 5.0);
    let r = run(&a, render(&notes, 0.0, 4.5, 1.0, 0.0), 0.0, 4.5, 1.0);
    assert_eq!(r.events.len(), 7);
    assert_eq!(r.events[0].kind, EventKind::DoubleStop);
    assert_eq!(r.events[4].kind, EventKind::Chord);
    assert_eq!(r.count(Status::Hit), 7, "{}", r.text(100));
    assert!(r.extras.is_empty(), "{:?}", r.extras);

    // the student: a double stop with the B string a fret low, a power chord missing its top note, double stops
    // 40 ms late
    let mut played: Vec<Played> = Vec::new();
    for (k, n) in notes.iter().enumerate() {
        let mut n = n.clone();
        if k == 3 {
            n.fret = 7; // the second double stop's B string: fret 7
        }
        if n.t < 2.4 {
            n.t += 0.04;
        }
        if (n.t - 3.008).abs() < 1e-6 {
            continue; // the second power chord's fifth (A string); an octave can't be told from the root's harmonic
        }
        played.push(n);
    }
    let r = run(&a, render(&played, 0.0, 4.5, 1.0, 0.0), 0.0, 4.5, 1.0);
    let s = statuses(&r);
    assert_eq!(s[1], Status::Wrong, "{}", r.text(100));
    assert!(
        r.events[1].played.contains(&Pos {
            string: 4,
            fret: 7,
            midi: 66
        }),
        "{:?}",
        r.events[1]
    );
    // the power chord without its fifth is its root twice (root and octave), not the chord: the fifth's 2nd harmonic
    // is in the root's 3rd, but no string sounds off the root's own series (D960, D961)
    assert_eq!(s[5], Status::Wrong, "{}", r.text(100));
    assert_eq!(
        r.events[5].missing,
        vec![Pos {
            string: 1,
            fret: 7,
            midi: 52
        }]
    );
    for i in [0, 2, 3] {
        assert_eq!(s[i], Status::Hit, "{i}: {}", r.text(100));
        assert!((r.events[i].offset_ms.unwrap() - 40.0).abs() < 6.0);
    }
    let text = r.problems.join("\n");
    assert!(
        text.contains("the double stop: you played F# (B string, fret 7) instead of G (B string, fret 8)"),
        "{text}"
    );
    assert!(
        r.events[5]
            .note
            .as_ref()
            .is_some_and(|n| n.contains("didn't sound")),
        "{:?}",
        r.events[5]
    );
    assert!(
        text.contains("ms late on the double stops"),
        "{text} {:?}",
        r.events.iter().map(|e| e.offset_ms).collect::<Vec<_>>()
    );
}

#[test]
fn noise_and_level_changes_dont_change_the_verdict() {
    let notes = lick();
    let a = chart(&notes, 6.0);
    let mut x = render(&notes, 0.0, 5.0, 1.0, 0.0);
    let mut seed: u32 = 9;
    let n = x.len();
    for (i, v) in x.iter_mut().enumerate() {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = ((seed >> 8) as f32 / 16777216.0 - 0.5) * 0.006; // hiss about 45 dB under the notes
        let hum = 0.003 * (std::f32::consts::TAU * 50.0 * i as f32 / RATE as f32).sin();
        // the second half 20 dB quieter (the volume knob turned down)
        let gain = if i > n / 2 { 0.1 } else { 1.0 };
        *v = *v * gain + noise + hum;
    }
    let r = run(&a, x, 0.0, 5.0, 1.0);
    assert!(r.count(Status::Hit) >= 15, "{}", r.text(100));
    assert!(r.extras.len() <= 1, "{:?}", r.extras);
}

#[test]
fn a_hammer_on_is_heard_without_a_pluck_and_bends_are_followed() {
    let mut notes = vec![
        p(0.5, 3, 5),
        Played {
            pick: false,
            ..p(0.75, 3, 7)
        },
        p(1.5, 4, 8),
    ];
    notes.push(Played {
        bend: 2.0,
        ..p(2.0, 3, 7)
    });
    let a = chart(&notes, 4.0);
    let r = run(&a, render(&notes, 0.0, 3.5, 1.0, 0.0), 0.0, 3.5, 1.0);
    assert_eq!(statuses(&r), [Status::Hit; 4], "{}", r.text(100));
    assert!(r.events[3].note.is_none(), "{:?}", r.events[3].note);
    // the bend only reaches a semitone: right (the live scorer hears a bend anywhere on its way up), and noted
    let mut played = notes.clone();
    played[3].bend = 1.0;
    let r = run(&a, render(&played, 0.0, 3.5, 1.0, 0.0), 0.0, 3.5, 1.0);
    assert_eq!(r.events[3].status, Status::Hit, "{}", r.text(100));
    assert!(
        r.events[3]
            .note
            .as_ref()
            .unwrap()
            .starts_with("bend reached +1.0 of +2"),
        "{:?}",
        r.events[3]
    );
    // the hammer-on not played: not called wrong
    let mut played = notes.clone();
    played.remove(1);
    let r = run(&a, render(&played, 0.0, 3.5, 1.0, 0.0), 0.0, 3.5, 1.0);
    assert_ne!(r.events[1].status, Status::Hit, "{}", r.text(100));
    assert_ne!(r.events[1].status, Status::Wrong);
}

#[test]
fn a_silent_take_misses_everything() {
    let notes = lick();
    let a = chart(&notes, 6.0);
    let r = run(&a, vec![0.0; RATE as usize * 6], 0.0, 5.0, 1.0);
    assert_eq!(r.count(Status::Missed), 16);
    assert_eq!(r.accuracy(), 0.0);
    assert!(!r.passed(0.5));
    assert!(
        r.problems.iter().any(|p| p.contains("missed")),
        "{:?}",
        r.problems
    );
}

#[test]
fn the_report_as_text_json_and_tabs() {
    let notes = lick();
    let a = chart(&notes, 6.0);
    let mut played = notes.clone();
    played[4].fret = 4;
    let r = run(&a, render(&played, 0.0, 5.0, 1.0, 0.0), 0.0, 5.0, 1.0);
    let tabs = r.ascii_tabs(200);
    let lines: Vec<&str> = tabs.lines().collect();
    assert_eq!(lines[0], "chart");
    assert!(lines[1].starts_with(" e|"), "{tabs}");
    assert!(lines[8].starts_with(" e|"), "{tabs}");
    assert!(lines[1].contains("-5-"), "{tabs}");
    assert!(
        lines[8].contains("-4-"),
        "the played fret 4 on the high E: {tabs}"
    );
    assert!(lines[14].contains('X'), "{tabs}");
    let j = r.to_json();
    assert_eq!(j["summary"]["wrong"], 1);
    assert_eq!(j["events"][4]["status"], "wrong");
    assert_eq!(j["events"][4]["played"][0]["fret"], 4);
    assert_eq!(j["events"][4]["played"][0]["string_name"], "high E");
    assert_eq!(j["events"][4]["expected"][0]["note"], "A4");
    assert!(j["about"].as_str().unwrap().contains("accuracy"));
    assert!(r.text(100).contains("accuracy 94%"));
}

#[test]
fn the_background_job_reports_progress_and_a_result() {
    let notes = lick();
    let a = chart(&notes, 6.0);
    let take = input(&a, render(&notes, 0.0, 5.0, 1.0, 0.0), 0.0, 5.0, 1.0);
    let live = replay::live_take(&take, &Default::default());
    let mut job = TakeJob::start(take, live);
    let t = Instant::now();
    while !job.finished() && t.elapsed().as_secs() < 30 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!((job.progress() - 1.0).abs() < 1e-6);
    let r = job.take().unwrap();
    assert_eq!(r.count(Status::Hit), 16);
    assert!(job.take().is_none(), "taken once");
}

#[test]
fn nothing_checkable_is_not_zero_percent() {
    // a stretch with no notes: nothing could be checked (the live scorer judges every note it has, hammer-ons
    // included: a hammer-on not heard is missed, as on the highway)
    let notes = vec![p(3.0, 3, 7)];
    let a = chart(&notes, 4.0);
    let r = run(&a, vec![0.0; RATE as usize * 3], 0.0, 2.5, 1.0);
    assert!(r.events.is_empty());
    assert_eq!(r.checked(), 0);
    assert_eq!(r.accuracy_checked(), None);
    assert!(!r.passed(0.5));
    assert_eq!(r.to_json()["summary"]["checked"], 0);
    let notes = lick();
    let r = run(
        &chart(&notes, 6.0),
        render(&notes, 0.0, 5.0, 1.0, 0.0),
        0.0,
        5.0,
        1.0,
    );
    assert_eq!(r.checked(), 16);
    assert_eq!(r.accuracy_checked(), Some(1.0));
}

#[test]
fn problems_name_bars_by_the_charts_measures() {
    // the stretch starts at the chart's third bar (measure 3)
    let notes: Vec<Played> = lick().into_iter().map(|n| Played { t: n.t + 4.0, ..n }).collect();
    let a = chart(&notes, 10.0);
    let mut played = notes.clone();
    played[4].fret = 4;
    let r = run(&a, render(&played, 4.0, 5.0, 1.0, 0.0), 4.0, 9.0, 1.0);
    assert_eq!(r.bars[0].number, 3);
    assert!(r.problems[0].starts_with("Bar 3, beat "), "{:?}", r.problems);
    let j = r.to_json();
    assert_eq!(j["events"][4]["measure"], 3);
    assert_eq!(j["events"][4]["bar"], 1);
}

/// The same power chord struck again a sixteenth later, its low string barely sounding (a quick strum's weakest
/// string): still the chord, as the scorer takes it (`detect::need`: two of three), with the string noted. Its fifth
/// missing is another sound (root and octave), and is wrong, live too since D960.
#[test]
fn a_chord_struck_again_with_a_quiet_root_is_still_the_chord() {
    let shape = [(1, 0), (2, 2), (3, 2)];
    let mut notes = Vec::new();
    for t in [0.5, 0.66, 1.2] {
        notes.extend(strum(t, &shape));
    }
    // (the chart has the notes at the strum's start)
    let at = [0.5, 0.66, 1.2];
    let on_the_beat: Vec<Played> = notes
        .iter()
        .map(|n| Played {
            t: *at.iter().rfind(|&&t| t <= n.t + 1e-6).unwrap(),
            ..n.clone()
        })
        .collect();
    let a = chart(&on_the_beat, 2.5);
    let clean = run(&a, render(&notes, 0.0, 2.0, 1.0, 0.0), 0.0, 2.0, 1.0);
    assert_eq!(clean.count(Status::Hit), 3, "{}", clean.text(100));

    // the second strike's root at a twentieth of the level
    let quiet: Vec<Played> = notes
        .iter()
        .map(|n| Played {
            amp: if (n.t - 0.66).abs() < 0.001 && n.string == 1 {
                n.amp * 0.05
            } else {
                n.amp
            },
            ..n.clone()
        })
        .collect();
    let r = run(&a, render(&quiet, 0.0, 2.0, 1.0, 0.0), 0.0, 2.0, 1.0);
    assert_eq!(statuses(&r), vec![Status::Hit; 3], "{}", r.text(100));

    // the fifth never played (root and octave): one note twice, not the chord (D960, D961: nothing sounds off the
    // root's own series), the string that didn't sound noted
    let no_fifth: Vec<Played> = notes.iter().filter(|n| n.string != 2).cloned().collect();
    let r = run(&a, render(&no_fifth, 0.0, 2.0, 1.0, 0.0), 0.0, 2.0, 1.0);
    for e in &r.events {
        assert_eq!(e.status, Status::Wrong, "{}", r.text(100));
        assert!(e.missing.iter().any(|p| p.midi == 52), "{e:?}");
    }
}

/// The same low note struck again a sixteenth later (the song's B2 B2): the note before still rings as loud as the
/// new one, so what "got louder" is only the attack's leftovers. Each is read as the note it is.
#[test]
fn a_low_note_struck_again_fast_is_read_as_that_note() {
    let notes: Vec<Played> = [0.5, 0.66, 0.82, 1.5, 1.66].iter().map(|&t| p(t, 0, 7)).collect();
    let a = chart(&notes, 2.5);
    let r = run(&a, render(&notes, 0.0, 2.0, 1.0, 0.0), 0.0, 2.0, 1.0);
    assert_eq!(statuses(&r), vec![Status::Hit; 5], "{}", r.text(100));
    assert!(
        r.events.iter().all(|e| e.played.iter().all(|p| p.midi == 47)),
        "{:?}",
        r.events
    );
}

/// P54.14: a capo on fret 2. The chart's open strings sound at fret 2 from the nut and its fretted notes as charted;
/// a take played that way is right, and an open string without the capo is reported as what it is.
#[test]
fn a_capo_take_is_judged_at_the_capos_pitch() {
    let neck = Neck::new(&Arrangement {
        capo: 2,
        ..Arrangement::new("Rhythm")
    });
    // the open B string under the capo is C#4 (61): fret 0 on the chart
    assert_eq!(
        neck.place(61, Some(4), 3.0).unwrap(),
        Pos {
            string: 4,
            fret: 0,
            midi: 61
        }
    );
    assert_eq!(neck.pos(4, 0).midi, 61);
    assert_eq!(neck.pos(4, 4).midi, 63);
    // behind the capo (C4 on the B string, fret 1) is played elsewhere: the G string's fret 5
    assert_eq!(
        neck.place(60, Some(4), 5.0).unwrap(),
        Pos {
            string: 3,
            fret: 5,
            midi: 60
        }
    );
    // the open string with no capo on is under no fret of the capo's neck
    assert!(neck.fret_on(4, 59).is_none());
    // charted: open G, B, high E and fret 4 on the D string, twice; played: those at the capo's pitch, then the open
    // G string without the capo
    let charted = [
        p(0.5, 3, 0),
        p(1.0, 4, 0),
        p(1.5, 5, 0),
        p(2.0, 2, 4),
        p(2.5, 3, 0),
    ];
    let mut a = chart(&charted, 4.0);
    a.capo = 2;
    let played = [
        p(0.5, 3, 2),
        p(1.0, 4, 2),
        p(1.5, 5, 2),
        p(2.0, 2, 4),
        p(2.5, 3, 0),
    ];
    let r = run(&a, render(&played, 0.0, 3.5, 1.0, 0.0), 0.0, 3.5, 1.0);
    assert_eq!(
        statuses(&r),
        vec![Status::Hit, Status::Hit, Status::Hit, Status::Hit, Status::Wrong],
        "{}",
        r.text(100)
    );
}
