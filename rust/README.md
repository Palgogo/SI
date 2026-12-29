# Standalone SIQ package CLI

The default Linux branch includes the reviewed **siq-pack** parser/editor CLI.
It does not include or ship the experimental native Rust GUI, media player, or
game host. The existing C# SIGame for Linux remains the gameplay release.

- [Install, repository trust, upgrade and rollback](cli-packaging/README.md)
- [Agent workflow and machine-readable commands](docs/siq-pack-agent.md)
- [Workspace automation](docs/siq-pack-workspace.md)
- [Archive safety](docs/siq-archive-safety.md)
- [Legacy format boundary](docs/siq-v4-compatibility.md)

Build or verify the standalone CLI with Rustup's pinned toolchain:

```sh
cd rust
cargo build --locked -p siq --features pack-cli --release --bin siq-pack
cargo test --locked -p siq --all-targets
cargo test --locked -p siq --features pack-cli --all-targets
cargo test --locked -p si-engine --all-targets
cargo clippy --locked -p siq --features pack-cli --all-targets -- -D warnings
```

The minimal workspace contains the exact reviewed CLI/model crate (`siq`),
the headless engine/trace oracle (`si-engine`, `si-trace`) needed for compatibility
regression checks, neutral text fixtures and existing upstream C# golden traces.
The latter crates are test/reference tools only: native package CD ships
**only** the `siq-pack` executable, documentation and active dependency notices.
The Cargo lock was pruned solely to remove experimental GUI/native-host
dependencies; no game source or game release workflow is changed.
