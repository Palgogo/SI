# Native Rust host experiment

First small step for [the roadmap](https://github.com/Palgogo/SI/issues/6).
This workspace lives separately from the existing C# application and is not included in its Linux packaging.

The existing [engine trace format](../test/Common/SIEngine.Trace.Tests/FORMAT.md) is already a cross-language contract.
Do not invent a second incompatible format or copy the existing test corpus. The Rust `si-trace` tool validates the
JSONL envelope, then compares lines exactly, detecting the first differing, missing or additional event. Tests also
read every current reference trace directly from the C# test directory. This step does **not** implement SIQ reading
or a game engine and is not evidence that the game is already compatible.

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

## Next vertical slices

1. A small SIQ loader reads a synthetic package with one round, theme and text question. Validate its model trace.
2. A deterministic engine plays that question, emits a trace and is compared to the C# reference.
3. Native host and board display the same state and are exercised by visual E2E tests.
4. Add actual images, audio, video, special question types and packaging, one tested change at a time.

Credit: this experiment uses the format and reference traces from Vladimir Khil's SI project and the Linux fork.
The repository's MIT [license](../LICENSE) applies. Keep existing attribution when reusing source or fixtures.
