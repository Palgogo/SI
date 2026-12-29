# siq-pack Linux packaging and release policy

`siq-pack` is the Rust SIQ editor/agent CLI, separate from the SIGame gameplay host.
The executable includes offline pack tooling and the opt-in workspace API client. It uses `curl` for workspace HTTP/HTTPS; package managers install it and CA certificates as dependencies. No service is started and no profile or game pack is read/written during installation.

## Signed package feed (Arch / Omarchy and APT)

The intended shared stable repository serves both `siq-pack` and
`sigamemaker`. **Do not enable it until the repository owner announces that
the feed is live and supplies the trusted full production key fingerprint via
an independently authenticated channel.** At the time this guide was added,
the production signing key/Pages activation had not yet been provisioned.
A fingerprint downloaded from the same untrusted feed is not a trust anchor.
Never disable signature verification or use `SigLevel = Never`.

The initially proposed feed root `https://palgogo.github.io/SIGameMaker/palgogo`
is **blocked** by the existing user-site custom-domain redirect to HTTP.
Do not use it as-is. The owner has selected the dedicated HTTPS endpoint
`https://packages.palgogo.com/palgogo`, but DNS, Pages activation, HTTPS and
production signing must be verified before use. The owner must announce the
trusted full fingerprint and activation. Until then use reviewed manual assets below.
The [feed repository](https://github.com/Palgogo/SIGameMaker) owns feed
publication and trust setup; the current signed index and packages retain
the current and previous reviewed release. Older historical versions are
available as versioned release artifacts; those are not automatically signed
by the feed.

### Arch Linux / Omarchy (x86_64)

1. Once the feed is live, download and inspect the key. Compare the **full**
   fingerprint with the separately authenticated value. Stop on mismatch.

   ```sh
   KEY=$(mktemp)
   FEED_ROOT='https://packages.palgogo.com/palgogo'
   curl --fail --proto '=https' --tlsv1.2 \
     "$FEED_ROOT/key.asc" -o "$KEY"
   gpg --show-keys --with-fingerprint "$KEY"
   # Only AFTER the out-of-band fingerprint comparison:
   sudo pacman-key --add "$KEY"
   sudo pacman-key --lsign-key '<TRUSTED_FULL_FINGERPRINT>'
   rm "$KEY"
   ```

2. Add exactly one block after the official repositories in
   `/etc/pacman.conf` (or its existing custom Include file). Substitute no
   signature settings; keep this repository separate.

   ```ini
   [palgogo]
   SigLevel = Required DatabaseRequired TrustedOnly
   Server = https://packages.palgogo.com/palgogo/arch/$arch
   ```

3. Full system update, then install; never refresh databases alone and
   partially upgrade. On standard Arch:

   ```sh
   sudo pacman -Syu palgogo/siq-pack palgogo/sigamemaker
   # subsequent updates:
   sudo pacman -Syu
   ```

   On Omarchy, use its [normal update workflow](https://learn.omacom.io/books/2/pages/68)
   so config migrations accompany package updates. Its channel changes may
   replace pacman.conf and mirrorlist ([upstream update process](https://github.com/omacom/omarchy/blob/quattro/docs/update-process.md)).
   Recheck your custom Include/repository block after changing channels; if
   missing, restore the reviewed block and run the full Omarchy update again.
   Do not bypass Omarchy's direct-pacman guard.

   ```sh
   omarchy update
   sudo pacman -S palgogo/siq-pack palgogo/sigamemaker
   # subsequent updates:
   omarchy update
   ```

   Inspect installed and available package versions on either distribution:

   ```sh
   pacman -Q siq-pack sigamemaker
   pacman -Si siq-pack sigamemaker
   pacman -Sl palgogo
   ```

### Debian / Ubuntu (amd64)

Download the same signing key and independently compare the full fingerprint
with the trusted owner-provided value before installing a dedicated keyring
and deb822 source.
Never trust arbitrary keys globally or allow insecure repositories.

```sh
KEY=$(mktemp)
FEED_ROOT='https://packages.palgogo.com/palgogo'
curl --fail --proto '=https' --tlsv1.2 \
  "$FEED_ROOT/key.asc" -o "$KEY"
gpg --show-keys --with-fingerprint "$KEY"
# Only AFTER the out-of-band fingerprint comparison:
sudo install -d -m 0755 /etc/apt/keyrings
gpg --dearmor < "$KEY" | sudo tee /etc/apt/keyrings/palgogo.gpg >/dev/null
sudo chmod 0644 /etc/apt/keyrings/palgogo.gpg
rm "$KEY"
sudo tee /etc/apt/sources.list.d/palgogo.sources >/dev/null <<'EOF'
Types: deb
URIs: https://packages.palgogo.com/palgogo/apt
Suites: stable
Components: main
Architectures: amd64
Signed-By: /etc/apt/keyrings/palgogo.gpg
EOF
sudo apt update
apt-cache policy siq-pack sigamemaker
sudo apt install siq-pack sigamemaker
dpkg-query -W siq-pack sigamemaker
apt list --all-versions siq-pack sigamemaker
# subsequent updates:
sudo apt update
sudo apt upgrade
```

If the key/index verification fails, stop and inspect the repo/key rotation
announcement. Never bypass package-manager signatures.

### Version checks and rollback

```sh
type -a siq-pack
/usr/bin/siq-pack --version
/usr/bin/sigamemaker --version
```

An older manually installed `~/.local/bin/siq-pack` may shadow the native
package in PATH. Use `/usr/bin/siq-pack` or deliberately move your old binary
aside after checking it; no automatic removal. CLI profiles stay in
`${XDG_CONFIG_HOME:-$HOME/.config}/siq-pack/profiles` and editor state stays
in its dedicated state directory, so back those up separately before changes.

- **Arch:** the index lists the newest candidate. Keep your previous signed
  package in the package cache or fetch its exact versioned filename and
  detached `.sig` from the signed feed archive
  (`.../palgogo/arch/x86_64/`). Verify with
  `pacman-key --verify PACKAGE.pkg.tar.zst.sig PACKAGE.pkg.tar.zst`,
  then `sudo pacman -U ./PACKAGE.pkg.tar.zst`. Select a compatible version;
  do not downgrade unrelated OS packages.
- **APT:** inspect `apt-cache policy siq-pack` and use the exact available
  version, e.g. `sudo apt install --allow-downgrades siq-pack=VERSION`.
  Do the same for Maker only if its data/API compatibility is reviewed.
- Stop the running Maker user service or foreground process before updating
  or rolling it back; back up its existing state first. CLI installation
  changes only native executable/docs and never copies or removes state.
  See [Maker installation and state guide](https://github.com/Palgogo/SIGameMaker/blob/main/packaging/linux/RELEASE.md)
  before migrating old previews or restoring a data backup.

## Manual package install (when the feed is not yet available)

From the reviewed [CLI release assets](https://github.com/Palgogo/SI/releases), first compare `SHA256SUMS` against the release artifacts, then install the matching x86_64 package:

```sh
sha256sum -c SHA256SUMS
sudo apt install ./siq-pack_*_amd64.deb   # Debian 12+ / Ubuntu 24.04+
sudo pacman -U ./siq-pack-*-x86_64.pkg.tar.zst  # Arch / Omarchy
siq-pack --version
siq-pack --help
siq-pack agent-help --json
```

The portable `siq-pack-...-linux-x86_64.tar.gz` can be extracted anywhere and launched as `.../bin/siq-pack`; it requires a compatible glibc (baseline 2.36), libgcc and `curl` for the workspace client. The tested starting point is x86_64 Debian 12/Ubuntu 24.04/current Arch. Other distributions/architectures/OS are not yet certified. Never download or run unreviewed binaries from unknown sources.

Package upgrade replaces system executable/docs only. Uninstall (`apt remove siq-pack` or `pacman -R siq-pack`) never removes your packs or local profile files (`$XDG_CONFIG_HOME/siq-pack/profiles`, or `~/.config/siq-pack/profiles`). `SIQ_WORKSPACE_PROFILE_DIR` can choose another profile directory. Back up these files separately if desired. Stored IDs are selectors, not authorization to replay edits; the workspace client re-resolves live state. Preview workflow artifacts are not published releases; do not install the upgrade-test fixture artifact.

## Version and CD policy

- Canonical visible build version: `YYYY.MM.DD+g<7 lowercase git hex>`; `siq-pack --version` prints it for CD builds. Development Cargo builds retain their original SemVer and the JSON schema/protocol is unchanged.
- The release stream is **CLI-specific**: `siq-pack-vYYYY.MM.DD.N` (real UTC calendar date and positive unpadded iteration `N`). This deliberately does not trigger game tags such as `linux-v*`. Select the next same-day sequence monotonically; never reuse/repoint a release tag or replace its assets. Debian `YYYY.MM.DD.N+g<sha>-1`, Arch `YYYY.MM.DD.N.g<sha>-1` (pkgver + pkgrel) sort by date then numeric iteration, not the hash. Always choose release sequence after inspecting previously used tags. Date is the tag's declared UTC release date; preview uses commit UTC date. The exact sequence, full SHA and date are in `build-info.json`.
- Separate **siq-pack Linux CD** workflow: PR/push checks on its candidate branch; `workflow_dispatch` builds artifacts only, taking a sequence or using the workflow run number as an isolated preview sequence. Dispatch never publishes, even if manually run from an existing tag. CI builds against Debian 12 with the repository-pinned Rust toolchain and `--locked`, then builds Arch with unprivileged makepkg from the portable payload. Both formats are independently installed, upgraded and uninstalled in clean containers; real Maker API and profile smoke tests use a pinned neutral fixture. No private pack or profile appears in release artifacts.
- Only an actual push of a validated, CLI-specific tag after review can create a **draft** GitHub release. The job checks all clean-install gates first, verifies checksums, refuses an already existing release, and uploads immutable versioned package filenames and release notes from the CHANGELOG. Only maintainers can manually publish the draft after inspecting the changes, provenance and artifacts. The build jobs have read-only permissions; only the tag-only draft-release job has `contents: write`. No branch, tag or published release is automatically created by dispatch or PR.
- `build-info.json` records source SHA, source commit timestamp, release date/hash/sequence, native versions, OS/ABI, Rust toolchain, locked dependency hash and executable SHA-256. `files.sha256` verifies payload; `SHA256SUMS` verifies distributable files. Repack from identical inputs reproducibly where host tools permit, but rolling Arch/container/base repos and compiler outputs can vary; these manifests attest observed contents, not bit-identical independent builds or signatures.

Local builder: from clean checkout Linux x86_64 with Rust toolchain and Debian packaging tools, `bash rust/cli-packaging/build-linux.sh /tmp/new-cli-dist --sequence 1`. It refuses an existing output directory. Local output uses the actual local ABI; only CD's Debian 12 artifact is the supported portable baseline. Arch build uses the generated `PKGBUILD` and portable archive in the same directory with `makepkg` as a non-root user. Never build or install packages into your working NUC as part of CI.
