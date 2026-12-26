# Classic final round fixture

Original short text quiz; no third-party media. Three regular questions establish
positive/negative/zero scores; three final themes include a zero-price question
and a second question in Astronomy that must never play. The Classic Pass driver
removes History and Nature, selects the first Astronomy question and ends.

## Reference contract and intentional native choices

- `RemoveOtherThemesStrategy` in `src/Common/SIEngine/QuestionSelectionStrategies`
  and `WellKnownGameRules.Classic` specify theme deletion and a default `stakeAll`
  question. The test compares the **actual** C# and Rust event traces for the same
  pack (69 lines, also committed as `fixtures/reference/final-round.Classic.jsonl`); the engine's public event stream does not include player-level scoring.
- The native offline moderator manually removes a theme (or NEXT randomly does
  so), enters private integer wagers, collects answers externally (paper/oral),
  and records a verdict per eligible player. NEXT after all verdicts reveals
  the expected answer and settles all wagers together. No first-buzz competition
  in the final, no round countdown; the existing answer clock remains adjustable.
- Positive scores qualify, wager is 0..current score, defaults to zero. A wrong
  or missing answer loses the wager, a correct answer adds it. A nonpositive
  score is ineligible; a final with no eligible players remains playable without
  scoring (offline C# permits the round). The connected C# client asks for a stake
  only when `player.Sum > 1`; Rust's positive-score rule is an explicit choice
  for the moderator, not a byte-for-byte SImulator phone protocol port.
- Score changes and canonical answer remain hidden from the board until NEXT reveals;
  the host sees the canonical answer only after wagers lock and the prompt opens.
- Only one Classic `final` round at the end, named nonempty themes, default
  `stakeAll` (or explicitly `stakeAll`), nonnegative price, first question of survivor. Do not claim
  support for `PlayAllQuestionsInFinalRound`, arbitrary script/answer modes,
  online phone stake/answer submission, automatic score correction/undo or
  alternate rulesets. Actual physical projector/phone rehearsal is still manual.

## Run

```sh
python3 rust/fixtures/final-round/build.py /tmp/final-round.siq
cd rust
cargo test --locked -p si-engine --test final_round -p si-host --test final_round
cargo run --locked -p si-engine -- /tmp/final-round.siq
cargo run --locked -p si-host -- /tmp/final-round.siq Alice Bob Carol Dave
```

`.github/workflows/rust-final-round.yml` builds the same pack, runs the existing
C# external pack trace driver, compares the full event stream and drives the
actual Rust release windows in Xvfb. PNG/OCR results are retained on both success
and failure at Full HD, standard HD and compact board sizes.
