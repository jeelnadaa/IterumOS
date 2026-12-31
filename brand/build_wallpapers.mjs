// SPDX-License-Identifier: GPL-3.0-or-later
// Draws the wallpapers into brand/wallpapers, each light and dark, in 3840 x 2400.
// Everything is made by design/prototype/walls.js, so there is no other source or licence.
//
// Run:  node brand/build_wallpapers.mjs        (needs Chrome, Chromium or Edge)
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const walls = pathToFileURL(path.join(here, '../design/prototype/walls.js')).href;
const places = [process.env.CHROME, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/google-chrome', '/usr/bin/chromium'];
const exe = places.find((f) => f && fs.existsSync(f));
if (!exe) { console.error('No Chrome, Chromium or Edge found. Name it in the variable CHROME.'); process.exit(2); }
const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'wallpapers-'));
fs.writeFileSync(path.join(folder, 'x.html'), `<script src="${walls}"></script>`);
const chrome = spawn(exe, ['--headless=new', '--remote-debugging-port=9336', `--user-data-dir=${folder}/profile`, '--allow-file-access-from-files', 'about:blank'], { stdio: 'ignore' });
const sleep = (t) => new Promise((r) => setTimeout(r, t));
let tab;
for (let i = 0; i < 100 && !tab; i++) { try { tab = (await (await fetch('http://127.0.0.1:9336/json')).json()).find((x) => x.type === 'page'); } catch { /* still starting */ } await sleep(150); }
const ws = new WebSocket(tab.webSocketDebuggerUrl);
await new Promise((r) => (ws.onopen = r));
let id = 0; const waiting = {};
ws.onmessage = (e) => { const m = JSON.parse(e.data); waiting[m.id]?.(m); };
const send = (method, params = {}) => new Promise((r) => { waiting[++id] = r; ws.send(JSON.stringify({ id, method, params })); });
const ev = async (expression) => (await send('Runtime.evaluate', { expression })).result.result.value;
await send('Page.navigate', { url: pathToFileURL(path.join(folder, 'x.html')).href });
await sleep(1200);
for (const k of JSON.parse(await ev('JSON.stringify(Object.keys(PAPERS))'))) for (const look of ['dark', 'light']) {
  const data = await ev(`paper('${k}', ${look === 'light'}, 3840, 2400).toDataURL('image/jpeg', .9)`);
  fs.writeFileSync(path.join(here, 'wallpapers', `${k}-${look}.jpg`), Buffer.from(data.split(',')[1], 'base64'));
  console.log(`${k}-${look}.jpg`);
}
ws.close(); chrome.kill();
