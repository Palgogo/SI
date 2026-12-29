#!/usr/bin/env bash
# Runtime baseline: official Debian 12 x86_64 builder in CD; local Linux builds
# remain possible but their manifest records their actual OS / glibc ABI.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
out=$(realpath -m "${1:?usage: build-linux.sh OUTPUT_DIR --sequence N | --tag TAG}")
shift
[[ $# == 2 && ( $1 == --sequence || $1 == --tag ) ]]
[[ $(uname -m) == x86_64 && $(uname -s) == Linux ]]
[[ ! -e "$out" ]] || { echo "Refuse existing output directory: $out" >&2; exit 1; }
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Only the repository path; container ownership can differ from runner checkout.
commit=$(git -c safe.directory="$repo" -C "$repo" rev-parse HEAD)
epoch=$(git -c safe.directory="$repo" -C "$repo" log -1 --format=%ct)
git -c safe.directory="$repo" -C "$repo" diff --quiet
git -c safe.directory="$repo" -C "$repo" diff --cached --quiet
python3 "$here/release_meta.py" --commit "$commit" --epoch "$epoch" "$@" > "$work/version.json"
readversion() { python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$work/version.json" "$1"; }
export SOURCE_DATE_EPOCH="$epoch"
export SIQ_PACK_RELEASE_VERSION="$(readversion version)"
release_id=$(readversion release_id)
deb_version=$(readversion debian_version)
arch_version=$(readversion arch_version)
cd "$repo/rust"
cargo build --locked --release -p siq --features pack-cli --bin siq-pack
cargo metadata --locked --format-version 1 --filter-platform x86_64-unknown-linux-gnu --features siq/pack-cli > "$work/metadata.json"
cargo tree --locked -p siq --features pack-cli --target x86_64-unknown-linux-gnu --edges normal,build --prefix none --format '{p}' > "$work/tree.txt"
target=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["target_directory"])' "$work/metadata.json")
root="siq-pack-$release_id-linux-x86_64"
prefix="$work/$root"
name=siq-pack
install -d "$prefix/bin" "$prefix/share/doc/$name" "$prefix/share/licenses/$name"
install -m755 "$target/release/siq-pack" "$prefix/bin/siq-pack"
strip --strip-unneeded "$prefix/bin/siq-pack"
# Record the actual required symbol ABI; local builds must not claim Debian12
# compatibility if a newer host linked newer glibc symbols.
glibc_required=$(readelf --version-info "$prefix/bin/siq-pack" | grep -oE 'GLIBC_[0-9]+(\.[0-9]+)+' | sed 's/GLIBC_//' | sort -Vu | tail -1)
[[ -n "$glibc_required" ]]
if [[ -n ${SIQ_REQUIRE_BASELINE:-} ]]; then
    dpkg --compare-versions "$glibc_required" le "$SIQ_REQUIRE_BASELINE"
fi
# Retain a baseline floor for the portable support claim.
if dpkg --compare-versions "$glibc_required" lt 2.36; then glibc_dep=2.36; else glibc_dep="$glibc_required"; fi
[[ $("$prefix/bin/siq-pack" --version) == "siq-pack $SIQ_PACK_RELEASE_VERSION" ]]
"$prefix/bin/siq-pack" --help >/dev/null
install -m644 docs/siq-pack-agent.md docs/siq-pack-plan.schema.json docs/siq-pack-review.md docs/siq-pack-workspace.md docs/siq-pack-workspace.schema.json docs/siq-v4-compatibility.md "$prefix/share/doc/$name/"
install -m644 "$here/README.md" "$here/CHANGELOG.md" "$prefix/share/doc/$name/"
install -m644 "$work/tree.txt" "$prefix/share/doc/$name/active-build-dependencies.txt"
python3 "$here/collect-cli-notices.py" "$repo" "$prefix/share/licenses/$name" "$(rustc --print sysroot)" "$work/metadata.json" "$work/tree.txt"
ln -s ../../licenses/$name/LICENSE "$prefix/share/doc/$name/copyright"
python3 - "$work/version.json" "$prefix/share/doc/$name/build-info.json" "$glibc_required" <<'PY'
import hashlib,json, pathlib, platform, subprocess, sys
source,dest,glibc=sys.argv[1:]
m=json.load(open(source));m.update({"os_release":pathlib.Path('/etc/os-release').read_text(),"glibc":platform.libc_ver(),"glibc_required":glibc,"cargo_lock_sha256":hashlib.sha256(pathlib.Path('Cargo.lock').read_bytes()).hexdigest(),"cargo_features":["pack-cli"],"rustc":subprocess.check_output(['rustc','--version','--verbose'],text=True),"binary_sha256":hashlib.sha256((pathlib.Path(dest).parents[3]/'bin'/'siq-pack').read_bytes()).hexdigest()})
m["build_os_packages"]=subprocess.check_output(["dpkg-query","-W"],text=True).splitlines()
pathlib.Path(dest).write_text(json.dumps(m,indent=2,sort_keys=True)+'\n')
PY
(cd "$prefix"; find . -type f ! -path './share/doc/siq-pack/files.sha256' -print0 | sort -z | xargs -0 sha256sum > share/doc/siq-pack/files.sha256; sha256sum -c share/doc/siq-pack/files.sha256 >/dev/null)
archive="$root.tar.gz"
tar --sort=name --mtime="@$epoch" --owner=0 --group=0 --numeric-owner -C "$work" -cf - "$root" | gzip -n > "$out/$archive"
deb="$work/deb"
install -d "$deb/DEBIAN" "$deb/usr"
cp -a "$prefix/." "$deb/usr/"
cat > "$deb/DEBIAN/control" <<CONTROL
Package: siq-pack
Version: $deb_version
Architecture: amd64
Maintainer: SIGame contributors
Section: utils
Priority: optional
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Depends: libc6 (>= $glibc_dep), libgcc-s1, curl, ca-certificates
Homepage: https://github.com/Palgogo/SI
Description: Local SIQ pack and editor workspace CLI
 Inspect, validate and compose local quiz packs, or opt in to trusted
 workspace editing. Native packages install only executable and documentation.
CONTROL
dpkg-deb --root-owner-group --build "$deb" "$out/siq-pack_${deb_version}_amd64.deb"
sha=$(sha256sum "$out/$archive" | cut -d' ' -f1)
sed -e "s/@ARCH_PKGVER@/${arch_version%-1}/g" -e "s/@GLIBC@/$glibc_dep/g" -e "s/@ARCHIVE@/$archive/g" -e "s/@SHA256@/$sha/g" -e "s/@ROOT@/$root/g" "$here/PKGBUILD.in" > "$out/PKGBUILD"
cp "$prefix/share/doc/$name/build-info.json" "$out/build-info.json"
(cd "$out"; sha256sum ./*.deb ./*.tar.gz PKGBUILD build-info.json > SHA256SUMS; sha256sum -c SHA256SUMS)
