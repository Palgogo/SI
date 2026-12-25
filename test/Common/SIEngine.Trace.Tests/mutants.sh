#!/bin/bash
# Mutation check for the trace tests: makes one small change to the engine or the reader at a time, runs the trace
# tests and expects them to fail. A mutant that survives is a gap in the fixtures or the invariants.
# Lines are found by their text, so the script survives upstream merges; a mutant whose text is gone is SKIPPED.
# Run from the repository root. Every source file is restored after each mutant, also on Ctrl+C.
set -uo pipefail
project=test/Common/SIEngine.Trace.Tests/SIEngine.Trace.Tests.csproj
current=""
trap '[ -n "$current" ] && git checkout -q -- "$current"' EXIT INT TERM

survived=0 skipped=0
mutant() {
  local name=$1 file=$2 from=$3 to=$4
  local line
  line=$(grep -nF -- "$from" "$file" | head -1 | cut -d: -f1)
  if [ -z "$line" ]; then echo "SKIP   $name: text not found in $file"; skipped=$((skipped + 1)); return; fi
  current=$file
  python3 - "$file" "$line" "$from" "$to" <<'PY'
import sys
path, line, old, new = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
lines = open(path, encoding='utf-8-sig').read().split('\n')
lines[line - 1] = lines[line - 1].replace(old, new, 1)
open(path, 'w', encoding='utf-8').write('\n'.join(lines))
PY
  local failed
  failed=$(dotnet test "$project" --nologo -v q 2>&1 | grep -oE "Failed: +[0-9]+|error CS[0-9]+" | head -1)
  git checkout -q -- "$file"; current=""
  if [[ -z "$failed" || "$failed" =~ ^Failed:\ +0$ ]]; then echo "ALIVE  $name"; survived=$((survived + 1)); else echo "KILLED $name ($failed)"; fi
}

mutant "isLast of grouped content"  src/Common/SIEngine.Core/QuestionEngine.cs 'OnQuestionContent(contentItems, true)' 'OnQuestionContent(contentItems, false)'
mutant "empty right answer"         src/Common/SIPackages/Question.cs          'Right.Add("");' ';'
mutant "themes with empty cells"    src/Common/SIEngine/GameEngine.cs          'q.Price != Question.InvalidPrice' 'true'
mutant "round end reason"           src/Common/SIEngine/GameEngine.cs          '_roundEndReason = RoundEndReason.Completed;' '_roundEndReason = RoundEndReason.Timeout;'
mutant "point answer deviation"     src/Common/SIEngine.Core/QuestionEngine.cs 'CultureInfo.InvariantCulture, out deviation)' 'CultureInfo.InvariantCulture, out _)'
mutant "audio default placement"    src/Common/SIPackages/ContentItem.cs       'ContentPlacements.Background : ContentPlacements.Screen' 'ContentPlacements.Screen : ContentPlacements.Screen'
mutant "completion mode dropped"    src/Common/SIEngine.Core/QuestionEngine.cs '_playHandler.OnAskAnswer(mode, duration, completionMode);' '_playHandler.OnAskAnswer(mode, duration, null);'
mutant "withButton alias"           src/Common/SIPackages/Question.cs          'QuestionTypes.WithButton => QuestionTypes.Simple' 'QuestionTypes.WithButton => QuestionTypes.NoRisk'
# First match is the fork fix in OnQuestionType
mutant "unsupported question fix"   src/Common/SIEngine/GameEngine.cs          'Stage = GameStage.Question;' ';'
mutant "Back inside a question"     src/Common/SIEngine.Core/QuestionEngine.cs '_contentIndex = Math.Max(_lastContentStartIndex - 1, 0);' '_contentIndex = 0;'

echo "survived: $survived, skipped: $skipped"
exit $((survived + skipped > 0))
