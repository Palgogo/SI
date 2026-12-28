#!/usr/bin/env bash
# Run immediately after installation, BEFORE adding visual-test dependencies;
# this catches undeclared shared-library/plugin requirements that dev tools hide.
set -euo pipefail
prefix=${1:?usage: check-runtime.sh PREFIX}
pkg=sigame-rust-preview
require_executable() { [[ -x "$1" ]] || { echo "Missing executable: $1" >&2; exit 1; }; }
require_file() { [[ -s "$1" ]] || { echo "Missing or empty installed file: $1" >&2; exit 1; }; }
for executable in "$prefix/lib/$pkg/si-host" "$prefix/lib/$pkg/si-media-play" \
    "$prefix/bin/sigame-rust-model" "$prefix/bin/sigame-rust-engine" "$prefix/bin/sigame-rust-trace"; do
    require_executable "$executable"
    echo "== $executable =="
    dependencies=$(ldd "$executable")
    printf '%s\n' "$dependencies"
    if grep -Fq 'not found' <<< "$dependencies"; then
        exit 1
    fi
done
require_executable "$prefix/bin/sigame-rust-host"
require_executable "$prefix/bin/sigame-rust-media"
require_file "$prefix/share/licenses/$pkg/LICENSE"
require_file "$prefix/share/licenses/$pkg/Geologica.OFL.txt"
require_file "$prefix/share/licenses/$pkg/FiraSans.OFL.txt"
require_file "$prefix/share/licenses/$pkg/FontAwesome.OFL.txt"
require_file "$prefix/share/licenses/$pkg/dependency-licenses.json"
require_file "$prefix/share/doc/$pkg/copyright"
test "$(readlink "$prefix/bin/sigame-rust-media")" = "../lib/$pkg/si-media-play"
test "$(readlink "$prefix/share/doc/$pkg/copyright")" = "../../licenses/$pkg/LICENSE"
(
    cd "$prefix"
    require_file "share/doc/$pkg/files.sha256"
    sha256sum --quiet -c "share/doc/$pkg/files.sha256"
    printf 'Verified %s staged file hashes\n' "$(wc -l < "share/doc/$pkg/files.sha256")"
)
# Dynamic plugin availability matters even when ldd succeeds.
gst-inspect-1.0 --version
for element in playbin fakesink ximagesink avdec_h264 vp8dec vorbisdec wavparse autoaudiosink qtdemux oggdemux id3demux opusdec; do
    gst-inspect-1.0 "$element" > /dev/null
    printf 'GStreamer: found %s\n' "$element"
done
# Native playback can select any compatible decoder implementation. Verify
# each required codec family without unnecessarily pinning decoder vendors.
require_decoder() {
    local element
    for element in "$@"; do
        if gst-inspect-1.0 "$element" > /dev/null 2>&1; then
            printf 'GStreamer: found %s\n' "$element"
            return 0
        fi
    done
    printf 'Missing GStreamer decoder: %s\n' "$*" >&2
    return 1
}
require_decoder mpg123audiodec avdec_mp3
require_decoder avdec_aac faad
require_decoder av1dec dav1ddec avdec_av1
# Actual physical output is a separate manual gate, not inferred from installed plugins.
fc-match --format "%{family}\n" "DejaVu Sans" | grep -Fx "DejaVu Sans"
