# Native typed-answer compatibility

This layer consumes the source-preserving SIQ model directly. It does not
rewrite the author's answer labels, append synthetic question slides, normalize
the source final price, or replace content placements with screen text.

- **Select:** the original labels and one text or embedded image per option
  appear together only when the final question batch is answerable. The
  moderator may mark the named option and then judge manually; selecting an
  option never scores by itself. A wrong option is marked after a wrong verdict,
  and the authored correct label is marked only at reveal. During hidden-stake
  and final questions selection controls are disabled and options remain
  publicly unmarked until reveal; collect each player's answer privately.
  The original clue stays visible with the options. Image choices use the
  same bounded image cache as the clue.
- **Point:** validate a single normalized x,y[,aspectRatio] target and one
  final-batch embedded image. The moderator sees a marked copy privately
  for manual grading. The board sees the original until explicit reveal.
  The tolerance ellipse reflects the authored deviation/aspect ratio;
  this is a visual aid, not automatic coordinate grading. The original C#
  offline controller does not implement point answer rendering; this is a
  native usability improvement, not a claim of exact C# offline UI parity.
- **Timing:** preserve authored item duration (milliseconds) and answer
  duration (seconds). The final answer window uses the authored nonzero
  duration; zero keeps the normal moderator setting. An independent advisory
  content hold clock displays remaining authored time for each batch.
  Pausing freezes all clocks. Neither timer expires into a new question or
  blocks manual NEXT; the offline host remains in control.
- **Showman replic:** a standalone authored replic is displayed as a showman
  message. When it follows a previously visible static batch, that picture
  or text remains on screen with the replic. Previously stopped media is
  never replayed to reconstruct the background.
- **Final/secret defaults:** Classic final play uses hidden individual wagers
  without modifying the authored source type/price. A missing secret price
  range leaves the nominal price unchanged; the model does not invent a
  price parameter.
- **Bounds:** two to eight single-content select options; one target image
  for point; distinct standalone replic; four simultaneous screen pictures;
  embedded HTML is an explicit inert non-scoring placeholder. Unknown
  answer types/parameters and unsupported combinations fail explicitly.

Public tests exercise structural fixtures, privacy, independent verdicts,
point-marker pixel generation and clock transitions. Real user-supplied
media stays in the private corpus workflow; its contents are not checked into
the repository or uploaded as public CI artifacts.

The native reveal screen deliberately remains visible for the moderator even
for select/point callbacks that the headless C# pass policy consumes in a
single step. Existing previously supported exact C# reference traces remain
gated. Do not equate private full Rust execution with a fresh visual C# parity
run for these newly supported types.
