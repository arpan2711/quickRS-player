//! P54.41 device stress (D649): the engine on the null devices while they are pulled out and plugged back in over
//! and over, and while the route is switched as fast as a person clicking through Settings › Sound (devices, duplex
//! and two-clock, exclusive on and off, every buffer size). The song must keep its place and keep going (the silent
//! timer while no output is there), every loss must come back, and the engine must end up on the last route asked
//! for. One test per file: the unplug switch is global to the process.

use std::sync::Arc;
use std::time::{Duration, Instant};

use qrs_audio::backend::null::set_unplugged;
use qrs_audio::backend::{Backend, BufferSize, DeviceId};
use qrs_audio::decode::SongBuffer;
use qrs_audio::{Engine, Event, InputRoute, Route};

fn null(id: &str) -> DeviceId {
    DeviceId {
        backend: Backend::Null,
        id: id.into(),
    }
}

fn song(seconds: f64) -> SongBuffer {
    let n = (48000.0 * seconds) as usize;
    SongBuffer {
        rate: 48000,
        samples: Arc::new(vec![0i16; n * 2]),
    }
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn wait_until(secs: u64, mut f: impl FnMut() -> bool) -> bool {
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(secs) {
        if f() {
            return true;
        }
        sleep(5);
    }
    false
}

fn route(i: usize) -> Route {
    let bufs = [64u32, 128, 256, 512, 1024];
    let input = |id: &str| {
        Some(InputRoute {
            device: null(id),
            channel: (i % 3) as i32 - 1,
        })
    };
    let (input, output) = match i % 4 {
        0 => (input("null:sine"), Some(null("null:sine"))), // duplex
        1 => (input("null:sine"), Some(null("null"))),      // two clocks
        2 => (None, Some(null("null:sine"))),               // output only
        _ => (input("null:sine"), None),                    // no output: the silent timer
    };
    Route {
        input,
        output,
        exclusive: i.is_multiple_of(2),
        buffer: BufferSize::Frames(bufs[i % bufs.len()]),
        base_channel: 0,
    }
}

fn count(e: &Engine, lost: &mut u32, back: &mut u32) {
    for ev in e.events() {
        match ev {
            Event::InputLost(_) | Event::OutputLost(_) => *lost += 1,
            Event::InputBack(_) | Event::OutputBack(_) => *back += 1,
            Event::Changed => {}
        }
    }
}

#[test]
fn unplugging_and_switching_devices_never_loses_the_song() {
    let e = Engine::new();
    e.open(route(0));
    assert!(e.settle(Duration::from_secs(10)));
    e.load_song(song(3600.0));
    e.set_monitor(true);
    sleep(20);
    e.play(Some(0.0));
    assert!(wait_until(10, || e.position() > 0.05), "playing");
    let duration = e.duration();

    // 1. unplug / replug 40 times, at random-ish intervals
    let (mut lost, mut back) = (0u32, 0u32);
    let mut last = e.position();
    for k in 0..40u64 {
        set_unplugged(true);
        sleep(60 + (k * 37) % 300);
        assert!(
            wait_until(10, || {
                let s = e.status();
                s.input_error.is_some() || s.output_error.is_some() || s.silent_output
            }),
            "unplug #{k} seen: {:?}",
            e.status()
        );
        let p = e.position();
        assert!(
            p >= last - 0.05,
            "unplug #{k}: the song stepped back {last} -> {p}"
        );
        set_unplugged(false);
        assert!(
            wait_until(15, || {
                let s = e.status();
                s.input.is_some() && s.output.is_some() && s.input_error.is_none() && s.output_error.is_none()
            }),
            "replug #{k} came back: {:?}",
            e.status()
        );
        count(&e, &mut lost, &mut back);
        last = e.position();
        sleep((k * 53) % 200);
    }
    assert!(e.playing(), "still playing after the unplugging");
    // every loss said is answered (a duplex device said its input came back too: it was said lost with it)
    // (the engine shows a device as running just before it says it's back: the last word may still be on its way)
    wait_until(5, || {
        count(&e, &mut lost, &mut back);
        back >= lost
    });
    assert!(lost > 0 && back == lost, "losses {lost}, comebacks {back}");

    // 2. switch the route 200 times, most without waiting for the last switch to land
    for i in 0..200 {
        e.open(route(i));
        if i % 10 == 0 {
            assert!(e.settle(Duration::from_secs(10)), "switch {i} settled");
        } else {
            sleep(i as u64 % 7);
        }
        if i % 25 == 0 {
            // a pull-out in the middle of the switching
            set_unplugged(true);
            sleep(30);
            set_unplugged(false);
        }
    }
    let want = route(199);
    assert!(e.settle(Duration::from_secs(10)));
    assert!(
        wait_until(15, || {
            let s = e.status();
            s.route == want && s.input.is_some() && s.input_error.is_none()
        }),
        "ends on the last route: {:?}",
        e.status()
    );
    let p0 = e.position();
    sleep(300);
    let p1 = e.position();
    assert!(e.playing() && p1 > p0, "still playing at the end: {p0} -> {p1}");
    assert!((e.duration() - duration).abs() < 1e-9, "the song is the same");
    // the song clock ran the whole time (wall time ~ song time, give or take the switching)
    eprintln!(
        "device stress: {lost} losses, {back} comebacks, song at {p1:.1} s, stats {:?}",
        e.stats()
    );
}
