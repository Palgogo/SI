# Private workspace editing operations

The draft transaction endpoint is `POST /api/workspace/drafts/:id/apply`.
Read the current draft and revision before calling it; for a cross-pack copy
read the source draft's current revision too.

```json
{
  "revision": 7,
  "dryRun": true,
  "operations": [
    {"op":"setQuestion","questionId":"target-question-id","fields":{"price":300,"answer":"Revised answer"}},
    {"op":"setStep","questionId":"target-question-id","stepId":"text-step-id","fields":{"value":"Revised clue","duration":5,"wait":true}},
    {"op":"setAnswerDuration","questionId":"target-question-id","duration":15},
    {"op":"setPack","packId":"target-pack-model-id","fields":{"description":"New description"}},
    {"op":"copyQuestion","sourceDraftId":"other-draft-id","sourceRevision":3,"questionId":"source-question-id","targetThemeId":"destination-theme-id"}
  ]
}
```

All object IDs are stable editor identifiers, not array positions.
Identifiers are nonempty strings of at most 256 characters without ASCII control
characters. Plans contain 1–128 operations. Unknown operations/fields are errors.
Text fields are strings (up to 1 MiB of UTF-16 code units). Omitted fields are left
unchanged.

| `op` | Required fields besides `op` |
| --- | --- |
| `setPack` | `packId`, `fields` |
| `setRound` | `roundId`, `fields` |
| `setTheme` | `themeId`, `fields` |
| `setQuestion` | `questionId`, `fields` |
| `setStep` | `questionId`, `stepId`, `fields` |
| `setAnswerDuration` | `questionId`, integer `duration` in seconds |
| `copyQuestion` | `sourceDraftId`, `sourceRevision`, `questionId`, `targetThemeId` |
| `copyTheme` | `sourceDraftId`, `sourceRevision`, `themeId`, `targetRoundId` |
| `copyRound` | `sourceDraftId`, `sourceRevision`, `roundId` |

## Editing fields

`setPack.fields`: any of `name`, `author`, `description`, `language` (strings),
`difficulty` (integer 1–10). `packId` is the current editor model's ID, distinct
from the workspace draft ID in the endpoint path.
`setRound.fields` and `setTheme.fields`: `name` (string). These metadata edits
never change round type, prices, question count or order.

`setQuestion.fields` accepts:
- `type`: `simple`, `forAll`, `stake`, `stakeAll`, `bagcat`, `noRisk`.
- `price`: integer 0–2147483647. Final questions cannot acquire a face value;
  interlude questions must match their round price.
- `answer`, `alternatives`, `wrong`, `comment`, `source`: strings. Alternative
  and wrong-answer lists use newline-separated text, not arrays. Numeric answers
  must be signed 32-bit integer text. Select/point answers derive from the
  option/target, not `answer`. Nonempty alternatives/wrong lists require text.
- `cat`: partial object for `bagcat`, keys `theme` (string),
  `selectionMode` (`any` or `exceptCurrent`), `showBeforeTransfer` (boolean),
  `price` (partial nonnegative 32-bit integer `minimum`, `maximum`, `step`).
  The resulting range must pass existing editor validation.
- `completionMode`: `all` or `firstCorrect` for `forAll`.
- `correctOption`: uniquely matching existing select label; updates the
  derived answer, not the options themselves.
- `answerDeviation`: nonnegative 32-bit integer string for number answer.
- `pointDeviation`: nonnegative finite number for point answer.

`setStep.fields` accepts:
- `value`: text steps only; `caption`: image steps only.
- `duration`: integer seconds 0–35999, where 0 is game default. Captioned images
  need zero or at least 2 seconds.
- `wait`: boolean for content, not answer-marker steps.
- `placement`: `screen` or `replic` for text; `screen` for image/video;
  `screen` or `background` for audio.
- `point`: object with normalized finite `x` and `y` in [0,1] and positive
  finite `ratio`; only the existing image directly before a point question's
  answer marker can receive the point.
- `setAnswerDuration` finds the single existing answer marker and changes just
  that duration. It does not insert/remove markers.

Step IDs may address active or dormant custom-reveal steps. Edits do not
implicitly convert answer formats, upload/replace media, create or remove steps,
reorder content, or erase dormant fields on a type change. Incomplete unrelated
draft content remains editable; export readiness is a separate check.

## Copy, privacy, and transaction guarantees

Every copy names a different source draft and its exact revision. A stale
source fails instead of silently using newer data. The helper does not change
source content, revision, media index, history, merge workspace or actual blobs.
Question/theme copies require matching source/destination round types. Interlude
prices must agree, not silently reprice imported questions. A final theme may
hold one question; a copied final theme must hold exactly one. A target may have
at most one final, which remains last. Question/theme copies append; round copies
append before an existing final (or append a new final when none exists). No
cross-pack move/delete/replace is implemented.

The copied subtree keeps all authored fields, including dormant custom reveal
steps, question types/prices, option/point settings, timings, comments and media
references. It receives fresh editor IDs for rounds/themes/questions/steps and
fresh media IDs, preserving shared references within the copy. Media descriptors
retain the exact content hash, MIME type and other metadata. The server verifies
actual blobs exist. The helper doesn't fetch/rewrite media bytes.
The copied root receives inherited source-pack and ancestor author/source
attribution; explicit content and target package-level author stay unchanged.
Previously edited question source text remains authoritative.

The helper works on an isolated clone; any failed operation rejects the whole
plan. The server owns target-revision checks, locking, commit/history/undo
and dry-run handling. Fresh IDs are allocated deterministically against used IDs,
so dry run and apply with identical revisions and same plan agree.

## Result and error contract

The helper returns `{current, media, merge, changes}`; the server adds document
identity, target revision and dry-run status to the API response. `changes` is an
array with one entry per operation, zero-based `operationIndex`, and `op`.
Field entries include the relevant object IDs and a `fields` array of
`{field,beforeExists,before,afterExists,after}` (missing values represented by
null plus the existence flags). An unchanged assignment yields an empty diff.
Copies include `sourceDraftId`, `sourceRevision`, `sourceId`, `targetId`,
`destinationId`, `ids` map array `{kind,oldId,newId}` and `media` map array
`{oldId,newId,hash}`.

The helper throws `WorkspaceOperationError` with `status`, `code`, `message`,
`operationIndex` (null when the initial target/plan is invalid). Examples:
`invalid_operation`, `invalid_field`, `invalid_model` (400);
`not_found` (404); `stale_source`, `incompatible_round`, `missing_media`,
`id_collision` (409). The server owns target-revision conflict reporting.

These APIs and diffs are for the private workspace. Public regression fixtures
contain only neutral data and verify the actual SIQ export has exact copied
image bytes. Never publish original question content/media or private diffs as
CI artifacts.

```sh
cd deploy/sigamemaker-nuc
node --test tests/workspace-ops.mjs
```
