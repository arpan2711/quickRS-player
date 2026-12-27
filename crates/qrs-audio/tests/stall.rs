//! P61: a device that stops calling without saying so is treated as lost. In a test program of its own: the stall is
//! a switch for every null device in the process.

use std::time::{Duration, Instant};

use qrs_audio::backend::{Backend, BufferSize, DeviceId, null};
use qrs_audio::engine::Event;
use qrs_audio::{Engine, Route};

#[test]
fn a_stream_that_stops_calling_is_lost() {
    let e = Engine::new();
    e.open(Route {
        input: None,
        output: Some(DeviceId {
            backend: Backend::Null,
            id: "null:sine".into(),
        }),
        exclusive: false,
        buffer: BufferSize::Default,
        base_channel: 0,
    });
    assert!(e.settle(Duration::from_secs(10)));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!e.events().iter().any(|ev| matches!(ev, Event::OutputLost(_))));
    null::set_stalled(true);
    let t = Instant::now();
    let lost = loop {
        if let Some(Event::OutputLost(m)) = e
            .events()
            .into_iter()
            .find(|ev| matches!(ev, Event::OutputLost(_)))
        {
            break m;
        }
        assert!(t.elapsed() < Duration::from_secs(15), "never noticed");
        std::thread::sleep(Duration::from_millis(50));
    };
    null::set_stalled(false);
    assert!(lost.contains("stopped responding"), "{lost}");
}
