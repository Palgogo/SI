# SIQ Studio integration preview

This is an experimental, private workspace for a user and their agent. The existing editor deployment on port 4173 is independent. The preferred interaction is package tabs → round tabs → the audience-style grid → question/answer preview + editing controls. The alternative compact tree/details layout is a design draft only, not part of this preview.

## Try without touching the working editor (rootless Docker)

On a trusted NUC, create a **separate checkout** and run the preview script:

```sh
mkdir -p ~/apps
cd ~/apps
git clone --branch editor/studio-night-integration https://github.com/Palgogo/SI.git SI-studio-preview
cd SI-studio-preview/deploy/sigamemaker-nuc
./start-studio-preview-rootless.sh
```

This starts a separately named Compose project on the NUC loopback port 4174, with persistent `./studio-data`. It must not be pointed at the existing editor's `data/`. On the laptop, use an SSH local forwarding tunnel to the NUC (replace the hostname with your trusted tailnet/SSH host):

```sh
ssh -N -L 4174:127.0.0.1:4174 USER@NUC
```

Open http://localhost:4174/. Do not expose it through a public proxy or Funnel. The app deliberately has no public multi-user authentication. Keep the NUC's bridge and tailnet restricted to trusted devices. Browser HTTPS or localhost is required for Web Crypto. For an agent on the NUC itself, the HTTP loopback endpoint is http://127.0.0.1:4174.

To stop just the isolated preview, use:

```sh
docker compose -p sigamemaker-studio-preview -f compose.studio-preview-rootless.yaml down
```

Do not remove the data directory. Export a backup SIQ before making major changes. Use separate copies of any original real packs and inspect their import report; no data is silently discarded as an authorized action. The existing web SIQ model is not a full lossless XML editor and unsupported designs may need review or repair. No server update is required until the preview is accepted.

## State and editing

Each pack is an independent server-owned draft with a stable ID and revision. Binary media are stored by SHA-256, once per content hash. The existing legacy `state.json`/history is preserved as a frozen backup on first migration; do not point an old editor at new workspace storage. A failed migration or invalid update is not a request to discard content. Keep a backup of the data directory while the editor is stopped. New workspace pointer/revision files are committed atomically. Media garbage collection is not automatic.

Browser/client writes use explicit draft IDs and optimistic revision preconditions. The active browser selection is context, not an implicit authorization to edit. Agents should fetch context and inspect draft IDs, plan structured operations, dry run, and submit the same operation batch with explicit execution and the expected source/target revisions. A conflict is a request to inspect refreshed state, not permission to overwrite another change.

The Rust CLI client lives in its separate `tools/siq-pack-workspace` branch / draft PR. Discover its actual command syntax via `siq-pack workspace --help` and `siq-pack workspace agent-help`. It uses the same server API, not direct writes to the storage directory. Use the private loopback endpoint on port 4174 for preview testing. Export from the browser as a new ordinary SIQ, check the package and referenced media with the existing CLI validator, and open the exported copy in the game host before relying on it.

## Acceptance

- Backend regression, independent cross-pack transaction and migration tests.
- Browser import, package and round selection, variable price cells, question and answer views, independent drafts, conflict and restart, exact referenced media bytes after export.
- CLI dry-run, explicit commit and browser live refresh on an actual local server, plus rejection of stale source/target revisions.
- Neutral public fixtures; authorized original packs tested privately only. Record unsupported content and actual codec results rather than claiming that any browser can play every file.

The preview is not a public release or a replacement for the existing working editor.
