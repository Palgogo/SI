#!/bin/sh
# Use the shipped companion, not a helper discoverable on PATH. Resolve symlinks
# to keep a relocated archive and /usr installation on the same entry point.
set -eu
launcher=$(readlink -f -- "$0")
prefix=$(dirname "$(dirname "$launcher")")
export SI_MEDIA_PLAYER="$prefix/lib/sigame-rust-preview/si-media-play"
exec "$prefix/lib/sigame-rust-preview/si-host" "$@"
