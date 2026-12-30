# siq-pack changes

## Unreleased

- Migrate standalone CLI CI and Linux packaging actions to pinned Node.js 24 runtime; the Rust gameplay-independent CLI remains separate from the C# host.
- Update the live signed-feed installation guide and workspace/agent help to reflect actual round, question and media commands, native port 4180 and the legacy fallback 4173.
- Clarify English/Russian root onboarding and keep the original C# development reference accessible.

## 2026.12.29.100 — first stable standalone native CLI packages

[Published CLI release](https://github.com/Palgogo/SI/releases/tag/siq-pack-v2026.12.29.100) (2026-12-29); [companion editor release](https://github.com/Palgogo/SIGameMaker/releases/tag/v2026.12.29.100).

- Separate Linux x86_64 CLI packages (.deb, Arch pkg.tar.zst, portable tar.gz).
- CalVer build display, exact source/build provenance and checksum manifest.
- Offline SIQ discovery, inspection, validation, source-preserving composition and editor metadata remapping.
- Optional trusted Maker workspace with revision-safe operations, local profiles, round/question/media shortcuts and history/undo.
- Legacy-format compatibility diagnostics are explicit; not every SIQ can be edited or played losslessly.

The [signed native package feed](https://github.com/Palgogo/SIGameMaker/blob/main/packaging/feed/README.md) was activated on 2026-12-29. Future CLI notes add dated, sequence-specific sections before the release tag is created. The game/Linux prerelease has a separate release history and pipeline.
