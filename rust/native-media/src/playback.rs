use crate::{MediaAsset, MediaKind};
use gst::prelude::*;
use gstreamer as gst;
use std::time::Duration;

/// GStreamer's confirmed top-level pipeline state, not the requested state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlaybackState {
    Stopped,
    Ready,
    Paused,
    Playing,
    Unknown,
}

/// Backend events consumed by the host rather than game logic itself.
#[derive(Clone, Debug, PartialEq)]
pub enum PlaybackEvent {
    StateChanged(PlaybackState),
    DurationChanged(Option<u64>),
    Buffering(i32),
    AsyncDone,
    EndOfStream,
    Error(String),
    Warning(String),
}

/// Plays one local asset. Use one instance per active clip.
///
/// This backend is intentionally independent of Iced and the SI game state.
/// A video clip uses GStreamer's default native video sink (typically its own
/// window); a future board adapter can pass an explicit video sink to
/// `open_with_sinks` instead.
pub struct Playback {
    pipeline: gst::Element,
    bus: gst::Bus,
    // Keep extracted data alive until after pipeline teardown.
    _asset: MediaAsset,
}

impl Playback {
    /// Construct a stopped playback session with automatic native sinks.
    pub fn open(asset: MediaAsset) -> Result<Self, String> {
        Self::open_with_sinks(asset, None, None)
    }

    /// Allow a future native screen adapter to supply its own GStreamer sinks.
    /// The caller must pass properly constructed compatible sink elements.
    pub fn open_with_sinks(
        asset: MediaAsset,
        audio_sink: Option<gst::Element>,
        video_sink: Option<gst::Element>,
    ) -> Result<Self, String> {
        gst::init().map_err(|e| format!("initialize GStreamer: {e}"))?;
        let pipeline = gst::ElementFactory::make("playbin")
            .build()
            .map_err(|e| format!("create playbin (check GStreamer plugins): {e}"))?;
        let uri = gst::glib::filename_to_uri(asset.path(), None)
            .map_err(|e| format!("convert local clip path to URI: {e}"))?;
        pipeline.set_property("uri", uri.as_str());
        // Audio questions must never create a second video/visualization
        // window, even if a real MP3 carries embedded artwork or a container
        // is mislabeled. Keep all other playbin defaults intact.
        if asset.kind() == MediaKind::Audio {
            configure_audio_only(&pipeline)?;
        }
        if let Some(sink) = audio_sink {
            pipeline.set_property("audio-sink", &sink);
        }
        if let Some(sink) = video_sink {
            pipeline.set_property("video-sink", &sink);
        }
        let bus = pipeline
            .bus()
            .ok_or("playbin does not provide a message bus")?;
        Ok(Self {
            pipeline,
            bus,
            _asset: asset,
        })
    }

    /// Request playback. State changes may complete asynchronously.
    pub fn play(&self) -> Result<(), String> {
        self.set_state(gst::State::Playing)
    }

    /// Pause without resetting position. Can also be used to preroll before seeking.
    pub fn pause(&self) -> Result<(), String> {
        self.set_state(gst::State::Paused)
    }

    /// Request teardown. A subsequent play starts the same asset from the beginning.
    pub fn stop(&self) -> Result<(), String> {
        self.set_state(gst::State::Null)
    }

    /// Seek to an absolute position in milliseconds after preroll.
    /// Rejects requests beyond a known duration. Exact frame/timestamp matching
    /// depends on codec, container and GStreamer decoder.
    pub fn seek_ms(&self, position: u64) -> Result<(), String> {
        // ClockTime::NONE is reserved and ClockTime stores nanoseconds.
        if position > (u64::MAX - 1) / 1_000_000 {
            return Err("seek timestamp out of range".into());
        }
        if self
            .duration_ms()
            .is_some_and(|duration| position > duration)
        {
            return Err("seek exceeds clip duration".into());
        }
        self.pipeline
            .seek_simple(
                gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
                gst::ClockTime::from_mseconds(position),
            )
            .map_err(|e| format!("seek not accepted: {e}"))
    }

    /// A position may be unavailable while a clip is starting or stopped.
    pub fn position_ms(&self) -> Option<u64> {
        self.pipeline
            .query_position::<gst::ClockTime>()
            .map(|time| time.mseconds())
    }

    /// Duration may be unknown until preroll has finished.
    pub fn duration_ms(&self) -> Option<u64> {
        self.pipeline
            .query_duration::<gst::ClockTime>()
            .map(|time| time.mseconds())
    }

