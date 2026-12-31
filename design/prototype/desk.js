// SPDX-License-Identifier: GPL-3.0-or-later
// The desktop: windows, panels and what they do.
const $ = (q, r = document) => r.querySelector(q), $$ = (q, r = document) => [...r.querySelectorAll(q)];
const stage = $('#stage'), desk = $('#desk'), shell = $('#shell'), over = $('#over');
const S = { design: 'iterum', keys: 'iterum', scheme: 'dark', calm: matchMedia('(prefers-reduced-motion: reduce)').matches, wins: [], z: 10, ws: 1, tile: false, open: null, vol: 62, bright: 80, accent: '', mic: 45, own: '', walls: { windows: 'silk', mac: 'evening', iterum: 'cello' } };
const now = () => PAPERS[S.walls[S.design]];
const NAMES = { windows: 'Windows', mac: 'Mac', iterum: 'IterumOS' };
const DOCK = ['files', 'web', 'terminal', 'music', 'store', 'settings'];
const SPRING = 'linear(0,.006,.025 2.8%,.101 6.1%,.539 18.9%,.721 25.3%,.849 31.5%,.937 38.1%,.968 41.8%,.991 45.7%,1.006 50.1%,1.015 55%,1.017 63.9%,1.001)';
const BOUNCE = 'linear(0,.004,.016,.035,.063,.098,.141 13.6%,.25,.391,.563,.765,1,.891 40.9%,.848,.813,.785,.766,.754,.75,.754,.766,.785,.813,.848,.891 68.2%,1 72.7%,.973,.953,.941,.938,.941,.953,.973,1,.988,.984,.988,1)';
const ms = (n) => (S.calm ? Math.min(n, 120) : n);
let scale = 1;
// One look turns into another. Each design does it in its own way; starting another change ends the first.
let last = [720, 450];
addEventListener('pointerdown', (e) => { const r = $('#fit').getBoundingClientRect(); last = [Math.min(Math.max(e.clientX - r.left, 0), r.width), Math.min(Math.max(e.clientY - r.top, 0), r.height)]; }, true);
const TURN = {
  // Slanted panes of glass open side by side.
  windows(w, h) {
    const cuts = [0, .13, .2, .42, .5, .71, .78, 1], lean = h * .42, frame = (t) => { const p = []; cuts.slice(0, -1).forEach((c, i) => { const a = c * (w + lean), b = a + (cuts[i + 1] - c) * (w + lean) * t + (t === 1 ? 1 : 0); p.push(`${a}px 0px`, `${b}px 0px`, `${b - lean}px ${h}px`, `${a - lean}px ${h}px`, `${a}px 0px`); }); return `polygon(${p.join(',')})`; };
    return { keys: [{ clipPath: frame(0) }, { clipPath: frame(1) }], ms: 720, ease: 'cubic-bezier(.6,0,.1,1)' };
  },
  // A drop falls where you pressed and spreads.
  mac(w, h) { const [x, y] = last, r = Math.hypot(Math.max(x, w - x), Math.max(y, h - y)); return { keys: [{ clipPath: `circle(0px at ${x}px ${y}px)` }, { clipPath: `circle(${r * .3}px at ${x}px ${y}px)`, offset: .3 }, { clipPath: `circle(${r + 2}px at ${x}px ${y}px)` }], ms: 820, ease: 'cubic-bezier(.45,.05,.2,1)', old: [{ transform: 'none', filter: 'none' }, { transform: 'scale(1.05)', filter: 'brightness(.8)' }] }; },
  // The repeat sign crosses the screen: a thin bar runs ahead, the thick one brings the new look.
  iterum(w, h) { const thin = w * .018, gap = w * .03, f = (x) => `polygon(0px 0px,${x}px 0px,${x}px ${h}px,0px ${h}px,0px 0px,${x + gap}px 0px,${x + gap + thin}px 0px,${x + gap + thin}px ${h}px,${x + gap}px ${h}px,${x + gap}px 0px)`; return { keys: [{ clipPath: f(-gap - thin) }, { clipPath: f(w * .16), offset: .34 }, { clipPath: f(w * .2), offset: .48 }, { clipPath: f(w + 2) }], ms: 900, ease: 'cubic-bezier(.5,0,.2,1)', old: [{ transform: 'none' }, { transform: `translateX(${w * .05}px)` }] }; },
};
function soft(go, how = S.design) {
  if (!document.startViewTransition) return go();
  const t = document.startViewTransition(go); t.finished.catch(() => {});
  t.ready.then(() => {
    const r = $('#fit').getBoundingClientRect(), to = (part, keys, o) => document.documentElement.animate(keys, { ...o, fill: 'both', pseudoElement: `::view-transition-${part}(stage)` });
    if (S.calm) return to('new', [{ opacity: 0 }, { opacity: 1 }], { duration: 140 });
    const a = TURN[how](r.width, r.height); to('new', a.keys, { duration: a.ms, easing: a.ease }); if (a.old) to('old', a.old, { duration: a.ms, easing: a.ease });
  }).catch(() => {});
}

function fit() {
  scale = Math.min(innerWidth / 1440, (innerHeight - $('#bench').offsetHeight) / 900);
  stage.style.transform = `scale(${scale})`;
  $('#fit').style.height = 900 * scale + 'px'; $('#fit').style.width = 1440 * scale + 'px';
}
addEventListener('resize', fit);
const at = (e) => { const r = stage.getBoundingClientRect(); return [(e.clientX - r.left) / scale, (e.clientY - r.top) / scale]; };

// -- light that follows the pointer over glass
stage.addEventListener('pointermove', (e) => {
  const g = e.target.closest?.('.glass, .liquid');
  if (g) { const r = g.getBoundingClientRect(); g.style.setProperty('--mx', (e.clientX - r.left) / scale + 'px'); g.style.setProperty('--my', (e.clientY - r.top) / scale + 'px'); }
});
// -- a ring where something was pressed
stage.addEventListener('pointerdown', (e) => {
  const b = e.target.closest?.('button'); if (!b || S.calm) return;
  const r = b.getBoundingClientRect(), s = document.createElement('span'); s.className = 'tap';
  s.style.left = (e.clientX - r.left) / scale + 'px'; s.style.top = (e.clientY - r.top) / scale + 'px';
  if (getComputedStyle(b).position === 'static') b.style.position = 'relative';
  b.append(s); setTimeout(() => s.remove(), 600);
});

