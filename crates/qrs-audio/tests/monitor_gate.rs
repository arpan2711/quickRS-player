//! P61.9b: monitoring is allowed for one input. A device that opens in its place (Automatic falling back to a
//! laptop mic) is muted until the app allows it, though the app may draw no frame meanwhile; the same device
//! reopening or coming back stays heard. One test per file: the unplug switch is global to the process.

use std::time::{Duration, Instant};

use qrs_audio::backend::null::{STAND_IN, set_unplugged};
use qrs_audio::backend::{Backend, BufferSize, DeviceId};
use qrs_audio::{Engine, InputRoute, Route};

/// The interface and the microphone that takes its place.
const A: &str = STAND_IN;
const B: &str = "null:sine";

fn null(id: &str) -> DeviceId {
    DeviceId {
        backend: Backend::Null,
        id: id.into(),
    }
}

fn open(e: &Engine, input: Option<&str>, output: &str, buffer: u32) {
    e.open(Route {
        input: input.map(|id| InputRoute {
            device: null(id),
            channel: 0,
        }),
        output: Some(null(output)),
        exclusive: false,
        buffer: BufferSize::Frames(buffer),
        base_channel: 0,
    });
    assert!(e.settle(Duration::from_secs(10)));
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// The loudest the output gets over 1.2 s (the test signal plucks once a second).
fn loudest(e: &Engine) -> f32 {
    let t = Instant::now();
    let mut max = 0.0f32;
    while t.elapsed() < Duration::from_millis(1200) {
        max = max.max(e.meters().output_peak);
        sleep(10);
    }
    max
}

fn assert_heard(e: &Engine, what: &str) {
    assert!(loudest(e) > 0.03, "{what}: not heard");
}

fn assert_muted(e: &Engine, what: &str) {
    // (the output meter falls 20 dB a second)
    sleep(2500);
    let p = loudest(e);
    assert!(p < 0.001, "{what}: heard at {p}");
}

#[test]
fn a_device_that_takes_another_s_place_is_muted_until_allowed() {
    // one device both ways (one callback), and two devices (the cushion)
    for (duplex, buffer) in [(true, 256), (false, 128)] {
        let out = |input: &'static str| if duplex { input } else { "null" };
        let e = Engine::new();
        open(&e, Some(A), out(A), buffer);
        e.set_monitor(true);
        assert_heard(&e, "allowed");

        // the same device again, at another buffer
        open(&e, Some(A), out(A), 512);
        assert_heard(&e, "reopened");

        // another takes its place: quiet, though the setting is still on
        open(&e, Some(B), out(B), buffer);
        assert_muted(&e, "fallback");
        assert!(e.monitor());
        // ... also when the output is opened again
        open(&e, Some(B), out(B), 512);
        assert_muted(&e, "fallback reopened");

        // the first is back before the app ever looked
        open(&e, Some(A), out(A), buffer);
        assert_heard(&e, "back");

        // no input for a while (waiting for the interface), and the app applies its setting meanwhile
        open(&e, None, "null", buffer);
        e.set_monitor(true);
        open(&e, Some(A), out(A), buffer);
        assert_heard(&e, "back after a wait");
        open(&e, None, "null", buffer);
        e.set_monitor(true);
        open(&e, Some(B), out(B), buffer);
        assert_muted(&e, "another after a wait");

        // the app allows this one
        e.set_monitor(true);
        assert_heard(&e, "allowed now");

        // switched off by hand, unplugged, the app turning "on" with nothing there, and plugged in again
        e.set_monitor(false);
        assert_muted(&e, "off");
        open(&e, None, "null", buffer);
        e.set_monitor(true);
        open(&e, Some(B), out(B), buffer);
        assert_muted(&e, "off, unplugged, back");
        e.set_monitor(true);
        assert_heard(&e, "allowed again");
    }

    // allowed with no input at all: the first to turn up is quiet
    let e = Engine::new();
    e.set_monitor(true);
    open(&e, Some(B), "null", 256);
    assert_muted(&e, "a first input nobody allowed");

    // pulled out and plugged in again: the engine brings it back by itself, heard as before
    let e = Engine::new();
    open(&e, Some(A), "null", 256);
    e.set_monitor(true);
    assert_heard(&e, "before the pull");
    set_unplugged(true);
    sleep(500);
    set_unplugged(false);
    let t = Instant::now();
    while e.status().input.is_none() && t.elapsed() < Duration::from_secs(10) {
        sleep(20);
    }
    sleep(200);
    assert_heard(&e, "replugged");
}
