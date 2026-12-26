# SIQ archive and reference validation

This gate applies to the experimental Rust metadata reader, image reader and
standalone native audio/video helper. Both workspaces compile the same small
`rust/shared/siq_archive.rs` module with their existing ZIP dependency. This does
not change the external `siq::load` or gameplay model APIs.

## Run the gate

```sh
cd rust
cargo test --locked -p siq -- --nocapture
cargo clippy --locked -p siq --all-targets -- -D warnings
cargo test --locked --manifest-path native-media/Cargo.toml -- --nocapture
cargo clippy --locked --manifest-path native-media/Cargo.toml --all-targets -- -D warnings
cargo run --locked -p siq --bin siq-model -- --validate /path/to/pack.siq
```

`siq-model <pack>` retains the metadata JSONL output and missing-media warnings.
`--validate` makes missing internal media references a nonzero exit; malformed
or unsupported metadata already exits nonzero. A successful strict result means
that metadata parsed and the named references are present, **not** that every
payload is valid, decodable, supported by the game engine, or safe to distribute.
The host and native helper perform their own bounded image/playback checks when
actually loading media. HTML/external references are not opened by this gate.

## Accepted archive envelope and budgets

- A single-disk ZIP or bounded single-disk ZIP64. A conventional ZIP comment
  is supported. Self-extracting/prefixed archives, split volumes, trailing junk,
  ambiguous embedded end-of-directory signatures and non-standard extra central
  directory records are not a supported envelope. Stored and deflate data use
  the pinned `zip` reader; ZIP payloads are never decoded by new custom code.
- At most 4,096 physical central-directory entries (before the library interns
  names), 16 MiB central-directory records, 64 KiB ZIP64 extensible footer data,
  and 4,096 bytes per entry/reference path. The guarded index receives only a
  bounded directory snapshot, rather than scanning payloads for fallback footers.
- Ordinary files and directories only; reject raw and decoded duplicate names,
  file/directory shadows, symbolic links/special file modes, invalid UTF-8 flagged
  as UTF-8, invalid percent-decoded UTF-8, absolute paths, `..`, `.`, empty
  components, backslashes, control characters and colon. ZIP names are
  percent-decoded once; XML references are already decoded and stay literal.
  Unicode is compared exactly (no NFC or case-fold rewrite).
- XML: 2 MiB per XML entry, 200,000 parsed nodes, DTD entity processing disabled;
  declared uncompressed lengths must match actual consumed bytes/CRC. Current
  namespace is SIQ v5 and accepted version values are `5` and `5.0`; older
  namespace/version and unsupported structures fail explicitly. Gameplay support
  is separately defined by the engine's compatibility rules.
- Referenced images: 12 MiB encoded per file, 64 MiB total unique referenced
  bytes; empty/missing or dishonest entries fail. The native image decoder
  separately limits dimensions and decoded memory. Audio/video helper streams
  only the selected referenced asset (up to 512 MiB) into a private temporary
  directory under a generated basename. Nothing extracts user-controlled paths.

The reader deliberately does not unpack or decompress unreferenced media. It
checks index structure and ZIP path safety, not arbitrary archive content.
Resource limits reduce denial-of-service risk but are not a complete sandbox or
security audit of third-party ZIP/image/GStreamer decoders. Native player sandboxing,
large-archive compatibility beyond the declared limits, real packs supplied by the
user, and continuous dependency-advisory review remain separate tasks.

## Regression evidence

`crates/siq/tests/archive_safety.rs` builds its own small archives and validates
ZIP64, actual raw duplicate names (patched local+central entries), forged
counts/sizes/offsets, directory aliases, symlinks, percent encoding, Unicode,
XML node/entry/image budgets, and 1,024 seeded mutations plus all truncations
at seven-byte steps. These deterministic mutations are not a continuously running
coverage-guided fuzzer. Standalone `si-media` tests independently exercise raw
ZIP duplicates, aliases and dishonest media sizes. CLI tests verify exit status
and output against an actual bundled model reference plus generated missing refs.
