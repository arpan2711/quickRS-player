//! `backend::only_null` (D900): no real device is listed or opened. In a test program of its own, since it can't
//! be turned off again.

use std::time::Duration;

use qrs_audio::backend::{self, Backend, BufferSize, DeviceId, OutputRequest};
use qrs_audio::{Audio, AudioPrefs};

#[test]
fn only_the_no_device_backend_is_listed_or_opened() {
    backend::only_null();
    assert!(backend::enumerate().iter().all(|d| d.id.backend == Backend::Null));
    assert!(backend::asio_driver_names().is_empty());
    for b in [Backend::Wasapi, Backend::Asio, Backend::System] {
        assert!(backend::enumerate_only(b).is_empty(), "{b:?}");
        let req = OutputRequest {
            device: DeviceId {
                backend: b,
                id: "any".into(),
            },
            buffer: BufferSize::Default,
            exclusive: false,
            rate: None,
        };
        let opened = backend::open_output(&req, &mut |_| unreachable!("opened {b:?}"));
        assert!(opened.is_err(), "{b:?}");
    }
    let audio = Audio::start(AudioPrefs::default(), Vec::new());
    assert!(audio.wait_ready(Duration::from_secs(20)));
    assert!(audio.devices().iter().all(|d| d.id.backend == Backend::Null));
}
