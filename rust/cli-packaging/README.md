# siq-pack Linux packaging and release policy

`siq-pack` is the Rust SIQ editor/agent CLI, separate from the SIGame gameplay host.
The executable includes offline pack tooling and the opt-in workspace API client. It uses `curl` for workspace HTTP/HTTPS; package managers install it and CA certificates as dependencies. No service is started and no profile or game pack is read/written during installation.

## Signed package feed (Arch / Omarchy and APT)

The shared stable repository is **live** at `https://packages.palgogo.com/palgogo` as of 2026-12-29. It serves the independently versioned `siq-pack` CLI and `sigamemaker` editor, not the SIGame gameplay host.

### First installation

Use the [authoritative signed-feed instructions](https://github.com/Palgogo/SIGameMaker/blob/main/packaging/feed/README.md):

- [Arch Linux / Omarchy](https://github.com/Palgogo/SIGameMaker/blob/main/packaging/feed/README.md#arch--omarchy): one-time bootstrap verifies the pinned maintainer key and signed repository database from the dedicated HTTPS package host. The `--install` mode includes a **full system update**, then installation of both packages. `--setup` registers the feed only; `--check` is read-only. Once configured, use Omarchy's normal update mechanism or plain Arch's full package update. Channel changes may replace pacman.conf; use the setup helper to restore only the Palgogo repo if necessary.
- [Debian / Ubuntu](https://github.com/Palgogo/SIGameMaker/blob/main/packaging/feed/README.md#debian--ubuntu): verify the full production fingerprint through the separate trusted maintainer channel, then configure the dedicated APT keyring and deb822 source.

Do not trust a fingerprint merely because it is served alongside a key; never disable signature checks or perform a partial Arch upgrade.

Once configured, follow your distro's normal updates. The current native packages target Linux x86_64 (Debian 12+, Ubuntu 24.04+, current Arch). The feed retains the current and previous reviewed release; older exact versions and portable packages are available from the independently published [CLI releases](https://github.com/Palgogo/SI/releases), not automatically signed by the feed.

The editor runs on a private native loopback origin at `http://127.0.0.1:4180`; legacy source/Docker uses 4173. The CLI fallback is still 4173 for backwards compatibility, so set the intended workspace URL explicitly (or store it in a named profile).

```sh
siq-pack --version
siq-pack agent-help --json
# If Maker is running and its workspace is enabled:
siq-pack ws --url http://127.0.0.1:4180 list --json
```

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

## Manual package install (alternative to the signed feed)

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
- Only the creation push of a reviewed, annotated CLI-specific stable tag can publish GitHub Releases; forced tag updates and deletions are refused. Push the exact green `linux` commit; the read-only build pins the annotated tag object and exact tested commit; the publication job checks both against the remote and `origin/linux` ancestry (including same-commit reannotation), monotonic date/sequence, the source/build provenance, all clean-install gates and checksums. It creates a draft for asset upload, validates GitHub's uploaded asset names, byte counts and SHA-256 digests, then publishes that exact release ID with `make_latest=false` (the game's Latest release is unchanged). No branch, tag or published release is created by dispatch or PR. The build jobs have read-only permissions; only the stable-tag publication job has `contents: write`. Existing drafts or releases are never automatically edited; a failed check leaves any new draft nonpublic for maintainer investigation. This change only applies to future stable tags built from reviewed code containing this workflow; existing release drafts do not automatically publish.
- The [shared signed feed](https://github.com/Palgogo/SIGameMaker/blob/main/packaging/feed/README.md) is a separate CD stage. GitHub Release publication alone does not publish to APT/pacman. The feed validates the current published stable release in each stream before production signing; only the protected signing approval grants access to the production key. No signing key or cross-repository write token exists in this CLI workflow. The maintainer should restrict stable tag creation/update/deletion and workflow changes to trusted maintainers. Automated publication does not turn GitHub-generated preview artifacts into stable packages.
- `build-info.json` records source SHA, source commit timestamp, release date/hash/sequence, native versions, OS/ABI, Rust toolchain, locked dependency hash and executable SHA-256. `files.sha256` verifies payload; `SHA256SUMS` verifies distributable files. Repack from identical inputs reproducibly where host tools permit, but rolling Arch/container/base repos and compiler outputs can vary; these manifests attest observed contents, not bit-identical independent builds or signatures.

Local builder: from clean checkout Linux x86_64 with Rust toolchain and Debian packaging tools, `bash rust/cli-packaging/build-linux.sh /tmp/new-cli-dist --sequence 1`. It refuses an existing output directory. Local output uses the actual local ABI; only CD's Debian 12 artifact is the supported portable baseline. Arch build uses the generated `PKGBUILD` and portable archive in the same directory with `makepkg` as a non-root user. Never build or install packages into your working NUC as part of CI.