// -- windows
const area = () => ({ windows: { x: 0, y: 0, w: 1440, h: 828 }, mac: { x: 0, y: 32, w: 1440, h: 772 }, iterum: { x: 86, y: 10, w: 1344, h: 880 } })[S.design];
function controls(w) {
  const b = (k, n, i) => `<button class="wc ${k}" data-wc="${k}" aria-label="${n}">${ic(i)}</button>`;
  return S.design === 'mac' ? b('close', 'Close', 'close') + b('min', 'Minimize', 'min') + b('max', 'Zoom', 'plus') : b('min', 'Minimize', 'min') + b('max', 'Maximize', 'max') + b('close', 'Close', 'close');
}
function openApp(app, from) {
  const old = S.wins.find((w) => w.app === app);
  if (old) { if (old.min) restore(old); return focus(old); }
  const a = APPS[app], r = area(), n = S.wins.length;
  const w = { app, x: r.x + Math.max(20, (r.w - a.w) / 2 + ((n * 67) % 260) - 130), y: r.y + Math.max(12, (r.h - a.h) / 2 + ((n * 41) % 110) - 60), w: a.w, h: a.h, ws: S.ws };
  const el = w.el = document.createElement('section');
  el.className = `win app-${app}`; el.setAttribute('aria-label', a.name); el.innerHTML = `<div class="edge"></div><div class="pane glass"><header class="cap"><div class="wcs">${controls(w)}</div><span class="cap-t">${a.name}</span></header><div class="body">${VIEW[app]()}</div></div><i class="grip"></i>`;
  desk.append(el); S.wins.push(w); wire(w); focus(w); place(w, false);
  const b = from?.getBoundingClientRect?.(), s = stage.getBoundingClientRect();
  const dx = b ? (b.left + b.width / 2 - s.left) / scale - (w.x + w.w / 2) : 0, dy = b ? (b.top + b.height / 2 - s.top) / scale - (w.y + w.h / 2) : 40;
  const k = S.calm ? [{ opacity: 0 }, { opacity: 1 }] : { windows: [{ opacity: 0, transform: 'scale(.86) translateY(26px)' }, { opacity: 1, transform: 'none' }], mac: [{ opacity: 0, transform: `translate(${dx}px,${dy}px) scale(.06)`, filter: 'blur(6px)' }, { opacity: 1, transform: 'none', filter: 'none' }], iterum: [{ transform: 'translateX(-170px)', clipPath: 'inset(-60px 100% -60px -60px)' }, { transform: 'none', clipPath: 'inset(-60px -60px -60px -60px)' }] }[S.design];
  el.animate(k, { duration: ms({ windows: 380, mac: 520, iterum: 460 }[S.design]), easing: S.calm ? 'ease-out' : S.design !== 'mac' ? 'cubic-bezier(.1,.9,.2,1)' : SPRING });
  if (S.tile) retile(); refresh();
}
function place(w, move = true) {
  const s = w.el.style; w.el.classList.toggle('moving', move && !S.calm);
  s.left = w.x + 'px'; s.top = w.y + 'px'; s.width = w.w + 'px'; s.height = w.h + 'px'; $('.term pre', w.el)?.scrollTo(0, 1e5);
}
function focus(w) {
  S.wins.forEach((o) => o.el.classList.remove('active')); if (!w) return refresh();
  w.el.classList.add('active'); w.el.style.zIndex = ++S.z; w.used = S.z; refresh();
}
const top1 = () => S.wins.filter((w) => !w.min && w.ws === S.ws).sort((a, b) => b.used - a.used)[0];
function iconOf(app) { return $(`[data-app="${app}"]`, shell); }
function fly(w, out) {
  const b = iconOf(w.app)?.getBoundingClientRect(), s = stage.getBoundingClientRect();
  const tx = b ? (b.left + b.width / 2 - s.left) / scale - (w.x + w.w / 2) : 0, ty = b ? (b.top + b.height / 2 - s.top) / scale - (w.y + w.h / 2) : 420;
  const end = `translate(${tx}px,${ty}px)`;
  const k = S.calm ? [{ opacity: 1 }, { opacity: 0 }] : S.design === 'mac'
    ? [{ transform: 'none', clipPath: 'polygon(0 0,100% 0,100% 50%,100% 100%,0 100%,0 50%)', opacity: 1 }, { transform: `translate(${tx * .22}px,${ty * .34}px) scale(.82,.94)`, clipPath: 'polygon(0 0,100% 0,82% 50%,56% 100%,44% 100%,18% 50%)', opacity: 1, offset: .42 }, { transform: `${end} scale(.05,.09)`, clipPath: 'polygon(30% 0,70% 0,60% 50%,54% 100%,46% 100%,40% 50%)', opacity: .35 }]
    : S.design === 'windows' ? [{ transform: 'none', opacity: 1 }, { transform: `${end} scale(.08)`, opacity: 0 }]
      : [{ transform: 'none', opacity: 1 }, { transform: `translate(${tx * .55}px,${ty * .8}px) scale(.34)`, opacity: 1, offset: .62 }, { transform: `${end} scale(.05)`, opacity: 0 }];
  return w.el.animate(out ? k : k.slice().reverse().map(({ offset, ...f }) => (offset ? { ...f, offset: 1 - offset } : f)), { duration: ms({ windows: 300, mac: 620, iterum: 380 }[S.design]), easing: S.design === 'windows' ? 'cubic-bezier(.3,0,.1,1)' : 'cubic-bezier(.5,0,.15,1)', fill: out ? 'forwards' : 'none' });
}
function minimize(w) { w.min = true; const a = fly(w, true); a.onfinish = () => { if (w.min) w.el.style.display = 'none'; a.cancel(); }; focus(top1()); if (S.tile) retile(); refresh(); }
function restore(w) { w.min = false; w.el.style.display = ''; fly(w, false); focus(w); if (S.tile) retile(); }
function closeWin(w) {
  S.wins = S.wins.filter((o) => o !== w);
  const k = S.calm ? [{ opacity: 1 }, { opacity: 0 }] : S.design === 'iterum' ? [{ transform: 'none', clipPath: 'inset(-60px -60px -60px -60px)' }, { transform: 'translateX(-90px)', clipPath: 'inset(-60px 100% -60px -60px)' }] : [{ transform: 'none', opacity: 1 }, { transform: 'scale(.92)', opacity: 0 }];
  w.el.animate(k, { duration: ms(S.design === 'iterum' ? 220 : 170), easing: 'ease-in', fill: 'forwards' }).onfinish = () => w.el.remove();
  focus(top1()); if (S.tile) retile(); refresh();
}
function maximize(w) {
  const r = area();
  if (w.old) { Object.assign(w, w.old); w.old = null; } else { w.old = { x: w.x, y: w.y, w: w.w, h: w.h }; const g = S.design === 'windows' ? 0 : S.design === 'mac' ? 6 : 10; Object.assign(w, { x: r.x + g, y: r.y + g, w: r.w - g * 2, h: r.h - g * 2 }); }
  w.el.classList.toggle('maxed', !!w.old); place(w);
}
function snapZone(x, y) {
  const r = area(), g = S.design === 'windows' ? 0 : 10, hw = r.w / 2, hh = r.h / 2;
  const z = (a, b, c, d) => ({ x: r.x + a + g, y: r.y + b + g, w: c - g * 2, h: d - g * 2 });
  if (y < r.y + 8 && x > r.x + 180 && x < 1240) return z(0, 0, r.w, r.h);
  if (x < r.x + 14) return y < r.y + 120 ? z(0, 0, hw, hh) : y > r.y + r.h - 120 ? z(0, hh, hw, hh) : z(0, 0, hw, r.h);
  if (x > r.x + r.w - 14) return y < r.y + 120 ? z(hw, 0, hw, hh) : y > r.y + r.h - 120 ? z(hw, hh, hw, hh) : z(hw, 0, hw, r.h);
}
function retile() {
  const r = area(), g = S.design === 'windows' ? 8 : 12, l = S.wins.filter((w) => !w.min && w.ws === S.ws);
  const cut = (list, x, y, w, h, side) => {
    if (!list.length) return; const [a, ...rest] = list; a.free = a.free || { x: a.x, y: a.y, w: a.w, h: a.h };
    if (!rest.length) return void (Object.assign(a, { x: x + g / 2, y: y + g / 2, w: w - g, h: h - g }), place(a));
    if (side) { Object.assign(a, { x: x + g / 2, y: y + g / 2, w: w / 2 - g, h: h - g }); place(a); cut(rest, x + w / 2, y, w / 2, h, false); } else { Object.assign(a, { x: x + g / 2, y: y + g / 2, w: w - g, h: h / 2 - g }); place(a); cut(rest, x, y + h / 2, w, h / 2, true); }
  };
  cut(l, r.x + g / 2, r.y + g / 2, r.w - g, r.h - g, true);
}
function setTile(on) {
  S.tile = on; stage.classList.toggle('tiled', on);
  if (on) retile(); else S.wins.forEach((w) => { if (w.free) { Object.assign(w, w.free); w.free = null; place(w); } });
  $$('[data-tile]').forEach((b) => { b.classList.toggle('on', on); b.setAttribute('aria-checked', on); }); refresh();
}

