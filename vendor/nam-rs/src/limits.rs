//! quickRS (P61 round 2, H2): how big a capture may be before anything is allocated for it. A file of a few hundred
//! bytes asked for 8 TB (one dilation of 10^12), which ends the process. Every size the runtime allocates, loops over
//! or processes with is checked here; a real capture (16 channels, kernels of a few taps, dilations in the hundreds,
//! tens of layers) is far inside each limit.

use crate::error::Error;
use crate::model::{ModelConfig, NamModel, WaveNetConfig};

pub(crate) const MAX_KERNEL: usize = 4096;
pub(crate) const MAX_DILATION: usize = 1 << 16;
/// Channels, bottleneck, head, condition and LSTM hidden widths.
pub(crate) const MAX_CHANNELS: usize = 512;
/// Layers in one layer-array (also an LSTM's), layer-arrays, submodels, nested condition_dsps.
pub(crate) const MAX_LAYERS: usize = 256;
pub(crate) const MAX_ARRAYS: usize = 32;
pub(crate) const MAX_SUBMODELS: usize = 32;
const MAX_NESTING: usize = 4;
/// The longest block the runtime processes at once (`wavenet::conv::MAX_BLOCK`).
const BLOCK: usize = 1024;
/// Samples of history: 11 s at 48 kHz.
const MAX_RECEPTIVE_FIELD: usize = 1 << 19;
/// f32s of history and scratch one model (with its submodels and condition_dsp) may hold: 256 MB.
const MAX_STATE: usize = 1 << 26;
/// The scratch blocks each layer keeps per channel of its widest signal (an upper bound).
const BLOCKS_PER_LAYER: usize = 12;
const RATES: std::ops::RangeInclusive<f64> = 8_000.0..=384_000.0;

pub(crate) fn refuse(why: impl std::fmt::Display) -> Error {
    Error::UnsupportedFeature(format!("too large or malformed: {why}"))
}

fn within(n: usize, max: usize, what: &str) -> Result<usize, Error> {
    if n == 0 || n > max {
        return Err(refuse(format_args!("{what} is {n} (1 to {max})")));
    }
    Ok(n)
}

/// Refuses a model whose sizes would ask for too much. Cheap: no allocation in proportion to the sizes.
pub(crate) fn check(model: &NamModel) -> Result<(), Error> {
    let mut state = 0usize;
    walk(model, 0, &mut state)?;
    Ok(())
}

/// The model's receptive field; adds what it allocates to `state`.
fn walk(model: &NamModel, depth: usize, state: &mut usize) -> Result<usize, Error> {
    if depth > MAX_NESTING {
        return Err(refuse("models nested too deep"));
    }
    if let Some(r) = model.sample_rate {
        if !RATES.contains(&r) {
            return Err(refuse(format_args!("sample rate {r} Hz")));
        }
    }
    match &model.config {
        ModelConfig::WaveNet(cfg) => wavenet(cfg, depth, state),
        ModelConfig::Lstm(cfg) => {
            within(cfg.input_size, 1, "LSTM input_size")?;
            let h = within(cfg.hidden_size, MAX_CHANNELS, "LSTM hidden_size")?;
            let n = within(cfg.num_layers, MAX_LAYERS, "LSTM num_layers")?;
            add_state(state, n * (4 * h * (2 * h) + 16 * h))?;
            Ok(0)
        }
        ModelConfig::Slimmable(cfg) => {
            if cfg.submodels.len() > MAX_SUBMODELS {
                return Err(refuse("too many submodels"));
            }
            let mut rf = 0;
            for sm in &cfg.submodels {
                rf = rf.max(walk(&sm.model, depth + 1, state)?);
            }
            Ok(rf)
        }
    }
}

