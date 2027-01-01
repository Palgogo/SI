#!/bin/bash
# The no-score board check (B is right) exercises two independent routes:
# wrong A -> NEXT, and wrong A -> B -> authored image (without NEXT).
# Check guest and X11 host options at each moment; also check that the image
# is hidden before B and displayed immediately after picking it.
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
FIXTURE=$(mktemp -d "${TMPDIR:-/tmp}/sigame-choice-ci.XXXXXX") || exit 1
trap 'rm -rf "$FIXTURE"' EXIT
pack=$FIXTURE/media.siq
"$HERE/choice_media.py" pack "$HERE/options.xml" "$pack" || exit 1

check_colors() {
  local dir=$1
  "$HERE/colors.py" "$dir/1-options.png" A=grey,B=grey,C=grey,D=grey || fail=1
  "$HERE/colors.py" "$dir/2-chosen.png"  A=red,B=grey,C=grey,D=grey || fail=1
  "$HERE/colors.py" "$dir/3-reveal.png"  A=red,B=green,C=grey,D=grey || fail=1
  # No Wayland host capture in this harness yet. Under X11 (including CI), host shots are mandatory.
  if [[ -z ${HYPRLAND_INSTANCE_SIGNATURE:-} ]]; then
    "$HERE/host.py" "$dir/1-options-host.png" A=plain,B=plain,C=plain,D=plain || fail=1
    "$HERE/host.py" "$dir/2-chosen-host.png"  A=red,B=plain,C=plain,D=plain || fail=1
    "$HERE/host.py" "$dir/3-reveal-host.png"  A=red,B=green,C=plain,D=plain || fail=1
  fi
}

for board in "${BOARDS[@]}"; do
  dir=$OUT/$board
  close=(); [[ $board == browser ]] && close=(board-closed)
  echo "== $board board: wrong A, then NEXT"
  if KEEP_LOG=1 "$HERE/vscreen.sh" "${ARGS[@]}" --board "$board" --out "$dir" \
      "START GAME" until:A sleep:1 shot:1-options A sleep:1 shot:2-chosen NEXT sleep:1.5 shot:3-reveal \
      "End game" sleep:1 Yes sleep:1 "${close[@]}"; then
    check_colors "$dir"
  else
    echo "FAIL $board: the NEXT scenario did not finish"; fail=1
  fi

  dir=$OUT/$board/direct
  echo "== $board board: wrong A, then correct B with media (no NEXT)"
  if KEEP_LOG=1 "$HERE/vscreen.sh" "${ARGS[@]}" --pack "$pack" --board "$board" --out "$dir" \
      "START GAME" until:A sleep:1 shot:1-options A sleep:1 shot:2-chosen B sleep:1.5 shot:3-reveal \
      "End game" sleep:1 Yes sleep:1 "${close[@]}"; then
    check_colors "$dir"
    "$HERE/choice_media.py" check "$dir/1-options.png" absent || fail=1
    "$HERE/choice_media.py" check "$dir/2-chosen.png" absent || fail=1
    "$HERE/choice_media.py" check "$dir/3-reveal.png" present || fail=1
  else
    echo "FAIL $board: the direct choice scenario did not finish"; fail=1
  fi
done
exit $fail