function drag(e, move, up) {
  const m = (v) => move(...at(v), v), u = (v) => { removeEventListener('pointermove', m); removeEventListener('pointerup', u); stage.classList.remove('dragging'); up?.(...at(v)); };
  stage.classList.add('dragging'); addEventListener('pointermove', m); addEventListener('pointerup', u);
}
function wire(w) {
  const el = w.el;
  el.addEventListener('pointerdown', () => { if (!el.classList.contains('active')) focus(w); shut(); });
  const grab = (e) => {
    if (e.target.closest('button,input,label,a,canvas,.file')) return;
    const [sx, sy] = at(e), ox = w.x, oy = w.y; let zone, moved = false;
    drag(e, (x, y) => {
      if (!moved && Math.hypot(x - sx, y - sy) < 4) return; moved = true;
      if (w.old) { const f = (sx - w.x) / w.w; Object.assign(w, { w: w.old.w, h: w.old.h }); w.old = null; el.classList.remove('maxed'); w.dx = -(f * w.w); w.dy = -20; }
      w.x = w.dx != null ? x + w.dx : ox + x - sx; w.y = Math.max(area().y - 4, w.dy != null ? y + w.dy : oy + y - sy); place(w, false);
      zone = snapZone(x, y); const g = $('#ghost'); g.classList.toggle('on', !!zone); if (zone) Object.assign(g.style, { left: zone.x + 'px', top: zone.y + 'px', width: zone.w + 'px', height: zone.h + 'px' });
    }, () => { w.dx = w.dy = null; $('#ghost').classList.remove('on'); if (zone) { w.old = w.old || { x: ox, y: oy, w: w.w, h: w.h }; Object.assign(w, zone); place(w); } else if (S.tile && moved) retile(); });
  };
  $('.cap', el).addEventListener('pointerdown', grab); $$('.bar', el).forEach((b) => b.addEventListener('pointerdown', grab));
  $('.cap', el).addEventListener('dblclick', (e) => { if (!e.target.closest('button')) maximize(w); });
  $('.grip', el).addEventListener('pointerdown', (e) => { e.stopPropagation(); focus(w); const [sx, sy] = at(e), ow = w.w, oh = w.h; drag(e, (x, y) => { w.w = Math.max(380, ow + x - sx); w.h = Math.max(260, oh + y - sy); place(w, false); }); });
  el.addEventListener('click', (e) => {
    const b = e.target.closest('button'); if (!b) return;
    if (b.dataset.wc) return { close: closeWin, min: minimize, max: maximize }[b.dataset.wc](w);
    if (b.dataset.side) { $$('.s-item', el).forEach((s) => s.classList.toggle('on', s === b)); const h = $('.bar h2', el); if (h) h.textContent = b.dataset.side; if (w.app === 'settings') { const c = $('.scroll', el); c.innerHTML = PAGE(b.dataset.side); c.scrollTop = 0; c.animate([{ opacity: 0, transform: 'translateY(10px)' }, { opacity: 1, transform: 'none' }], { duration: ms(240), easing: 'ease-out' }); thumbs(el); marks(); } return; }
    if (b.dataset.file) { $$('.file', el).forEach((f) => f.classList.toggle('on', f === b)); const i = $('.info', el); i.innerHTML = VIEW.fileInfo(+b.dataset.file); i.animate([{ opacity: 0, transform: 'translateX(14px)' }, { opacity: 1, transform: 'none' }], { duration: ms(260), easing: 'ease-out' }); return; }
    if (b.closest('.views')) $$('button', b.parentNode).forEach((o) => o.classList.toggle('on', o === b));
    if (b.dataset.paper) return setPaper(b.dataset.paper);
    if (b.dataset.pick) return setDesign(b.dataset.pick);
    if (b.dataset.s) return setScheme(b.dataset.s === 'auto' ? 'dark' : b.dataset.s);
    if (b.dataset.k) return setKeys(b.dataset.k);
    if (b.dataset.accent) { S.own = b.dataset.accent; return soft(() => setAccent(S.own), 'mac'); }
    if ('tile' in b.dataset) return setTile(!S.tile);
    if (b.classList.contains('switch')) { const on = b.classList.toggle('on'); b.setAttribute('aria-checked', on); return; }
    if ('code' in b.dataset) { const on = el.classList.toggle('coding'); b.setAttribute('aria-pressed', on); return code(); }
    if (b.classList.contains('get')) return getApp(b);
    if ('play' in b.dataset) { b.innerHTML = ic(el.classList.toggle('still') ? 'play' : 'pause'); return; }
    if (b.classList.contains('danger')) { const r = $('.tr.on', el); if (r) { r.classList.add('gone'); setTimeout(() => r.remove(), ms(320)); toast('tasks', 'Browser ended', 'It gave back 1.4 GB of memory.'); } return; }
    if (b.classList.contains('tr')) $$('.tr', el).forEach((t) => t.classList.toggle('on', t === b));
  });
  el.addEventListener('input', ({ target: i }) => { if ('glass' in i.dataset) stage.style.setProperty('--clear', i.value / 100); else if ('corner' in i.dataset) stage.style.setProperty('--win-r', i.value + 'px'); else return; code(); });
  if (w.app === 'files') $('.info', el).innerHTML = VIEW.fileInfo(4);
  if (w.app === 'settings') { thumbs(el); marks(); code(); }
  if (w.app === 'music') cover($('[data-cover]', el));
}
function getApp(b) {
  if (b.dataset.on) return; b.dataset.on = 1; b.classList.add('busy'); b.innerHTML = '<svg viewBox="0 0 28 28"><circle cx="14" cy="14" r="11"/><circle cx="14" cy="14" r="11" class="p"/></svg>';
  setTimeout(() => { b.classList.remove('busy'); b.classList.add('done'); b.innerHTML = ic('check') + 'Open'; toast('store', 'Installed', 'Ready in the start menu.'); }, 1700);
}
function thumbs(el) {
  $$('[data-thumb]', el).forEach((c) => mini(c, paper(S.walls[c.dataset.thumb], S.scheme === 'light', 320, 200), c.dataset.thumb)); $$('[data-paper] canvas', el).forEach((c) => c.getContext('2d').drawImage(paper(c.parentNode.dataset.paper, S.scheme === 'light', 320, 200), 0, 0, c.width, c.height));
  const m = $('.mini', el); if (m) mini(m, $('#wall'), S.design);
}
function mini(c, wall, d) {
  const x = c.getContext('2d'), w = c.width, h = c.height, u = w / 160; x.drawImage(wall, 0, 0, w, h);
  const box = (a, b, e, f, r, col) => { x.fillStyle = col; x.beginPath(); x.roundRect(a * u, b * u, e * u, f * u, r * u); x.fill(); };
  const p = S.scheme === 'light' ? '#ffffffd8' : '#1b2028d8', q = S.scheme === 'light' ? '#ffffff' : '#e9eef5';
  box(26, 20, 78, 50, d === 'mac' ? 6 : 3, p); box(54, 32, 80, 50, d === 'mac' ? 6 : 3, p);
  if (d === 'mac') { ['#ff5f57', '#febc2e', '#28c840'].forEach((k, i) => box(59 + i * 6, 36, 3.6, 3.6, 1.8, k)); box(0, 0, 160, 7, 0, p); box(44, 86, 72, 11, 4, p); for (let i = 0; i < 6; i++) box(49 + i * 11, 88, 7, 7, 2, i ? q : S.accent); }
  if (d === 'windows') { box(6, 87, 148, 10, 4, p); for (let i = 0; i < 7; i++) box(54 + i * 8, 89.500, 5, 5, 1.4, i ? q : S.accent); }
  if (d === 'iterum') { const T = PAPERS[S.walls.iterum], f = (T[S.scheme]).frame; x.fillStyle = f; x.beginPath(); x.rect(0, 0, w, h); x.roundRect(10 * u, 2 * u, w - 12 * u, h - 4 * u, 4 * u); x.fill('evenodd'); box(12, 5, 1.4, 60, .7, '#ffffff70'); box(12, 5, 1.4, 30, .7, T.accent); for (let i = 0; i < 7; i++) box(2.6, 6 + i * 8, 5, 5, 1.2, T.icons[i % 4]); x.strokeStyle = T.accent; x.lineWidth = 1.4 * u; x.beginPath(); x.roundRect(54 * u, 32 * u, 80 * u, 50 * u, 4 * u); x.stroke(); }
}
function cover(c) {
  const x = c.getContext('2d'), f = (k, d) => { x.fillStyle = k; x.beginPath(); d(); x.fill(); };
  f('#d8482f', () => x.rect(0, 0, 600, 600)); f('#8f2418', () => x.rect(118, 0, 150, 600)); f('#f7e8d0', () => x.rect(60, 0, 150, 600)); f('#8f2418', () => x.rect(306, 0, 44, 600)); f('#f7e8d0', () => x.rect(272, 0, 44, 600));
  f('#8f2418', () => x.arc(484, 212, 84, 0, TAU)); f('#f7e8d0', () => x.arc(458, 192, 84, 0, TAU)); f('#8f2418', () => x.roundRect(400, 356, 168, 168, 14)); f('#1c5f6b', () => x.roundRect(374, 336, 168, 168, 14));
}
function code() {
  $$('.app-settings .code').forEach((c) => {
    const k = (n, v, s) => `    <b>${n}</b> ${s ? `<em>"${v}"</em>` : `<u>${v}</u>`}\n`, st = getComputedStyle(stage);
    c.innerHTML = `<span>// ~/.config/iterum/theme.kdl</span>\n<i>theme</i> {\n` + k('base', S.design, 1) + k('scheme', S.scheme, 1) + k('accent', S.accent, 1) + k('wallpaper', S.walls[S.design], 1) + k('glass', (+st.getPropertyValue('--clear')).toFixed(2)) + k('corners', parseInt(st.getPropertyValue('--win-r'))) + k('shortcuts', S.keys, 1) + `}\n<i>tiling</i> {\n` + k('layout', S.tile ? 'dwindle' : 'floating', 1) + '}';
  });
}
function marks() {
  const on = (q, k, v) => $$(q).forEach((b) => { const o = b.dataset[k] === v; b.classList.toggle('on', o); b.setAttribute('aria-checked', o); });
  on('[data-pick]', 'pick', S.design); on('[data-s]', 's', S.scheme); on('[data-k]', 'k', S.keys); on('[data-accent]', 'accent', S.accent); on('[data-paper]', 'paper', S.walls[S.design]);
}

