# Independent native Rust verification

Baseline: PR #25 (commit `159fb4968d4602170de49fd67f5eac17e0ac8566`). The
working C# Linux release is deliberately outside this experiment. Each native
feature must pass independently and then pass together on the **exact combined
commit**, not just on its development branch.

## Evidence and gate checklist

| Area | Baseline evidence | Required independent integration evidence |
|---|---|---|
| Contract and loader | Golden trace validation, real package/model dump, bounded ZIP/media access; unsupported content rejected. | Compare reference C# and Rust event traces at byte/normalized event level for each newly supported construct; replay malformed/missing/duplicate/wrong collection/unsafe path/oversize; add realistic authorized pack and property/fuzz checks. Validating golden reference files is not Rust gameplay parity against every golden trace. |
| Classic gameplay | Minimal C# trace matched, text/format fixtures, 15-question photo pack played to package end, real host+board/score/timer/buzzer. | Manual/random selection; 3s intended timeout; immediate and repeated NEXT; pause/unpause; no double selection/scoring; complete game to final. Assert exact state/events and also actual UI. |
| Sequential content | Single content, mixed text+one media supported; separate video window. | Reference C# `OnContentStart`/one `OnQuestionContent` per batch, `isLast`, order, explicit answer gating, next/EOS behavior, absent stale text/image/video, audio stop, malformed media. Run text→image→video, image→caption+audio, question/answer combinations through real host/board. Preserve moderator canonical right answer visibility while public board hides it until reveal. |
| Special questions | C# oracle `tools/linux/vscreen/types.sh` / `types.xml` exercises question/answer appearance; reference golden traces describe events. | Test stake/secret/secretPublicPrice/noRisk/forAll/stakeAll (only declare actual supported rules): eligibility, player choice, price/stake range, score change per correct/wrong/pass, hidden vs public information, invalid/stale actions, return to normal table. Distinguish SImulator moderator policy from generic SIEngine event strategy. |
| Final | C# reference final traces/theme-delete flow; no baseline native final. | Correct eligibility, elimination order and tie rules, theme list visibility, wagers (including zero/min/max where valid), private vs audience answers, adjudication, score and placement, finish, invalid/repeated action; native screenshots show every decision checkpoint. |
| Native GUI | Actual Xvfb host/board, 3 resolutions, comparison against real C# photo quiz, expected answer host-only; photo not stretched. | Re-run same visual and native media regression artifacts on combined head; confirm new special/final UI at normal and small sizes; prevent hidden answers, stale pixels and clipped host controls. Xvfb is not actual Hyprland/Wayland/projector proof. |
| Media | Native GStreamer decode/pause/seek/EOS tests, format matrix, 8 decoded video examples; separate video window. | Native actual photo/video/audio question AND answer, invalid/missing clips, navigation while loading, stop on stage change and exit, visible decoded-frame assertions. Physical sound, video placement and frame-drop benchmarking remain separate manual/measurement tasks. |
| Installation | Native files built in CI; package tests still required. | Install actual release artifacts on clean Ubuntu and Arch, not source-tree execution; invoke installed host/helper; same mixed game, final, cleanup; missing dependency diagnostics; package metadata/licenses/notices and archive inventory. |
| Performance | Opt-in headless comparison in this PR. | Compare on the user's actual laptop at 1080p/4K, physical projector and sound, repeated warm and controlled cold-cache measurements. Video frame drops and artifact size must be measured for equivalent installed packages rather than inferred from photo test or executable bytes. |
| WASM (optional, after native gate) | None. | Shared parser/engine native and browser test vectors, browser-local file input and media, WASM build independent of GStreamer, offline Playwright from declared fixtures. |

For every independent draft: record tested head SHA, test command/run URL,
assertion coverage, artifact (actual screenshots, traces, logs), missing
functionality. Failed runs remain evidence of failures, not green checks.
For the combined draft, rerun `rust-ci.yml`, `rust-native-media-ci.yml`, and
`rust-photo-quiz-visual.yml` at that SHA; trigger the photo workflow for the
combined branch. Add new final/special/installation workflows as required.
Only report a gate as passed when every required actual assertion completes.

## Baseline independently checked

