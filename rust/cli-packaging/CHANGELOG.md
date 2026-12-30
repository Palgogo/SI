# siq-pack changes

## Unreleased — quiz authoring

- Create empty themes and plain-text or single-choice questions from the CLI; replace choice lists and select a correct answer atomically through the compatible Maker API. Existing preview/revision guards and explicit profiles are preserved.

## Unreleased — simplified stable release CD

- A reviewed, annotated stable CLI tag automatically publishes after all native package tests, exact source/tag checks and upload checksum validation; existing release drafts are left untouched. The gameplay host's Latest release is preserved. Production feed signing remains separately protected.

## 2026.12.30.100 — release candidate

Candidate for the next standalone CLI release; it is **not published** until the reviewed immutable tag and GitHub release exist. The signed feed is promoted separately.

- Migrate standalone CLI CI and Linux packaging actions to pinned Node.js 24 runtime; the Rust gameplay-independent CLI remains separate from the C# host ([#81](https://github.com/Palgogo/SI/pull/81)).
- Update the live signed-feed installation guide and workspace/agent help to reflect actual round, question and media commands, native port 4180 and the legacy fallback 4173 ([#82](https://github.com/Palgogo/SI/pull/82)).
- Clarify English/Russian root onboarding and keep the original C# development reference accessible ([#82](https://github.com/Palgogo/SI/pull/82)).

## 2026.12.29.100 — first stable standalone native CLI packages

[Published CLI release](https://github.com/Palgogo/SI/releases/tag/siq-pack-v2026.12.29.100) (2026-12-29); [companion editor release](https://github.com/Palgogo/SIGameMaker/releases/tag/v2026.12.29.100).

- Separate Linux x86_64 CLI packages (.deb, Arch pkg.tar.zst, portable tar.gz).
- CalVer build display, exact source/build provenance and checksum manifest.
- Offline SIQ discovery, inspection, validation, source-preserving composition and editor metadata remapping.
- Optional trusted Maker workspace with revision-safe operations, local profiles, round/question/media shortcuts and history/undo.
- Legacy-format compatibility diagnostics are explicit; not every SIQ can be edited or played losslessly.

The [signed native package feed](https://github.com/Palgogo/SIGameMaker/blob/main/packaging/feed/README.md) was activated on 2026-12-29. Future CLI notes add dated, sequence-specific sections before the release tag is created. The game/Linux prerelease has a separate release history and pipeline.
