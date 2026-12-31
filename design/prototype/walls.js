// SPDX-License-Identifier: GPL-3.0-or-later
// Wallpapers, drawn by code. Every one is our own.
const W = 1440, H = 900;
const TAU = Math.PI * 2;

function grain(cx, amount) {
  const im = cx.getImageData(0, 0, cx.canvas.width, cx.canvas.height), d = im.data;
  let s = 7;
  for (let i = 0; i < d.length; i += 4) {
    s = (s * 16807) % 2147483647;
    const n = (s / 2147483647 - 0.5) * amount;
    d[i] += n; d[i + 1] += n; d[i + 2] += n;
  }
  cx.putImageData(im, 0, 0);
}

// The wallpapers. IterumOS takes all its colours from them; the other two designs take the accent.
const hue = (h, c = 1) => ({ dark: { frame: `hsl(${h} ${44 * c}% 11%)`, ink: '#f1f1f4', tint: rgbOf(h, .4 * c, .17) }, light: { frame: `hsl(${h} ${46 * c}% 27%)`, ink: '#f8f7fa', tint: '254 253 252' } });
function rgbOf(h, s, l) { const f = (n) => { const k = (n + h / 30) % 12; return Math.round(255 * (l - s * Math.min(l, 1 - l) * Math.max(-1, Math.min(k - 3, 9 - k, 1)))); }; return `${f(0)} ${f(8)} ${f(4)}`; }
const COOL = ['#2f6fb5', '#4a62c4', '#2b8a93', '#7a5cb8'], WARM = ['#c2553a', '#b0762a', '#8a5a86', '#3f7f86'];
const PAPERS = {
  silk: { name: 'Silk', group: 'Cool', accent: '#74b8ff', on: '#06182b', icons: COOL, draw: silk, dark: ['#040b1c', '#0a2a66', '#1660c4', '#6fc3ff'], light: ['#7fb2ee', '#a9d0fa', '#d3e8ff', '#ffffff'] },
  snow: { name: 'Snow', group: 'Cool', accent: '#8fd3e8', on: '#06202a', icons: COOL, draw: dune, dark: ['#0b1a30', '#2b4a6b', '#8fb2cc', '#16263f', '#3a5f82'], light: ['#a8cfee', '#e9f4fb', '#ffffff', '#9dbbd8', '#d3e4f1'] },
  moonrise: { name: 'Moonrise', group: 'Cool', accent: '#a9b8ff', on: '#10143a', icons: COOL, draw: sea, dark: ['#070b1f', '#1a2553', '#4b5a9a', '#eef1ff', '#060a1c'], light: ['#8fa9e0', '#bccdf2', '#e8ecfb', '#ffffff', '#6f8cc9'] },
  apricot: { name: 'Apricot', group: 'Warm', accent: '#ffb08a', on: '#2e1206', icons: WARM, draw: silk, dark: ['#1a0a10', '#5a1f2c', '#c4553a', '#ffb27a'], light: ['#f0a184', '#fac3a5', '#ffe2cc', '#fffaf4'] },
  dune: { name: 'Dune', group: 'Warm', accent: '#f0b878', on: '#2a1604', icons: WARM, draw: dune, dark: ['#231a34', '#8a4a4c', '#d08a5c', '#2b1622', '#75403c'], light: ['#8cc0d8', '#f6e3c8', '#f4c48c', '#b4683f', '#e0a06c'] },
  evening: { name: 'Evening', group: 'Warm', accent: '#ff9f78', on: '#2c0f05', icons: WARM, draw: sea, dark: ['#1c1738', '#6b3560', '#e8795a', '#ffe0b0', '#140f28'], light: ['#86b4dc', '#f3cdbb', '#ffd9a8', '#fffaf0', '#7fa3c4'] },
  cello: { name: 'Cello', group: 'Instruments', accent: '#ff7a5a', on: '#210b05', icons: ['#c8452e', '#b67a1e', '#2f7f7c', '#a34d63'], draw: cello,
    dark: { frame: '#0d2b31', ink: '#f3ece1', tint: '19 55 63', ground: '#1b5863', cast: '#113d46' }, light: { frame: '#1a5763', ink: '#f8f3ea', tint: '255 253 250', ground: '#86b8b6', cast: '#5f9896' } },
  piano: { name: 'Piano', group: 'Instruments', accent: '#ff9db5', on: '#2b0713', icons: ['#c93f68', '#3f63d8', '#2b8a86', '#8a55c4'], draw: piano,
    dark: { frame: '#121b4e', ink: '#eff0fb', tint: '27 38 101', ground: '#2944bd', cast: '#1a2f8c' }, light: { frame: '#2940ad', ink: '#f4f5ff', tint: '253 253 255', ground: '#9eb0f5', cast: '#7488d8' } },
  horn: { name: 'Horn', group: 'Instruments', accent: '#f2bd45', on: '#1f1500', icons: ['#b9661c', '#b0453a', '#2f8a5b', '#3a7f94'], draw: horn,
    dark: { frame: '#0f3024', ink: '#f1efe2', tint: '21 63 47', ground: '#1f6b4d', cast: '#134a35' }, light: { frame: '#1c6044', ink: '#f6f5ea', tint: '254 254 250', ground: '#9ccba9', cast: '#76ab88' } },
};
// These name the colours of the picture above; the interface gets its own, made from one hue.
for (const [k, h] of [['silk', hue(216)], ['snow', hue(200, .8)], ['moonrise', hue(232)], ['apricot', hue(14, .8)], ['dune', hue(24, .8)], ['evening', hue(340, .7)]]) { const p = PAPERS[k]; p.ink = { dark: p.dark, light: p.light }; p.dark = h.dark; p.light = h.light; }

