#!/usr/bin/env bash
# Test the installed application, not Cargo outputs. Run in an Xvfb-capable
# disposable environment with the repository's original synthetic fixtures.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
prefix=$(realpath "${1:?usage: installed-smoke.sh PREFIX EVIDENCE_DIR [archive]}")
out=$(realpath -m "${2:?usage: installed-smoke.sh PREFIX EVIDENCE_DIR [archive]}")
mode=${3:-package}
[[ $mode == package || $mode == archive ]]
mkdir -p "$out"
cd "$repo/rust"
unset SI_MEDIA_PLAYER
python3 fixtures/build-minimal.py "$out/minimal-text.siq"
"$prefix/bin/sigame-rust-model" "$out/minimal-text.siq" > "$out/model.jsonl"
"$prefix/bin/sigame-rust-trace" compare fixtures/reference/minimal-text.model.jsonl "$out/model.jsonl"
"$prefix/bin/sigame-rust-engine" "$out/minimal-text.siq" > "$out/game.jsonl"
"$prefix/bin/sigame-rust-trace" compare fixtures/reference/minimal-text.Classic.jsonl "$out/game.jsonl"
# Reuse the actual native full text-game control sequence, including audience
# window, score, next round and closing both windows.
xvfb-run -a -s '-screen 0 3840x1200x24' python3 tools/native-host-smoke.py \
    "$prefix/bin/sigame-rust-host" "$out/text-visual"
python3 fixtures/media/generate.py "$out/media"
# The visual harness needs the path for its own helper assertions. The packaged
# launcher always sets SI_MEDIA_PLAYER to its own sibling; no external helper is
# necessary when a user invokes sigame-rust-host from an archive or /usr/bin.
export SI_MEDIA_PLAYER="$prefix/lib/sigame-rust-preview/si-media-play"
if [[ $mode == package ]]; then
    python3 tools/native-media-smoke.py "$prefix/bin/sigame-rust-media" "$out/media" "$out/media-decode"
    xvfb-run -a -s '-screen 0 3840x1200x24' python3 tools/native-media-visual.py \
        "$prefix/bin/sigame-rust-host" "$out/media" "$out/media-visual"
fi
# Both distributions AND relocated archives must play actual caption/media
# questions and answers, with a matching decoded video frame.
xvfb-run -a -s '-screen 0 3840x1200x24' python3 tools/native-media-visual.py \
    "$prefix/bin/sigame-rust-host" "$out/media" "$out/caption-visual" --captions
# Independently generated C# oracle and an entire mixed-media special/final
# game through the actual installed (or relocated) native package.
python3 fixtures/integrated-night/build.py "$out/combined"
"$prefix/bin/sigame-rust-model" --validate "$out/combined/integrated-night.siq" > "$out/combined-model.jsonl"
"$prefix/bin/sigame-rust-engine" "$out/combined/integrated-night.siq" > "$out/combined-game.jsonl"
"$prefix/bin/sigame-rust-trace" compare fixtures/integrated-night/reference.Classic.jsonl "$out/combined-game.jsonl"
xvfb-run -a -s '-screen 0 3840x1200x24' python3 tools/native-integrated-game.py \
    "$prefix/bin/sigame-rust-host" "$out/combined" "$out/combined-visual"
echo "Installed $mode smoke completed: $prefix"
