#!/bin/bash
# Mutation check for the trace tests: makes one small change to the engine or the reader at a time, runs the trace
# tests and expects them to fail. A mutant that survives is a gap in the fixtures or the invariants.
# Run from the repository root. Every source file is restored after each mutant, also on Ctrl+C.
set -uo pipefail
project=test/Common/SIEngine.Trace.Tests/SIEngine.Trace.Tests.csproj
current=""
trap '[ -n "$current" ] && git checkout -q -- "$current"' EXIT INT TERM

survived=0
mutant() {
  local name=$1 file=$2 line=$3 from=$4 to=$5
  grep -qF -- "$from" <(sed -n "${line}p" "$file") || { echo "SKIP  $name: line $line no longer matches"; return; }
  current=$file
  sed -i "${line}s|$(printf '%s' "$from" | sed 's/[][\.*^$|]/\\&/g')|$to|" "$file"
  local failed
  failed=$(dotnet test "$project" --nologo -v q 2>&1 | grep -oE "Failed: +[0-9]+|error CS[0-9]+" | head -1)
  git checkout -q -- "$file"; current=""
  if [[ "$failed" =~ ^Failed:\ +0$ || -z "$failed" ]]; then echo "ALIVE $name"; survived=$((survived + 1)); else echo "KILLED $name ($failed)"; fi
}

mutant "isLast of grouped content" src/Common/SIEngine.Core/QuestionEngine.cs 485 'OnQuestionContent(contentItems, true)' 'OnQuestionContent(contentItems, false)'
mutant "empty right answer"        src/Common/SIPackages/Question.cs           217 'Right.Add("");' ';'
mutant "themes with empty cells"   src/Common/SIEngine/GameEngine.cs           238 'q.Price != Question.InvalidPrice' 'true'
mutant "round end reason"          src/Common/SIEngine/GameEngine.cs           309 'RoundEndReason.Completed' 'RoundEndReason.Timeout'
mutant "point answer deviation"    src/Common/SIEngine.Core/QuestionEngine.cs  228 'out deviation' 'out _'
mutant "audio default placement"   src/Common/SIPackages/ContentItem.cs        112 'ContentPlacements.Background : ContentPlacements.Screen' 'ContentPlacements.Screen : ContentPlacements.Screen'

echo "survived: $survived"
exit $((survived > 0))
