// Opens the board URL in headless Chromium (CDP). For each file $VS_DIR/req-<name> it writes $VS_DIR/<name>.png
// (req-text-<name>: the board text to <name>.txt); req-quit exits.
const DIR = process.env.VS_DIR; const PORT = process.env.VS_CDP_PORT;
import fs from 'node:fs';
const url = fs.readFileSync(DIR + '/url', 'utf8').trim();
const ver = await (await fetch('http://127.0.0.1:' + PORT + '/json/list')).json();
// Chrome is started with the board URL, as the real launcher does: one history entry, so window.close() works
const page = ver.find(t => t.type === 'page' && t.url.includes('/webtable/'));
const ws = new WebSocket(page.webSocketDebuggerUrl);
let id = 0; const wait = new Map();
const send = (method, params = {}) => new Promise(r => { const i = ++id; wait.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
// Everything the board plays or fails to load goes to $VS_DIR/media.log (time in ms, kind, details)
const log = (kind, text) => fs.appendFileSync(DIR + '/media.log', `${Date.now()}\t${kind}\t${text}\n`);
const urls = new Map();
ws.onmessage = e => {
  const m = JSON.parse(e.data);
  if (m.id && wait.has(m.id)) { wait.get(m.id)(m.result); wait.delete(m.id); return; }
  const p = m.params || {};
  switch (m.method) {
    case 'Network.webSocketFrameSent':
      if (p.response.payloadData.includes('__siMediaState')) log('state', p.response.payloadData);
      break;
    case 'Network.webSocketFrameReceived':
      if (/"(content|contentShape|replic|setAnswerOptions)"/i.test(p.response.payloadData) || p.response.payloadData.includes('/media/')) log('recv', p.response.payloadData.slice(0, 400));
      break;
    case 'Network.requestWillBeSent': urls.set(p.requestId, p.request.url); break;
    case 'Network.responseReceived':
      if (p.response.status >= 400) log('http', `${p.response.status} ${p.response.url}`);
      else if (/\/(media|Images|Audio|Video)\//i.test(p.response.url)) log('load', `${p.response.status} ${p.response.mimeType} ${decodeURIComponent(p.response.url.split('/').pop())}`);
      break;
    case 'Network.loadingFailed':
      if (!p.canceled) log('fail', `${p.errorText} ${urls.get(p.requestId) || ''}`);
      break;
    case 'Runtime.exceptionThrown': log('exc', JSON.stringify(p.exceptionDetails).slice(0, 400)); break;
    case 'Runtime.consoleAPICalled':
      if (p.type === 'error' || p.type === 'warning') log('console', p.args.map(a => a.value ?? a.description).join(' ').slice(0, 400));
      break;
  }
};
await new Promise(r => ws.onopen = r);
await send('Network.enable');
await send('Runtime.enable');
await send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 720, deviceScaleFactor: 1, mobile: false });
fs.writeFileSync('' + DIR + '/ready', '1');
for (;;) {
  for (const f of fs.readdirSync('' + DIR + '').filter(f => f.startsWith('req-'))) {
    const name = f.slice(4); fs.unlinkSync('' + DIR + '/' + f);
    if (name === 'quit') { process.exit(0); }
    if (name.startsWith('media-')) {
      const r = await send('Runtime.evaluate', { returnByValue: true, expression: `JSON.stringify([...document.querySelectorAll('video,audio,img')].map(e => ({
        tag: e.tagName.toLowerCase(), src: decodeURIComponent((e.currentSrc || e.src || '').split('/').pop()).slice(0, 80),
        ready: e.readyState, paused: e.paused, time: e.currentTime, duration: e.duration, error: e.error && e.error.code,
        w: e.videoWidth ?? e.naturalWidth, h: e.videoHeight ?? e.naturalHeight, complete: e.complete })))` });
      log('snap', (r && r.result && r.result.value) || '[]');
      fs.writeFileSync(DIR + '/' + name + '.txt', '');
      continue;
    }
    if (name.startsWith('text-')) {
      // The visible board text, for checks like "the answer is shown"
      const r = await send('Runtime.evaluate', { expression: process.env.VS_TEXT_EXPR || "[...document.querySelectorAll('.tableCaptionContent, .tableContent')].map(e => e.innerText).join(' | ')", returnByValue: true });
      fs.writeFileSync(DIR + '/' + name + '.txt', (r && r.result && r.result.value) || '');
      continue;
    }
    const shot = await send('Page.captureScreenshot', { format: 'png' });
    fs.writeFileSync(DIR + '/' + name + '.png', Buffer.from(shot.data, 'base64'));
  }
  await new Promise(r => setTimeout(r, 100));
}
