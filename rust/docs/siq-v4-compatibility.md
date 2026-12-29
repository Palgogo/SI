# SIQ v4 upgrade: bounded compatibility checkpoint

This change fixes source-model fidelity, not all legacy gameplay. The reference
is VladimirKhil/SI revision
`d6db5a1aa6f548cb0ed2bb0a70b0a0f1b7843b39`:
[legacy schema](https://github.com/VladimirKhil/SI/blob/d6db5a1aa6f548cb0ed2bb0a70b0a0f1b7843b39/assets/ygpackage3.1.xsd),
[Question.ReadXml and Upgrade](https://github.com/VladimirKhil/SI/blob/d6db5a1aa6f548cb0ed2bb0a70b0a0f1b7843b39/src/Common/SIPackages/Question.cs),
[Atom](https://github.com/VladimirKhil/SI/blob/d6db5a1aa6f548cb0ed2bb0a70b0a0f1b7843b39/src/Common/SIPackages/Atom.cs).

- Authored info (authors, sources, comments, optional scalar extension/presenter
  comments) is carried at package, round, theme and question scopes; the logo
  reference is retained. The bounded v5 parser revalidates the resulting model.
- Legacy atom time is parsed as the official signed integer (noninteger or
  absent defaults to zero). The special `-1` means zero duration and do not
  wait for finish; nonnegative integer durations are seconds, converted to
  milliseconds by the v5 reader. Values below `-1` explicitly fail instead of
  generating unsupported negative duration. Oral/audio placement and the
  first reveal marker follow the reference conversion.
- Legacy bagcat `knows=never` is not an ordinary secret. It now fails closed:
  `siq-pack inspect/validate --json` returns the structured error code
  `unsupported_legacy_secret_no_question`. The native engine refuses this
  input before emitting a game trace or scoring a question. Real support must
  implement the distinct official no-question selection and scoring rule;
  this change is not that implementation. Unknown legacy question types fail
  rather than silently becoming ordinary questions.
- CLI composition remains v5-only; there is no claim of lossless v4
  re-export. Legacy registry ID resolution, all special parameter combinations,
  custom scripts, HTML, and complete original-host playback parity are outside
  this change. Existing ordinary cat cost compatibility behavior is unchanged.

Neutral source fixtures are in `rust/fixtures/legacy-v4-*.xml`. Both validate
against the pinned upstream v4 XSD. Rust tests check typed model timing,
placement, answer partition and credits, and the explicit rejection in
parser/legacy host projection and CLI. Synthetic media is generated locally
when testing the actual model/engine binaries; no source pack/media is committed.

```sh
cd rust
cargo test -p siq --features pack-cli --locked
cargo test -p siq --no-default-features --locked
cargo test -p si-engine --locked
```
