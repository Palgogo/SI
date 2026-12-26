#!/usr/bin/env bash
# Same source checkout, same host, same photo quiz and Xvfb geometry.
# Usage: run-native-benchmark.sh <C# executable> <Rust executable> <output-directory>
set -euo pipefail
original=$(realpath "$1")
rust=$(realpath "$2")
out=$(realpath -m "$3")
repo=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$out"
cd "$repo"
python3 rust/fixtures/photo-quiz/build.py "$out/photo-quiz.siq"
{
  git rev-parse HEAD
  uname -a
  lscpu
  free -h
  sha256sum "$out/photo-quiz.siq"
  dotnet --info
  rustc --version
} >"$out/environment.txt"
python3 - "$original" "$rust" "$out" <<'PY'
import json,sys
from pathlib import Path
original,rust,out=map(Path,sys.argv[1:])
# Original is a framework-dependent .NET publish/build directory. The
# system-installed .NET runtime and libraries are not included. Rust's
# external runtime dependencies and optional media helper aren't included.
out.joinpath("sizes.json").write_text(json.dumps({
    "original_executable_bytes":original.stat().st_size,
    "original_build_output_logical_bytes":sum(p.stat().st_size for p in original.parent.rglob("*") if p.is_file()),
    "rust_host_executable_bytes":rust.stat().st_size,
    "scope":"Uncompressed logical file bytes. Not packaged or installed sizes; excludes system runtime libraries and optional Rust media helper.",
},indent=2))
PY

# Each process gets a fresh display and original temporary config/cache.
# Both apps run on the same runner, alternating order. OS disk caches
# are deliberately not flushed; do not call the first run a cold-cache run.
status=0
run() {
  local ordinal=$1 mode=$2 res=$3 binary=$4 screen=$5
  local target="$out/run-$ordinal-$mode-$res"
  mkdir -p "$target"
  echo "Benchmark $ordinal $mode $res"
  if ! SI_BENCHMARK=1 SI_BENCH_BOARD_SIZE="$res" timeout --kill-after=10s 150s \
      dbus-run-session -- xvfb-run -a -s "-screen 0 $screen" \
      /usr/bin/python3 rust/tools/photo-quiz-comparison.py "$mode" "$binary" "$out/photo-quiz.siq" "$target" \
      >"$target/driver.log" 2>&1; then
    tail -100 "$target/driver.log"
    status=1
  fi
}
run 01 original 1920x1080 "$original" 3280x1200x24
run 02 rust     1920x1080 "$rust"     3280x1200x24
run 03 rust     1920x1080 "$rust"     3280x1200x24
run 04 original 1920x1080 "$original" 3280x1200x24
run 05 original 1920x1080 "$original" 3280x1200x24
run 06 rust     1920x1080 "$rust"     3280x1200x24
run 07 rust     3840x2160 "$rust"     5200x2400x24
run 08 original 3840x2160 "$original" 5200x2400x24
python3 rust/tools/benchmark_report.py "$out" || status=1
exit "$status"
