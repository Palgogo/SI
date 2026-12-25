#!/bin/bash
# The board check: a select question (B is right). The host picks A, then NEXT reveals the answer.
# Fails when an option has the wrong colour at any of the three moments.
#
#   check.sh [--app DIR] [--out DIR] [window|browser]...   (default: both boards)
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ARGS=() OUT=$PWD/vscreen-shots
while [[ $# -gt 0 && $1 == --* ]]; do
  [[ $1 == --out ]] && OUT=$2 || ARGS+=("$1" "$2"); shift 2
done
BOARDS=("${@:-window browser}"); [[ $# -eq 0 ]] && BOARDS=(window browser)
fail=0
for board in "${BOARDS[@]}"; do
  dir=$OUT/$board
  echo "== $board board"
  if ! KEEP_LOG=1 "$HERE/vscreen.sh" "${ARGS[@]}" --board "$board" --out "$dir" \
      "START GAME" until:A sleep:1 shot:1-options A sleep:1 shot:2-chosen NEXT sleep:1.5 shot:3-reveal \
      "End game" sleep:1 Yes sleep:1 $([[ $board == browser ]] && echo board-closed); then
    echo "FAIL $board: the scenario did not finish"; fail=1; continue
  fi
  "$HERE/colors.py" "$dir/1-options.png" A=grey,B=grey,C=grey,D=grey || fail=1
  "$HERE/colors.py" "$dir/2-chosen.png"  A=orange,B=grey,C=grey,D=grey || fail=1
  "$HERE/colors.py" "$dir/3-reveal.png"  A=orange,B=green,C=grey,D=grey || fail=1
  if [[ -f $dir/1-options-host.png ]]; then
    # The host sees the same as the audience: every option drawn, the pick kept after the reveal
    "$HERE/host.py" "$dir/1-options-host.png" A=plain,B=plain,C=plain,D=plain || fail=1
    "$HERE/host.py" "$dir/2-chosen-host.png"  A=orange,B=plain,C=plain,D=plain || fail=1
    "$HERE/host.py" "$dir/3-reveal-host.png"  A=orange,B=green,C=plain,D=plain || fail=1
  fi
done
exit $fail
