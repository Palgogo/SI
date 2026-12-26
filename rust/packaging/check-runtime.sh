#!/usr/bin/env bash
# Run immediately after installation, BEFORE adding visual-test dependencies;
# this catches undeclared shared-library/plugin requirements that dev tools hide.
set -euo pipefail
prefix=${1:?usage: check-runtime.sh PREFIX}
pkg=sigame-rust-preview
for executable in "$prefix/lib/$pkg/si-host" "$prefix/lib/$pkg/si-media-play" \
    "$prefix/bin/sigame-rust-model" "$prefix/bin/sigame-rust-engine" "$prefix/bin/sigame-rust-trace"; do
    test -x "$executable"
    echo "== $executable =="
    dependencies=$(ldd "$executable")
    printf '%s\n' "$dependencies"
    if grep -Fq 'not found' <<< "$dependencies"; then
        exit 1
    fi
done
test -x "$prefix/bin/sigame-rust-host"
test -x "$prefix/bin/sigame-rust-media"
test -s "$prefix/share/licenses/$pkg/LICENSE"
test -s "$prefix/share/licenses/$pkg/Geologica.OFL.txt"
test -s "$prefix/share/licenses/$pkg/FiraSans.OFL.txt"
test -s "$prefix/share/licenses/$pkg/dependency-licenses.json"
test -s "$prefix/share/doc/$pkg/copyright"
# Dynamic plugin availability matters even when ldd succeeds.
gst-inspect-1.0 --version
for element in playbin fakesink ximagesink avdec_h264 vp8dec vorbisdec wavparse autoaudiosink; do
    gst-inspect-1.0 "$element" > /dev/null
    printf 'GStreamer: found %s\n' "$element"
done
# Actual physical output is a separate manual gate, not inferred from installed plugins.
fc-match --format "%{family}\n" "DejaVu Sans" | grep -Fx "DejaVu Sans"
