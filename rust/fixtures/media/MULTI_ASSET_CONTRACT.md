# Simultaneous screen images and background audio: C# contract

This is a **fixture/reference-only** test specification, not a claim that the
Rust host implements these packs yet. It starts from the sequential baseline
(#31), where multiple simultaneous media assets intentionally fail rather than
silently discarding one. Run from the repository root:

```sh
python3 rust/fixtures/media/generate_multi_asset.py /tmp/si-multi
mkdir -p /tmp/si-multi-packs /tmp/si-multi-traces
cp /tmp/si-multi/multi-asset-matrix.siq /tmp/si-multi-packs/
TRACE_PACKS_DIR=/tmp/si-multi-packs TRACE_OUT_DIR=/tmp/si-multi-traces \
  dotnet test test/Common/SIEngine.Trace.Tests/SIEngine.Trace.Tests.csproj \
    --filter Name=ExternalPacks -m:1 -nodeReuse:false -p:UseSharedCompilation=false
cargo run --locked --manifest-path rust/Cargo.toml -p si-trace -- compare \
  rust/fixtures/reference/multi-asset-matrix.Classic.jsonl \
  /tmp/si-multi-traces/multi-asset-matrix.Classic.jsonl
```

The checked-in 60-line Classic JSONL is **actual C# output**, generated with
.NET SDK 10.0.405 (not an invented or Rust-generated trace). SHA-256:
`fc23f2af4c78f364253ec88db02721acc354b69d68e6bfca96971e31f0d0e742`.
All eight question/explicit-answer contents occur in a single batch each,
with original item order, one wait=true at the end, `isLast=true`, and
audio normalized to background placement by the reference SIQ reader.

## Reference presentation layout

- `src/SImulator/SImulator.ViewModel/Controllers/GameEngineController.cs`,
  `OnQuestionContent`: receives the complete current batch, updates the
  ActiveContent and media state.
- `WebPresentationController.cs`, `OnQuestionContent`: collects every
  screen text/image/video in one ordered `screen` content list; independently
  sends a background audio message. The moderator and board do not need a
  separate NEXT for the second simultaneous asset.
- `src/SImulator/SImulator/webtable/main.js`, `onScreenContent`: each text
  item becomes its own vertically ordered content group. Contiguous visual
  assets form a group with grid column count chosen from the board aspect
  ratio; two images on a landscape board are one row with two columns.
  The image group weight is 5 per row, text group weight scales with length
  (clamped to 1–5). Audio lives in a separate single background state
  (`onContent("background")`); later background audio messages replace
  earlier audio rather than mix independently.
- Linux Avalonia uses this very webtable through its native WebKit board
  (see `src/SImulator/SImulator.Avalonia/README.md`), not an unrelated UI.

## Supported candidate shape and acceptance criteria

One screen caption, zero to two embedded PNG/JPEG screen images, and at most
one embedded background WAV/OGG audio. No more than four items. Preserve
authored screen order when filtering out the background item: caption before
two contiguous images => caption above their shared row; between images =>
vertical image / caption / image groups; after image(s) => caption below.
Keep aspect ratio, responsive group sizing, and pinned host-only answer.
Retain existing one-item and caption+video paths unchanged. Do not mix
multiple audiovisual helpers or silently remove content.

| Price | Authored question | Authored explicit answer |
|--:|--|--|
| 100 | two simultaneous images | two distinct images |
| 200 | image then background tone | background tone then image |
| 300 | caption, background tone, image | image, background tone, caption |
| 400 | image, tone, caption, image | caption, image, image, tone |

For implementation validation:
1. Compare actual Rust Classic trace to the fresh C# trace (all 60 lines).
2. In generated-corpus host tests, assert complete current screen items,
   ordered image references, exact one background media reference, no answer
   asset before reveal, no stale question asset/media on reveal, and all
   current assets cleared on Table/NEXT. Verify scoring and sequence behavior
   already covered by #31.
3. In native visual tests, match **both** different decoded image patterns to
   independent non-overlapping screen regions. Assert horizontal ordering for
   adjacent images at landscape aspect ratio; assert caption order using OCR.
   Check host canonical answer before reveal and absence on audience.
   Capture question/reveal and resize (1280×720 and at least one smaller
   or taller viewport). Prove raw decoded audio buffers and EOS retains the
   batch; early NEXT retires prior helper and changes all content together.
4. Explicit negative packs (`multi-asset-two-videos.siq`,
   `multi-asset-image-video.siq`, `multi-asset-two-audios.siq`,
   `multi-asset-three-images.siq`, `multi-asset-unsupported-answer.siq`)
   must reject clearly at question/answer validation. Existing negative
   timing, invalid ZIP/media refs, HTML and remote assets remain unsupported.

The generator uses only original synthetic FFmpeg image patterns and standalone
nonmusical sine test tones. No recorded music or external media. The reference
trace verifies batching and placement, not physical speakers or projector.