// -- panels that open and close
function shut() { if (S.open) { const o = S.open; S.open = null; const el = $('#panel'); el?.classList.add('leave'); $$('.lit', shell).forEach((b) => b.classList.remove('lit')); setTimeout(() => el?.remove(), ms(220)); stage.classList.remove('has-' + o); } }
function panel(name, html, cls = '') {
  if (S.open === name) return shut(); shut(); $('#panel')?.remove(); S.open = name; stage.classList.add('has-' + name);
  over.insertAdjacentHTML('beforeend', `<div id="panel" class="panel p-${name} glass liquid ${cls}" role="dialog" aria-label="${name}">${html}</div>`);
  $$(`[data-do="${name}"]`, shell).forEach((b) => b.classList.add('lit')); return $('#panel');
}
over.addEventListener('click', (e) => { const b = e.target.closest('[data-app]'); if (b) { const a = b.dataset.app; shut(); setTimeout(() => openApp(APPS[a] ? a : 'files', iconOf(a)), ms(80)); return; } const d = e.target.closest('[data-do]'); if (d) run(d.dataset.do, d); const t = e.target.closest('.tile'); if (t && !t.dataset.do) { t.classList.toggle('on'); t.setAttribute('aria-pressed', t.classList.contains('on')); } });
desk.addEventListener('pointerdown', (e) => { if (e.target === desk) { shut(); focus(null); } });
$('#wall').addEventListener('pointerdown', shut);

const ALL = [['files', 'Files'], ['web', 'Browser'], ['terminal', 'Terminal'], ['music', 'Music'], ['photos', 'Pictures'], ['notes', 'Notes'], ['store', 'Store'], ['settings', 'Settings'], ['tasks', 'Task Manager']];
const appBtn = ([a, n], i) => `<button class="a-btn" data-app="${a}" style="--i:${i}">${appIcon(a)}<span>${n}</span></button>`;
const RECENT = [['image', 'Lofoten.jpg', '2 min ago'], ['doc', 'Budget 2027', 'Yesterday'], ['doc', 'Letter to Ada', 'Monday']];
const slider = (i, n, k) => `<label class="slide">${ic(i)}<input type="range" min="0" max="100" value="${S[k]}" data-v="${k}" aria-label="${n}" style="--v:${S[k]}%"></label>`;
const MUSIC = () => `<div class="now"><canvas width="600" height="600" data-cover></canvas><div><b>Again, slower</b><small>Reprise Quartet</small></div><button aria-label="Pause">${ic('pause')}</button><button aria-label="Next">${ic('skip')}</button></div>`;
const LIST = () => [['wifi', 'Wi-Fi', 'Reprise', 1], ['bt', 'Bluetooth', '2 devices', 1], ['moon', 'Dark', '', S.scheme === 'dark', 'scheme'], ['tile', 'Tiles', '', S.tile, 'tile'], ['bell', 'Quiet', '', 0]];
// Faders, like on a mixing desk.
const fader = (i, n, k) => `<label class="fader"><output>${S[k]}</output><input type="range" min="0" max="100" value="${S[k]}" data-v="${k}" aria-label="${n}" style="--v:${S[k]}%">${ic(i)}<span>${n}</span></label>`;
const TILES = () => row([['wifi', 'Wi-Fi', 'Reprise', 1], ['bt', 'Bluetooth', '2 devices', 1], ['moon', 'Dark', '', S.scheme === 'dark', 'scheme'], ['tile', 'Tiles', '', S.tile, 'tile'], ['bell', 'Quiet', '', 0], ['cam', 'Capture', '', 0, 'shot']], ([i, n, s, on, d]) => `<button class="tile${on ? ' on' : ''}" aria-pressed="${!!on}"${d ? ` data-do="${d}"` : ''}><span>${ic(i)}</span><b>${n}</b>${s ? `<small>${s}</small>` : ''}</button>`);
const NOTES = [['mail', 'web', 'Ada', 'The tickets are booked. Ferry at 16:45, bring a jacket.', '2 min'], ['down', 'store', '3 updates', 'Ready to install. No restart needed.', '1 h'], ['image', 'photos', 'Pictures', '48 new photos from your phone.', '3 h']];
const CAL = () => { const n = new Date(), y = n.getFullYear(), m = n.getMonth(), f = (new Date(y, m, 1).getDay() + 6) % 7, d = new Date(y, m + 1, 0).getDate(); return `<div class="cal"><b>${n.toLocaleDateString('en', { month: 'long', year: 'numeric' })}</b><div>${row(['M', 'T', 'W', 'T', 'F', 'S', 'S'], (x) => `<i>${x}</i>`)}${'<span></span>'.repeat(f)}${row([...Array(d)], (_, i) => `<span class="${i + 1 === n.getDate() ? 'today' : ''}">${i + 1}</span>`)}</div></div>`; };