    /// Set linear volume between zero and one.
    pub fn set_volume(&self, volume: f64) -> Result<(), String> {
        if !(0.0..=1.0).contains(&volume) {
            return Err("volume must be between 0.0 and 1.0".into());
        }
        self.pipeline.set_property("volume", volume);
        Ok(())
    }

    /// Translate pending GStreamer bus messages into stable engine-independent
    /// events. Poll from a host timer or worker; never block inside UI rendering.
    pub fn poll_events(&self) -> Vec<PlaybackEvent> {
        let mut events = Vec::new();
        // Keep a finite budget per UI iteration, including ignored messages.
        for _ in 0..128 {
            let Some(message) = self.bus.timed_pop(gst::ClockTime::from_mseconds(0)) else {
                break;
            };
            let event = match message.view() {
                gst::MessageView::StateChanged(state)
                    if message.src().is_some_and(|source| {
                        source == self.pipeline.upcast_ref::<gst::Object>()
                    }) =>
                {
                    Some(PlaybackEvent::StateChanged(match state.current() {
                        gst::State::Null => PlaybackState::Stopped,
                        gst::State::Ready => PlaybackState::Ready,
                        gst::State::Paused => PlaybackState::Paused,
                        gst::State::Playing => PlaybackState::Playing,
                        _ => PlaybackState::Unknown,
                    }))
                }
                gst::MessageView::DurationChanged(_) => {
                    Some(PlaybackEvent::DurationChanged(self.duration_ms()))
                }
                gst::MessageView::Buffering(buffer) => {
                    Some(PlaybackEvent::Buffering(buffer.percent()))
                }
                gst::MessageView::AsyncDone(_) => Some(PlaybackEvent::AsyncDone),
                gst::MessageView::Eos(_) => Some(PlaybackEvent::EndOfStream),
                gst::MessageView::Error(error) => {
                    Some(PlaybackEvent::Error(error.error().to_string()))
                }
                gst::MessageView::Warning(warning) => {
                    Some(PlaybackEvent::Warning(warning.error().to_string()))
                }
                _ => None,
            };
            if let Some(event) = event {
                events.push(event);
            }
        }
        events
    }

    /// Wait for a requested transition only in a worker or CLI, not an Iced update.
    /// Returns true if the pipeline has reached its requested state; false on timeout.
    pub fn await_state_change(&self, timeout: Duration) -> Result<bool, String> {
        let milliseconds = timeout
            .as_millis()
            .min(((u64::MAX - 1) / 1_000_000) as u128) as u64;
        let (result, _, pending) = self
            .pipeline
            .state(gst::ClockTime::from_mseconds(milliseconds));
        result.map_err(|e| format!("GStreamer state change: {e:?}"))?;
        Ok(pending == gst::State::VoidPending)
    }

    fn set_state(&self, state: gst::State) -> Result<(), String> {
        self.pipeline
            .set_state(state)
            .map(|_| ())
            .map_err(|e| format!("request {state:?}: {e:?}"))
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn configure_audio_only(pipeline: &gst::Element) -> Result<(), String> {
    let current = pipeline.property_value("flags");
    let flags_class = gst::glib::FlagsClass::with_type(current.type_())
        .ok_or("playbin flags property is not a flags type")?;
    let flags = flags_class
        .builder_with_value(current)
        .ok_or("could not initialize playbin flags")?
        .set_by_nick("audio")
        .unset_by_nick("video")
        .unset_by_nick("text")
        .unset_by_nick("vis")
        .build()
        .ok_or("could not configure audio-only playback")?;
    pipeline.set_property_from_value("flags", &flags);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_mode_clears_visual_streams_without_changing_other_flags() {
        gst::init().unwrap();
        let pipeline = gst::ElementFactory::make("playbin").build().unwrap();
        let original = pipeline.property_value("flags");
        let class = gst::glib::FlagsClass::with_type(original.type_()).unwrap();
        let flags = class
            .builder_with_value(original)
            .unwrap()
            .set_by_nick("video")
            .set_by_nick("text")
            .set_by_nick("vis")
            .set_by_nick("soft-volume")
            .build()
            .unwrap();
        pipeline.set_property_from_value("flags", &flags);

        configure_audio_only(&pipeline).unwrap();

        let flags = pipeline.property_value("flags");
        assert!(class.is_set_by_nick(&flags, "audio"));
        assert!(class.is_set_by_nick(&flags, "soft-volume"));
        for ignored in ["video", "text", "vis"] {
            assert!(!class.is_set_by_nick(&flags, ignored));
        }
    }
}
