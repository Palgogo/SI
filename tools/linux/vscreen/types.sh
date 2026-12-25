#!/bin/bash
# Every question type of the packs on the browser board: simple, stake, secret, secretPublicPrice, noRisk,
# forAll, stakeAll and a final round. For each one the board must show the question text and later its answer.
#
#   types.sh [--app DIR] [--out DIR]
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
ARGS=() OUT=$PWD/vscreen-shots
while [[ $# -gt 0 && $1 == --* ]]; do
  [[ $1 == --out ]] && OUT=$2 || ARGS+=("$1" "$2"); shift 2
done
dir=$OUT/types
rm -f "$dir/record.log"
echo "== question types"
# The host plays the questions in random order, so NEXT is pressed enough times for all of them
KEEP_LOG=1 "$HERE/vscreen.sh" "${ARGS[@]}" --board browser --pack-xml "$HERE/types.xml" --out "$dir" \
  "START GAME" record:45 shot:end || { echo "FAIL types: the scenario did not finish"; exit 1; }
python3 - "$dir/record.log" <<'PY'
import sys
lines = [l.rstrip("\n").split("\t", 1)[1] for l in open(sys.argv[1], encoding="utf-8") if "\t" in l]
fail = 0
for t in ["простой", "ставка", "кот", "кот открытый", "без риска", "для всех", "ставка всех", "финал"]:
    q = next((i for i, l in enumerate(lines) if f"Вопрос «{t}»?" in l), None)
    a = next((i for i, l in enumerate(lines) if f"Ответ «{t}»" in l), None)
    ok = q is not None and a is not None and q < a
    fail |= not ok
    print(("ok   " if ok else "FAIL ") + f"{t}: question at NEXT {None if q is None else q + 1}, answer at NEXT {None if a is None else a + 1}")
sys.exit(fail)
PY
