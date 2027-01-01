#!/bin/bash
# Real keyboard regression: after a click on "Next round" leaves that button focused,
# Space key down/up must perform only NEXT in the round selected by that explicit click.
# No automatic selection while this test inspects the stage.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ARGS=() OUT=$PWD/vscreen-shots
while [[ $# -gt 0 ]]; do
  [[ $1 == --out ]] && OUT=$2 || ARGS+=("$1" "$2"); shift 2
done
dir=$OUT/round-keys
KEEP_LOG=1 VSCREEN_SELECTION_TIME=0 "$HERE/vscreen.sh" "${ARGS[@]}" --board browser --pack-xml "$HERE/round-keys.xml" --out "$dir" \
    "START GAME" expect:ROUND_ONE_MARKER "Next round  ▶" "focus:Next round  ▶" key:space sleep:0.6 text:round-two \
    keyhold:space sleep:1.0 text:held-space key:space sleep:2.5 text:question-two \
    "End game" sleep:1 Yes sleep:1 board-closed
python3 - "$dir" <<'PY'
from pathlib import Path
import sys
p=Path(sys.argv[1])
round_two=(p/"round-two.txt").read_text()
held_space=(p/"held-space.txt").read_text()
question_two=(p/"question-two.txt").read_text()
assert "ROUND_TWO_MARKER" in round_two, f"Space after explicit round jump did not enter round two: {round_two!r}"
assert "THEME_TWO_MARKER" in held_space, f"Held Space did not show round-two themes/table: {held_space!r}"
assert "QUESTION_TWO_MARKER" not in held_space and "ANSWER_TWO_MARKER" not in held_space, f"Held Space repeated NEXT: {held_space!r}"
assert "QUESTION_TWO_MARKER" in question_two, f"The next key press did not open round-two question: {question_two!r}"
assert all("ROUND_THREE_MARKER" not in t and "QUESTION_THREE_MARKER" not in t for t in (round_two, held_space, question_two)), "Space skipped a round"
print("ok   focused round button: Space advances only within round two; held Space does not repeat")
PY
