# Native Rust host experiment

First small step for [the roadmap](https://github.com/Palgogo/SI/issues/6).
This workspace lives separately from the existing C# application and is not included in its Linux packaging.

The existing [engine trace format](../test/Common/SIEngine.Trace.Tests/FORMAT.md) is already a cross-language contract.
Do not invent a second incompatible format or copy the existing test corpus. The Rust `si-trace` tool validates the
JSONL envelope, then compares lines exactly, detecting the first differing, missing or additional event. Tests also
read every current reference trace directly from the C# test directory. The first step validates trace format; the next slice adds the limited SIQ reader below. Neither is evidence that the complete game is compatible.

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


### Independently generated text fixture oracle

The original minimal pack includes one round, theme and text question. Its model
and 21-event Classic gameplay reference in `fixtures/reference/` were generated
by the unchanged C# `ExternalPacks` test against the actual SIQ ZIP. The Rust
reader's JSONL must match the model byte-for-byte; the Classic trace is **not**
a Rust gameplay result yet and will gate the next engine slice.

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
