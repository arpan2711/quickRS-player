//! A .nam file asking for more than any capture needs is refused with a reason, before anything is allocated for it
//! (P61 round 2, H2). Each of these ended the process, panicked, or never returned.

use qrs_audio::board::{self, nam};

/// A one-layer WaveNet (10 weights) with the given fields in place of the usual ones.
fn wavenet(channels: usize, kernel: u64, dilation: u64, condition: usize, rate: f64) -> String {
    let w = ["0.1"; 10].join(",");
    format!(
        r#"{{"version":"0.5.4","architecture":"WaveNet","config":{{"layers":[{{"input_size":1,
        "condition_size":{condition},"channels":{channels},"head_size":1,"kernel_size":{kernel},
        "dilations":[{dilation}],"activation":"Tanh","gated":false,"head_bias":false}}],
        "head":null,"head_scale":0.02}},"weights":[{w}],"sample_rate":{rate}}}"#
    )
}

fn refused(id: u32, json: &str) {
    let e = nam::register_nam(id, json).expect_err("a bad capture was accepted");
    assert!(e.contains("too large or malformed") || e.contains("layer"), "{e}");
    assert!(nam::capture_info(id).is_none());
}

#[test]
fn an_ordinary_capture_plays() {
    nam::register_nam(77, &wavenet(1, 3, 2, 1, 48000.0)).unwrap();
    let mut b = board::Board::default();
    let mut k = board::Block::of("amp_nam").unwrap();
    k.asset = 77;
    b.blocks = vec![k];
    assert!(
        board::render(&b, 48000, &vec![0.1; 4800])
            .iter()
            .all(|x| x.is_finite())
    );
}

#[test]
fn a_huge_dilation_is_refused() {
    // (8 TB of history: the allocator ended the process)
    refused(1, &wavenet(1, 3, 1_000_000_000_000, 1, 48000.0));
    // (wraps usize: a panic here, a ring of one sample in a release build)
    refused(2, &wavenet(1, 3, 1 << 63, 1, 48000.0));
}

#[test]
fn a_huge_receptive_field_is_refused() {
    refused(3, &wavenet(1, 3, 60_000_000, 1, 48000.0));
}

#[test]
fn a_huge_rate_is_refused() {
    refused(4, &wavenet(1, 3, 2, 1, 1e15));
}

#[test]
fn a_condition_width_nothing_feeds_is_refused() {
    // (16 weights: two condition rows, where one is fed; it panicked on the first block played)
    let json = wavenet(1, 3, 2, 2, 48000.0).replace(&["0.1"; 10].join(","), &["0.1"; 11].join(","));
    refused(5, &json);
}

#[test]
fn an_lstm_of_endless_empty_layers_is_refused() {
    // (no width, so no weights per layer: counting them looped 10^15 times)
    let json = r#"{"version":"0.5.4","architecture":"LSTM",
        "config":{"input_size":1,"hidden_size":0,"num_layers":1000000000000000},"weights":[0.5]}"#;
    refused(6, json);
}
