# Optional offline browser text preview (WASM)

This standalone experimental workspace builds `si-wasm` from the exact native
`siq` and `si-engine` libraries. It does not import Iced, GStreamer, a game server,
HTTP client or the native presenter. The separate lockfile retains the same
pinned parser/engine dependency versions without touching native builds.

## Run locally

Requires Rust 1.101.0, `wasm32-unknown-unknown`, wasm-bindgen CLI **0.2.131**,
Python 3 and a current browser. No service is required at runtime; dependencies
and build tool downloads are needed once when building.

```sh
rustup toolchain install 1.101.0 --profile minimal --target wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131 --locked
cd web-preview
bash tools/build.sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory dist
```

Open `http://127.0.0.1:8000` in your browser. The demo includes a downloadable
original `host-text.siq` pack. Select it (or another supported local text SIQ)
with the file picker, enter comma-separated player names, and open the separate
player board. Click a price to choose the question manually. NEXT at the table
chooses the first available cell **deterministically** (not random). A correct or
incorrect moderator verdict updates that player's score and reveals the answer;
NEXT can reveal without a score. After reveal, TABLE returns for manual choice,
or NEXT immediately opens the next available question, eventually finishing.

## Boundaries

- This is intentionally a small text-only Classic browser preview, not a
  replacement for the verified native host. Modern SIQ v5, standard rounds,
  simple positive-price questions, a single nonempty text prompt and optional
  single text answer; first canonical grading answer. 1–10 players. 8 MiB
  compressed upload cap checked before browser allocation and again in Rust;
  existing parser XML/ZIP limits, at most 32 rounds, 32 themes per round, 32
  questions per theme, 1000 total. No media entries loaded even if unreferenced.
- Final rounds, special rules, multiple/sequential items, image/audio/video/HTML,
  physical second-screen placement, clocks, player phone/buzzer links, random
  timer, save/resume and network multiplayer are **not implemented** here. Packs
  requiring unsupported content are rejected explicitly; use the native host.
- `WebHost` delegates legal cell selection, score changes and reference steps to
  the shared Engine/ScoreBoard. Rust returns a deliberately phase-gated public
  JSON projection, separate from the moderator grading answer. Game revisions
  reject stale/duplicate actions. i64 scores are decimal strings in both DTOs.
- Browser audience popup opens with `noopener` and receives **only** the public
  DTO through a randomly named same-origin `BroadcastChannel`; it never loads
  the engine or host UI. The host preview uses this identical renderer. This
  prevents accidental disclosure over the display channel; it is not a security
  boundary against someone who controls the local host browser or already has
  the pack. Text is assigned via `textContent` (not HTML). Local static assets
  and user-selected files only; no public site, background network or uploads.
- Audio/video later need a bounded archive byte reader and browser media backend
  with explicit phase/revision lifetimes; image dimension limits must be on the
  shared boundary. Full rules should extract and share native presenter state,
  not rewrite game rules in JavaScript. Those are follow-up stages.

## Reproducible verification

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-features --all-targets -- -D warnings
cargo clippy --locked --target wasm32-unknown-unknown --lib -- -D warnings
bash tools/build.sh
bash tools/test-trace.sh
python -m pip install playwright==1.62.0
python -m playwright install chromium --only-shell
python tools/browser-e2e.py tmp/visual-evidence
```

The native adapter tests exercise complete two-round gameplay, signed scores,
explicit answer text, stale/invalid actions and unsupported/unsafe inputs. The
separate Node-target **trace-test** binding runs actual compiled WASM and compares
its generated `model_trace` / `classic_trace` against independently recorded
C# JSONL goldens from the native project (minimal fixture 21 lines, final fixture
69 lines as *pure-engine* trace only). The playable browser bundle is built
without that feature and checked to contain no raw trace export.

The optional workflow serves the production static bundle on loopback and drives
actual Chromium with Playwright: real local file picker, unsupported and escaped
text inputs, separate read-only popup, no private-answer DTO leakage before reveal,
manual and NEXT gameplay, score and duplicate/stale action guards, clean game
finish, full/compact display screenshots, no external requests. It retains a
private build/evidence artifact; it does not deploy or publish a site.
