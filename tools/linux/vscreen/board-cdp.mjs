// Opens the board URL in headless Chromium (CDP). For each file $VS_DIR/req-<name> it writes $VS_DIR/<name>.png; req-quit exits.
const DIR = process.env.VS_DIR; const PORT = process.env.VS_CDP_PORT;
import fs from 'node:fs';
const url = fs.readFileSync(DIR + '/url', 'utf8').trim();
const ver = await (await fetch('http://127.0.0.1:' + PORT + '/json/list')).json();
const page = ver.find(t => t.type === 'page');
const ws = new WebSocket(page.webSocketDebuggerUrl);
let id = 0; const wait = new Map();
const send = (method, params = {}) => new Promise(r => { const i = ++id; wait.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
ws.onmessage = e => { const m = JSON.parse(e.data); if (m.id && wait.has(m.id)) { wait.get(m.id)(m.result); wait.delete(m.id); } };
await new Promise(r => ws.onopen = r);
await send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 720, deviceScaleFactor: 1, mobile: false });
await send('Page.navigate', { url });
fs.writeFileSync('' + DIR + '/ready', '1');
for (;;) {
  for (const f of fs.readdirSync('' + DIR + '').filter(f => f.startsWith('req-'))) {
    const name = f.slice(4); fs.unlinkSync('' + DIR + '/' + f);
    if (name === 'quit') { process.exit(0); }
    const shot = await send('Page.captureScreenshot', { format: 'png' });
    fs.writeFileSync(DIR + '/' + name + '.png', Buffer.from(shot.data, 'base64'));
  }
  await new Promise(r => setTimeout(r, 100));
}
