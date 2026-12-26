# Native audio/video backend (experimental)

An independent, opt-in Linux Rust playback slice based on GStreamer's `playbin`, with no browser or external video-site fetching. It lives in a separate Cargo workspace so the existing text/image host workspace, its lockfile and ordinary CI do not pull in system GStreamer development libraries. The game engine continues to reject unsupported question types until integration.

## Native setup

Ubuntu/Debian example (use development libraries matching the distro's installed GStreamer runtime):

```bash
sudo apt install pkg-config libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
  gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad \
  gstreamer1.0-plugins-ugly gstreamer1.0-libav
```

Arch Linux: install `gstreamer`, `gst-plugins-base`, `gst-plugins-good`, and the codec/plugin packages needed for your local assets (for example `gst-plugins-bad`, `gst-plugins-ugly`, `gst-libav`). Audio and display output depend on the machine's installed sinks and desktop environment. See the [official playback API documentation](https://gstreamer.freedesktop.org/documentation/playback/playbin.html).

The native feature is explicit:

```bash
# From the repository root; the first build resolves this experimental workspace's dependencies.
cargo run --manifest-path rust/native-media/Cargo.toml --features native --bin si-media-play -- \
  file video /path/to/your-own-clip.mp4
cargo run --manifest-path rust/native-media/Cargo.toml --features native --bin si-media-play -- \
  siq audio /path/to/your-own-package.siq 'example sound.wav'
```

While playing, type `pause`, `play`, `seek 2000`, `volume 0.5`, `status`, `stop`, or `quit` followed by Enter. Seeking is absolute milliseconds and requires a prerolled, seekable stream. At end-of-stream, the CLI stops, keeping the session available for replay. Close the CLI with `quit` even if you close the native sink's video window. The default video sink typically opens an independent native window; this is not yet a second-display or Iced video overlay.

## Integration API

- `MediaAsset::from_local(path, kind)` accepts a local regular file; `MediaAsset::from_siq_file(path, kind, decoded_reference)` resolves one Audio/ or Video/ archive entry.
- SIQ extraction never writes archive-supplied paths: checks for invalid/duplicate decoded paths, rejects symlinks/nonregular chosen members, caps archive entries and chosen asset bytes, streams the chosen file to a private temporary directory with a generated basename. The temp directory survives until playback is dropped.
- `Playback::open(asset)` constructs a stopped pipeline; `play`, `pause`, `seek_ms`, `stop`, `set_volume`, `position_ms`, `duration_ms`, `poll_events` provide the lifecycle. Successful requests can be asynchronous; use confirmed events and query results rather than assuming success.
- `Playback::open_with_sinks(asset, audio_sink, video_sink)` lets a future Iced/Wayland/X11 adapter provide sink elements instead of auto outputs. The future host glue should own one playback session per active clip, drop it on question/round transitions, surface bus errors and keep UI responsive by polling events on its worker/timer.
- Native codec selection and seek precision depend on the installed GStreamer plugins. Only recognized audio/video extensions and local paths/internal package references are admitted; this is not a sandbox for malicious codec content. Do not treat untrusted media files as safe merely from their extension.

## Deferred verification and integration

This branch intentionally has no native host integration, no automatic media questions, no projector placement, no embedded video texture, and no CI modification. Asset-focused test sources exist but were not executed. Build, playback, runtime device behavior, and error recovery were not verified in this iteration. When verification resumes, test WAV/MP3 and MP4/WebM files you own, SIQ assets with encoded spaces, pause/resume, seek, EOS, missing codec, and repeated stop/drop while observing the native output. Pin the separate lockfile or merge dependencies into the root workspace when the media adapter is integrated.