function run(what, from) {
  ({
    start() {
      const p = S.design === 'mac'
        ? panel('start', `<label class="find big">${ic('search')}<input placeholder="Search" aria-label="Search"></label><div class="all">${row([...ALL, ['photos', 'Darkroom'], ['notes', 'Paper'], ['music', 'Tape'], ['tasks', 'Tempo'], ['web', 'Lantern']], appBtn)}</div>`)
        : S.design === 'windows'
          ? panel('start', `<label class="find big">${ic('search')}<input placeholder="Search programs, settings and files" aria-label="Search"></label><h4>Pinned <button>All programs ${ic('next')}</button></h4><div class="all">${row(ALL, appBtn)}</div><h4>Recent</h4><div class="rec">${row(RECENT, ([i, n, t]) => `<button><span>${ic(i)}</span><b>${n}</b><small>${t}</small></button>`)}</div><footer><button class="me"><i>A</i>Ada Larsen</button><button data-do="lock" aria-label="Lock">${ic('lock')}</button><button data-do="lock" aria-label="Power">${ic('power')}</button></footer>`)
          : panel('start', `<label class="find big">${ic('search')}<input placeholder="Open or find" aria-label="Search"></label><div class="index"><div class="all">${row(ALL, appBtn)}</div><div class="deck-side"><h4>Lately</h4><div class="rec">${row(RECENT, ([i, n, t]) => `<button><span>${ic(i)}</span><b>${n}</b><small>${t}</small></button>`)}</div><h4>Playing</h4>${MUSIC()}</div></div><footer><button class="me"><i>A</i>Ada Larsen</button><button data-do="lock">${ic('lock')}Lock</button><button data-do="lock">${ic('power')}Off</button></footer>`);
      if (!p) return; $$('[data-cover]', p).forEach(cover); const i = $('input', p); i.focus({ preventScroll: true });
      i.addEventListener('input', () => { const q = i.value.toLowerCase(); $$('.a-btn', p).forEach((b) => b.classList.toggle('hide', !b.textContent.toLowerCase().includes(q))); });
      i.addEventListener('keydown', (e) => { if (e.key === 'Enter') $('.a-btn:not(.hide)', p)?.click(); });
    },
    search() {
      const p = panel('search', `<label class="find big">${ic('search')}<input placeholder="${S.design === 'mac' ? 'Search' : 'Find anything'}" aria-label="Search"></label><div class="hits"></div>`); if (!p) return;
      const i = $('input', p), h = $('.hits', p);
      const HITS = [...ALL.map(([a, n]) => [appIcon(a), n, 'Program', a]), [`<span class="h-ic">${ic('brush')}</span>`, 'Accent colour', 'Setting in Look', 'settings'], [`<span class="h-ic">${ic('tile')}</span>`, 'Arrange windows by themselves', 'Setting in Layouts', 'settings'], [`<span class="h-ic">${ic('image')}</span>`, 'Lofoten.jpg', 'Picture in Documents', 'files'], [`<span class="h-ic">${ic('doc')}</span>`, 'Letter to Ada', 'Document', 'files']];
      const show = () => { const q = i.value.trim().toLowerCase(); let l = HITS.filter((x) => q && (x[1] + x[2]).toLowerCase().includes(q)).slice(0, 6); if (/^[\d\s+*/().-]+$/.test(q) && /[+*/-]/.test(q)) { try { l = [[`<span class="h-ic">=</span>`, String(Function(`return (${q})`)()), 'Press Enter to copy', 'x'], ...l]; } catch { /* not finished */ } } h.innerHTML = row(l, ([a, n, k, o], x) => `<button class="hit${x ? '' : ' on'}" data-app="${o}" style="--i:${x}">${a}<b>${n}</b><small>${k}</small></button>`); p.classList.toggle('grown', !!l.length); };
      i.addEventListener('input', show); i.addEventListener('keydown', (e) => { if (e.key === 'Enter') $('.hit', p)?.click(); }); i.focus({ preventScroll: true }); i.value = 'le'; show();
    },
    quick() { const p = panel('quick', S.design === 'iterum' ? `<div class="mix"><div class="faders">${fader('sun', 'Screen', 'bright')}${fader('sound', 'Sound', 'vol')}${fader('mic', 'Mic', 'mic')}</div><div class="sws">${row(LIST(), ([i, n, s, on, d]) => `<button class="tile${on ? ' on' : ''}" aria-pressed="${!!on}"${d ? ` data-do="${d}"` : ''}>${ic(i)}<b>${n}</b><small>${s}</small><i class="sq"></i></button>`)}</div></div><footer><span class="me">${ic('battery')}82 %, 5 hours left</span><button data-do="shot">${ic('cam')}Screenshot</button><button data-app="settings">${ic('settings')}Settings</button></footer>` : `<div class="tiles">${TILES()}</div>${slider('sun', 'Brightness', 'bright')}${slider('sound', 'Volume', 'vol')}${MUSIC()}<footer><span>${ic('battery')}82 %</span><button data-app="settings">${ic('settings')}All settings</button></footer>`); if (p) { $$('[data-cover]', p).forEach(cover); } },
    notes() { panel('notes', `<h3>Notifications</h3>${row(NOTES, ([, a, n, t, w], i) => `<div class="n-card" style="--i:${i}">${appIcon(a)}<div><b>${n}</b><p>${t}</p></div><small>${w}</small></div>`)}${CAL()}`); },
    switcher() {
      const l = S.wins.slice().sort((a, b) => b.used - a.used); if (l.length < 2) { openApp('files'); openApp('terminal'); return setTimeout(() => run('switcher'), 500); }
      const p = panel('switcher', row(l, (w, i) => `<button class="sw${i === 1 ? ' on' : ''}" style="--i:${i}"><span class="sw-h">${appIcon(w.app)}<b>${APPS[w.app].name}</b></span><div class="snap"></div></button>`)); if (!p) return;
      $$('.sw', p).forEach((b, i) => { const c = l[i].el.cloneNode(true); c.removeAttribute('style'); c.style.cssText = `width:${l[i].w}px;height:${l[i].h}px;transform:scale(${Math.min(230 / l[i].w, 150 / l[i].h)});`; c.inert = true; c.classList.add('still-pic'); copyArt(l[i].el, c); $('.snap', b).append(c); b.addEventListener('click', () => { shut(); if (l[i].min) restore(l[i]); goto(l[i].ws); focus(l[i]); }); });
      let n = 1; clearInterval(S.cycle); S.cycle = setInterval(() => { if (S.open !== 'switcher') return clearInterval(S.cycle); n = (n + 1) % l.length; $$('.sw', p).forEach((b, i) => b.classList.toggle('on', i === n)); }, 1100);
    },
    overview() { if (stage.classList.toggle('overview')) { shut(); spread(); } else S.wins.forEach((w) => (w.el.style.transform = '')); },
    wall() { const l = Object.keys(PAPERS); setPaper(l[(l.indexOf(S.walls[S.design]) + 1) % l.length]); },
    tile() { setTile(!S.tile); }, scheme() { setScheme(S.scheme === 'dark' ? 'light' : 'dark'); },
    shot() { shut(); over.insertAdjacentHTML('beforeend', '<div class="flash"></div>'); setTimeout(() => $('.flash')?.remove(), 500); toast('photos', 'Screenshot taken', 'Copied, and saved in Pictures.'); },
    lock() { lock(); }, first() { first(); },
    toast() { toast('web', 'Ada', 'The tickets are booked. Ferry at 16:45, bring a jacket.'); },
  })[what]?.();
}
function copyArt(a, b) { const x = $$('canvas', a), y = $$('canvas', b); y.forEach((c, i) => { try { c.getContext('2d').drawImage(x[i], 0, 0); } catch { /* empty */ } }); }
function spread() {
  const l = S.wins.filter((w) => !w.min && w.ws === S.ws), c = Math.ceil(Math.sqrt(l.length)), rows = Math.ceil(l.length / c), cw = 1300 / c, ch = 640 / rows;
  const last = l.length - c * (rows - 1);
  l.forEach((w, i) => { const inRow = i >= c * (rows - 1) ? last : c, k = Math.min((cw - 40) / w.w, (ch - 50) / w.h, .8), cx = 70 + cw * (i % c) + cw / 2 + (c - inRow) * cw / 2, cy = 190 + ch * Math.floor(i / c) + ch / 2; w.el.style.transform = `translate(${cx - w.x - w.w / 2}px,${cy - w.y - w.h / 2}px) scale(${k})`; });
}
desk.addEventListener('click', (e) => { if (!stage.classList.contains('overview')) return; const el = e.target.closest('.win'); run('overview'); if (el) focus(S.wins.find((w) => w.el === el)); e.stopPropagation(); }, true);
function goto(n) {
  if (n === S.ws) return; const dir = n > S.ws ? 1 : -1, old = S.wins.filter((w) => w.ws === S.ws && !w.min); S.ws = n;
  const now = S.wins.filter((w) => w.ws === n && !w.min), t = { duration: ms(420), easing: 'cubic-bezier(.2,.8,.2,1)' };
  const off = (d) => (S.calm ? { opacity: 0 } : S.design === 'iterum' ? { transform: `translateY(${d * 900}px)` } : { transform: `translateX(${d * 1440}px)` });
  old.forEach((w, i) => (w.el.animate([{ transform: 'none', opacity: 1 }, off(-dir)], { ...t, easing: 'cubic-bezier(.4,0,.2,1)', duration: t.duration * .7, delay: S.design === 'iterum' ? i * 30 : 0, fill: 'forwards' }).onfinish = (e) => { if (w.ws !== S.ws) w.el.style.display = 'none'; e.target.cancel(); }));
  now.forEach((w, i) => { w.el.style.display = ''; w.el.animate([off(dir), { transform: 'none', opacity: 1 }], { ...t, delay: S.design === 'iterum' ? 60 + i * 45 : 0, fill: 'backwards' }); });
  if (!S.calm) $('#wall').animate([{ transform: 'none' }, { transform: S.design === 'iterum' ? `translateY(${-dir * 26}px) scale(1.07)` : `translateX(${-dir * 26}px) scale(1.04)`, offset: .4 }, { transform: 'none' }], { duration: t.duration * 1.3, easing: 'ease-in-out' });
  focus(top1()); if (S.tile) retile();
}
function toast(app, title, text) {
  const t = document.createElement('div'); t.className = 'toast glass liquid'; t.innerHTML = `${appIcon(app)}<div><b>${title}</b><p>${text}</p></div><button aria-label="Dismiss">${ic('close')}</button>`; $('#toasts').append(t);
  const go = () => { t.classList.add('leave'); setTimeout(() => t.remove(), ms(380)); }; $('button', t).onclick = go; setTimeout(go, 5200);
}
const clock = () => new Date().toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
const day = () => new Date().toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long' });
function lock() {
  shut(); $('#lock')?.remove(); stage.classList.add('locked');
  over.insertAdjacentHTML('beforeend', `<div id="lock" role="dialog" aria-label="Lock screen"><div class="l-time"><span>${row([...clock()], (c, i) => `<i style="--i:${i}">${c}</i>`)}</span><b>${day()}</b></div><form><div class="face">A</div><b>Ada Larsen</b><label class="find">${ic('lock')}<input type="password" placeholder="Password: type anything" aria-label="Password" autocomplete="off"><button aria-label="Unlock">${ic('next')}</button></label></form></div>`);
  const f = $('#lock form'); f.onsubmit = (e) => { e.preventDefault(); const i = $('input', f); if (!i.value) { f.classList.remove('no'); void f.offsetWidth; f.classList.add('no'); return i.focus(); } $('#lock').classList.add('leave'); stage.classList.remove('locked'); setTimeout(() => $('#lock')?.remove(), ms(700)); };
  $('input', f).focus({ preventScroll: true });
}
function first() {
  shut(); $('#first')?.remove(); stage.classList.add('locked');
  over.insertAdjacentHTML('beforeend', `<div id="first" role="dialog" aria-label="First start"><div class="f-mark">${MARK}</div><h2>How should your desktop feel?</h2><p>All three do the same. You can change it at any time.</p><div class="f-row">${row([['windows', 'Windows', 'A taskbar and a start menu'], ['mac', 'Mac', 'A menu bar and a Dock'], ['iterum', 'IterumOS', 'One bar, and colours from your picture']], ([k, n, t], i) => `<button class="f-card" data-first="${k}" style="--i:${i}"><canvas width="640" height="400" data-thumb="${k}"></canvas><b>${n}</b><small>${t}</small></button>`)}</div><div class="f-keys"><span>Shortcuts</span><div class="seg">${row(Object.entries(NAMES), ([k, n]) => `<button data-fk="${k}" class="${k === S.keys ? 'on' : ''}">${k === 'mac' ? 'macOS' : n}</button>`)}</div></div></div>`);
  thumbs({ querySelectorAll: (q) => $$('#first ' + q), querySelector: () => null }); const f = $('#first');
  f.onclick = (e) => { const k = e.target.closest('[data-fk]'); if (k) { setKeys(k.dataset.fk); $$('[data-fk]', f).forEach((b) => b.classList.toggle('on', b === k)); return; } const c = e.target.closest('[data-first]'); if (!c) return; f.remove(); stage.classList.remove('locked'); setDesign(c.dataset.first); };
}

