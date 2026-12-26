// Renderer of PUBLIC DTOs only. No WASM module, engine or private host data.
export function element(tag, text = '', className = '') {
  const node = document.createElement(tag);
  if (text !== '') node.textContent = text;
  if (className) node.className = className;
  return node;
}

export function renderAudience(root, snapshot) {
  root.replaceChildren();
  if (!snapshot) {
    root.append(element('p', 'Waiting for a local pack', 'empty'));
    return;
  }
  root.dataset.screen = snapshot.screen;
  root.dataset.revision = String(snapshot.revision);
  const scores = element('div', '', 'scores');
  snapshot.players.forEach(player => {
    const card = element('div', '', 'score-card');
    card.append(element('span', player.name, 'player-name'), element('strong', player.score, 'score-value'));
    scores.append(card);
  });
  root.append(scores);
  const title = snapshot.screen === 'finished' ? 'Game finished'
    : snapshot.screen === 'table' ? snapshot.round
      : `${snapshot.theme} · ${snapshot.price}${snapshot.screen === 'reveal' ? ' · Right answer' : ''}`;
  root.append(element('div', title, 'board-heading'));
  const content = element('div', '', 'board-content');
  if (snapshot.screen === 'table') {
    const table = element('div', '', 'board-table');
    for (const theme of snapshot.themes) {
      const row = element('div', '', 'board-row');
      row.append(element('div', theme.name, 'theme-name'));
      const cells = element('div', '', 'board-cells');
      for (const cell of theme.cells) {
        cells.append(element('div', cell.available ? String(cell.price) : '—', cell.available ? 'board-cell' : 'board-cell played'));
      }
      row.append(cells);
      table.append(row);
    }
    content.append(table);
  } else {
    const text = snapshot.screen === 'finished' ? 'Final scores' : snapshot.text;
    content.classList.add('question-content');
    if (snapshot.screen === 'question') content.classList.add('question-frame');
    content.append(element('p', text, 'board-text'));
  }
  root.append(content);
}
