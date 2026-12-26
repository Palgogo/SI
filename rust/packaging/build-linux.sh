#!/usr/bin/env bash
# Build the actual preview executables against the target distribution's system
# ABI; stage one relocatable tree for the archive and native packages.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
out=$(realpath -m "${1:?usage: build-linux.sh OUTPUT_DIR}")
source /etc/os-release
case "${ID}:${VERSION_ID:-}" in
  ubuntu:24.04) platform=ubuntu24.04 ;;
  arch:*) platform=arch ;;
  *) echo "Unsupported build host: $ID ${VERSION_ID:-}" >&2; exit 1 ;;
esac
test "$(uname -m)" = x86_64
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$repo/rust"
# CI container checkout is the runner's verified workspace but may be
# owned by its different UID. Trust only that exact path for these read commands.
source_commit=$(git -c safe.directory="$repo" rev-parse HEAD)
if [[ -z "${SOURCE_DATE_EPOCH:-}" ]]; then
    SOURCE_DATE_EPOCH=$(git -c safe.directory="$repo" log -1 --format=%ct)
fi
[[ "$SOURCE_DATE_EPOCH" =~ ^[0-9]+$ ]] || { echo "Invalid SOURCE_DATE_EPOCH" >&2; exit 1; }
export SOURCE_DATE_EPOCH
version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml","rb"))["workspace"]["package"]["version"])')
media_version=$(python3 -c 'import tomllib; print(tomllib.load(open("native-media/Cargo.toml","rb"))["package"]["version"])')
test "$version" = "$media_version" || { echo "Host/helper package versions differ" >&2; exit 1; }
# Both lockfiles must remain intact. Cargo/Rust caches stay outside staging.
cargo build --locked --release --workspace
cargo build --locked --release --manifest-path native-media/Cargo.toml --features native --bin si-media-play
cargo metadata --locked --format-version 1 --filter-platform x86_64-unknown-linux-gnu > "$work/host-metadata.json"
cargo metadata --locked --format-version 1 --filter-platform x86_64-unknown-linux-gnu \
  --manifest-path native-media/Cargo.toml --features native > "$work/media-metadata.json"
python3 "$here/check-font-assets.py" "$repo" "$work/host-metadata.json"
cargo tree --locked --workspace --target x86_64-unknown-linux-gnu --edges normal,build \
  --prefix none --format '{p}' > "$work/host-build-tree.txt"
cargo tree --locked --manifest-path native-media/Cargo.toml --features native \
  --target x86_64-unknown-linux-gnu --edges normal,build --prefix none --format '{p}' > "$work/media-build-tree.txt"
name=sigame-rust-preview
release="$name-$version-$platform-x86_64"
prefix="$work/$release"
install -d "$prefix/bin" "$prefix/lib/$name" "$prefix/share/doc/$name"
# Use Cargo's actual target dirs (honor CARGO_TARGET_DIR, if set).
target_dir() { python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["target_directory"])' "$1"; }
host_target=$(target_dir "$work/host-metadata.json")
media_target=$(target_dir "$work/media-metadata.json")
install -m755 "$host_target/release/si-host" "$prefix/lib/$name/si-host"
install -m755 "$media_target/release/si-media-play" "$prefix/lib/$name/si-media-play"
install -m755 "$host_target/release/si-trace" "$prefix/bin/sigame-rust-trace"
install -m755 "$host_target/release/si-engine" "$prefix/bin/sigame-rust-engine"
install -m755 "$host_target/release/siq-model" "$prefix/bin/sigame-rust-model"
install -m755 "$here/launcher.sh" "$prefix/bin/sigame-rust-host"
ln -s "../lib/$name/si-media-play" "$prefix/bin/sigame-rust-media"
# Strip debug/symbol tables consistently across preview packages, not source binaries.
strip --strip-unneeded "$prefix/lib/$name/"* "$prefix/bin/sigame-rust-trace" \
  "$prefix/bin/sigame-rust-engine" "$prefix/bin/sigame-rust-model"
install -m644 "$here/README.md" "$prefix/share/doc/$name/README.md"
python3 "$here/collect-notices.py" "$repo" "$prefix/share/licenses/$name" "$(rustc --print sysroot)" \
  "$work/host-metadata.json" "$work/media-metadata.json" \
  --build-tree "$work/host-build-tree.txt" --build-tree "$work/media-build-tree.txt"
{
    echo "== Native host workspace =="
    cat "$work/host-build-tree.txt"
    echo "== Native media helper workspace =="
    cat "$work/media-build-tree.txt"
} > "$prefix/share/doc/$name/active-build-dependencies.txt"
ln -s "../../licenses/$name/LICENSE" "$prefix/share/doc/$name/copyright"
{
  printf 'source_commit=%s\nversion=%s\n' "$source_commit" "$version"
  cat /etc/os-release
  rustc --version --verbose
  pkg-config --modversion gstreamer-1.0
  ldd --version | sed -n '1p'
} > "$prefix/share/doc/$name/build-info.txt"
# Manifest refers to the package's /usr tree or the relocated archive root.
# Verify the actual installed files, including all dependency notices.
(
    cd "$prefix"
    find . -type f ! -path "./share/doc/$name/files.sha256" -print0 \
      | sort -z | xargs -0 sha256sum > "share/doc/$name/files.sha256"
)
# Never include a user's SIQ, Rust cache, or other application in the artifact.
tar --sort=name --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner \
  -C "$work" -cf - "$release" | gzip -n > "$out/$release.tar.gz"

if [[ $platform == ubuntu24.04 ]]; then
    debroot="$work/deb"
    install -d "$debroot/DEBIAN" "$debroot/usr"
    cp -a "$prefix/." "$debroot/usr/"
    cat > "$debroot/DEBIAN/control" <<CONTROL
Package: $name
Version: $version-1
Architecture: amd64
Maintainer: SIGame Rust preview contributors
Section: games
Priority: optional
Installed-Size: $(du -sk "$debroot/usr" | cut -f1)
Depends: $(cat "$here/ubuntu-depends.txt")
Homepage: https://github.com/Palgogo/SI
Description: Experimental native Rust SIGame-compatible offline quiz host
 Runs a supported SIQ package with native host and audience windows.
 This preview coexists with the existing C# Linux SIGame package.
CONTROL
    dpkg-deb --root-owner-group --build "$debroot" "$out/${name}_${version}-1_amd64.deb"
else
    # makepkg must run as an unprivileged user; leave its input in OUTPUT_DIR
    # so CI/local callers can build as that user, with normal dependency checks.
    sum=$(sha256sum "$out/$release.tar.gz" | cut -d' ' -f1)
    sed -e "s/@VERSION@/$version/g" -e "s/@SHA256@/$sum/g" "$here/PKGBUILD.in" > "$out/PKGBUILD"
fi
echo "Built $release in $out"
