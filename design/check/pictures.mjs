// SPDX-License-Identifier: GPL-3.0-or-later
// Photographs the prototype for tests/desktop/test_pictures.py, which compares the OS with it. See design/README.md.
//   node design/check/pictures.mjs [FOLDER]
import { spawn } from 'node:child_process'; import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path'; import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url)), out = process.argv[2] || path.join(here, '../../tests/desktop/pictures');
const places = [process.env.CHROME, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'];
const exe = places.find((f) => f && fs.existsSync(f)); if (!exe) { console.error('No Chrome, Chromium or Edge found. Name it in the variable CHROME.'); process.exit(2); }
const [W, H] = [1440, 900], sleep = (t) => new Promise((r) => setTimeout(r, t));
const chrome = spawn(exe, ['--headless=new', '--remote-debugging-port=9335', '--no-sandbox', `--user-data-dir=${fs.mkdtempSync(path.join(os.tmpdir(), 'design-'))}`, `--window-size=${W},${H}`, '--hide-scrollbars', '--allow-file-access-from-files', 'about:blank'], { stdio: 'ignore' });
let tab, errors = 0, id = 0; const waiting = {};
for (let i = 0; i < 100 && !tab; i++) { try { tab = (await (await fetch('http://127.0.0.1:9335/json')).json()).find((x) => x.type === 'page'); } catch { /* still starting */ } await sleep(150); }
if (!tab) { console.error('The browser did not start.'); chrome.kill(); process.exit(2); }
const ws = new WebSocket(tab.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
ws.onmessage = (e) => { const m = JSON.parse(e.data); waiting[m.id]?.(m); };
const send = (method, params = {}) => new Promise((r) => { waiting[++id] = r; ws.send(JSON.stringify({ id, method, params })); });
const run = async (x) => { const r = await send('Runtime.evaluate', { expression: x, awaitPromise: true }); if (r.result.exceptionDetails) { errors++; console.log('Script error in', x.slice(0, 80), r.result.exceptionDetails.exception?.description?.slice(0, 200)); } };
await send('Runtime.enable'); await send('Page.enable');
await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false });
await send('Page.navigate', { url: pathToFileURL(path.join(here, '../prototype/index.html')).href }); await sleep(3000);
await run("document.querySelector('#bench').style.display='none'; fit()");

const empty = "shut(); S.wins.forEach(w => w.el.remove()); S.wins = []; document.querySelectorAll('.toast').forEach(t => t.remove()); refresh();";
const program = (a) => `${empty} openApp('${a}'); Object.assign(S.wins[0], { x: 240, y: 120 }); place(S.wins[0], false); focus(S.wins[0])`;
const scenes = { desk: empty, start: `${empty} run('start')`, quick: `${empty} run('quick')`, notes: `${empty} run('notes')`, search: `${empty} run('search')`, files: program('files'), settings: program('settings'), tasks: program('tasks'), lock: `${empty} lock()` };
fs.mkdirSync(out, { recursive: true });
for (const d of ['windows', 'mac', 'iterum']) {
  await run(`${empty} setDesign('${d}')`); await sleep(1600);
  for (const [name, js] of Object.entries(scenes)) {
    await run(js); await sleep(1300);
    // A quarter of the size is enough to compare, and keeps the repository small.
    const r = await send('Page.captureScreenshot', { format: 'jpeg', quality: 85, clip: { x: 0, y: 0, width: W, height: H, scale: 0.25 } });
    fs.writeFileSync(path.join(out, `${d}-${name}.jpg`), Buffer.from(r.result.data, 'base64'));
  }
  await run("document.querySelector('#lock').remove(); stage.classList.remove('locked')"); await sleep(400);
}
ws.close(); chrome.kill(); process.exit(errors ? 1 : 0);