// -- the three shells
const SHELLS = {
  windows: () => `<div class="taskbar glass liquid"><div class="tb-l"><button class="wx">${ic('cloud')}<span><b>12°</b><small>Clear later</small></span></button></div><div class="tb-c"><i class="blob"></i><button data-do="start" class="start" aria-label="Start">${MARK}</button><button data-do="search" aria-label="Search">${ic('search')}</button><button data-do="overview" aria-label="All windows">${ic('grid')}</button>${row(DOCK, (a) => `<button data-app="${a}" aria-label="${APPS[a].name}">${appIcon(a)}<i class="run"></i></button>`)}</div><div class="tb-r"><button data-do="quick" aria-label="Quick settings">${ic('wifi')}${ic('sound')}${ic('battery')}</button><button data-do="notes" class="clk"><b data-clock>${clock()}</b><small>${new Date().toLocaleDateString('en-GB')}</small></button></div></div>`,
  mac: () => `<div class="menubar"><button data-do="start" aria-label="All programs">${MARK}</button><b data-title>Files</b>${row(['File', 'Edit', 'View', 'Go', 'Window', 'Help'], (m) => `<button class="mm">${m}</button>`)}<span></span><button aria-label="Battery">${ic('battery')}</button><button aria-label="Wi-Fi">${ic('wifi')}</button><button data-do="search" aria-label="Search">${ic('search')}</button><button data-do="quick" aria-label="Control centre">${ic('list')}</button><button data-do="notes" class="clk"><span data-clock>${new Date().toLocaleDateString('en-GB', { weekday: 'short', day: 'numeric', month: 'short' })}  ${clock()}</span></button></div><div class="dock glass liquid">${row(['files', 'web', 'terminal', 'music', 'photos', 'store', 'settings', 'tasks'], (a) => `<button data-app="${a}" aria-label="${APPS[a]?.name || 'Pictures'}"><em>${APPS[a]?.name || 'Pictures'}</em>${appIcon(a)}<i class="run"></i></button>`)}<hr><button data-app="trash" aria-label="Trash"><em>Trash</em>${appIcon('trash')}<i class="run"></i></button></div>`,
  // The shape of the logo, as tall as the screen: a thick bar with everything on it, a thin bar with the desktops.
  iterum: () => `<div class="frame"></div><nav class="thick" aria-label="Bar"><button data-do="start" class="start" aria-label="Programs">${MARK}</button><button data-do="search" aria-label="Search">${ic('search')}</button>
    <div class="shelf">${row(['files', 'web', 'terminal', 'music', 'store', 'settings', 'tasks'], (a) => `<button data-app="${a}" aria-label="${APPS[a].name}"><i class="run"></i>${appIcon(a)}<em>${APPS[a].name}</em></button>`)}</div>
    <button data-do="tile" data-tile aria-label="Tiles or free windows">${ic('tile')}</button><button data-do="quick" class="stat" aria-label="Controls">${ic('wifi')}${ic('sound')}</button><button data-do="notes" class="when" aria-label="Clock and 3 notifications"><b data-hh>${clock().slice(0, 2)}</b><b data-mm>${clock().slice(3)}</b><i class="dot"></i></button></nav>
    <div class="thin" role="tablist" aria-label="Desktops">${row([1, 2, 3, 4], (n) => `<button role="tab" data-ws="${n}" aria-label="Desktop ${n}"><span></span></button>`)}</div>`,
};
const WIDGETS = { windows: '', mac: '', iterum: () => `<div class="w-clock"><b data-clock>${clock()}</b><span>${day()}</span><span>12°, clear by evening</span></div>` };