// Soft pictures are worked out point by point, at any size. A little noise keeps the colour steps from showing.
const hex = (c) => { const n = parseInt(c.slice(1), 16); return [n >> 16, (n >> 8) & 255, n & 255]; };
const mix = (a, b, t) => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
const step = (a, b, x) => { const t = Math.min(1, Math.max(0, (x - a) / (b - a))); return t * t * (3 - 2 * t); };
function points(cx, f) {
  const w = cx.canvas.width, h = cx.canvas.height, im = cx.createImageData(w, h), d = im.data; let s = 7, i = 0;
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) { const c = f(x / h, y / h, 1 / h); s = (s * 16807) % 2147483647; const n = (s / 2147483647 - .5) * 5; d[i++] = c[0] + n; d[i++] = c[1] + n; d[i++] = c[2] + n; d[i++] = 255; }
  cx.putImageData(im, 0, 0);
}
// Wide folds of cloth, one over the other.
function silk(cx, P, light, ink) {
  const [deep, a, b, top] = ink.map(hex);
  points(cx, (x, y, px) => {
    const f = y * 1.55 - x * .92 + .34 * Math.sin(x * 1.7 + y * .9 + .4) + .13 * Math.sin(x * 3.1 - y * 2.3 + 1.2) + 2.1, n = Math.floor(f), q = f - n, slope = 2.1;
    const k = .5 + .5 * Math.sin(n * 2.4 + x * 1.1 + .6), body = mix(mix(a, b, k), top, step(.35, 1, q) * (light ? .85 : .55) * (.45 + .55 * k));
    const under = mix(deep, body, step(-.05, .52, q)), edge = step(1 - px * slope * 3.2, 1 - px * slope * 1.6, q);
    return mix(mix(under, mix(body, top, .7), edge * .8), under, 0);
  });
}
// One large dune, or a drift of snow: a lit side, a shadow side, and the line between them.
function dune(cx, P, light, ink) {
  const [skyA, skyB, lit, dark, far] = ink.map(hex), px0 = 1.02, py0 = .4;
  points(cx, (x, y, px) => {
    const dx = x - px0, line = py0 + (dx < 0 ? .62 * Math.pow(-dx, 1.28) * (1 - .22 * -dx) : .5 * Math.pow(dx, 1.35)), back = .61 - .07 * Math.sin(x * 1.9 + .5) - .025 * Math.sin(x * 4.3 + 2);
    const sky = mix(skyA, skyB, step(0, .66, y)), land2 = mix(far, skyB, .42 - .3 * step(.55, .95, y));
    let c = mix(sky, land2, step(back - px, back + px, y));
    const t = Math.max(0, (y - py0) / .6), ridge = px0 - .62 * t + .2 * Math.sin(t * 3.5) - .1 * Math.sin(t * 6.2), away = x - ridge;
    const wave = Math.sin((y * 46 + Math.sin(x * 3) * 5 - x * 9)) * .035 * step(.15, .9, t);
    const left = mix(mix(lit, [255, 255, 255], light ? .16 : .05), mix(lit, far, .55), step(0, .95, -away * .85 + t * .1) + wave), right = mix(dark, mix(dark, far, .75), step(0, .8, away) + wave * .6);
    return mix(c, mix(left, right, step(-px, px, away)), step(line - px, line + px, y));
  });
}
// The sea with a low sun or moon, and its light on the water.
function sea(cx, P, light, ink) {
  const [high, mid, low, sun, deep] = ink.map(hex), hz = .66, sx = 1.08, sy = .5, r = .085;
  points(cx, (x, y, px) => {
    const d = Math.hypot(x - sx, y - sy);
    if (y < hz) { let c = y < .4 ? mix(high, mid, step(-.05, .4, y)) : mix(mid, low, step(.4, hz, y)); c = mix(c, sun, .34 * Math.exp(-Math.max(0, d - r) * 5.5)); const band = .12 * Math.exp(-Math.pow((y - .585 - .012 * Math.sin(x * 2.2)) / .014, 2)) * step(.2, .9, Math.sin(x * 1.4 + .3)); c = mix(c, mid, band * 2.6); return mix(sun, c, step(r - px, r + px, d)); }
    const t = (y - hz) / (1 - hz), row = Math.pow(t, .58), wide = .035 + row * .17, lines = Math.sin(row * 88 + Math.sin(x * (15 - row * 9) + row * 34) * 1.5) * .5 + .5;
    let c = mix(mix(low, high, .42), deep, step(0, .85, t)); c = mix(c, mix(low, sun, .3), .1 * lines * (1 - t));
    const path = Math.exp(-Math.pow((x - sx) / wide, 2)) * step(.52 + t * .2, .86, lines) * (1 - t * .5); return mix(c, sun, path * .82 + .16 * Math.exp(-Math.pow((x - sx) / (wide * 2.4), 2)) * (1 - t));
  });
}
const shape = (cx, fill, draw) => { cx.fillStyle = fill; cx.beginPath(); draw(cx); cx.fill(); };
function cello(cx, P, light) {
  const wood = light ? '#e0593c' : '#c8452e', shade = light ? '#b23c28' : '#8f2b20', dark = '#1d1517', bone = '#f4e3c6';
  const body = (c) => {
    const side = (m) => { c.bezierCurveTo(m * 190, -452, m * 262, -372, m * 246, -262); c.bezierCurveTo(m * 240, -214, m * 262, -196, m * 268, -176); c.bezierCurveTo(m * 176, -150, m * 158, 20, m * 286, 92); };
    c.moveTo(0, -430); side(1); c.bezierCurveTo(276, 122, 262, 132, 284, 170); c.bezierCurveTo(372, 330, 268, 484, 0, 484);
    c.bezierCurveTo(-268, 484, -372, 330, -284, 170); c.bezierCurveTo(-262, 132, -276, 122, -286, 92); c.bezierCurveTo(-158, 20, -176, -150, -268, -176); c.bezierCurveTo(-262, -196, -240, -214, -246, -262); c.bezierCurveTo(-262, -372, -190, -452, 0, -430);
  };
  cx.translate(985, 392); cx.rotate(.46); cx.scale(1.52, 1.52);
  cx.save(); cx.translate(-52, 62); shape(cx, P.cast, body); cx.restore();
  shape(cx, wood, body);
  cx.save(); cx.beginPath(); body(cx); cx.clip();
  shape(cx, shade, (c) => { c.moveTo(-420, -520); c.lineTo(-120, -520); c.bezierCurveTo(-190, -300, -40, -150, -96, 20); c.bezierCurveTo(-150, 190, -60, 380, 60, 520); c.lineTo(-420, 520); });
  cx.restore();
  cx.save(); cx.scale(.945, .955); cx.beginPath(); body(cx); cx.restore(); cx.strokeStyle = dark; cx.lineWidth = 2.6; cx.stroke();
  for (const m of [-1, 1]) {
    cx.save(); cx.translate(m * 132, 34); cx.scale(m, 1); cx.rotate(-.1); cx.strokeStyle = dark; cx.lineCap = 'round'; cx.lineWidth = 15;
    cx.beginPath(); cx.moveTo(-14, -104); cx.bezierCurveTo(-52, -92, -34, -44, 0, 0); cx.bezierCurveTo(32, 42, 52, 92, 14, 106); cx.stroke();
    shape(cx, dark, (c) => { c.arc(-9, -94, 15, 0, TAU); }); shape(cx, dark, (c) => { c.arc(9, 96, 18, 0, TAU); }); cx.restore();
  }
  shape(cx, dark, (c) => { c.moveTo(-58, 212); c.lineTo(58, 212); c.lineTo(34, 442); c.lineTo(-34, 442); });
  shape(cx, '#352629', (c) => { c.moveTo(10, 212); c.lineTo(58, 212); c.lineTo(34, 442); c.lineTo(10, 442); });
  shape(cx, shade, (c) => { c.roundRect(-108, 62, 190, 30, 12); }); shape(cx, bone, (c) => { c.moveTo(-86, 78); c.bezierCurveTo(-78, 36, -40, 30, 0, 30); c.bezierCurveTo(40, 30, 78, 36, 86, 78); c.lineTo(50, 78); c.bezierCurveTo(46, 60, 22, 58, 0, 58); c.bezierCurveTo(-22, 58, -46, 60, -50, 78); });
  shape(cx, shade, (c) => { c.moveTo(-70, -900); c.lineTo(20, -900); c.lineTo(30, -52); c.lineTo(-82, -52); });
  shape(cx, dark, (c) => { c.moveTo(-34, -900); c.lineTo(34, -900); c.lineTo(52, -74); c.lineTo(-52, -74); });
  shape(cx, '#352629', (c) => { c.moveTo(8, -900); c.lineTo(34, -900); c.lineTo(52, -74); c.lineTo(12, -74); });
  [[-1, 3.6], [-.34, 3], [.34, 2.4], [1, 1.8]].forEach(([k, w]) => { cx.strokeStyle = bone; cx.lineWidth = w; cx.beginPath(); cx.moveTo(k * 24, -900); cx.lineTo(k * 40, 33); cx.lineTo(k * 34, 224); cx.stroke(); });
}
function piano(cx, P, light) {
  const white = '#f5f0e6', edge = light ? '#c3c8e6' : '#b9bfe0', black = '#16162c', top = '#30315a', hot = '#ff8fab';
  cx.translate(300, -170); cx.rotate(.34); const w = 172, h = 860;
  shape(cx, P.cast, (c) => { c.rect(-240, 0, w * 9 + 200, h + 74); });
  for (let i = -1; i < 9; i++) { const x = i * w, d = i === 3 ? 26 : 0; shape(cx, edge, (c) => { c.roundRect(x, 0, w - 7, h + 26, [0, 0, 16, 16]); }); shape(cx, d ? hot : white, (c) => { c.roundRect(x, 0, w - 7, h + d, [0, 0, 14, 14]); }); if (!d && i === 4) shape(cx, edge, (c) => { c.moveTo(x, 0); c.lineTo(x + 26, 0); c.lineTo(x + 26, h - 20); c.lineTo(x, h); }); }
  [0, 1, 3, 4, 5, 7, 8].forEach((i) => { const x = i * w - 56; shape(cx, i === 4 ? '#d2607f' : edge, (c) => { c.moveTo(x - 34, 0); c.lineTo(x + 90, 0); c.lineTo(x + 90, 548); c.lineTo(x - 34, 590); }); shape(cx, black, (c) => { c.roundRect(x, -10, 106, 560, [0, 0, 12, 12]); }); shape(cx, top, (c) => { c.roundRect(x + 14, -10, 78, 512, [0, 0, 9, 9]); }); });
}
function horn(cx, P, light) {
  const brass = light ? '#efb53c' : '#dfa02c', hi = '#ffe3a0', low = light ? '#c07c1b' : '#a5681a', deep = '#3b2109';
  const tube = (draw, w) => { cx.lineCap = 'butt'; cx.save(); cx.translate(-34, 40); cx.strokeStyle = P.cast; cx.lineWidth = w; cx.beginPath(); draw(cx); cx.stroke(); cx.restore(); [[low, w, 0], [brass, w * .72, w * .1], [hi, w * .13, w * .2]].forEach(([c, l, o]) => { cx.save(); cx.translate(o, -o); cx.strokeStyle = c; cx.lineWidth = l; cx.beginPath(); draw(cx); cx.stroke(); cx.restore(); }); };
  tube((c) => { c.arc(610, 250, 330, 0, TAU); }, 62); tube((c) => { c.moveTo(-60, 700); c.lineTo(420, 700); c.arc(420, 520, 180, Math.PI / 2, -Math.PI / 2, true); c.lineTo(-60, 340); }, 54);
  cx.translate(1010, 520); cx.rotate(-.5);
  const disc = (x, y, r, c, q = .9) => shape(cx, c, (k) => { k.ellipse(x, y, r * q, r, 0, 0, TAU); });
  disc(-60, 34, 470, P.cast); disc(0, 0, 470, low); disc(7, -4, 456, hi); disc(10, -4, 442, brass);
  cx.save(); cx.beginPath(); cx.ellipse(10, -4, 442 * .9, 442, 0, 0, TAU); cx.clip(); shape(cx, low, (c) => { c.ellipse(-150, 90, 420, 470, 0, 0, TAU); }); disc(46, -24, 352, brass); shape(cx, hi, (c) => { c.ellipse(150, -120, 70, 220, -.5, 0, TAU); }); disc(60, -20, 262, low); disc(84, -22, 214, deep); disc(116, -26, 150, '#1c0e03'); cx.restore();
}
// Each picture is drawn once and kept.
const KEPT = {};
function paper(id, light, w = W, h = H) {
  const key = id + light + w; if (KEPT[key]) return KEPT[key];
  const c = document.createElement('canvas'), p = PAPERS[id]; c.width = w; c.height = h; const cx = c.getContext('2d', { willReadFrequently: true });
  if (p.ink) p.draw(cx, p, light, p.ink[light ? 'light' : 'dark']);
  else { const q = light ? p.light : p.dark; cx.scale(w / W, h / H); cx.fillStyle = q.ground; cx.fillRect(0, 0, W, H); cx.save(); p.draw(cx, q, light); cx.restore(); grain(cx, light ? 9 : 12); }
  return (KEPT[key] = c);
}
function paintWall(id, light) { document.getElementById('wall').getContext('2d').drawImage(paper(id, light), 0, 0); }
