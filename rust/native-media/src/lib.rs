//! Standalone native media backend for the Rust SIGame experiment.
mod asset;
#[path = "../../shared/siq_archive.rs"]
mod siq_archive;

pub use asset::{MediaAsset, MediaKind};

#[cfg(feature = "native")]
mod playback;
#[cfg(feature = "native")]
pub use playback::{Playback, PlaybackEvent, PlaybackState};
