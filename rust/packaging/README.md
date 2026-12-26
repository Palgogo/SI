# Linux native Rust preview packages (x86-64)

This is the separate experimental Rust host. It does not replace SImulator's
existing Linux release, conflict with its package, or require C#, Chromium or a
local web server. The first artifact set targets **Ubuntu 24.04 LTS (amd64)** and
**Arch Linux (x86_64)**, and builds separately against each distribution's ABI.
The tar.gz variants are relocatable, not fully static or cross-distribution
binaries. No aarch64, other Ubuntu versions or other distributions are claimed.

## Install / play

Use the artifact from the corresponding distribution in the GitHub Actions
"Rust Linux preview packages" workflow. Extract the Actions download ZIP before
installing. The workflow does not create GitHub releases or tags; these local
packages are unsigned experimental builds. Compare `SHA256SUMS` from the build
artifact with the downloaded files before testing.

Ubuntu 24.04 LTS:

```sh
sha256sum -c SHA256SUMS
sudo apt install ./sigame-rust-preview_0.1.0-1_amd64.deb
sigame-rust-host /path/to/pack.siq "Alice" "Bob"
sudo apt remove sigame-rust-preview
```

Arch Linux (after a full system update, not a partial upgrade):

```sh
sha256sum -c SHA256SUMS
sudo pacman -Syu
sudo pacman -U ./sigame-rust-preview-0.1.0-1-x86_64.pkg.tar.zst
sigame-rust-host /path/to/pack.siq "Alice" "Bob"
sudo pacman -R sigame-rust-preview
```

Package install pulls in the real runtime libraries, DejaVu Sans font, GStreamer
playback plugins, and the companion helper. On a desktop session, select a
question package you have permission to use; then open the audience board,
move it to the second screen and press F11 there. A local package is required
at launch; this preview does not install an application-menu shortcut or
override the existing SIQ file association.

The launcher automatically finds its own media companion even when the archive
is unpacked under a directory with spaces. It does not depend on a preconfigured
`SI_MEDIA_PLAYER` or probe PATH for an arbitrary helper. Call the binaries
directly only when intentionally experimenting with a different helper.
Optional LAN buttons still require the explicit `--buzzer` or trusted private
`--buzzer-bind` flag before the package path. Native video remains a separate
GStreamer window; physical projector and sound-device checks are manual gates.
Compatibility and limitations follow the experimental host, not the C# game.

For the archive variant, first install equivalent runtime dependencies from the
OS repositories. The complete lists are `ubuntu-depends.txt` and the
`depends` array of `PKGBUILD.in` in the source tree. No compiler is needed.
Then extract the matching distribution's archive and run:

```sh
tar -xzf sigame-rust-preview-0.1.0-ubuntu24.04-x86_64.tar.gz
./sigame-rust-preview-0.1.0-ubuntu24.04-x86_64/bin/sigame-rust-host /path/to/pack.siq
```

The archive does not install files system-wide, and removal is deleting the
extracted directory. The CLI inspection/gameplay/trace tools are respectively
`sigame-rust-model`, `sigame-rust-engine`, and `sigame-rust-trace`; the
standalone helper is `sigame-rust-media`.

## Build and verify from source

On the target distribution, install Rustup, the toolchain pinned in
`rust/rust-toolchain.toml`, Python 3.11+, a native C compiler/binutils,
pkg-config, and the host/GStreamer development dependencies. The CI workflow
lists the exact commands for Ubuntu and Arch. From the repository root:

```sh
rust/packaging/build-linux.sh "$PWD/rust/target/dist-native"
# On Arch, as a regular (non-root) user after installing all runtime dependencies:
(cd rust/target/dist-native && makepkg --noconfirm --cleanbuild --clean)
```

The script compiles both locked workspaces in release mode, stages only the
preview executables and companion, collects source licenses/notices and build
provenance, and creates the tar.gz. Ubuntu additionally gets a native .deb;
Arch gets a locally generated PKGBUILD with the matching archive SHA256.

The CI build artifacts contain the native packages, archives, checksums and OS
package inventory. Two **fresh** distro containers consume those artifacts:
install with the actual package managers; before adding GUI harness tools,
check all staged file SHA256 hashes, dynamic ELF dependencies, GStreamer plugin
availability, fonts, licenses and helper linkage. The official minimal container
images exclude some documentation by default; CI temporarily re-includes the
preview's complete payload to verify it rather than silently ignoring missing
files. Then run the installed CLI and actual native two-window
text game, decoded WAV/OGG/MP4/WebM pause/seek/replay/error checks, image and
media question/answer visual regressions, score/reveal/exit. On the integrated
candidate, compare the installed CLI to the independently generated 58-line C#
combined-game oracle and complete an actual two-window special/sequence/final
game. Remove the native package, then exercise the archive in a path containing
spaces, including mixed caption and video-question/answer frames and the same
combined game. Evidence includes logs, actual
screenshots, and test-generated SIQ; they are test artifacts, not bundled
commercial packs. Xvfb and headless decoded audio buffers do not verify a
physical display, audible sound, or a phone on LAN.

No release workflow permissions or tag triggers are needed. The workflow is
reusable through `workflow_call`, and also runs on experiment branches.

## Attribution and release gate

The original MIT license, Geologica, Fira Sans and Font Awesome embedded SIL Open Font
Licenses, verified Iced upstream MIT license, Rust toolchain notices, and
available resolved Cargo dependency license and notice files are installed under `share/licenses/sigame-rust-preview`.
`dependency-licenses.json` inventories resolved crates, including conservative
build/dev dependencies, with a flag for membership in the active normal/build
graph. `active-build-dependencies.txt` records that graph for both workspaces.
`NOTICE-REVIEW.txt` explicitly flags crates lacking
a separate notice file. An active normal/build dependency without a preserved
notice fails the build. Review omissions and SPDX expressions before a public release. The two Iced
icon glyphs match the official Font Awesome 4.7.0 font contours; their license
and provenance are preserved and the build checks the three reviewed font hashes. The OS supplies GStreamer plugins, system fonts and dynamic
libraries; those aren't copied into the archive. This is packaging evidence,
not a completed legal audit.