shell.addEventListener('click', (e) => {
  const b = e.target.closest('button'); if (!b) return; e.stopPropagation();
  if (stage.classList.contains('overview') && b.dataset.do !== 'overview') run('overview');
  if (b.dataset.ws) return goto(+b.dataset.ws);
  if (b.dataset.do) return run(b.dataset.do, b);
  const a = b.dataset.app; if (!a) return; shut();
  const w = S.wins.find((x) => x.app === a);
  if (!w) { if (S.design === 'mac' && !S.calm) $('.app-icon', b).animate([{ transform: 'none' }, { transform: 'translateY(-34px)' }, { transform: 'none' }, { transform: 'translateY(-14px)' }, { transform: 'none' }], { duration: 760, easing: 'cubic-bezier(.3,0,.6,1)' }); return openApp(APPS[a] ? a : 'files', b); }
  if (w.ws !== S.ws) { goto(w.ws); return focus(w); }
  if (w.min) return restore(w); if (w.el.classList.contains('active') && S.design !== 'mac') return minimize(w); focus(w);
});
// Icons grow under the pointer, like looking through a drop of water.
shell.addEventListener('pointermove', (e) => {
  const d = e.target.closest('.dock'); if (!d || S.calm) return; const x = at(e)[0], s = stage.getBoundingClientRect();
  $$('button', d).forEach((b) => { const r = b.getBoundingClientRect(), c = (r.left + r.width / 2 - s.left) / scale, k = Math.max(0, 1 - Math.abs(x - c) / 150); b.style.setProperty('--grow', (k * k * (3 - 2 * k)).toFixed(3)); });
});
shell.addEventListener('pointerleave', () => $$('[style*="--grow"]', shell).forEach((b) => b.style.setProperty('--grow', 0)), true);
shell.addEventListener('pointerover', (e) => { const c = e.target.closest('.tb-c'); if (!c) return; const b = e.target.closest('button'), t = $('.blob', c); if (b) { t.style.cssText = `opacity:1;left:${b.offsetLeft}px;width:${b.offsetWidth}px`; } });
shell.addEventListener('pointerout', (e) => { const c = e.target.closest('.tb-c'); if (c && !c.contains(e.relatedTarget)) $('.blob', c).style.opacity = 0; });
over.addEventListener('input', (e) => { const i = e.target; if (i.dataset.v) { S[i.dataset.v] = +i.value; i.style.setProperty('--v', i.value + '%'); const o = $('output', i.parentNode); if (o) o.textContent = i.value; if (i.dataset.v === 'bright') stage.style.setProperty('--dimmed', (1 - i.value / 100) * .55); } });

function refresh() {
  const t = top1();
  $$('[data-app]', shell).forEach((b) => { const w = S.wins.find((x) => x.app === b.dataset.app); b.classList.toggle('running', !!w); b.classList.toggle('front', !!w && w === t && w.el.classList.contains('active')); });
  $$('[data-ws]', shell).forEach((b) => { const n = +b.dataset.ws, l = S.wins.filter((w) => w.ws === n); b.classList.toggle('on', n === S.ws); b.setAttribute('aria-selected', n === S.ws); b.classList.toggle('full', !!l.length); $('span', b).innerHTML = row(l.slice(0, 4), (w) => appIcon(w.app)); });
  const m = $('[data-title]'); if (m) m.textContent = t ? APPS[t.app].name : 'Desktop';
  $$('[data-tile]', shell).forEach((b) => b.classList.toggle('on', S.tile)); stage.classList.toggle('busy', S.wins.some((w) => !w.min && w.ws === S.ws)); $$('[data-say=design]').forEach((x) => (x.textContent = NAMES[S.design])); $$('[data-say=accent]').forEach((x) => (x.textContent = S.accent));
}

