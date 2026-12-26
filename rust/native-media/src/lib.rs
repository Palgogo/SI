//! Standalone native media backend for the Rust SIGame experiment.
mod asset;

pub use asset::{MediaAsset, MediaKind};

#[cfg(feature = "native")]
mod playback;
#[cfg(feature = "native")]
pub use playback::{Playback, PlaybackEvent, PlaybackState};
