import { renderAudience } from './audience.js';
const root = document.querySelector('#audience');
const token = location.hash.slice(1);
if (!/^[0-9a-f]{32}$/.test(token)) {
  root.textContent = 'Open this board from the moderator page.';
} else {
  const channel = new BroadcastChannel(`sigame-preview-${token}`);
  let game = -1;
  let revision = -1;
  channel.onmessage = ({ data }) => {
    // Any stale message from another pack/action is harmless.
    if (data?.kind !== 'snapshot' || !Number.isInteger(data.game) || data.game < game) return;
    const next = data.snapshot;
    if (next !== null && (!Number.isInteger(next.revision) || (data.game === game && next.revision < revision))) return;
    game = data.game;
    revision = next?.revision ?? -1;
    renderAudience(root, next);
  };
  channel.postMessage({ kind: 'ready' });
  window.addEventListener('pagehide', () => channel.close(), { once: true });
}
