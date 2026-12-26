# Native ordinary-question selection countdown

The default native host now offers a manually selectable table for **three
seconds**, then opens one randomly selected available cell. Pressing NEXT on the
table immediately chooses a random available cell instead of waiting for the
countdown. Pressing NEXT on reveal opens the next available question directly,
following the existing fast-NEXT presenter behavior. No extra animation or
wait is required. This is the ordinary question choice only, not a random final
theme removal or a special-question decision.

```sh
cd rust
# Default: three seconds
cargo run --locked -p si-host -- /path/to/pack.siq Alice Bob
# Manual selection only (NEXT remains an immediate random choice)
cargo run --locked -p si-host -- --selection-seconds 0 /path/to/pack.siq Alice Bob
# Custom timeout (0–3600 whole seconds)
cargo run --locked -p si-host -- --selection-seconds 10 /path/to/pack.siq Alice Bob
```

The flag is optional, can appear before or after an opt-in buzzer flag, and
must precede the pack path. The default does not alter the round/answer timer
settings. No saved user settings exist in this experimental Rust host; this
flag applies to the current launch only. Existing manual-visual and media tests
explicitly choose `0` to keep their intended manual flow deterministic.

- The countdown starts when the host window actually opens and at each new
  ordinary table-choice revision, not while the application begins loading.
- It uses elapsed monotonic time and the existing 250 ms coalesced UI ticker;
  the pure clock expires at exactly the configured boundary, while a busy GUI
  can observe it on the next tick. Pause freezes remaining selection time, and
  resume continues it. Manual selection, NEXT or leaving the table cancels it.
- When the timer fires, the presenter rechecks the table's engine stage, lack
  of selected question, available choices and current revision. A timer event
  can be consumed only once; it is not an answer timer or decision handler.
- Old view revisions are rejected. NEXT is a deliberate pointer press-down
  action (no release action on a newly rendered question). A held keyboard N
  release is accepted only if its press belonged to the current revision, and
  the audience window never controls the game. A trailing repeated NEXT within
  250 ms of a successful transition is ignored, not delayed. Manual cell and
  grading actions aren't held by this guard.
- Random choice uses one current available cell, never precomputed stale cells.
  The pure helper can be given a seeded RNG in tests. It does not impose a
  deterministic seed on a live game.

The C# reference's `GameViewModel.OnSelectionStart` and
`SelectionTimer_Elapsed` distinguish choice lifetime, pause, decisions, zero
(timeout disabled), and random selection; this Rust slice uses monotonic elapsed
clock time rather than repeating a one-second event count. C# also has final
random theme removal and restored-question decisions, neither of which is part
of this ordinary-table timer. When integrating other modes, eligibility must
remain the actual ordinary table's `Stage::AwaitChoice`, not other decisions.

## Verification

```sh
cargo test --locked -p si-host --all-targets
cargo clippy --locked -p si-host --all-targets -- -D warnings
cargo build --locked --release -p si-host
xvfb-run -a -s '-screen 0 3840x1200x24' \
  python3 tools/native-selection-smoke.py ./target/release/si-host /tmp/selection-evidence
```

Fake-clock tests cover the exact 2.999/3.000 second boundary, delayed/stale
clock events, pause/resume, disabled mode, one expiry per selection generation,
manual selection, held/duplicate NEXT, no answer reveal on stale clicks and
non-table exclusion. Real X11 smoke checks the actual native window and OCR:
default automatic selection, old held keyboard input, manual zero mode and
held mouse release, rapid NEXT, immediate next question, pause longer than the
configured timeout/resume and explicit manual choice that cancels expiry.
