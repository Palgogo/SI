import init, { WebHost, max_upload_bytes } from './pkg/si_wasm.js';
import { element, renderAudience } from './audience.js';

const input = document.querySelector('#pack');
const names = document.querySelector('#names');
const status = document.querySelector('#status');
const stage = document.querySelector('#host-stage');
const controls = document.querySelector('#host-controls');
const board = document.querySelector('#audience');
const session = [...crypto.getRandomValues(new Uint8Array(16))].map(x => x.toString(16).padStart(2, '0')).join('');
const channel = new BroadcastChannel(`sigame-preview-${session}`);
let host = null;
let game = 0;
let loadEpoch = 0;
let publicSnapshot = null;
function report(message, error = false) {
  status.textContent = message;
  status.classList.toggle('error', error);
}
function sendPublic() {
  // Deliberately only the public DTO is broadcast. The board does not load
  // WASM or import moderator code and opens with noopener.
  channel.postMessage({ kind: 'snapshot', game, snapshot: publicSnapshot });
}
channel.onmessage = ({ data }) => { if (data?.kind === 'ready') sendPublic(); };
document.querySelector('#open-board').addEventListener('click', () => {
  window.open(`board.html#${session}`, '_blank', 'noopener');
});
window.addEventListener('pagehide', () => channel.close(), { once: true });

function action(revision, perform) {
  // DOM handlers belong to the exact visible revision (and game generation).
  const target = host;
  return () => {
    if (target !== host) return;
    try {
      perform(target, revision);
      render();
      report('Ready · local game only');
    } catch (error) {
      report(String(error), true);
    }
  };
}
function button(text, label, onClick, className = '') {
  const node = element('button', text, className);
  node.type = 'button';
  node.setAttribute('aria-label', label);
  node.addEventListener('click', onClick);
  return node;
}
function render() {
  // Do not store or broadcast hostSnapshot. Only this moderator DOM contains
  // the expected answer; publicSnapshot is a separate Rust projection.
  const snapshot = JSON.parse(host.host_snapshot());
  publicSnapshot = JSON.parse(host.audience_snapshot());
  const revision = snapshot.revision;
  stage.replaceChildren();
  stage.dataset.screen = snapshot.screen;
  stage.dataset.revision = String(revision);
  controls.replaceChildren();
  stage.append(element('p', snapshot.package, 'pack-title'));
  const titles = { table: 'Choose question', question: 'Question', reveal: 'Answer revealed', finished: 'Game finished' };
  stage.append(element('h3', titles[snapshot.screen]));
  if (snapshot.round) stage.append(element('p', snapshot.round, 'muted'));
  if (snapshot.screen === 'table') {
    const grid = element('div', '', 'host-table');
    for (const theme of snapshot.themes) {
      const row = element('div', '', 'host-row');
      row.append(element('div', theme.name, 'theme-name'));
      const cells = element('div', '', 'host-cells');
      for (const cell of theme.cells) {
        const node = button(cell.available ? String(cell.price) : 'Played', `Choose ${theme.name} ${cell.price}`, action(revision, (h, rev) => h.choose(rev, cell.round, cell.theme, cell.question)));
        node.disabled = !cell.available;
        cells.append(node);
      }
      row.append(cells);
      grid.append(row);
    }
    stage.append(grid);
  } else if (snapshot.screen === 'question' || snapshot.screen === 'reveal') {
    // The pinned, distinctly private grading answer is not copied into the
    // public projection, even while the answer clock would be active natively.
    const expected = element('div', '', 'expected');
    expected.append(element('strong', 'Expected answer · host only'), element('p', snapshot.expectedAnswer));
    stage.append(expected, element('p', `${snapshot.theme} · ${snapshot.price}`, 'muted'), element('div', snapshot.text, 'host-prompt'));
  } else {
    stage.append(element('p', 'All questions completed. Final scores are on the player board.'));
  }
  const players = element('div', '', 'host-scores');
  snapshot.players.forEach((player, index) => {
    const panel = element('div', '', 'host-player');
    panel.append(element('strong', `${player.name}: ${player.score}`));
    if (snapshot.screen === 'question') {
      const judgments = element('div', '', 'judgments');
      judgments.append(button('Correct', `Correct ${player.name}`, action(revision, (h, rev) => h.judge(rev, index, true)), 'correct'));
      judgments.append(button('Incorrect', `Incorrect ${player.name}`, action(revision, (h, rev) => h.judge(rev, index, false)), 'incorrect'));
      panel.append(judgments);
    }
    players.append(panel);
  });
  stage.append(players);
  if (snapshot.screen === 'reveal') controls.append(button('TABLE', 'Return to table', action(revision, (h, rev) => h.table(rev)), 'secondary'));
  if (snapshot.screen !== 'finished') {
    const text = snapshot.screen === 'question' ? 'NEXT · reveal' : snapshot.screen === 'table' ? 'NEXT · first available' : 'NEXT · next question';
    controls.append(button(text, 'NEXT', action(revision, (h, rev) => h.next(rev)), 'next'));
  }
  renderAudience(board, publicSnapshot);
  sendPublic();
}

input.addEventListener('change', async () => {
  const file = input.files?.[0];
  if (!file) return;
  const epoch = ++loadEpoch;
  if (file.size === 0 || file.size > max_upload_bytes()) { report('Choose a nonempty SIQ file up to 8 MiB.', true); return; }
  report('Loading locally…');
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (epoch !== loadEpoch) return;
    const next = new WebHost(bytes, JSON.stringify(names.value.split(',').map(name => name.trim())));
    if (host) host.free();
    host = next;
    game++;
    render();
    report('Ready · local game only');
  } catch (error) {
    if (epoch === loadEpoch) report(String(error), true);
  }
});

try {
  await init();
  input.disabled = false;
  report('Ready · choose a text SIQ pack (up to 8 MiB)');
} catch (error) {
  report(`Local engine failed to start: ${error}`, true);
}
