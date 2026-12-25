# Engine trace format

A trace is the list of every call the offline engine (`SIEngine`) makes to its two handler interfaces while it plays a
whole pack with a fixed policy. Any engine, in C# or another language, that produces the same lines for the same pack
and rules preset plays the pack the same way. This file is the contract.

## Lines

- One JSON object per line, UTF-8, `\n` line ends, a final `\n` after the last line.
- Keys in the order shown in the tables, no spaces. Only `"`, `\` and control characters are escaped; Cyrillic and
  other text is written as is (C#: `JavaScriptEncoder.UnsafeRelaxedJsonEscaping`).
- Every line starts with `"e"`: the method name exactly as in the C# interface, or a `driver.*` event.
- Only plain data: strings, numbers, booleans, arrays, `null`. No object identity, time or machine paths.
- A method that returns `bool` has `"ret"` last, with the value the recorder returned.
- Callbacks passed by the engine are not written. The driver's use of them is its own `driver.*` line.

Shared shapes:

- `item` (a `ContentItem`): `{"type","value","isRef","placement","duration","waitForFinish"}`; `duration` in whole
  milliseconds.
- `range` (a `NumberSet`): `{"min","max","step"}`, or `null`.
- Enums are written by name (`"SelectByPlayer"`, `"Completed"`).

## Policies

Unless a policy says otherwise, the engine options are `ShowRight`, `PlaySpecials`, `IsPressMode`,
`IsMultimediaPressMode` all `true` and `PlayAllQuestionsInFinalRound` `false`. `ShouldPlayRoundWithRemovableThemes` returns `true`, `OnQuestionEnd` returns `false`, and at most 200,000 moves.

Rules presets: `Classic`, `Simple`, `Quiz`, `TurnTaking` from `WellKnownGameRules`, and `ThemeByPlayer`, defined in
the tests: `TurnTaking` with final and theme-list rounds played with `SelectThemeByPlayer` and `forYourself`
questions (prepared upstream, not yet switched on there). `Pass` runs with every preset: `<pack>.<rules>.jsonl`.

| Policy | Rules | Question-level `bool` | Choices | Moves | Golden file |
|---|---|---|---|---|---|
| `Pass` | all five presets | `false` (go on) | lowest index | `MoveNext` only | `<pack>.<rules>.jsonl` |
| `Wait` | `Classic` | `true` (pause) | lowest index | `MoveNext` only | `<pack>.Classic.Wait.jsonl` |
| `Seeded` | `Classic` | `false` | random, seed 20261225 | `MoveNext` only | `<pack>.Classic.Seeded.jsonl` |
| `Navigate` | `Classic` | `false` | random, seed 7 | random, see below | `<pack>.Classic.Navigate.jsonl` |
| `Plain` | `Classic` | `false` | lowest index | `MoveNext` only | `<pack>.Classic.Plain.jsonl` |
| `TextPress` | `Classic` | `false` | lowest index | `MoveNext` only | `<pack>.Classic.TextPress.jsonl` |

`Plain` options: every option `false` except `PlayAllQuestionsInFinalRound` `true` (no false starts, so buttons open
with `OnButtonPressStart`). `TextPress` options: the defaults with `IsMultimediaPressMode` `false`.

- Theme selection (`AskForThemeSelection`): the lowest offered index, or `Below(count)` of the sorted options.
- A pending question selection is dropped when the engine reports `OnQuestionSelected` by itself.
- Lowest index: the option with the lowest theme index, then the lowest question index. For theme deletion, the lowest
  theme index that neither the driver nor the engine (`OnThemeDeleted`) has removed.
- Random: SplitMix64 (Vigna) seeded with `seed XOR FNV-1a-64(UTF-8 bytes of the pack file name)`. `Below(n)` is
  `next() mod n`. Options are sorted as for "lowest index" first, then one is taken by `Below(count)`.
- Navigate moves: before each step draw `roll = Below(100)`.
  `0-2`: `MoveBack` then `MoveNext` (as SImulator's Back button). `3-4`: if the stage is `Question`, `MoveToAnswer`;
  then `MoveNext` (as a right answer in SImulator). `5`: `MoveNextRound`. Otherwise `MoveNext`.
  Each non-`MoveNext` move is written as `driver.move` before it runs.
- `driver.start` for `Pass` has only `pack` and `rules` (it predates policies); the others add `policy` and `seed`
  (the policy seed, before mixing).

## Engine contract

Behaviour pinned by `EngineContractTests`, which the traces rely on:

- `MoveToAnswer` outside the `Question` stage throws `InvalidOperationException`.
- `MoveNextRound` before the first `MoveNext` returns `false` and calls nothing.
- `MoveNextRound` during a question calls `OnRoundEnd` with `Manual` and **no** `OnQuestionEnd` or `OnQuestionAborted`.
- An unsupported question: `OnUnsupportedQuestion` once, then `OnQuestionEnd` (fork fix; upstream repeats the call
  on every `MoveNext`).
- After `MoveBack` to the table, the next `MoveNext` selects the restored question again (`OnQuestionSelected`
  without `AskForQuestionSelection`). `MoveBack` inside a question steps back one content piece.
- Pausing changes nothing: the `Wait` trace without `ret`, `steps`, `policy` and `seed` equals the `Pass` trace.

Rules checked on every trace (`TraceInvariantTests`): one `OnPackage` first and one `OnPackageEnd` last; the game ends
at stage `None`; the driver selects only offered questions; with forward-only policies no question is offered twice
in a round, questions do not overlap and every round that starts ends; an open question is closed only by its end,
an abort, or a `Manual` round end.

## Driver events

| Event | Fields |
|---|---|
| `driver.start` | `pack` (file name), `rules` (preset name) |
| `driver.select` | `themeIndex`, `questionIndex` |
| `driver.selectTheme` | `themeIndex` |
| `driver.deleteTheme` | `themeIndex` |
| `driver.end` | `steps` (number of `MoveNext` calls), `stage` (engine stage at the end) |
| `driver.error` | `type` (exception type name); the only line after `driver.start` when loading or playing throws |

## Package level: `ISIEnginePlayHandler` (22 methods)

| Method | Fields |
|---|---|
| `OnPackage` | `name`, `rounds` (count) |
| `OnPackageEnd` | none |
| `OnGameThemes` | `themes` (array of names) |
| `OnRound` | `name`, `strategy` |
| `OnRoundEnd` | `reason` |
| `OnRoundSkip` | `strategy` |
| `ShouldPlayRoundWithRemovableThemes` | `ret` (`true`) |
| `OnRoundThemes` | `themes` (array of names) |
| `OnThemeList` | `themes`, `willPlayAllThemes`, `isFirstPlay` (named `OnFinalThemes` before the upstream merge of 2026-12-25) |
| `AskForQuestionSelection` | `options` (array of `[themeIndex, questionIndex]`, sorted) |
| `OnQuestionSelected` | `themeIndex`, `questionIndex` |
| `AskForThemeSelection` | `options` (array of theme indexes, sorted) |
| `AskForThemeDelete` | none |
| `OnThemeDeleted` | `themeIndex` |
| `OnThemeSelected` | `themeIndex`, `questionIndex` |
| `OnTheme` | `name` |
| `OnQuestion` | `price`, `rightCount` |
| `OnQuestionType` | `typeName`, `isDefault` |
| `OnQuestionRestored` | `themeIndex`, `questionIndex`, `price` |
| `OnQuestionEnd` | `comments`, `ret` (`false`) |
| `OnQuestionAborted` | none |
| `OnUnsupportedQuestion` | none (a question type without a script) |

## Question level: `IQuestionEnginePlayHandler` (19 methods)

| Method | Fields |
|---|---|
| `OnQuestionStart` | `buttonsRequired`, `rightAnswers` (array of strings) |
| `OnAnswerOptions` | `options` (array of `{"label","content":item}`), `screens` (array of arrays of `item`), `ret` |
| `OnNumericAnswerType` | `deviation`, `ret` |
| `OnPointAnswerType` | `deviation`, `ret` |
| `OnClientAnswerType` | `ret` |
| `OnQuestionContent` | `content` (array of `item`), `isLast` |
| `OnAskAnswer` | `mode`, `duration`, `completionMode` (`null`, or `firstCorrect` for "who is faster") |
| `OnButtonPressStart` | `ret` |
| `OnSetAnswerer` | `mode`, `select`, `stakeVisibility`, `ret` |
| `OnAnnouncePrice` | `range`, `ret` |
| `OnSetPrice` | `mode`, `range`, `ret` |
| `OnSetTheme` | `themeName`, `ret` |
| `OnAccept` | `ret` |
| `OnRightAnswer` | `ret` |
| `OnContentStart` | `content` (array of `item`) |
| `OnSimpleRightAnswerStart` | none |
| `OnRightAnswerOption` | `rightOptionLabel`, `ret` |
| `OnRightAnswerPoint` | `rightAnswer`, `ret` |
| `OnAnswerStart` | none |

## Package model

`<pack>.model.jsonl` is what `SIPackages` reads, independent of any game. Lines, in this order:

| Line | Fields |
|---|---|
| `package` | `name`, `version`, `restriction`, `publisher`, `difficulty`, `date`, `language`, `logo`, `authors`, `tags`, `info`, `rounds` |
| `files` | `images`, `audio`, `video`, `html`: file names in each collection, sorted by ordinal comparison |
| `round` | `r`, `name`, `type`, `info`, `themes` (count) |
| `theme` | `r`, `t`, `name`, `info`, `questions` (count) |
| `question` | `r`, `t`, `q`, `price`, `typeName`, `parameters`, `right`, `wrong`, `script` (step types or `null`), `info` |
| `error` | `type`: the only line when loading throws |

- `info`: `{"authors","sources","comments"}`.
- `parameters`: in `content.xml` order, each `{"name","type","isRef","simple","content","group","numbers"}`;
  `content` is an array of `item`, `group` nested parameters, `numbers` a `range`; absent values are `null`.

## Not covered

Stakes, wrong answers, players and the final with real bets live in `SImulator.ViewModel`, not in the engine. A second
policy ("the first player answers right") is the natural next step.
