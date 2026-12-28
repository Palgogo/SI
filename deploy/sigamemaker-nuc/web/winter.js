// A single New Year season, synchronized for all visitors (Moscow, UTC+3).
export const WINTER_START = Date.parse('2026-12-27T06:00:00+03:00');
export const WINTER_END = Date.parse('2027-01-02T00:00:00+03:00');

export function isWinterSeason(now = Date.now()) {
  return now >= WINTER_START && now < WINTER_END;
}

export function createWinterDecoration(doc) {
  const layer = doc.createElement('div');
  layer.className = 'winter-decor';
  layer.setAttribute('aria-hidden', 'true');
  layer.inert = true;

  const snow = doc.createElement('div');
  snow.className = 'winter-snow';
  // A single full-width snowfall, painted behind the public page content.
  for (let i = 0; i < 48; i++) {
    const flake = doc.createElement('span');
    const duration = 16 + (i * 7 % 13);
    flake.textContent = ['❄︎', '❅︎', '❆︎'][i % 3];
    flake.style.setProperty('--x', `${i * 37 % 101}%`);
    flake.style.setProperty('--size', `${14 + i * 7 % 11}px`);
    flake.style.setProperty('--duration', `${duration}s`);
    flake.style.setProperty('--delay', `-${(i * 13 % duration)}s`);
    flake.style.setProperty('--drift', `${i % 2 ? 28 : -28}px`);
    flake.style.setProperty('--opacity', `${.32 + (i % 4) * .09}`);
    snow.append(flake);
  }

  const garland = doc.createElement('div');
  garland.className = 'winter-garland';
  for (let i = 0; i < 10; i++) {
    const wire = doc.createElement('span');
    wire.className = 'winter-wire';
    for (let j = 0; j < 3; j++) {
      const bulb = doc.createElement('i');
      bulb.style.setProperty('--bulb', ['#ffc44d', '#58a5eb', '#ef5b61', '#38b78d'][(i * 3 + j) % 4]);
      bulb.style.setProperty('--twinkle-duration', `${2.8 + (i * 3 + j) % 5 * .58}s`);
      bulb.style.setProperty('--twinkle-delay', `-${(i * 7 + j * 3) % 17 / 4}s`);
      wire.append(bulb);
    }
    garland.append(wire);
  }
  const forest = doc.createElement('div');
  forest.className = 'winter-forest';
  // Three trees of different depths on each side, with ample space from the edges.
  for (let i = 0; i < 6; i++) {
    forest.append(doc.createElement('span'));
  }
  layer.append(forest, snow, garland);
  return layer;
}
