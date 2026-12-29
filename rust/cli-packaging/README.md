# siq-pack Linux packaging and release policy

`siq-pack` is the Rust SIQ editor/agent CLI, separate from the SIGame gameplay host.
The executable includes offline pack tooling and the opt-in workspace API client. It uses `curl` for workspace HTTP/HTTPS; package managers install it and CA certificates as dependencies. No service is started and no profile or game pack is read/written during installation.

## Install

From the verified CLI release assets, first compare `SHA256SUMS` against the release artifacts, then install the matching x86_64 package:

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