The exact #25 head had three successful push workflows:
[Rust experiment](https://github.com/Palgogo/SI/actions/runs/52012268700),
[native media](https://github.com/Palgogo/SI/actions/runs/52012268606),
[real photo quiz](https://github.com/Palgogo/SI/actions/runs/52012268712).
The original and Rust photo-quiz artifacts contain identical SIQ bytes
(SHA-256 `8d306cd4ad136a76a97126f3e28e1557452d068ca39175b170240c94b7d29050`).
Rust CLI evidence contains 15 selections, 15 question ends and one package
end. The native photo question match was 0.980 and host-only expected-answer
text was visible; the explicit photo-answer match was 0.989. The 1920×1080,
1280×720 and 820×640 responsive photo checks reported 1.000, 0.978, 1.000
respectively (rounded to three decimals), with absent hidden photos.
Mixed native video showed decoded frame match 0.961 (forbidden asset match
0.084) and retirement of the helper window on reveal. These are bounded
regression checks, not all-package support.

Three explicit pending baseline features must not be reported as complete:
- Native Rust currently selects a random question immediately when NEXT is
  pressed on the table; it has **no automatic, configurable 3-second
  selection timeout**. C# PR #1 is not a Rust implementation. Preserve
  manual selection, immediate NEXT, pause/stale/duplicate protection and
  support explicit timeout disable for fixture-driven UI tests.
- Loader has bounded archive checks and a fixed negative fixture suite, but
  no dedicated fuzz/property-test gate yet; dependencies/license checks in
  the roadmap are likewise not complete.
- Historic sections of the Rust README describe previous slices and contain
  stale statements about unverified builds/tests. A current compatibility
  and evidence summary should accompany the combined release candidate.

## Headless benchmark

This experiment uses the same original NASA photo quiz on both native
desktop clients (same first photo, same host size, audience board 1080p
or 4K), same Ubuntu runner and sequential—not concurrent—application
launches. The setup and test paths are the previously validated actual
X11 test driver, not a mock, synthetic state injection or standalone
microbenchmark.

```bash
dotnet build src/SImulator/SImulator.Avalonia/SImulator.Avalonia.csproj -c Release -o /tmp/original
(cd rust && cargo build --locked --release -p si-host)
bash rust/tools/run-native-benchmark.sh /tmp/original/SImulator rust/target/release/si-host /tmp/si-bench
```

Install the visual dependencies listed by `.github/workflows/rust-native-benchmark.yml`.
The GitHub workflow builds both clients in **one** job, runs three pairs at
1920×1080 (alternating order), one pair at 3840×2160, and uploads raw
process samples, the fixture, screenshots, environment/build info, driver/app
logs, and JSON/Markdown summary. Every launch uses a new Xvfb session and a
fresh C# settings/cache directory; its selection timeout is disabled and
thinking time is set to 30 seconds in the benchmark (to hold the same
photo during sampling). The post-sample screenshot must still show that
photo. Both clients have automatic selection disabled for manual fixture
actions. Kernel/disk caches are not flushed. Report
first and subsequent launch results as such, not as controlled cold/warm runs.

Timing uses monotonic elapsed milliseconds:
- Process launch to first visible host window (xdotool poll).
- Launch to visible board and visually verified table (includes distinct
  startup UX, driver actions, round intro and OCR; not pure app latency).
- First actual question input to photo observed in real captured desktop
  pixels (full OpenCV match ≥0.8), bounded by capture times. Rapid
  downsampled probes avoid repeated OCR during this measurement; a
  downsampled positive must pass the full matcher on the same captured
  pixels. Only fully checked negatives may tighten the conservative
  lower bound. Both clients use the same actual X11 mouse action for
  specifically verified theme/price cells (other original startup controls
  still use AT-SPI). Driver durations are retained separately; the value is
  a UI-observation bound, not an internal render timestamp. Sampling adds
  overhead and coarse resolution; do not subtract driver time to claim exact
  render latency.
- After verified table and verified photo, sample the idle app process tree
  for five seconds on each screen. Descendant identity is PID plus starttime,
  retaining reparented children observed earlier. Process-tree RSS sums
  shared mappings multiple times; PSS apportions them and is only reported
  when every process in every included sample exposes it. CPU is difference
  of sampled user/system ticks per observed process, percent of one core,
  may miss short-lived processes; Xvfb, desktop infrastructure and test
  driver's CPU/memory are outside the app tree.
- The size report is raw logical file bytes from the framework-dependent C#
  build output directory and Rust executable. It omits system-installed
  shared runtime libraries and the optional media helper, and is **not**
  a comparison of installed/distribution/archive sizes.

No performance threshold is asserted. This establishes reproducible
measurements for a simple photo checkpoint; it does not measure video
throughput, frame drops, physical latency or full-game performance.
A first photo test failure, incomplete process-tree samples or missing
paired run makes benchmark CI fail and retains the partial results.
An exact known `XNotSupported(XOpenDisplayFailed)` before any table/window
assertion gets one fresh Xvfb retry; retain the failed-launch log and never
retry an actual gameplay or visual assertion.

## Actual photo driver regression

An original-client CI failure consumed the first 100 cell while the
test was still trying to advance the intro: the board screenshot showed
an empty first-row 100, then the repeated-price accessibility click chose
100 under "Города Европы" instead. This was a real wrong selection, not
just missing OCR. The new driver detects the original host's distinct
NEXT hint ("Space or" versus "random question") and never presses NEXT
during actual selection; uncertain OCR waits rather than advances.
Both clients identify the actual "Космос" row label, validate the
requested number within that row's specific price-column crop, then click
that verified cell. The full scenario directly verifies that the consumed
100 cannot be selected in the same row, even though other rows still have
100, before choosing 200. Actual photo matching, hidden-answer checks,
subsequent reveal and full-game trace assertions are unchanged.

A second original-client failure showed the expected Earthrise answer title
and caption but a visible loading spinner; the host was already presenting
`[image] earthrise.jpg`. The real image had not yet rendered. Once either the
public Right answer state or the host's **current** preview confirms the
requested answer has begun, the driver now holds that stage and waits up to
a bounded 30 seconds for the same exact image/text match. It must not issue
NEXT while media is loading. Timeout remains a genuine test failure, with
screenshots retained; the image threshold and answer text checks are not
relaxed.

## Manual verification / decision log

Do not block automated reversible work on these; keep them separate for
the user's eventual rehearsal:
1. Confirm real dual-screen setup, display server, resolution/scale, expected
   video target and sound device. Test source-to-projector output and
   actual speakers; Xvfb cannot establish either.
2. Run an authorized real game pack with the user's preferred special
   questions/final policy. Do not copy private/commercial packs or media
   into a public repo. Use generated fixtures for public CI.
3. Switch from the C# fallback only after the user deliberately chooses
   it based on evidence. Do not merge the experiment or publish a release
   automatically.
4. Decide if optional WASM is a full separate UI or focused browser demo
   only after the native MVP has met its gate.
