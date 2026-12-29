#!/usr/bin/env bash
# Executes under root in disposable clean CI containers only. Never invoke
# this script on a real NUC or workstation; it installs/removes CLI packages.
set -euo pipefail
[[ ${SIQ_PACKAGE_TEST_CONTAINER:-} == 1 && $EUID == 0 ]] || { echo 'Disposable CI container only' >&2; exit 1; }
distro=${1:?distro}; release=$(realpath "$2"); upgrade=$(realpath "$3"); maker=$(realpath "$4"); repo=$(realpath "$5")
[[ "$distro" == arch || "$distro" == debian || "$distro" == ubuntu ]]
useradd -m cli-smoke
home=$(getent passwd cli-smoke | cut -d: -f6)
run() { runuser -u cli-smoke -- env HOME="$home" XDG_CONFIG_HOME="$home/.config" PATH="$PATH" "$@"; }
get() { python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$1/build-info.json" "$2"; }
meta="/usr/share/doc/siq-pack/build-info.json"
verify_installed() {
  local target=$1 field expected installed
  expected=$(get "$target" version)
  [[ $(run siq-pack --version) == "siq-pack $expected" ]]
  [[ $(run sh -c 'command -v siq-pack') == /usr/bin/siq-pack ]]
  cmp "$meta" "$target/build-info.json"
  (cd /usr; sha256sum -c share/doc/siq-pack/files.sha256 >/dev/null)
  run siq-pack --help >/dev/null
  run siq-pack ws --help >/dev/null
  run siq-pack ws p --help >/dev/null
  run siq-pack agent-help --json | python3 -c 'import sys,json; assert json.load(sys.stdin)["ok"]'
  if [[ $distro == arch ]]; then
    field=arch_version; installed=$(pacman -Q siq-pack | awk '{print $2}')
  else
    field=debian_version; installed=$(dpkg-query -W -f='${Version}' siq-pack)
  fi
  [[ "$installed" == "$(get "$target" "$field")" ]]
}
install_package() {
  if [[ $distro == arch ]]; then
    pacman -U --noconfirm "$1/"*.pkg.tar.zst
  else
    dpkg -i "$1/"*.deb
  fi
}
[[ -z $(command -v siq-pack || true) ]]
# CD uses a single Debian 12-built binary, but the Arch package and installer
# remain actual makepkg and pacman; both versions are package-manager ordered.
if [[ $distro == arch ]]; then
  [[ $(vercmp "$(get "$release" arch_version)" "$(get "$upgrade" arch_version)") == -1 ]]
else
  dpkg --compare-versions "$(get "$release" debian_version)" lt "$(get "$upgrade" debian_version)"
fi
install_package "$release"
verify_installed "$release"
run python3 "$repo/rust/tools/check_maker_workspace_profiles.py" --maker "$maker/self-hosted" --cli /usr/bin/siq-pack --xsd "$maker/si-studio/docs/siq_5.xsd"
# This profile is deliberately separate from the self-contained API fixture.
# No live server is required when the profile stores only a loopback origin.
run siq-pack ws --profile package-smoke --url http://127.0.0.1:4173 profile set --json
profile="$home/.config/siq-pack/profiles/package-smoke.json"
[[ -f "$profile" && $(stat -c '%a' "$profile") == 600 ]]
original=$(sha256sum "$profile" | cut -d' ' -f1)
run siq-pack ws --profile package-smoke profile show --stored --json > /tmp/siq-pack-profile-before.json
install_package "$upgrade"
verify_installed "$upgrade"
[[ $(sha256sum "$profile" | cut -d' ' -f1) == "$original" ]]
run siq-pack ws --profile package-smoke profile show --stored --json > /tmp/siq-pack-profile-upgraded.json
cmp /tmp/siq-pack-profile-before.json /tmp/siq-pack-profile-upgraded.json
if [[ $distro == arch ]]; then pacman -R --noconfirm siq-pack; else dpkg --purge siq-pack; fi
[[ ! -e /usr/bin/siq-pack && $(sha256sum "$profile" | cut -d' ' -f1) == "$original" ]]
mkdir -p "$home/relocated"
tar -xzf "$release/"*.tar.gz -C "$home/relocated"
portable=$(find "$home/relocated" -type f -path '*/bin/siq-pack')
chown -R cli-smoke:cli-smoke "$home/relocated"
[[ $(run "$portable" --version) == "siq-pack $(get "$release" version)" ]]
run "$portable" --help >/dev/null
run "$portable" ws --profile package-smoke profile show --stored --json > /tmp/siq-pack-profile-portable.json
cmp /tmp/siq-pack-profile-before.json /tmp/siq-pack-profile-portable.json
# Profile still exists after purge. Reinstall first version to test rollback
# from a clean system, then remove once more without deleting local data.
install_package "$release"
verify_installed "$release"
run siq-pack ws --profile package-smoke profile show --stored --json > /tmp/siq-pack-profile-rollback.json
cmp /tmp/siq-pack-profile-before.json /tmp/siq-pack-profile-rollback.json
if [[ $distro == arch ]]; then pacman -R --noconfirm siq-pack; else dpkg --purge siq-pack; fi
[[ ! -e /usr/bin/siq-pack && $(sha256sum "$profile" | cut -d' ' -f1) == "$original" ]]
echo "PASS $distro: actual package/API, upgrade, removal, portable relocation, reinstall and profile bytes preserved"
