//! Pitch, onset and note detection, scoring and key guessing on audio buffers (no devices, no UI), and the ear
//! training's note-by-note checks.

pub mod chordname;
pub mod detect;
pub mod dyndiff;
pub mod ear;
pub mod hold;
pub mod hwcamera;
pub mod instrument;
pub mod keyguess;
pub mod onsets;
pub mod parts;
pub mod pitch;
pub mod similar;
pub mod spectrum;
pub mod take;
pub mod testsig;

pub use detect::{Held, Judgement, Pluck, SampleSource, Scorer};
pub use spectrum::Spectra;
