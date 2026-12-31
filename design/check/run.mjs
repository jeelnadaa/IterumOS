// SPDX-License-Identifier: GPL-3.0-or-later
// Opens the design prototype in a real browser and measures it. See design/README.md.
import { spawn } from 'node:child_process'; import fs from 'node:fs'; import os from 'node:os'; import path from 'node:path'; import { fileURLToPath, pathToFileURL } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url)), js = fs.readFileSync(path.join(here, 'measure.js'), 'utf8');
const url = pathToFileURL(path.join(here, '../prototype/index.html')).href;
const places = [process.env.CHROME, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'];
const exe = places.find((f) => f && fs.existsSync(f)); if (!exe) { console.error('No Chrome, Chromium or Edge found. Name it in the variable CHROME.'); process.exit(2); }
const chrome = spawn(exe, ['--headless=new', '--remote-debugging-port=9334', '--no-sandbox', `--user-data-dir=${fs.mkdtempSync(path.join(os.tmpdir(), 'design-'))}`, '--allow-file-access-from-files', 'about:blank'], { stdio: 'ignore' });
const sleep = (t) => new Promise((r) => setTimeout(r, t)); let tab, errors = 0;
for (let i = 0; i < 100 && !tab; i++) { try { tab = (await (await fetch('http://127.0.0.1:9334/json')).json()).find((x) => x.type === 'page'); } catch { /* still starting */ } await sleep(150); }
if (!tab) { console.error('The browser did not start.'); chrome.kill(); process.exit(2); }
const ws = new WebSocket(tab.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r)); let id = 0; const waiting = {};
ws.onmessage = (e) => { const m = JSON.parse(e.data); waiting[m.id]?.(m); if (m.method === 'Runtime.exceptionThrown') { errors++; console.log('Script error:', m.params.exceptionDetails.exception?.description?.slice(0, 300)); } };
const send = (method, params = {}) => new Promise((r) => { waiting[++id] = r; ws.send(JSON.stringify({ id, method, params })); });
const ev = async (x) => { const r = await send('Runtime.evaluate', { expression: x, awaitPromise: true }); if (r.result.exceptionDetails) { errors++; console.log('Script error in', x.slice(0, 60), r.result.exceptionDetails.exception?.description?.slice(0, 200)); } return r.result.result?.value; };
await send('Runtime.enable'); await send('Emulation.setDeviceMetricsOverride',{width:1440,height:1010,deviceScaleFactor:1,mobile:false}); await send('Page.navigate',{url}); await sleep(3000); await ev('calm(true)'); let bad=0; const seen=new Set();
const look=async(n)=>{const r=await ev(js); for(const l of (r||'').split('\n').filter(Boolean)){const key=l; if(!seen.has(key)){seen.add(key);console.log(`[${n}] ${l}`);bad++}}};
for(const d of ['windows','mac','iterum']) { await ev(`setDesign("${d}")`); await sleep(400);
 for(const s of ['start','search','quick','notes','switcher']){await ev(`shut()`);await sleep(250);await ev(`run("${s}")`);await sleep(600);await look(d+' '+s)}
 await ev('shut();run("toast")');await sleep(400);await look(d+' toast');
 for(const a of ['files','settings','terminal','tasks','store','web','music']) for(const [w,h] of [[0,0],[1330,860],[720,500],[660,500],[580,480],[520,420],[440,400],[380,260]]){await ev(`S.wins.slice().forEach(closeWin)`);await sleep(200);await ev(`openApp("${a}");${w?`S.wins[0].w=${w};S.wins[0].h=${h};place(S.wins[0],false)`:''}`);await sleep(350);await look(`${d} ${a} ${w||'usual'}`)}
 for(const [w,h] of [[900,580],[560,460],[380,400]]){await ev(`S.wins.slice().forEach(closeWin)`);await sleep(200);await ev(`openApp('settings');S.wins[0].w=${w};S.wins[0].h=${h};place(S.wins[0],false)`);await sleep(500);for(const p of await ev('Object.keys(PAGES).join()').then(x=>x.split(','))){await ev(`$('[data-side="${p}"]').click()`);await sleep(90);await look(`${d} settings ${p} ${w}`)}}
 await ev('run("lock")');await sleep(400);await look(d+' lock');await ev('$("#lock").remove();stage.classList.remove("locked");run("first")');await sleep(500);await look(d+' first');await ev('$("#first").remove();stage.classList.remove("locked")') }
console.log(bad ? `${bad} faults` : 'All text fits, and nothing covers anything else.');
ws.close(); chrome.kill(); process.exit(bad || errors ? 1 : 0);
