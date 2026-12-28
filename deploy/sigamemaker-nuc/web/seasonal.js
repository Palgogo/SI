import { WINTER_START, WINTER_END, createWinterDecoration } from './winter.js';

// Add future seasonal themes here; the preview selector and the schedule share this list.
export const themes = [
  { id: 'winter', label: 'Новый год', start: WINTER_START, end: WINTER_END, create: createWinterDecoration },
];
const previewOrigins = new Set([
  'https://preview.sigamemaker.cc',
  'https://preview-sigamemaker.karkaplay.workers.dev',
]);
const storageKey = 'sigamemaker.seasonal-preview';
const modes = [
  { id: 'auto', label: 'Автоматически' },
  { id: 'none', label: 'Без оформления' },
  ...themes,
];

export const isSeasonalPreview = origin => previewOrigins.has(origin);
const validMode = mode => modes.some(item => item.id === mode) ? mode : 'auto';
export function resolveTheme(time, mode = 'auto') {
  if (mode === 'auto') return themes.find(theme => time >= theme.start && time < theme.end);
  return themes.find(theme => theme.id === mode);
}

export function installSeasonalDecoration(doc = document, win = window, now = Date.now) {
  const preview = isSeasonalPreview(win.location?.origin);
  let mode = 'auto', layer = null, currentTheme, timer, selector;
  if (preview) {
    try { mode = validMode(win.sessionStorage.getItem(storageKey)); } catch {}
  }

  function sync() {
    win.clearTimeout(timer);
    const time = now();
    const theme = resolveTheme(time, mode);
    if (theme !== currentTheme) {
      layer?.remove();
      layer = theme ? theme.create(doc) : null;
      if (layer) doc.body.append(layer);
      currentTheme = theme;
    }

    // Automatically switch at the exact boundary even in an already open tab.
    if (mode === 'auto') {
      const boundaries = themes.flatMap(theme => [theme.start, theme.end]).filter(value => value > time);
      if (boundaries.length) timer = win.setTimeout(sync, Math.min(Math.min(...boundaries) - time, 60_000));
    }
  }

  function syncSelector() {
    const footer = doc.querySelector('#app .welcome-footer, .page-footer');
    if (!footer || selector?.parentElement === footer) return;
    if (!selector) {
      selector = doc.createElement('select');
      selector.className = 'seasonal-preview-select';
      selector.setAttribute('aria-label', 'Оформление Preview');
      for (const item of modes) {
        const option = doc.createElement('option');
        option.value = item.id;
        option.textContent = 'Оформление: ' + item.label;
        selector.append(option);
      }
      selector.value = mode;
      selector.addEventListener('change', () => {
        mode = validMode(selector.value);
        try { win.sessionStorage.setItem(storageKey, mode); } catch {}
        sync();
      });
    }
    footer.append(selector);
  }

  let observer;
  if (preview) {
    syncSelector();
    // The home footer is recreated whenever the SPA returns to the welcome screen.
    const app = doc.querySelector('#app');
    if (app) {
      observer = new win.MutationObserver(syncSelector);
      observer.observe(app, { childList: true });
    }
  }
  doc.addEventListener('visibilitychange', sync);
  win.addEventListener('pageshow', sync);
  sync();
  return () => {
    win.clearTimeout(timer);
    doc.removeEventListener('visibilitychange', sync);
    win.removeEventListener('pageshow', sync);
    observer?.disconnect();
    selector?.remove();
    layer?.remove();
  };
}

if (typeof document !== 'undefined') installSeasonalDecoration();