/// The channels a condition_dsp hands on (`Model::num_output_channels`).
fn out_channels(model: &NamModel, depth: usize) -> usize {
    match &model.config {
        ModelConfig::WaveNet(c) => c
            .post_stack_head
            .as_ref()
            .map(|h| h.out_channels)
            .or_else(|| c.layers.last().map(|l| l.head_size))
            .unwrap_or(1),
        ModelConfig::Slimmable(c) => match c.submodels.last() {
            Some(sm) if depth <= MAX_NESTING => out_channels(&sm.model, depth + 1),
            _ => 1,
        },
        ModelConfig::Lstm(_) => 1,
    }
}

fn add_state(state: &mut usize, more: usize) -> Result<(), Error> {
    *state = state.saturating_add(more);
    if *state > MAX_STATE {
        return Err(refuse("the model needs more than 256 MB"));
    }
    Ok(())
}

/// (every factor is bounded before it's multiplied, so nothing here can overflow)
fn wavenet(cfg: &WaveNetConfig, depth: usize, state: &mut usize) -> Result<usize, Error> {
    within(cfg.layers.len(), MAX_ARRAYS, "layer-arrays")?;
    let cond_out = cfg.condition_dsp.as_ref().map_or(1, |m| out_channels(m, 0));
    let mut rf = match &cfg.condition_dsp {
        Some(m) => walk(m, depth + 1, state)?.max(1),
        None => 1,
    };
    let mut width_in = 1;
    for la in &cfg.layers {
        within(la.dilations.len(), MAX_LAYERS, "layers")?;
        let channels = within(la.channels, MAX_CHANNELS, "channels")?;
        let bottleneck = within(la.bottleneck, MAX_CHANNELS, "bottleneck")?;
        let head = within(la.head_size, MAX_CHANNELS, "head_size")?;
        let cond = within(la.condition_size, MAX_CHANNELS, "condition_size")?;
        let head1x1 = within(
            la.head1x1.out_channels.unwrap_or(channels),
            MAX_CHANNELS,
            "head1x1 out_channels",
        )?;
        let head_k = within(la.head_kernel_size, MAX_KERNEL, "head kernel_size")?;
        // (a signal of another width than the one that feeds it would be read past its end while playing)
        if la.input_size != width_in {
            return Err(refuse(format_args!(
                "layer-array input_size {} where {width_in} channel(s) feed it",
                la.input_size
            )));
        }
        if la.condition_size != cond_out {
            return Err(refuse(format_args!(
                "condition_size {cond} where the condition signal has {cond_out} channel(s)"
            )));
        }
        width_in = channels;
        let widest = channels.max(2 * bottleneck).max(head1x1).max(cond).max(head);
        for (&k, &d) in la.kernel_sizes.iter().zip(&la.dilations) {
            let k = within(k, MAX_KERNEL, "kernel_size")?;
            let d = within(d, MAX_DILATION, "dilation")?;
            let history = (k - 1) * d;
            rf += history;
            if rf > MAX_RECEPTIVE_FIELD {
                return Err(refuse("the receptive field is longer than 11 s"));
            }
            add_state(state, channels * (2 * history + BLOCK))?;
            add_state(state, BLOCKS_PER_LAYER * widest * BLOCK)?;
        }
        rf += head_k - 1;
        add_state(state, widest * (2 * head_k + BLOCKS_PER_LAYER * BLOCK))?;
    }
    if let Some(h) = &cfg.post_stack_head {
        within(h.kernel_sizes.len(), MAX_LAYERS, "head convs")?;
        let widest = within(h.channels, MAX_CHANNELS, "head channels")?
            .max(within(h.out_channels, MAX_CHANNELS, "head out_channels")?)
            .max(width_in)
            .max(cfg.layers.last().map_or(1, |l| l.head_size));
        for &k in &h.kernel_sizes {
            let k = within(k, MAX_KERNEL, "head kernel_sizes")?;
            rf += k - 1;
            add_state(state, widest * (2 * k + 3 * BLOCK))?;
        }
    }
    if rf > MAX_RECEPTIVE_FIELD {
        return Err(refuse("the receptive field is longer than 11 s"));
    }
    Ok(rf)
}
