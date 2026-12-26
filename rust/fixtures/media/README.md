# Original synthetic media fixture matrix

Run from the repository root:

```sh
python3 rust/fixtures/media/generate.py /tmp/si-media-fixtures
```

FFmpeg synthesizes color test patterns/bars, still pictures and standalone
nonmusical sine test tones. No recorded content is downloaded. The generator
creates a v5 ZIP with names percent-encoded as real SIQ entries; the XML carries
decoded references. ZIP timestamps are fixed and each clip uses fixed size,
codec, rate and duration. The manifest includes per-asset SHA-256. Byte hashes
are intended to be repeatable with the same FFmpeg/version/platform; codec
implementation changes may produce different bytes with the same visual/audio
test content.

`media-matrix.siq` contains 15 simple questions, three themes of five cells.
Every question has a text right answer `Synthetic answer N`, and the following
explicit answer content where listed:

| Price | Question | Answer content |
|--:|--|--|
| 100 | PNG test pattern | JPEG portrait color bars |
| 200 | JPEG portrait test pattern | PNG landscape color bars |
| 300 | H.264 MP4 pattern (filename contains space) | VP8 WebM bars |
| 400 | VP8 WebM pattern | H.264 MP4 bars |
| 500 | PCM WAV tone | Vorbis OGG tone |
| 600 | Vorbis OGG tone | PCM WAV tone |
| 700 | Text | PNG |
| 800 | PNG | Text |
| 900 | Text | MP4 |
| 1000 | WebM | Text |
| 1100 | JPEG | WebM |
| 1200 | MP4 | JPEG |
| 1300 | OGG | PNG |
| 1400 | Text | WAV |
| 1500 | Text | Text right answer (no explicit answer param) |

All audiovisual clips are four seconds. The `assets/` directory contains the
individual original inputs used in the ZIP files. Negative SIQ fixtures exercise
missing and corrupt question/answer assets in each family, truncated
MP4, wrong collection, and duplicate percent-decoded ZIP entries.

## Native playback integration

```sh
cargo build --locked --manifest-path rust/native-media/Cargo.toml --features native --bin si-media-play
python3 rust/tools/native-media-smoke.py rust/native-media/target/debug/si-media-play /tmp/si-media-fixtures /tmp/si-playback-evidence
```

The test process launches the real helper and its actual GStreamer playbin.
For CI it uses clock-synchronized headless GStreamer fakesinks to **count raw,
decoded audio samples/video buffers and bytes**. It verifies negotiated raw
caps, confirmed Playing and Paused bus states, advancing/frozen clock and
buffer count, absolute/relative seek, EOS, replay, stop and replay again.
Negative cases demand both explicit errors and nonzero process exits.
A JSON report and per-case stdout/stderr logs are retained; CI publishes these
as an Actions artifact alongside the generated packs.

The headless path proves decode and timing, not physical speakers, compositor,
projector placement or embedded image/video rendering. The native host visual
tests cover display behavior separately. In normal gameplay the helper uses
automatic native audio/video sinks; the test sink instrumentation is enabled
only via `SI_MEDIA_TEST_SINKS=1`.

Visual Xvfb E2E may explicitly set `SI_MEDIA_TEST_XIMAGE=1` (with the headless
flag unset), which selects a real native X11 `ximagesink` and a synchronized
audio-only test sink; install `gstreamer1.0-x`. Neither test flag changes the
production default.
