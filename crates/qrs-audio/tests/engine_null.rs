//! The engine end to end on the null devices (no sound card): transport, clock, previews, the guitar path in
//! duplex and two-clock mode, onsets, reopening.

use std::sync::Arc;
use std::time::Duration;

use qrs_audio::backend::{Backend, BufferSize, DeviceId};
use qrs_audio::decode::SongBuffer;
use qrs_audio::rt::Clip;
use qrs_audio::stretch::StretchJob;
use qrs_audio::{Engine, InputRoute, Route};

fn null(id: &str) -> DeviceId {
    DeviceId {
        backend: Backend::Null,
        id: id.into(),
    }
}

fn song(seconds: f64) -> SongBuffer {
    let n = (48000.0 * seconds) as usize;
    let mut s = Vec::with_capacity(n * 2);
    for i in 0..n {
        let v = ((i as f64 * 440.0 / 48000.0 * std::f64::consts::TAU).sin() * 8000.0) as i16;
        s.push(v);
        s.push(v);
    }
    SongBuffer {
        rate: 48000,
        samples: Arc::new(s),
    }
}

/// Long enough for a loaded machine (settle returns as soon as the engine is up).
const SETTLE: Duration = Duration::from_secs(10);

/// The null devices' clocks are threads woken every few ms, so a busy machine (a parallel build, a CI runner)
/// starves them now and then and the cushion runs dry: not the engine's fault. Strict with QUICKRS_STRICT_RT=1.
fn check_gaps(gaps: u32, stats: &impl std::fmt::Debug) {
    if std::env::var("QUICKRS_STRICT_RT").is_ok_and(|v| v == "1") {
        assert!(gaps <= 2, "{stats:?}");
    } else if gaps > 2 {
        eprintln!("monitor gaps: {gaps} (a loaded machine? QUICKRS_STRICT_RT=1 makes this fail) {stats:?}");
    }
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// Tight timing checks only with QUICKRS_STRICT_RT=1 (as `check_gaps`): the engine's state changes land on its
/// device thread, which a loaded machine starves (P54.13, D447: the tests read state right after a command and
/// failed in a full parallel run).
fn strict() -> bool {
    std::env::var("QUICKRS_STRICT_RT").is_ok_and(|v| v == "1")
}

/// Waits for `f` to hold, as long as `SETTLE` at most: a command reaches the engine's thread when that thread next
/// runs. True when it held.
fn wait_until(mut f: impl FnMut() -> bool) -> bool {
    let t = std::time::Instant::now();
    loop {
        if f() {
            return true;
        }
        if t.elapsed() > SETTLE {
            return false;
        }
        sleep(2);
    }
}

#[test]
fn transport_on_the_silent_timer() {
    let e = Engine::new();
    assert!(e.settle(SETTLE));
    assert!(e.status().silent_output);
    e.load_song(song(1.0));
    sleep(30);
    assert_eq!(e.position(), 0.0);
    let t0 = std::time::Instant::now();
    e.play(None);
    assert!(wait_until(|| e.playing()), "playing after play");
    // (waits for what's asserted below, up to SETTLE: a device thread starved for a while is late, not wrong;
    // round-3 E9)
    assert!(wait_until(|| e.position() > 0.2), "the position moves");
    sleep(300u64.saturating_sub(t0.elapsed().as_millis() as u64));
    let p = e.position();
    // (against the time that really passed: on a loaded machine the sleep overshoots; P37.4)
    let slept = t0.elapsed().as_secs_f64().min(1.0);
    assert!(
        p > 0.2 && p < slept + 0.15,
        "position after {:.0} ms: {p}",
        slept * 1000.0
    );
    e.pause();
    let p1 = e.position();
    sleep(100);
    assert!((e.position() - p1).abs() < 0.02, "paused position moved");
    e.seek(0.8);
    assert!(
        wait_until(|| (e.position() - 0.8).abs() < 0.01),
        "seek to 0.8: {}",
        e.position()
    );
    e.play(None);
    sleep(400);
    assert!(wait_until(|| !e.playing()), "song should have ended");
    assert!(e.finished());
    // play again from the start after the end
    let t1 = std::time::Instant::now();
    e.toggle();
    assert!(wait_until(|| e.playing()), "playing again");
    sleep(50);
    // (from the start: against the time that really passed, as above; a loaded CI Mac overshot the sleep)
    let slept = t1.elapsed().as_secs_f64();
    let p = e.position();
    assert!(
        e.playing() && p < slept + 0.15,
        "position {p} after {:.0} ms",
        slept * 1000.0
    );
}

#[test]
fn position_never_steps_back_while_playing() {
    let e = Engine::new();
    e.settle(SETTLE);
    e.load_song(song(2.0));
    sleep(20);
    e.play(Some(0.0));
    let mut last = 0.0;
    for _ in 0..200 {
        let p = e.position();
        assert!(p >= last, "{p} < {last}");
        last = p;
        std::thread::sleep(Duration::from_micros(700));
    }
}

/// A loop going round: a seek back while playing shows at once and the clock carries on from there (it used to stay
/// at the old time until the song caught up, so the tab stayed at the loop's end).
#[test]
fn a_seek_back_while_playing_is_seen_at_once() {
    let e = Engine::new();
    e.settle(SETTLE);
    e.load_song(song(3.0));
    sleep(20);
    e.play(Some(1.5));
    assert!(
        wait_until(|| e.position() > 1.6),
        "playing on from 1.5: {}",
        e.position()
    );
    e.seek(0.5);
    let t = std::time::Instant::now();
    // (what the picture goes by too: at the seek's place, standing still until it's heard or already going)
    let c = e.heard_at(qrs_audio::clock::now_ns() as f64);
    assert!((c.song_time - 0.5).abs() < 0.03, "drawn: {}", c.song_time);
    let p = e.position();
    assert!((p - 0.5).abs() < 0.01, "right after the seek: {p}");
    sleep(150);
    // (on from 0.5 by the time that really passed: a starved device thread moves it less, never more)
    assert!(wait_until(|| e.position() >= 0.55), "150 ms on: {}", e.position());
    let p = e.position();
    let ran = t.elapsed().as_secs_f64();
    assert!(p < 0.5 + ran + 0.15, "{:.0} ms on: {p}", ran * 1000.0);
}

#[test]
fn preview_fades_in_and_out() {
    let e = Engine::new();
    e.settle(SETTLE);
    let clip = Clip {
        rate: 48000,
        samples: vec![0.1; 48000 * 2],
    };
    e.play_preview(clip, true, true);
    sleep(100);
    assert!(
        wait_until(|| e.previewing() && e.preview_position().0 > 0.0),
        "previewing"
    );
    let (pos, len) = e.preview_position();
    assert!(pos > 0.0 && (len - 1.0).abs() < 1e-6, "{pos} {len}");
    // it runs on between two blocks of audio (P62.3: read as the last block's end, a selection's cursor went in steps)
    let on = (0..400).any(|_| {
        let t = qrs_audio::clock::now_ns() as f64;
        let (a, b) = (
            e.preview_heard_at(t).0.song_time,
            e.preview_heard_at(t + 1e6).0.song_time,
        );
        sleep(1);
        (b - a - 0.001).abs() < 1e-6
    });
    assert!(on, "a millisecond on, a millisecond further");
    e.stop_preview(false);
    sleep(400);
    assert!(wait_until(|| !e.previewing()), "the preview stopped");
}

/// The loudest output over a while (the test signal plucks once a second and decays fast).
fn max_output_peak(e: &Engine, ms: u64) -> f32 {
    let start = std::time::Instant::now();
    let mut m = 0.0f32;
    while start.elapsed() < Duration::from_millis(ms) {
        m = m.max(e.meters().output_peak);
        sleep(5);
    }
    m
}

fn wait_onsets(e: &Engine, ms: u64) -> Vec<qrs_audio::rt::Onset> {
    let mut all = Vec::new();
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {
        all.extend(e.take_onsets());
        sleep(20);
    }
    all
}

#[test]
fn two_clock_guitar_path() {
    let e = Engine::new();
    e.open(Route {
        input: Some(InputRoute {
            device: null("null:sine"),
            channel: 0,
        }),
        output: Some(null("null")),
        exclusive: false,
        buffer: BufferSize::Frames(128),
        base_channel: 0,
    });
    assert!(e.settle(SETTLE));
    let st = e.status();
    assert!(st.input.is_some() && st.output.is_some() && !st.duplex, "{st:?}");
    e.load_song(song(5.0));
    sleep(20);
    e.take_onsets(); // plucks from before the song started
    e.play(Some(0.0));
    let onsets = wait_onsets(&e, 2300);
    assert!((2..=3).contains(&onsets.len()), "{} onsets", onsets.len());
    for o in &onsets {
        let t = o.song_time.expect("song time while playing");
        // the test signal plucks on whole seconds of input time
        assert!(t < 3.0, "{t}");
    }
    assert_eq!(e.meters().channel_count, 2);
    assert!(max_output_peak(&e, 1100) > 0.1, "the guitar is monitored");
    let mut buf = vec![0.0; 4096];
    assert!(e.capture().latest(&mut buf).is_some());
    assert!(buf.iter().any(|s| s.abs() > 0.01));
    // the two null clocks run in step, so the cushion shouldn't run dry after it primed
    check_gaps(e.stats().monitor_gaps, &e.stats());
}

/// P61: with the input gone its meter reads nothing (it held the last level, and the tuner went on naming a note).
#[test]
fn the_input_meter_drops_when_the_input_goes() {
    let e = Engine::new();
    let route = |input: bool| Route {
        input: input.then(|| InputRoute {
            device: null("null:sine"),
            channel: 0,
        }),
        output: Some(null("null")),
        exclusive: false,
        buffer: BufferSize::Frames(128),
        base_channel: 0,
    };
    e.open(route(true));
    assert!(e.settle(SETTLE));
    assert!(
        wait_until(|| e.meters().level > 0.0),
        "the test signal is metered"
    );
    e.open(route(false));
    assert!(e.settle(SETTLE));
    assert_eq!(e.meters().level, 0.0);
}

/// P61 M3: each pluck's song time against when the test signal really plucks (whole seconds of its input, a sample
/// count) and when the song was told to start, at full and at three quarter speed. An error in the engine's own
/// mapping of input time to song time shows here.
///
/// Song time is never given past what the output has rendered (`SongClock::at`). A real output is a buffer ahead; the
/// null one isn't, so on a busy PC a late output block holds a pluck's song time back a few ms. Such a run is tried
/// again; an error of the mapping is there every time.
#[test]
fn a_plucks_song_time_is_the_songs_time_at_that_moment() {
    for speed in [1.0, 0.75] {
        let mut said = Vec::new();
        while let Err(e) = pluck_times(speed) {
            said.push(e);
            assert!(said.len() < 5, "{speed}: wrong every time: {said:#?}");
        }
    }
}

fn pluck_times(speed: f64) -> Result<(), String> {
    use qrs_audio::clock::now_ns;
    let e = Engine::new();
    e.open(Route {
        input: Some(InputRoute {
            device: null("null:sine"),
            channel: 0,
        }),
        output: Some(null("null")),
        exclusive: false,
        buffer: BufferSize::Frames(128),
        base_channel: 0,
    });
    assert!(e.settle(SETTLE));
    e.load_song(song(8.0));
    if speed < 1.0 {
        let job = StretchJob::start(Arc::new(song(8.0)), speed, 0.0);
        assert!(wait_until(|| job.done()), "stretched");
        assert!(e.set_speed(speed, Some(job.buffer.clone())));
    }
    sleep(50);
    e.take_onsets();
    let before = now_ns() as f64 * 1e-9;
    e.play(Some(0.0));
    let after = now_ns() as f64 * 1e-9;
    assert!(e.playing());
    let onsets = wait_onsets(&e, 2500);
    let now = now_ns() as f64 * 1e-9;
    let check = |ok: bool, what: String| if ok { Ok(()) } else { Err(what) };
    check(
        (2..=3).contains(&onsets.len()),
        format!("{} onsets", onsets.len()),
    )?;
    let mut starts = Vec::new();
    for o in &onsets {
        // the pluck the signal made: on a whole second of its samples
        let off = (o.index + 24000) % 48000;
        assert!(off.abs_diff(24000) < 720, "{speed}: found at sample {}", o.index);
        let wall = o.wall_ns as f64 * 1e-9;
        check(
            wall > before - 0.05 && wall < now,
            format!("heard at {wall}, between {before} and {now}"),
        )?;
        // when song time 0 was heard, as this pluck's song time says it: within the call that started it (a
        // block is never run before its time; a starved device thread runs it late, hence the room before)
        let start = wall - o.song_time.expect("song time while playing") / speed;
        check(
            start > before - 0.05 && start < after + 0.001,
            format!("the song started at {start} by this pluck, but play() ran from {before} to {after}"),
        )?;
        starts.push((start, wall - o.index as f64 / 48000.0));
    }
    // and every pluck agrees
    for &(song, input) in &starts {
        check((song - starts[0].0).abs() < 0.002, format!("{starts:?}"))?;
        check((input - starts[0].1).abs() < 0.002, format!("{starts:?}"))?;
    }
    Ok(())
}

#[test]
fn duplex_guitar_path() {
    let e = Engine::new();
    e.open(Route {
        input: Some(InputRoute {
            device: null("null:sine"),
            channel: 1,
        }),
        output: Some(null("null:sine")),
        exclusive: false,
        buffer: BufferSize::Frames(64),
        base_channel: 0,
    });
    assert!(e.settle(SETTLE));
    assert!(e.status().duplex);
    assert_eq!(e.channel(), 1, "the route's channel is the one listened to");
    let onsets = wait_onsets(&e, 1600);
    assert!(!onsets.is_empty());
    assert!(onsets.iter().all(|o| o.song_time.is_none()), "no song playing");
    assert!(max_output_peak(&e, 1100) > 0.1, "the guitar is monitored");
    e.set_monitor(false);
    // (the output meter falls 20 dB a second, P58.10: 2.5 s takes the last pick 50 dB down)
    sleep(2500);
    assert!(max_output_peak(&e, 1100) < 0.001, "monitor off: {:?}", e.meters());
}

#[test]
fn reopening_keeps_the_song_and_position() {
    let e = Engine::new();
    e.settle(SETTLE);
    e.load_song(song(5.0));
    sleep(20);
    e.play(Some(1.0));
    assert!(wait_until(|| e.position() > 1.05), "playing from 1.0");
    sleep(200);
    let before = e.position();
    let t = std::time::Instant::now();
    e.open(Route {
        output: Some(null("null")),
        buffer: BufferSize::Frames(512),
        ..Default::default()
    });
    assert!(e.settle(SETTLE));
    sleep(50);
    assert!(wait_until(|| e.playing()), "still playing after reopen");
    let after = e.position();
    let ran = t.elapsed().as_secs_f64();
    assert!(
        after >= before - 0.05 && after < before + ran.max(0.35) + 0.15,
        "{before} -> {after} over {ran:.2} s"
    );
    assert_eq!(e.status().output.unwrap().block, 512);
}

#[test]
fn synth_player_renders_restarts_and_stops() {
    use qrs_audio::synth::{SynthNote, SynthPlayer, SynthState};
    use qrs_audio::tone::Preset;
    use qrs_formats::Techs;
    let e = Engine::new();
    e.settle(SETTLE);
    let note = |t: f64, string: i32, fret: i32| SynthNote {
        t,
        string,
        fret,
        sus: 0.0,
        tech: Techs::NONE,
        slide_to: -1,
        bend: 0.0,
        in_chord: false,
    };
    let notes = vec![
        note(0.0, 0, 3),
        note(0.25, 1, 5),
        note(0.5, 2, 5),
        note(0.75, 3, 4),
    ];
    let opens = vec![40, 45, 50, 55, 59, 64];
    let mut p = SynthPlayer::default();
    let wait_playing = |p: &mut SynthPlayer| {
        for _ in 0..300 {
            p.update(&e);
            if p.state == SynthState::Playing {
                return;
            }
            sleep(10);
        }
        panic!("the render never started");
    };
    let start = |p: &mut SynthPlayer, looped: bool| {
        p.start(
            notes.clone(),
            opens.clone(),
            0.0,
            1.0,
            1.0,
            false,
            looped,
            Preset::Clean.params(),
            e.rate(),
            Arc::new(|t| t),
        )
    };
    start(&mut p, false);
    assert_eq!(p.state, SynthState::Rendering);
    wait_playing(&mut p);
    sleep(100);
    let t = p.position(&e).expect("position while playing");
    assert!((0.0..1.0).contains(&t), "{t}");
    // restarting mid-way (Loop toggled): the new clip takes over
    start(&mut p, true);
    wait_playing(&mut p);
    sleep(1500); // longer than the clip: still going round
    p.update(&e);
    assert_eq!(p.state, SynthState::Playing);
    assert!(e.previewing());
    p.stop(&e);
    assert_eq!(p.state, SynthState::Idle);
    sleep(400);
    assert!(!e.previewing());
    // a one-shot runs out on its own
    start(&mut p, false);
    wait_playing(&mut p);
    sleep(2500);
    p.update(&e);
    assert_eq!(p.state, SynthState::Idle);
}

// -- the click and the drum loop (beat.rs) ----------------------------------------------------------------------

#[test]
fn the_click_plays_and_its_clock_follows() {
    use qrs_audio::beat::{BeatKind, BeatParams};
    let e = Engine::new();
    assert!(e.settle(SETTLE));
    let beat = || e.beat_clock().at(qrs_audio::clock::now_ns());
    assert!(!e.beat_clock().playing);
    let t = std::time::Instant::now();
    let click = BeatParams {
        kind: BeatKind::Click,
        bpm: 120.0,
        volume: 0.8,
    };
    e.beat_play(click);
    sleep(700);
    // (120 bpm: two beats a second, by the time that really passed; a starved device thread is behind, never ahead)
    assert!(
        wait_until(|| e.beat_clock().playing && beat() >= 0.8),
        "{}",
        beat()
    );
    let (at, ran) = (beat(), t.elapsed().as_secs_f64());
    assert!(at < 2.0 * ran + 0.4, "beat after {:.0} ms: {at}", ran * 1000.0);
    assert!(max_output_peak(&e, 600) > 0.2, "the click is heard");
    e.beat_stop();
    assert!(wait_until(|| !e.beat_clock().playing), "stopped");
    let b = beat();
    sleep(200);
    assert!(!e.beat_clock().playing && beat() == b, "stopped");
    // a reopened output plays on what was playing
    e.beat_play(BeatParams {
        kind: BeatKind::Drums,
        ..click
    });
    e.open(Route {
        output: Some(null("null")),
        buffer: BufferSize::Frames(256),
        ..Default::default()
    });
    assert!(e.settle(SETTLE));
    assert!(wait_until(|| e.beat_clock().playing), "playing again");
    assert!(max_output_peak(&e, 700) > 0.1, "the drums are heard");
}

/// Recording what's heard (P23.9): the song through the null output, streamed to a WAV as long as the wall clock
/// ran (a pause left out), the song's own samples in it.
#[test]
fn a_recording_is_as_long_as_it_ran() {
    use qrs_audio::recorder::Recorder;
    let e = Arc::new(Engine::new());
    e.open(Route {
        input: None,
        output: Some(null("null")),
        exclusive: false,
        buffer: BufferSize::Frames(256),
        base_channel: 0,
    });
    assert!(e.settle(SETTLE));
    e.load_song(song(10.0));
    e.play(None);
    let dir = std::env::temp_dir().join(format!("qrs-rec-e2e-{}", std::process::id()));
    let path = dir.join("take.wav");
    let t0 = std::time::Instant::now();
    let rec = Recorder::start(e.clone(), path.clone()).unwrap();
    sleep(1500);
    rec.set_paused(true);
    let paused_at = t0.elapsed().as_secs_f64();
    sleep(600);
    let p0 = std::time::Instant::now();
    rec.set_paused(false);
    sleep(700);
    assert!(!rec.paused());
    let saved = rec.stop().unwrap();
    let ran = paused_at + p0.elapsed().as_secs_f64();
    assert!(e.record_tap().is_none(), "the tap is off after stop");
    let (rate, ch, s) = qrs_audio::decode::read_wav_i16(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!((rate, ch), (48000, 2));
    let secs = s.len() as f64 / 2.0 / rate as f64;
    assert!((secs - saved.seconds).abs() < 1e-6, "{secs} vs {saved:?}");
    // the null clock runs on a sleeping thread and the pause lands on a 100 ms tick: within a few tenths
    // (a starved device thread records less than ran, never more)
    let short = if strict() { 0.4 } else { ran - 0.5 };
    assert!(
        secs < ran + 0.4 && secs > ran - short,
        "{secs} s recorded over {ran} s"
    );
    assert!(secs < 2.2 + 0.4, "the pause left out: {secs}");
    assert_eq!(saved.lost_seconds, 0.0);
    let peak = s.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0);
    assert!(peak > 4000, "the song is in it: peak {peak}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The master volume (P57.14, D730) turns down what's heard and leaves a recording at the mix's own level: a take
/// doesn't depend on how loud you listened.
#[test]
fn the_master_scales_what_you_hear_and_not_the_recording() {
    use qrs_audio::recorder::Recorder;
    let e = Arc::new(Engine::new());
    e.open(Route {
        input: None,
        output: Some(null("null")),
        exclusive: false,
        buffer: BufferSize::Frames(256),
        base_channel: 0,
    });
    assert!(e.settle(SETTLE));
    assert_eq!(e.master_gain(), 1.0, "the master starts at 100 %");
    e.set_song_gain(1.0);
    e.load_song(song(10.0));
    e.play(None);
    let full = max_output_peak(&e, 300);
    // the song is a 8000/32768 sine at unity, given back the decoder's headroom (P58.1)
    let want = 8000.0 / 32768.0 * qrs_audio::decode::SONG_MAKEUP;
    assert!((full - want).abs() < 0.02, "heard at 100 %: {full}");
    e.set_master_gain(0.25);
    assert_eq!(e.master_gain(), 0.25);
    sleep(100);
    // (the meter falls by 5 % a block, so wait it out before reading)
    let quiet = {
        let mut q = 1.0f32;
        assert!(
            wait_until(|| {
                q = e.meters().output_peak;
                q < want * 0.33
            }),
            "heard at 25 %: {q}"
        );
        q
    };
    assert!(quiet > want * 0.16, "heard at 25 %: {quiet}");
    let dir = std::env::temp_dir().join(format!("qrs-master-e2e-{}", std::process::id()));
    let path = dir.join("take.wav");
    let rec = Recorder::start(e.clone(), path.clone()).unwrap();
    sleep(500);
    rec.stop().unwrap();
    let (_, _, s) = qrs_audio::decode::read_wav_i16(&std::fs::read(&path).unwrap()).unwrap();
    let peak = s.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0);
    let rec_want = 8000.0 * qrs_audio::decode::SONG_MAKEUP;
    assert!(
        (rec_want * 0.95..=rec_want * 1.05).contains(&(peak as f32)),
        "recorded at the mix's level: {peak}"
    );
    e.set_master_gain(3.0);
    assert_eq!(e.master_gain(), 1.0, "clamped to 100 %");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A tone of NAM captures (P33): the guitar path's plucks are found as with any tone (the scorer hears the dry input,
/// before the tone), at their song times, and the captures' sound is monitored.
#[test]
fn a_nam_board_leaves_the_plucks_alone() {
    use qrs_audio::board::{Block, Board, nam};
    use qrs_audio::tone::ToneSpec;
    let tiny = r#"{"version": "0.5.4", "architecture": "WaveNet", "sample_rate": 48000,
        "config": {"layers": [{"input_size": 1, "condition_size": 1, "channels": 1, "head_size": 1,
            "kernel_size": 1, "dilations": [1], "activation": "Tanh", "gated": false, "head_bias": false}],
            "head": null, "head_scale": 1.0},
        "weights": [1.0, 2.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0]}"#;
    nam::register_nam(7701, tiny).unwrap();
    nam::register_nam(7702, tiny).unwrap();
    let mut pedal = Block::of("pedal_nam").unwrap();
    pedal.asset = 7701;
    let mut amp = Block::of("amp_nam").unwrap();
    amp.asset = 7702;
    let e = Engine::new();
    e.open(Route {
        input: Some(InputRoute {
            device: null("null:sine"),
            channel: 0,
        }),
        output: Some(null("null")),
        exclusive: false,
        buffer: BufferSize::Frames(128),
        base_channel: 0,
    });
    assert!(e.settle(SETTLE));
    e.set_tone(ToneSpec::Board {
        board: Board::new(vec![pedal, amp]),
    });
    e.load_song(song(5.0));
    sleep(20);
    e.take_onsets();
    e.play(Some(0.0));
    let onsets = wait_onsets(&e, 2300);
    assert!((2..=3).contains(&onsets.len()), "{} onsets", onsets.len());
    for o in &onsets {
        assert!(o.song_time.expect("song time while playing") < 3.0);
    }
    assert!(max_output_peak(&e, 1100) > 0.05, "the captures are heard");
    check_gaps(e.stats().monitor_gaps, &e.stats());
}

/// P63: the dry guitar kept beside a recording is the capture ring's own samples, from the moment Record was pressed; a
/// pause is left out of both files alike.
#[test]
fn the_dry_take_is_the_guitar_to_the_sample() {
    use qrs_audio::recorder::{Recorder, dry_beside};
    let e = Arc::new(Engine::new());
    e.open(Route {
        input: Some(InputRoute {
            device: null("null:sine"),
            channel: 0,
        }),
        output: Some(null("null:sine")),
        exclusive: false,
        buffer: BufferSize::Frames(128),
        base_channel: 0,
    });
    assert!(e.settle(SETTLE));
    let dir = std::env::temp_dir().join(format!("qrs-dry-e2e-{}", std::process::id()));
    let path = dir.join("take.wav");
    // not asked for: not there
    let rec = Recorder::start(e.clone(), path.clone()).unwrap();
    sleep(150);
    assert!(rec.stop().unwrap().dry.is_none() && !dry_beside(&path).exists());

    let rec = Recorder::start_with_dry(e.clone(), path.clone()).unwrap();
    sleep(1200);
    let saved = rec.stop().unwrap();
    let dry = saved.dry.expect("a dry file");
    assert_eq!(dry.path, dir.join("take (dry).wav"));
    assert_eq!((dry.lost_seconds, &dry.cut_short), (0.0, &None));
    let (x, rate) = qrs_audio::riff::read_mono(&dry.path).unwrap();
    assert_eq!(rate, 48000);
    assert!((x.len() as f64 / rate as f64 - dry.seconds).abs() < 1e-9);
    let mut ring = vec![0.0f32; x.len()];
    assert!(e.capture().read(dry.start, &mut ring));
    let off = x.iter().zip(&ring).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(off < 1.0 / 8_388_608.0, "{off}: to 24 bits");
    assert!(x.iter().any(|v| v.abs() > 0.1), "the guitar is in it");
    println!("wet {:.3} s, dry {:.3} s", saved.seconds, dry.seconds);
    assert!((saved.seconds - dry.seconds).abs() < 0.05);

    let rec = Recorder::start_with_dry(e.clone(), path.clone()).unwrap();
    sleep(500);
    rec.set_paused(true);
    sleep(700);
    rec.set_paused(false);
    sleep(500);
    let saved = rec.stop().unwrap();
    let dry = saved.dry.unwrap();
    println!("paused: wet {:.3} s, dry {:.3} s", saved.seconds, dry.seconds);
    assert!((saved.seconds - dry.seconds).abs() < 0.05, "paused together");
    assert!(dry.seconds < 1.0 + 0.5);
    let _ = std::fs::remove_dir_all(&dir);
}