// -- choosing
function colours() {
  const v = {}, T = now(), P = T[S.scheme], it = S.design === 'iterum'; v['--on'] = S.own ? '#0b1016' : T.on;
  if (it) { Object.assign(v, { '--frame': P.frame, '--f-ink': P.ink, '--tint': P.tint }); T.icons.forEach((c, i) => (v['--c' + (i + 1)] = c)); }
  ['--frame', '--f-ink', '--tint', '--on', '--c1', '--c2', '--c3', '--c4'].forEach((k) => (v[k] ? stage.style.setProperty(k, v[k]) : stage.style.removeProperty(k)));
  S.accent = S.own || T.accent; stage.style.setProperty('--accent', S.accent);
}
function setPaper(id) { if (id === S.walls[S.design]) return; soft(() => { S.walls[S.design] = id; S.own = ''; draw(); refresh(); marks(); code(); }); toast('photos', PAPERS[id].name, 'The colours follow the picture.'); }
function draw() { colours(); paintWall(S.walls[S.design], S.scheme === 'light'); shell.innerHTML = SHELLS[S.design](); const w = WIDGETS[S.design]; $('#widgets').innerHTML = w ? w() : ''; S.wins.forEach((x) => ($('.wcs', x.el).innerHTML = controls(x))); $$('.win.app-settings').forEach(thumbs); }
function setDesign(d) {
  shut(); stage.classList.remove('overview'); S.wins.forEach((w) => (w.el.style.transform = '')); const go = () => { S.design = d; stage.dataset.design = d; stage.style.removeProperty('--win-r'); draw(); const r = area(); S.wins.forEach((w) => { if (w.old) { Object.assign(w, w.old); w.old = null; w.el.classList.remove('maxed'); } w.y = Math.min(Math.max(w.y, r.y + 8), r.y + r.h - 200); place(w); }); if (S.tile) retile(); refresh(); marks(); code(); bench(); };
  soft(go, d);
}
function setScheme(s) { const go = () => { S.scheme = s; stage.dataset.scheme = s; draw(); refresh(); marks(); code(); bench(); }; soft(go); }
function setKeys(k) { S.keys = k; marks(); code(); bench(); }
function setAccent(c) { S.accent = c; stage.style.setProperty('--accent', c); marks(); code(); $$('.app-settings').forEach((e) => mini($('.mini', e), $('#wall'), S.design)); }

// -- the strip below the desktop, which isn't part of the designs
const KEYS = {
  windows: { start: 'Win', search: 'Win S', quick: 'Win A', notes: 'Win N', switcher: 'Alt Tab', overview: 'Win Tab', tile: 'Win T', lock: 'Win L' },
  mac: { start: '⌘ ⇧ Space', search: '⌘ Space', quick: '⌃ C', notes: '⌃ N', switcher: '⌘ Tab', overview: '⌃ ↑', tile: '⌘ ⌥ T', lock: '⌃ ⌘ Q' },
  iterum: { start: 'Super', search: 'Super Space', quick: 'Super C', notes: 'Super N', switcher: 'Super Tab', overview: 'Super Up', tile: 'Super T', lock: 'Super Esc' },
};
const SCENES = [['start', 'Start'], ['search', 'Search'], ['quick', 'Controls'], ['notes', 'Notifications'], ['switcher', 'Switch windows'], ['overview', 'All windows'], ['tile', 'Tiles'], ['wall', 'New wallpaper'], ['toast', 'Message'], ['lock', 'Lock screen'], ['first', 'First start']];
function bench() {
  $('#b-design').innerHTML = row(Object.entries(NAMES), ([k, n]) => `<button role="radio" aria-checked="${k === S.design}" data-d="${k}">${n}</button>`);
  $('#b-keys').innerHTML = '<span>Shortcuts</span>' + row(Object.entries(NAMES), ([k, n]) => `<button role="radio" aria-checked="${k === S.keys}" data-kk="${k}">${k === 'mac' ? 'macOS' : n}</button>`);
  $('#b-scenes').innerHTML = row(SCENES, ([k, n]) => `<button data-scene="${k}">${n}${KEYS[S.keys][k] ? `<kbd>${KEYS[S.keys][k]}</kbd>` : ''}</button>`);
  $('#b-scheme').textContent = S.scheme === 'dark' ? 'Light' : 'Dark';
}
$('#bench').addEventListener('click', (e) => { const b = e.target.closest('button'); if (!b) return; if (b.dataset.d) setDesign(b.dataset.d); if (b.dataset.kk) setKeys(b.dataset.kk); if (b.dataset.scene) { if (stage.classList.contains('overview') && b.dataset.scene !== 'overview') run('overview'); run(b.dataset.scene); } });
$('#b-scheme').onclick = () => run('scheme');
const calm = (on) => { S.calm = on; stage.classList.toggle('calm', on); $('#b-motion').setAttribute('aria-pressed', on); };
$('#b-motion').onclick = () => calm(!S.calm);
addEventListener('keydown', (e) => { if (e.key === 'Escape') { if (stage.classList.contains('overview')) run('overview'); shut(); } });

// Lines that move in Task Manager.
const LIVE = [[], [], [], []].map((_, k) => [...Array(40)].map((_, i) => 20 + 14 * Math.sin(i * .5 + k) + 8 * Math.sin(i * 1.7 + k * 2)));
setInterval(() => {
  LIVE.forEach((l, k) => { l.push(Math.max(3, Math.min(44, l.at(-1) + (Math.random() - .5) * (k === 1 ? 3 : 13)))); l.shift(); });
  $$('#desk canvas[data-line]').forEach((c) => { const l = LIVE[+c.dataset.line], x = c.getContext('2d'), w = c.width, h = c.height; x.clearRect(0, 0, w, h); x.beginPath(); l.forEach((v, i) => x.lineTo(i * w / 39, h - v)); x.strokeStyle = S.accent; x.lineWidth = 2.2; x.lineJoin = 'round'; x.stroke(); x.lineTo(w, h); x.lineTo(0, h); const g = x.createLinearGradient(0, 0, 0, h); g.addColorStop(0, S.accent + (S.design === 'iterum' ? '38' : '66')); g.addColorStop(1, S.accent + (S.design === 'iterum' ? '38' : '00')); x.fillStyle = g; x.fill(); });
  $$('[data-hh]').forEach((c) => (c.textContent = clock().slice(0, 2))); $$('[data-mm]').forEach((c) => (c.textContent = clock().slice(3))); $$('[data-clock]').forEach((c) => { const t = clock(); if (!c.textContent.includes(t)) c.textContent = c.textContent.replace(/\d\d:\d\d/, t); });
}, 700);

calm(S.calm); bench(); draw(); fit();
openApp('files'); openApp('terminal'); openApp('music');
Object.assign(S.wins[0], { x: 128, y: 74 }); Object.assign(S.wins[1], { x: 736, y: 456 }); Object.assign(S.wins[2], { x: 1010, y: 48, w: 372, h: 470 }); S.wins.forEach((w) => place(w, false)); focus(S.wins[0]);
document.fonts?.ready.then(fit);
