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

## Policy

- Options: `ShowRight`, `PlaySpecials`, `IsPressMode`, `IsMultimediaPressMode` all `true`.
- Nobody presses a button: every question-level `bool` method returns `false`.
- `ShouldPlayRoundWithRemovableThemes` returns `true`; `OnQuestionEnd` returns `false`.
- Question selection: the option with the lowest theme index, then the lowest question index.
- Theme deletion: the lowest theme index the driver has not deleted yet.
- Rules presets: `Classic` and `Simple` from `WellKnownGameRules`.
- At most 200,000 `MoveNext` steps.

## Driver events

| Event | Fields |
|---|---|
| `driver.start` | `pack` (file name), `rules` (preset name) |
| `driver.select` | `themeIndex`, `questionIndex` |
| `driver.deleteTheme` | `themeIndex` |
| `driver.end` | `steps` (number of `MoveNext` calls), `stage` (engine stage at the end) |
| `driver.error` | `type` (exception type name); the only line after `driver.start` when loading or playing throws |

## Package level: `ISIEnginePlayHandler` (20 methods)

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
| `OnFinalThemes` | `themes`, `willPlayAllThemes`, `isFirstPlay` |
| `AskForQuestionSelection` | `options` (array of `[themeIndex, questionIndex]`, sorted) |
| `OnQuestionSelected` | `themeIndex`, `questionIndex` |
| `AskForThemeDelete` | none |
| `OnThemeDeleted` | `themeIndex` |
| `OnThemeSelected` | `themeIndex`, `questionIndex` |
| `OnTheme` | `name` |
| `OnQuestion` | `price`, `rightCount` |
| `OnQuestionType` | `typeName`, `isDefault` |
| `OnQuestionRestored` | `themeIndex`, `questionIndex`, `price` |
| `OnQuestionEnd` | `comments`, `ret` (`false`) |
| `OnQuestionAborted` | none |

## Question level: `IQuestionEnginePlayHandler` (19 methods)

| Method | Fields |
|---|---|
| `OnQuestionStart` | `buttonsRequired`, `rightAnswers` (array of strings) |
| `OnAnswerOptions` | `options` (array of `{"label","content":item}`), `screens` (array of arrays of `item`), `ret` |
| `OnNumericAnswerType` | `deviation`, `ret` |
| `OnPointAnswerType` | `deviation`, `ret` |
| `OnClientAnswerType` | `ret` |
| `OnQuestionContent` | `content` (array of `item`), `isLast` |
| `OnAskAnswer` | `mode`, `duration` |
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

## Not covered

Stakes, wrong answers, players and the final with real bets live in `SImulator.ViewModel`, not in the engine. A second
policy ("the first player answers right") is the natural next step.
