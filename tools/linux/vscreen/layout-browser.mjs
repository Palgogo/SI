// Exercise the actual offline webtable bundle and stylesheet at TV and preview sizes.
// This is an isolated message-bridge test, not the full SImulator host scenario.
// Requires Node 22+, Chromium (CHROMIUM=/path/to/binary) and FFmpeg.
import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import fs from 'node:fs/promises';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

const board = fileURLToPath(new URL('../../../src/SImulator/SImulator/webtable/', import.meta.url));
const work = await fs.mkdtemp(path.join(os.tmpdir(), 'si-board-layout-'));
const out = process.env.VSCREEN_LAYOUT_OUT;
const shot = async (send, name) => {
    if (!out) return;
    await fs.mkdir(out, { recursive: true });
    const result = await send('Page.captureScreenshot', { format: 'png' });
    await fs.writeFile(path.join(out, `${name}.png`), Buffer.from(result.data, 'base64'));
};
// A deliberately small landscape asset, plus a silent synthetic video: no downloaded media.
const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="320" height="180" viewBox="0 0 320 180"><rect width="320" height="180" fill="#164c71"/><rect x="12" y="12" width="296" height="156" rx="8" fill="#f2ab4b"/><path d="M16 150 L130 45 L214 115 L250 75 L304 150Z" fill="#254b69"/><circle cx="256" cy="42" r="18" fill="#fff1aa"/></svg>';
const video = path.join(work, 'landscape.webm');
execFileSync('ffmpeg', ['-hide_banner', '-loglevel', 'error', '-f', 'lavfi', '-i', 'testsrc2=size=320x180:rate=10', '-t', '6', '-c:v', 'libvpx', '-an', video]);
const mime = { '.js': 'application/javascript', '.css': 'text/css', '.html': 'text/html', '.png': 'image/png', '.jpg': 'image/jpeg', '.ttf': 'font/ttf', '.woff': 'font/woff' };
const server = http.createServer(async (req, res) => {
    const pathname = new URL(req.url, 'http://localhost').pathname;
    if (pathname === '/landscape.svg') { res.setHeader('Content-Type', 'image/svg+xml'); res.end(svg); return; }
    if (pathname === '/landscape.webm') { res.setHeader('Content-Type', 'video/webm'); res.end(await fs.readFile(video)); return; }
    const name = pathname === '/' ? 'index.html' : pathname.slice(1);
    if (path.basename(name) !== name) { res.writeHead(404).end(); return; }
    try {
        const bytes = await fs.readFile(path.join(board, name));
        res.setHeader('Content-Type', mime[path.extname(name)] || 'application/octet-stream');
        res.end(bytes);
    } catch { res.writeHead(404).end(); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
const url = `http://127.0.0.1:${server.address().port}/`;
const profile = path.join(work, 'chromium');
const args = ['--headless', '--no-first-run', '--disable-dev-shm-usage', '--autoplay-policy=no-user-gesture-required', '--remote-debugging-port=0', `--user-data-dir=${profile}`, 'about:blank'];
if (process.env.CI || process.env.CHROMIUM_NO_SANDBOX) args.unshift('--no-sandbox');
const child = spawn(process.env.CHROMIUM || 'chromium', args, { stdio: 'ignore' });
let ws;
try {
    let port;
    for (let i = 0; i < 80; i++) {
        const data = await fs.readFile(path.join(profile, 'DevToolsActivePort'), 'utf8').catch(() => '');
        if (data) { port = data.split('\n')[0]; break; }
        if (child.exitCode !== null) throw new Error(`Chromium exited: ${child.exitCode}`);
        await sleep(250);
    }
    assert(port, 'Chromium DevTools port not available');
    const pages = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
    const tab = pages.find(t => t.type === 'page');
    ws = new WebSocket(tab.webSocketDebuggerUrl);
    await new Promise((resolve, reject) => { ws.onopen = resolve; ws.onerror = reject; });
    let id = 0;
    const pending = new Map();
    ws.onmessage = event => {
        const m = JSON.parse(event.data);
        if (!pending.has(m.id)) return;
        const { resolve, reject } = pending.get(m.id); pending.delete(m.id);
        if (m.error) reject(new Error(m.error.message)); else resolve(m.result);
    };
    const send = (method, params = {}) => new Promise((resolve, reject) => {
        pending.set(++id, { resolve, reject }); ws.send(JSON.stringify({ id, method, params }));
    });
    const evaluate = async expression => {
        const result = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
        if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description || result.exceptionDetails.text);
        return result.result.value;
    };
    const waitFor = async (expression, description) => {
        for (let i = 0; i < 80; i++) {
            if (await evaluate(expression)) return;
            await sleep(150);
        }
        throw new Error(`Timeout: ${description}`);
    };
    await send('Page.enable');
    await send('Page.addScriptToEvaluateOnNewDocument', { source: `
        window.__boardListeners=[]; window.__boardMessages=[]; window.chrome=window.chrome||{};
        window.chrome.webview={addEventListener:(type,fn)=>{if(type==='message')window.__boardListeners.push(fn)},postMessage:m=>window.__boardMessages.push(m)};
        window.sendBoard=m=>window.__boardListeners.forEach(fn=>fn({data:m}));
    ` });
    const message = (type, fields = {}) => evaluate(`window.sendBoard(${JSON.stringify({ type, ...fields })})`);
    const viewport = (width, height) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    const open = async (w, h) => {
        await viewport(w, h);
        await send('Page.navigate', { url });
        await waitFor("window.__boardMessages?.some(m=>m.type==='loaded')", 'board loaded');
        await message('playersVisibilityChanged', { isVisible: false });
        await message('setAppSound', { isEnabled: false });
    };
    const choices = async (n, screenContent) => {
        await message('answerOptionsLayout', { questionHasScreenContent: screenContent, typeNames: Array(n).fill('text') });
        await message('askAnswer');
        for (let i = 0; i < n; i++) await message('answerOption', { index: i, label: String.fromCharCode(65 + i), contentType: 'text', contentValue: ['Apple', 'Basil', 'A longer answer that needs wrapping', 'Date', 'Elderberry'][i] });
        await message('content', { placement: 'screen', content: [{ type: 'text', value: 'Which answer is correct?' }] });
        await waitFor(`document.querySelectorAll('.answerOption').length===${n}`, 'answer options visible');
        await sleep(600);
    };
    const geometry = () => evaluate(`(() => {
        const rect = e => {const r=e.getBoundingClientRect();return {x:r.x,y:r.y,w:r.width,h:r.height};};
        const layout=document.querySelector('.optionsLayout,.optionsLayoutStacked'), content=document.querySelector('.layout__content'), options=document.querySelector('.layout__options');
        return {className:layout.className,layout:rect(layout),content:rect(content),options:rect(options),cards:[...document.querySelectorAll('.answerOption')].map(e=>({...rect(e),state:e.className,text:e.innerText})),display:getComputedStyle(layout).display};
    })()`);
    const check = async (name, minShare, maxShare, stacked) => {
        const g = await geometry();
        assert.equal(g.display, 'grid');
        if (stacked !== null) assert.equal(g.className, stacked ? 'optionsLayoutStacked' : 'optionsLayout');
        assert(g.content.x + g.content.w <= g.options.x + 1, 'content and choices must not overlap');
        assert(Math.abs(g.content.y - g.options.y) < 2 && Math.abs(g.content.h - g.options.h) < 2, 'options must be at the right, not underneath');
        const share = g.content.w / g.layout.w;
        assert(share >= minShare && share <= maxShare, `media share: ${share}`);
        assert.equal(g.cards.length, 4);
        for (let i = 0; i < 4; i++) {
            assert(g.cards[i].w > 0 && g.cards[i].h > 0 && g.cards[i].text.includes(String.fromCharCode(65 + i)));
            if (i > 0) assert(g.cards[i].y >= g.cards[i - 1].y + g.cards[i - 1].h, 'options must form one vertical column');
        }
        console.log(`${name}: ${g.content.w.toFixed(1)}x${g.content.h.toFixed(1)} content, ${g.options.w.toFixed(1)}x${g.options.h.toFixed(1)} options`);
        await shot(send, name);
    };
    const reveal = async () => {
        await message('contentState', { placement: 'screen', layoutId: 1, itemState: 3 });
        await waitFor("document.querySelectorAll('.answerOption')[0]?.classList.contains('wrong')", 'wrong answer red');
        assert.equal(await evaluate("document.querySelector('.answerOption.right')===null"), true, 'wrong selection must not reveal the right option');
        await message('contentState', { placement: 'screen', layoutId: 2, itemState: 2 });
        await message('rightAnswerStart', { answer: 'B' });
        await message('content', { placement: 'screen', content: [{ type: 'image', value: `${url}landscape.svg` }] });
        await waitFor("document.querySelector('.layout__content .inGameImg')?.naturalWidth===320", 'authored answer image loaded');
        await sleep(600);
        assert.equal(await evaluate("document.querySelectorAll('.answerOption')[0].classList.contains('wrong')&&document.querySelectorAll('.answerOption')[1].classList.contains('right')"), true);
        const image = await evaluate(`(() => {const e=document.querySelector('.layout__content .inGameImg'), r=e.getBoundingClientRect(), parent=document.querySelector('.layout__content').getBoundingClientRect();return {w:r.width,h:r.height,parentW:parent.width,parentH:parent.height,fit:getComputedStyle(e).objectFit}})()`);
        assert.equal(image.fit, 'contain');
        assert(image.w >= image.parentW - 2 && image.h >= image.parentH - 2, 'image element must fill its available panel without cropping');
    };
    await open(1920, 1080); await choices(4, true); await reveal(); await check('tv-image-reveal', .74, .76, false);
    await viewport(1280, 720); await sleep(600); await check('hd-image-reveal', .74, .76, false);
    // Resizing below the web client's 800px breakpoint must preserve the option position
    // and reveal, whether or not its width state has been updated yet.
    await viewport(720, 405); await sleep(600); await check('small-image-reveal', .64, .66, null);
    await viewport(1920, 1080); await sleep(600); await check('tv-resized-image-reveal', .74, .76, false);
    // Opening directly in a small viewport also exercises the compact column.
    await open(720, 405); await choices(4, true); await reveal(); await check('small-open-image-reveal', .64, .66, true);
    await viewport(1920, 1080); await sleep(600);
    // Simulate the other path to stacked mode (a protocol layout without question-screen content).
    await message('questionEnd'); await choices(4, false); await reveal(); await check('forced-stacked-image-reveal', .74, .76, true);
    await message('content', { placement: 'screen', content: [{ type: 'video', value: `${url}landscape.webm` }] });
    await waitFor("document.querySelector('.layout__content video')?.readyState>=2", 'answer video loaded');
    await check('forced-stacked-video-reveal', .74, .76, true);
    const videoFit = await evaluate(`(() => {const e=document.querySelector('.layout__content video'), r=e.getBoundingClientRect(), p=document.querySelector('.layout__content').getBoundingClientRect();return {w:r.width,h:r.height,pw:p.width,ph:p.height,fit:getComputedStyle(e).objectFit}})()`);
    assert.equal(videoFit.fit, 'contain');
    assert(videoFit.w >= videoFit.pw - 2 && videoFit.h >= videoFit.ph - 2);
    await message('questionEnd'); await message('content', { placement: 'screen', content: [{ type: 'image', value: `${url}landscape.svg` }] });
    await waitFor("document.querySelector('.inGameImg')?.naturalWidth===320", 'ordinary question image');
    assert.equal(await evaluate("!document.querySelector('.layout__options')"), true, 'ordinary question must not reserve an option column');
    await shot(send, 'ordinary-image');
    await message('questionEnd'); await choices(5, false);
    assert.equal((await geometry()).display, 'flex', 'other option counts keep the existing stacked layout');
    await shot(send, 'five-choices');
    console.log('Board layout checks passed');
} finally {
    ws?.close();
    child.kill();
    await new Promise(resolve => { if (child.exitCode !== null || child.signalCode !== null) resolve(); else child.once('exit', resolve); });
    await new Promise(resolve => server.close(resolve));
    await fs.rm(work, { recursive: true, force: true });
}
