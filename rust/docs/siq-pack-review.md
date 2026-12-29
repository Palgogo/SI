# SIQ Pack CLI preview: implementation and review

Tracked separately under [issue #53](https://github.com/Palgogo/SI/issues/53). The optional pack-cli feature is opt-in: the model crate keeps its default dependency set. The reviewed standalone CLI is independent of the existing C# Linux host; the headless engine is retained only for regression verification.

## Review checklist

| Risk | Guard / test |
|---|---|
| Agent accidentally changes source or output | Source file opens read-only; plan SHA-256 verified before and after bounded reads. Explicit new output path only, tempfile with no-clobber publication. Tests compare hashes and deterministic fresh outputs. |
| Ambiguous selector or duplicate theme | One-based numeric round/theme indexes with expected SHA-256; strict versioned schema, reject unknown fields and repeated source aliases. |
| Dropped questions or unsupported data | Copy raw theme XML fragments and round info, preserve source credits; compare output model counts and check references with existing reader. Mixed round metadata or kind, duplicates, incompatible finals and unsupported structures fail closed. |
| UTF-8 XML BOM and escaping | Source offsets are taken on the same BOM-stripped text parsed by roxmltree. Real corpus found this boundary; neutral fixture explicitly carries a BOM. Text/attributes are escaped separately. |
| Wrong media or accidental disclosure | Copy only selected internal references; bounded reads, stream hashes, collision detection (including case), byte-exact re-open verification. Reject external media without fetching. HTML preserved only as opaque bytes; never executed by the CLI. |
| Path traversal / decompression bombs | Reuse existing bounded archive reader, entry/path checks, XML limits, explicit caps on input/output media and plan. No archive extraction to filesystem. |
| Agent unexpectedly sees answers | Default inspect/catalog has only pack/round/theme metadata; question text and answers are explicit options. Treat all pack content as untrusted data. |
| Unclear failures | JSON success or JSON operational error with code; nonzero exit; help/schema/agent-guide are built-in. CLI help and examples are exercised by integration tests. |
| Regression in native host | New dependencies are gated behind optional feature; package test suite still passes with and without feature. The CLI does not change legacy gameplay projection. |

## Tested evidence (local development)

- Actual private user-authorized input packs: compose two rounds, nine themes, 46 questions, 76 media assets from three source archives; exact media SHA-256 comparison, originals unchanged, output ZIP CRC and SIQ v5 XSD validation. Rust engine trace accepted all 46 authored question starts and ends, through package end. No source packs, content, media, archive logs, or generated private output are committed.
- Neutral public fixtures: inspect/catalog/answer privacy, CLI help and schema, original UTF-8 BOM, exact asset bytes, selected-only media, title/description and source credits, multi-source theme ordering, final placement, source hash mismatch, same-path different-bytes conflict, duplicate aliases/selections, external URL rejection, metadata conflict, no-clobber, deterministic output. Existing SIQ reader tests are also used.

## Remaining scope

Offline CLI supports v5 composition and metadata of newly composed packs. The opted-in workspace client can edit questions through the trusted local Maker API. It does not execute arbitrary HTML/scripts, remap different-content media name collisions, implement cross-version composition, offer a public API, or prove physical audio/video/projector playback. Package-level logo and original integrity registry are intentionally not inherited in a newly assembled package; warnings explain this. The output pack still needs a game-night rehearsal when unusual mechanics are present.
