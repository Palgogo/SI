# Native audio/video backend (experimental)

An independent, opt-in Linux Rust playback slice based on GStreamer's `playbin`, with no browser or external video-site fetching. It lives in a separate Cargo workspace so the existing text/image host workspace, its lockfile and ordinary CI do not pull in system GStreamer development libraries. The native Iced host uses this helper for its active question/answer clips; HTML and external media are not executed.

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
- Audio-class assets explicitly disable video, subtitle and visualization streams in playbin while retaining audio and volume defaults; embedded MP3 cover art cannot open a video window. Native codec selection and seek precision depend on the installed GStreamer plugins. Only recognized audio/video extensions and local paths/internal package references are admitted; this is not a sandbox for malicious codec content. Do not treat untrusted media files as safe merely from their extension.

## Private original-corpus acceptance

The repository's public workflow keeps legally unencumbered regression
fixtures. To test real clips directly from privately authorized SIQ archives,
use the same built or installed companion entry point and local-only harness:

```sh
python3 rust/tools/private-media-corpus.py \
  /path/to/si-media-play /path/to/private-siq-folder --mode both

# More coverage: one member for every codec group in every individual pack,
# or every audio/video member (can take a long time).
python3 rust/tools/private-media-corpus.py \
  /path/to/si-media-play /path/to/private-siq-folder --per-pack --mode siq
```

The Python script requires ffprobe. It inventories actual stream codecs,
video pixel format and attached artwork; by default it selects one real member
for each distinct signature and exercises both direct original SIQ playback and
exact-byte local extraction. It checks confirmed GStreamer Playing, decoded
raw buffer counts, pause, seek, resume, stop, replay, and clean exit.
Sub-second/short clips are explicitly identified as decode-only. A missing
decoder, failed extraction, or unsupported member is a failure, not a skipped
test. Only aggregate format counts and fixed diagnostic categories are printed;
private member names, paths, question/answer content, raw decoder errors and
media bytes are not exported. The private temp files are deleted. Do not copy
private media into a Git checkout or CI artifact.

For actual native image decoding, including every WebP/GIF/AVIF from the same
local corpus (not just one representative), run:

```sh
SI_PRIVATE_MEDIA_CORPUS=/path/to/private-siq-folder \
cargo test --locked --manifest-path rust/Cargo.toml -p si-host --lib \
  original_images_use_the_native_decoder_and_release_pixels -- --ignored --nocapture
```

The ignored opt-in image test reads exact original ZIP bytes and checks the
production decoder, lazy RGBA handle and release. Ordinary PNG/JPEG get one
representative each by default; set `SI_PRIVATE_IMAGE_ALL=1` to decode every
image. No images or raw pixel values are written or printed. This is decoder
and lifecycle coverage, not a replacement for full-pack game-state/GUI tests.

Installed-package runtime gates require MP3, Opus, AAC, AV1, H.264 and baseline
decoder/container plugin families; actual decoding still depends on the
particular stream and driver. Headless raw buffers do not prove audible audio,
projector placement or hardware decode behavior. Test those on your Linux
desktop separately.
