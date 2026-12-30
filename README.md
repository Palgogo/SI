# SIGame for Linux & siq-pack

[Русский](README.ru.md) · [Releases](https://github.com/Palgogo/SI/releases) · [MIT license](LICENSE)

An independent fork of [VladimirKhil/SI](https://github.com/VladimirKhil/SI) for hosting a quiz game on Linux. It also contains a separately released Rust CLI that works with local SIQ packs and the optional SIGameMaker workspace.

**Pick the product you need:**

| Tool | Purpose | First Linux distribution / install |
| --- | --- | --- |
| **SIGame Linux host** | Play an offline quiz with a second display or projector | [Linux game prerelease 0.1.7](https://github.com/Palgogo/SI/releases/tag/linux-v0.1.7) |
| **siq-pack CLI** (Rust) | Inspect/validate/compose SIQ archives and edit live Maker drafts | [First stable CLI v2026.12.29.100](https://github.com/Palgogo/SI/releases/tag/siq-pack-v2026.12.29.100) · [Current signed installation](rust/cli-packaging/README.md), x86_64 Linux |
| [**SIGameMaker**](https://github.com/Palgogo/SIGameMaker) | Browser-based multi-pack editor with live agent integration | Separate repository · [First stable native release](https://github.com/Palgogo/SIGameMaker/releases/tag/v2026.12.29.100) · [Current signed installation](https://github.com/Palgogo/SIGameMaker/blob/main/packaging/feed/README.md) |

The C# game host is not replaced by the Rust CLI. Each has a separate release stream; the native package feed serves the CLI and Maker editor, **not the game host**.

## Host an offline game

![The Linux game board](docs/linux/screenshots/board-table.png)

Install the Arch package or portable game build using [the Linux host guide](docs/linux/README.md). Connect the second display before launching, leave **Browser** selected as the board screen, open a pack and try a few questions before going live. Version 0.1.7 includes immediate NEXT at the board and preserved saved timer settings.

The Linux game is a **prerelease**: the build and virtual-display tests pass; a physical projector, real speakers and phone buzzer behavior still need a rehearsal. See [the hardware test checklist](https://github.com/Palgogo/SI/issues/5).

[More host screenshots and instructions](docs/linux/README.md) · [Linux roadmap](docs/linux/ROADMAP.md)

## Work with packs from the command line

The stable `siq-pack` Rust CLI runs independently of the game. Install it (and Maker if you want browser editing) from the [signed Arch/Omarchy or APT repository](https://github.com/Palgogo/SIGameMaker/blob/main/packaging/feed/README.md). This is a one-time trust setup for native package-manager updates. The [CLI install and rollback guide](rust/cli-packaging/README.md) also documents portable builds and manual packages.

Read-only local archive workflow:

```bash
siq-pack --version
siq-pack --help
siq-pack inspect ./my-game.siq --json
siq-pack validate ./my-game.siq --json
siq-pack agent-help --json
```

[Compose a new pack and preserve original files](rust/docs/siq-pack-agent.md). Validation checks archive/model and media references; it does not prove that every question type or codec works in a game.

### Edit live with an agent

Start the [SIGameMaker editor](https://github.com/Palgogo/SIGameMaker), enable its workspace in the browser, and choose the correct private origin:

```bash
# Native Maker uses 4180; legacy source/Docker uses 4173.
siq-pack ws --url http://127.0.0.1:4180 list --json
siq-pack ws agent-help --json
siq-pack ws schema --json
```

[Workspace CLI guide](rust/docs/siq-pack-workspace.md) covers local profiles, exact revision-pinned previews, question editing, copying themes/rounds, media upload/reuse, history and export. Mutations require explicit `--execute`; a stale revision is rejected, not silently replayed. Keep the workspace private.

## Development and contribution

- [Development reference](README.development.md) — inherited C# projects, build commands and navigation.
- [Architecture](ARCHITECTURE.md) · [Rust workspace](rust/README.md).
- [Game release notes](docs/linux/RELEASE_NOTES.md) · [CLI changelog](rust/cli-packaging/CHANGELOG.md) · [CLI release policy](rust/cli-packaging/README.md).
- [Security](SECURITY.md) · [Issues](https://github.com/Palgogo/SI/issues).

The original SI applications and format are by Vladimir Khil and contributors. This fork is separate from the official upstream project. The upstream source and license remain intact.
