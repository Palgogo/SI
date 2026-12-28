# Native Rust SIGame-compatible offline host

Experimental native Linux port, developed in small draft pull requests under
[roadmap #6](https://github.com/Palgogo/SI/issues/6). The working C# Linux host
is unchanged; this is not a replacement release or a claim of full SIQ compatibility.

## Current integration candidate

- Native Iced moderator and read-only fullscreen audience windows; responsive
  score cards and wide host themes; accepted answer visible only to the moderator
  before reveal.
- Classic SIQ v5: safe bounded ZIP/ZIP64 inspection, source-preserving model,
  explicit reference validation, text, PNG/JPEG/WebP/GIF/AVIF still presentation,
  internal audio/video, sequential question/answer batches, up to four simultaneous
  images, one caption and one background audio. Embedded HTML is an explicit
  inert non-scoring placeholder; scripts, external URLs, multiple videos and
  unsupported content or layouts fail explicitly.
- Authored select options, private moderator point targets, point reveal, standalone
  showman lines and nonblocking authored content/answer timers. The moderator
  still judges manually; see [typed answer compatibility](docs/real-pack-typed-answers.md).
- Regular questions, no-risk, for-all, visible auction, individual hidden stakes,
  secret and secret-public-price decisions, and the Classic removable-theme final.
  Moderator enters wagers/verdicts manually; the final settles all eligible wagers
  atomically. Exact engine traces are compared to unchanged C# reference runs;
  this does not prove equivalence of every optional C# host setting.
- Default 3-second random table selection, configurable with
  `--selection-seconds N` (0 disables automatic selection); manual NEXT chooses
  a random available question immediately. A small input guard rejects stale
  repeat presses. Round, answer and selection clocks remain independent.
- Optional private LAN first-buzz links and a separate native GStreamer helper.
  EOS never reveals or advances a question. Video is a separate playback window,
  not embedded on the audience board.
- Preview Ubuntu and Arch packages, install/uninstall and relocatable archive
  tests. See [packaging and installation](packaging/README.md).
  The project does not publish an experimental release automatically.

Evidence is deliberately separated into pure Rust tests, generated archives,
exact C# engine traces, actual X11 native windows/decoded media, and install
tests. See [verification matrix](docs/verification.md), [archive limits](docs/siq-archive-safety.md)
and [combined game fixture](fixtures/integrated-night/README.md). Check the
exact commit's CI before treating any candidate as verified. Synthetic media
and attributed public-domain NASA photos cover public CI; user-supplied media
is tested only through the private corpus workflow. Physical laptop/projector,
real phone Wi-Fi, audible speaker output, Wayland placement, arbitrary additional
packs, advanced scripts/alternate finals and optional WASM remain separate work.

## Quick start (source)

```sh
cd rust
cargo build --locked --workspace --release
cargo build --locked --manifest-path native-media/Cargo.toml --features native --bin si-media-play
./target/release/siq-model --validate /path/to/pack.siq
SI_MEDIA_PLAYER="$PWD/native-media/target/debug/si-media-play" \
  ./target/release/si-host --selection-seconds 3 /path/to/pack.siq "Alice" "Bob"
```

Open the audience board from the host, move it to the second screen and press
F11 there. Set `--selection-seconds 0` for fully manual question choice; use
the LAN flags only on a trusted private network.

## Development notes and historical slices

The sections below record the implementation and test foundations sequentially;
earlier slice exclusions are historical rather than current compatibility claims.

The existing [engine trace format](../test/Common/SIEngine.Trace.Tests/FORMAT.md) is already a cross-language contract.
Do not invent a second incompatible format or copy the existing test corpus. The Rust `si-trace` tool validates the
JSONL envelope, then compares lines exactly, detecting the first differing, missing or additional event. Tests also
read every current reference trace directly from the C# test directory. The first step validates trace format; the next slice adds the limited SIQ reader below. The first gameplay slice is described below. None of these narrow slices demonstrates full compatibility.

## Run locally

Install [Rustup](https://rustup.rs/) and enter this directory. The pinned toolchain and components are in
`rust-toolchain.toml`.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --all-targets -- --nocapture
cargo build --locked --workspace --release
trace=../test/Common/SIEngine.Trace.Tests/Golden/synthetic-features.Classic.jsonl
./target/release/si-trace validate "$trace"
./target/release/si-trace compare "$trace" "$trace"
```

A comparison against a Rust-produced trace should replace the second path as game functionality is implemented.
A differing trace returns a nonzero exit code and its first mismatch line number. Binary archives from unknown
sources are not needed for this step; tests use the reference project's existing traces.

## Initial implementation sequence

1. A small SIQ loader reads a synthetic package with one round, theme and text question. Validate its model trace.
2. A deterministic engine plays that question, emits a trace and is compared to the C# reference.
3. Native host and board display the same state and are exercised by visual E2E tests.
4. Add actual images, audio, video, special question types and packaging, one tested change at a time.

Credit: this experiment uses the format and reference traces from Vladimir Khil's SI project and the Linux fork.
The repository's MIT [license](../LICENSE) applies. Keep existing attribution when reusing source or fixtures.

## Stage 1: inspect an actual SIQ

The `siq-model` command reads the ZIP and XML without extracting files to disk.
It prints the same JSONL package-model contract as C# for the supported subset
and reports missing referenced media on stderr.

```sh
cargo build --locked --workspace --release
./target/release/siq-model ../test/Common/SIPackages.Tests/test.siq > /tmp/actual.model.jsonl
./target/release/si-trace compare ../test/Common/SIEngine.Trace.Tests/Golden/test.model.jsonl /tmp/actual.model.jsonl

python3 fixtures/build-minimal.py /tmp/minimal-text.siq
./target/release/siq-model /tmp/minimal-text.siq > /tmp/minimal-text.model.jsonl
./target/release/si-trace compare fixtures/reference/minimal-text.model.jsonl /tmp/minimal-text.model.jsonl
```

This first parser accepts SIQ v5 packages with simple questions, normal/table rounds,
text and metadata references to images/audio/video/HTML. It reads package/round/theme
names, tags, info, ordered parameters, question prices, answers and archive media
names. File names are decoded, path traversal and duplicate paths are rejected,
XML is bounded, DTDs are disabled, and malformed or unsupported structures fail
explicitly. It does not decode media payloads, play the game, load non-empty
global author/source registries, support final/special questions, question scripts,
explicit durations, or nested parameter groups yet. Existing C# packs can contain
features outside this deliberately narrow slice; their compatibility comes later.
For the bounded ZIP/ZIP64 envelope, strict `--validate` mode, rejection cases and
resource limits, see [SIQ archive and reference validation](docs/siq-archive-safety.md).


### Independently generated text fixture oracle

The original minimal pack includes one round, theme and text question. Its model
and 21-event Classic gameplay reference in `fixtures/reference/` were generated
by the unchanged C# `ExternalPacks` test against the actual SIQ ZIP. The Rust reader must match the model byte-for-byte, and the engine generates its own Classic trace for comparison. The reference itself is not a Rust gameplay result.

To regenerate intentionally (run from repository root with .NET 10 installed):

```sh
work=$(mktemp -d)
mkdir -p "$work/packs" "$work/traces"
python3 rust/fixtures/build-minimal.py "$work/packs/minimal-text.siq"
TRACE_PACKS_DIR="$work/packs" TRACE_OUT_DIR="$work/traces" \
  dotnet test test/Common/SIEngine.Trace.Tests/SIEngine.Trace.Tests.csproj --filter Name=ExternalPacks
diff -u rust/fixtures/reference/minimal-text.model.jsonl "$work/traces/minimal-text.model.jsonl"
diff -u rust/fixtures/reference/minimal-text.Classic.jsonl "$work/traces/minimal-text.Classic.jsonl"
```

Review differences rather than silently updating an oracle to make a test pass.
CI uploads the generated original SIQ and model outputs for inspection.


## Stage 2: smallest playable Classic game

`si-engine` is a pure Rust state machine for normal Classic rounds with simple
single text questions and regular prices. It uses the parsed SIQ package instead
of replaying a golden file. The driver advances the state, selects the lowest
available cell, reveals the answer and ends the game. It produces the same
21-event gameplay trace as C# for the independently generated minimal fixture.

```sh
cargo build --locked --workspace --release
python3 fixtures/build-minimal.py /tmp/minimal-text.siq
./target/release/si-engine /tmp/minimal-text.siq > /tmp/actual.Classic.jsonl
./target/release/si-trace compare fixtures/reference/minimal-text.Classic.jsonl /tmp/actual.Classic.jsonl
```

The presenter API accepts explicit advances and choices and cannot select a
question that's already been consumed. Tests exercise manual selection of a
second question, invalid or repeated input, multiple rounds, changed text/answer
values, and deterministic trace generation. Host-side `ScoreBoard` supports
correct (+price) / incorrect (-price) with one verdict per cell; it does not
claim parity with the C# host's full scoring and buzzer rules.

Only this text subset has gameplay parity evidence. Media playback, timer and
random-choice policy, special questions, final rounds, arbitrary question
scripts, multiple buzz attempts, and exact cultural sorting of multiple theme
names are later slices. Unsupported games fail rather than emit a fake successful
trace. The engine is not the final GUI: those reference-engine steps are internal,
and the presenter can group transitions into responsive user actions afterwards.

## Stage 3: native Linux host (text-only)

`si-host` is a real native Iced 0.13.1 desktop window using the tiny-skia
software renderer, not WebKit or a browser. It opens a SIQ file directly.
The host groups internal engine transitions into one visible action:
choose a price (or NEXT for a random available cell), judge or reveal,
then NEXT for the next unplayed question, including across rounds. TABLE
returns to manual selection. Player 1 and Player 2 are the two fixed
local score slots in this first experiment. Repeated verdicts and stale
mouse actions are rejected.

```sh
cargo build --locked --workspace --release
python3 fixtures/build-minimal.py /tmp/minimal-text.siq
./target/release/si-host /tmp/minimal-text.siq
```

The presenter tests verify valid/invalid choices, hidden answers, random
non-repetition, scoring, round transitions and completion. CI also opens
the release executable in Xvfb on a separate original two-round SIQ, clicks
actual rendered native controls, checks the visible text/pixel screenshots
using OCR, resizes the window, and checks the keyboard shortcut (release N).
The `native-host-visual` artifact contains the actual SIQ, PNGs, OCR evidence
and process log, even on failure. These are semantic visual assertions, not
pixel-identical golden screenshot tests; actual projector/Wayland/HiDPI and
separate player board window remain later stages.

To run just the native visual scenario on Linux with the CI dependencies:

```sh
xvfb-run -a -s '-screen 0 1280x900x24' python3 tools/native-host-smoke.py \
  ./target/release/si-host /tmp/native-host-visual
```

No media playback, final rounds, real buzzer/timers or production packaging
are claimed by this slice.

## Stage 4: separate native audience board

The host now runs as an Iced multi-window daemon. Click **OPEN BOARD** to open
the read-only player display. Move it to the projector/second monitor and press
F11 there to toggle fullscreen. CLOSE BOARD and reopen preserve the current game;
EXIT on the host exits both windows. N only advances when the host is focused.
There is one engine and one score state, not replicated/game-network state.
One to ten names can be provided after the SIQ path (default two players):

```sh
./target/release/si-host /tmp/minimal-text.siq "Аня" "Борис" "Вера"
```

Audience view borrows the host's public projection (table, question, revealed
answer, finished), with no answer before reveal and no host controls. The layout
uses the existing Geologica Bold font asset and colors/geometry sampled from the
checked-in C# reference board: navy backdrop, 10 equal-width score cards, 40/60
theme/price grid, large white text, blank consumed cells. The host uses the
original's black/gray grid, right score sidebar and blue NEXT; unimplemented
timers/media/extra controls are intentionally not drawn as if working.

The Linux visual E2E now verifies both real windows across a whole game,
including the read-only board, close/reopen without reset, score card values,
blank consumed cells, round changes and resizing. A separate generated 5×5
SIQ with ten named players captures a 1920×1080 board and 1366×850 host, checks
all visible prices/themes/names, compares 30 background regions to the original
C# reference screenshot, and repeats price checks at 720p. Actual screenshots,
OCR and palette evidence are uploaded. Original and Rust are compared visually,
not claimed to be pixel-identical (CSS effects and content differ).

```sh
xvfb-run -a -s '-screen 0 3840x1200x24' python3 tools/native-host-smoke.py \
  ./target/release/si-host /tmp/native-host-visual
xvfb-run -a -s '-screen 0 3840x1200x24' python3 tools/native-board-layout.py \
  ./target/release/si-host /tmp/native-board-visual
```

The stage 4 baseline was text-only; physical projector and automatic placement,
final/special rounds, buzzer and setup UX remain outside this slice.

### Responsive native layout and UX checks

Both views use Iced's actual widget layout constraints rather than cached window
dimensions. This matters when shrinking a Full HD board: a stale size could
clip digits or names. Full HD and 720p keep the original ten-card row; below
1100 logical pixels, six to ten player cards wrap into two rows. Price/theme
type sizes adjust to available space. Overlong names get a visible ellipsis
on the audience view while remaining in the host state. The host adapts row
height and keeps NEXT prominent; large games show one compact judgment row per
player, with 44-pixel controls, and a scrollable score panel. No answer or host
controls appear on the board before reveal. The board text palettes are checked
for a contrast ratio above 7:1 (not a formal accessibility certification).

Visual CI checks the rendered 5×5 board at 1920×1080, 1280×720, 1280×800 and
820×640: all 25 cell values and ten names must remain visible. It also captures
the compact host. The screenshots are actual virtual-desktop crops after
verified window geometry. Whole-window OCR and independent C# glyph-mask
matching (including aspect ratio checks) confirm complete cell values and
player labels. Exact audience body OCR and numeric glyph bounds guard against
residual pixels from previous questions. The opaque board background invalidates
the full surface on each game-state revision to prevent tiny-skia ghosting. The Full HD sample comparison still checks
30 color regions against the original. Real physical monitor/Wayland and
projector viewing-distance tests are still needed.

## Stage 5: embedded image questions

The native host now also accepts a single embedded PNG/JPEG question item and
a text answer. Host and audience board render the same predecoded image;
the board keeps aspect ratio, scales to its available area, and shows the
answer instead of the image on reveal. Text-only questions behave as before.

The SIQ ZIP reader resolves existing internal image references with the same
percent-decoded archive names as the metadata parser. It reads referenced
entries only, without extraction or network requests. Missing, unsafe,
duplicate, unsupported or corrupt assets fail explicitly. Image limits are
12 MiB encoded per image, 64 MiB total encoded, 4096 pixels per side,
12 megapixels per image and a 128 MiB decoded RGBA cache per pack.
Images are decoded as still pictures; HTML, external references,
multiple content items and special questions remain unsupported.

Source tests and actual native CI cover original PNG/JPEG question and answer fixtures, decode bounds, layout, gameplay and synchronized reveal.


## Stage 5: native round and answer clocks (experimental)

The host has independent round and answer countdowns, initially **120 minutes**
and **30 seconds**. The round clock runs throughout the visible round and
resets only on the next round. The answer clock starts for each selected
question and disappears on reveal; the next question gets a fresh clock.
These are experimental defaults, not a claim of parity with every C# timer
mode or all SIQ question types.

- **Pause clocks / Resume clocks** freezes/resumes both clocks, while the
  game remains manually controllable. It does not pause or reject NEXT.
- **+60s** extends the current round; **+10s** extends the currently active
  question. Extensions also work on expired/paused clocks.
- At zero the UI shows TIME UP, but it does not select, reveal, score, or
  skip a question. Only the host's game controls advance the engine.
- The player board shows a read-only answer countdown in its existing banner;
  opening/closing the board never resets game timers.

Clock logic is independent of the GUI and uses monotonic elapsed `Instant`
values. The bounded background ticker is active only while a clock can count
down; a delayed/coalesced GUI tick does not cause accumulated drift. Source
tests cover expiry, pause/resume, extensions, stale ticks and round/question
transitions without sleeping. Independent selection countdown and native visual tests were subsequently added; answer/round expiry only show time-up. Buzzer-specific thinking time and full configurable C# timer modes remain future work.


## Stage 6: integrated local audio/video (draft)

Text, images, independent clocks and internal SIQ audio/video now share the same
host state machine. This optional native playback path uses the isolated
GStreamer helper rather than adding system libraries to the default locked host
workspace. Build and install the helper dependencies as documented in
[native-media/README.md](native-media/README.md):

```sh
# from rust/
cargo build --manifest-path native-media/Cargo.toml --features native --bin si-media-play
SI_MEDIA_PLAYER="$PWD/native-media/target/debug/si-media-play" \
  cargo run --locked -p si-host -- /path/to/pack.siq "Player 1" "Player 2"
```

Classic single-item internal audio (screen/background) and video (screen)
questions with a text answer are supported by the presenter. On selection of a
media question the host automatically starts the helper, with no additional click.
Host controls send Play, Pause, Stop and relative seeks ±10 seconds; use NEXT or
judge to reveal immediately. On reveal/table/exit the old child receives stdin EOF;
it has up to 750 ms for cleanup before termination. The worker keeps at most one
child and a bounded command mailbox; the GUI never waits on decode or seek. Helper
errors are visible in the host status or terminal. The selected asset only is
extracted into the helper's private temporary directory; forced termination may
leave that directory behind. With no helper configured the host continues with a
clear disabled status and manual gameplay controls.

Audio plays through the system output and video opens in a **separate native
GStreamer window**, not inside the audience board or automatically on a projector.
The board displays the question type and its countdown; EOS and clock expiration
do not advance gameplay. Embedded video frames, automatic output placement,
media/timer synchronization, multiple content items and special questions remain
future work. The isolated helper and main workspace now each have a pinned lockfile. Native CI tests real decoded frames and audio buffers, pause/seek, EOS, cancellation and clean shutdown. Physical speaker and projector tests remain manual.


## Stage 7: opt-in native LAN player buttons (draft)

Launch without flags for the existing offline-only behavior. Enable player
buttons explicitly **before** the pack argument:

```sh
# Local-only rehearsal: host and browsers on the same computer, automatic port.
cargo run --locked -p si-host -- --buzzer /path/to/pack.siq "Alice" "Bob"

# Trusted LAN: replace with the host's actual private interface address.
cargo run --locked -p si-host -- --buzzer-bind 192.168.1.23:8088 /path/to/pack.siq "Alice" "Bob"
```

Choose **PLAYER LINKS** in the host's scrollable player panel, select each
player and copy their individual link. Share it privately with that player;
never present it on the audience screen. They can open the link in a phone
browser on the same trusted local network. For local-only mode the loopback
address is usable only on the host computer.

During a question, **OPEN BUTTONS** explicitly opens a fresh answer
opportunity. This is separate from the media/clock controls: the host may
open buttons while media is playing if they are ready to accept answers.
The first valid press wins the epoch and closes further presses; the winner
appears in the host question heading on the next bounded 250ms tick, even
when the clocks are paused. Close/reopen manually if another opportunity is
needed. The game still uses the existing manual judge and NEXT controls.
Reveal closes buttons, a new question/table resets the epoch, and finishing
the game or closing the host stops the listener. Closing the audience window
does not stop the listener. The board remains read-only and receives no tokens.

This is local plain HTTP, not an internet service: the server rejects
wildcard/public binds, requires a deliberate specific private interface, and
has a bounded listener and per-player secret capability. Do not expose it
through forwarding, tunnels, or untrusted Wi-Fi. An actual physical phone rehearsal remains manual; native X11 and HTTP client integration checks are in CI. The source tests cover first-winner concurrency, stale/duplicate capability presses,
request validation, CLI options and the host's non-advancing buzzer behavior.
Detailed API and security notes: [buzzer README](crates/si-host/src/buzzer/README.md).

### Explicit media answers

Modern SIQ v5 packages may supply an optional content parameter named
`answer`, distinct from the textual accepted answer in `right`. This slice
supports one text, static PNG/JPEG, embedded audio or embedded video item
in each of the question and answer parameters. Parameter order is immaterial.
Legacy implicit text answers retain their original C# trace. Explicit answer
content uses the C# `OnRightAnswer` event after `OnAnswerStart`.

Image answer payloads are subject to the same bounds and safety checks as
question images. Answer handles and playback references are not exposed in
the public host projection until reveal. The native playback controller
retires the question clip before starting an answer clip, and clears it on
NEXT; video remains a separate native playback window. The host can pause,
seek or stop an active answer clip after reveal. Model loading is not a
decoder check; real AV corruption and codec errors are surfaced by the
GStreamer helper when the selected asset is opened.

The Rust tests exercise a real ZIP image fixture matrix, phase-gated image
and AV references, C# explicit answer event shape, order independence,
missing/corrupt/oversized image answers, unsupported/unsafe answer forms,
and stale repeated NEXT in the native update path. Multiple media items,
HTML, remote URLs, special/final questions and animated PNG remain outside
this slice.

### Simultaneous text caption + one media asset

A narrow mixed batch is supported for a question and/or an explicit answer:
exactly one nonempty screen-text caption and one embedded static PNG/JPEG,
video (screen), or audio (background), in either order. The first item must
have `waitForFinish="false"` and the second must have `waitForFinish="true"`
(the default). This matches the C# engine's one simultaneous content batch;
the trace keeps both items and their ordering in the same `OnQuestionContent`
event. Both native projections retain the caption and asset; playback
remains phase-gated and video still plays in its separate native window.

Two default-`true` items are **sequential** in C#, not a simultaneous caption.
The engine now groups each question and explicit answer by its wait flags,
emits each supported batch once, and advances one batch per host NEXT. The
host shows the current batch position, and pins the expected answer even on
early question batches. Scoring and answer timer begin at the final visible
question batch (intentionally avoiding an extra click). A media EOS leaves
the game on the current batch with replay available; NEXT may interrupt the
clip, retires the old playback, and never skips to the next unanswered question.
A trailing all-no-wait batch coalesces with the following C# engine stage:
AskAnswer for question content, and immediate close for answer content.
The original C# and Rust Classic trace files are compared event-for-event and
step-for-step in CI. The host cannot return to the table until the final visible
answer batch.

Each batch supports one item, a caption with one embedded video/audio, or an
ordered simultaneous image group (up to four embedded images, one
screen caption, one background audio). Adjacent images share a responsive
row at landscape and stack on tall boards; a caption between authored images
remains between them. The background clip plays independently and retires on
NEXT; it is never counted as a screen slot. Multiple videos, video+image,
multiple audio clips, >2 images, explicit duration, remote/HTML assets and
unsupported placements fail clearly.

The fixture generator now also creates `caption-matrix.siq` and two
unsupported examples, plus `sequence-matrix.siq` and `caption-sequential.siq` with the same original synthetic patterns and tones.
The existing generated-corpus `media_matrix` test suite validates these
alongside the original 15 single-item combinations.

The native-media Xvfb job additionally runs the two representative mixed
caption cases using the real generated caption pack: caption/PNG question
to caption/MP4 answer, and MP4/caption question to JPEG/caption answer.
Host and audience screenshots are checked by OCR and image matching; actual
decoded video windows are matched and observed retiring. The test verifies
the hidden answer before reveal and prior caption/image cleanup on NEXT.
The sequential visual case also captures actual X11 frames of question and
answer batches, checks positive raw decoded audio buffer counts at EOS, and
asserts playback retirement and no automatic advancement. It does not prove
physical-speaker output or projector placement.

### Simultaneous screen images and background audio

`fixtures/media/generate_multi_asset.py` generates original pattern pairs,
standalone tones, and negative packs. See the C# reference layout and exact
60-line Classic trace in `fixtures/media/MULTI_ASSET_CONTRACT.md`.
Native multi-asset CI asserts two images occupy independent regions, a tall
viewport stacks adjacent images, caption order is retained, no explicit
answer assets leak during question, and one real background audio helper
has decoded buffers at EOS and is retired/replaced on NEXT or Table.
A separate generated-corpus regression also combines the image/audio group
with sequential special forAll and final wager/score settlement. No physical
speaker/projector test is claimed.

## Local agent-friendly SIQ CLI (separate preview)

Build with `cargo build --locked -p siq --features pack-cli --release --bin siq-pack`. The optional feature keeps the native host's default dependency set unchanged. See [agent workflow](docs/siq-pack-agent.md), [plan schema](docs/siq-pack-plan.schema.json) and [implementation review](docs/siq-pack-review.md). Existing `siq-model` is unchanged.
