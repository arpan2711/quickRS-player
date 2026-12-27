//! P61 round 2, M4: after a crash the sound stops before the message box, and stays stopped though a device is
//! opened again while the box waits.

use std::time::{Duration, Instant};

use qrs_audio::backend::null::STAND_IN;
use qrs_audio::backend::{Backend, BufferSize, DeviceId};
use qrs_audio::{Engine, InputRoute, Route};

fn open(e: &Engine, buffer: u32) {
    let null = |id: &str| DeviceId {
        backend: Backend::Null,
        id: id.into(),
    };
    e.open(Route {
        input: Some(InputRoute {
            device: null(STAND_IN),
            channel: 0,
        }),
        output: Some(null(STAND_IN)),
        exclusive: false,
        buffer: BufferSize::Frames(buffer),
        base_channel: 0,
    });
    assert!(e.settle(Duration::from_secs(10)));
}

fn loudest(e: &Engine) -> f32 {
    let (t, mut m) = (Instant::now(), 0.0f32);
    while t.elapsed() < Duration::from_millis(1200) {
        m = m.max(e.meters().output_peak);
        std::thread::sleep(Duration::from_millis(10));
    }
    m
}

#[test]
fn silence_quiets_the_guitar_for_good() {
    let e = Engine::new();
    open(&e, 256);
    e.set_monitor(true);
    assert!(loudest(&e) > 0.03);
    assert!(e.silence());
    // (the output meter falls 20 dB a second)
    std::thread::sleep(Duration::from_millis(2500));
    assert!(loudest(&e) < 0.001);
    open(&e, 512);
    std::thread::sleep(Duration::from_millis(2500));
    assert!(loudest(&e) < 0.001, "heard again after a reopen");
}

/// R3 L7: leaving the amp room while saving after a crash asked for the monitor again.
#[test]
fn nothing_brings_the_sound_back_after_silence() {
    let e = Engine::new();
    open(&e, 256);
    e.set_monitor(true);
    assert!(e.monitor_heard());
    assert!(e.silence());
    e.set_monitor(true);
    e.set_master_gain(1.0);
    assert!(!e.monitor_heard(), "the monitor is on again");
    std::thread::sleep(Duration::from_millis(2500));
    assert!(loudest(&e) < 0.001, "heard again");
}
