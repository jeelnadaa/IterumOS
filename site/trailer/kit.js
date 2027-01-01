// SPDX-License-Identifier: GPL-3.0-or-later
// What the trailer is drawn with: movement, letters, the two actors, photographs.
import { glyph, line, trace, CAP } from "../public/js/glyphs.js";

export const W = 1920, H = 1080;
export const C = {
  ink: "#15171C", paper: "#F3E9D2", amber: "#F2B01E", white: "#F4F6F9",
  cobalt: "#2A43C0", pink: "#FF8FAB", navy: "#17183A",      // from the wallpaper Piano
  teal: "#1C5560", deep: "#123C45", red: "#C8442B",          // Cello
  green: "#1E6B4A", gold: "#E0A22C", brown: "#3A2110",       // Horn
  night: "#0E1230", moon: "#DCE4FF", dusk: "#3B2450", coral: "#E8705A", // Moonrise, Evening
};

export const clamp = (x, a = 0, b = 1) => Math.min(b, Math.max(a, x));
export const lerp = (a, b, k) => a + (b - a) * k;
export const ease = {
  out: (x) => 1 - (1 - x) ** 4,
  in: (x) => x ** 3,
  both: (x) => (x < 0.5 ? 8 * x ** 4 : 1 - (-2 * x + 2) ** 4 / 2),
  // Goes a little too far and comes back, like something with weight.
  back: (x) => 1 + 2.4 * (x - 1) ** 3 + 1.4 * (x - 1) ** 2,
  drop: (x) => { const n = 7.5625, d = 2.75; return x < 1 / d ? n * x * x : x < 2 / d ? n * (x -= 1.5 / d) * x + 0.75 : x < 2.5 / d ? n * (x -= 2.25 / d) * x + 0.9375 : n * (x -= 2.625 / d) * x + 0.984375; },
  line: (x) => x,
};
/** How far the time t is between a and b, from 0 to 1. */
export const seg = (t, a, b, how = ease.out) => how(clamp((t - a) / (b - a)));
/** Swings around 0 after a hit at time a. */
export const ring = (t, a, speed = 18, calm = 5) => (t < a ? 0 : Math.sin((t - a) * speed) * Math.exp(-(t - a) * calm));
/** Always the same "random" number for the same seed, so every frame can be drawn on its own. */
export const chance = (n) => { const x = Math.sin(n * 127.1 + 311.7) * 43758.5453; return x - Math.floor(x); };

export let g;
export const use = (context) => { g = context; };
export const fill = (color) => { g.fillStyle = color; g.fillRect(0, 0, W, H); };
export function at(x, y, turn, scale, draw) {
  g.save(); g.translate(x, y); if (turn) g.rotate(turn);
  Array.isArray(scale) ? g.scale(...scale) : scale !== 1 && g.scale(scale, scale);
  draw(); g.restore();
}
export function bar(x, y, w, h, color, r = 8) {
  if (w <= 0 || h <= 0) return;
  g.fillStyle = color; g.beginPath(); g.roundRect(x, y, w, h, Math.min(r, w / 2, h / 2)); g.fill();
}
export function dot(x, y, r, color) { if (r <= 0) return; g.fillStyle = color; g.beginPath(); g.arc(x, y, r, 0, 7); g.fill(); }

/** Text in the typeface of the brand. */
export function say(text, x, y, size, color, { align = "left", weight = 400, mono = false, alpha = 1 } = {}) {
  g.save(); g.globalAlpha *= alpha; g.fillStyle = color; g.textAlign = align; g.textBaseline = "alphabetic";
  g.font = `${weight} ${size}px ${mono ? "AMono" : "ANext"}`; g.fillText(text, x, y); g.restore();
}
export function measure(text, size, { weight = 400, mono = false } = {}) { g.font = `${weight} ${size}px ${mono ? "AMono" : "ANext"}`; return g.measureText(text).width; }

/** The size at which a line of big letters is `width` wide. */
export const fit = (text, width, options) => (width / line(text, options).width) * CAP;
/**
 * Big letters. (x, y) is the left, middle or right end of the baseline and `size` the height of a capital.
 * `move(i, j, part)` moves each part on its own: {x, y, turn, scale, alpha, color}, in pixels.
 */
export function big(text, x, y, size, color, { align = "left", move, ...options } = {}) {
  const l = line(text, options), s = size / CAP;
  const left = x - (align === "center" ? l.width / 2 : align === "right" ? l.width : 0) * s;
  l.letters.forEach((letter, i) => letter.parts.forEach((p, j) => {
    const m = move ? move(i, j, p, letter) : null;
    if (m === false) return;
    const ox = left + letter.x * s, cx = ox + (p.x + p.w / 2) * s, cy = y - (p.y + p.h / 2) * s;
    g.save();
    if (m) {
      g.translate(cx + (m.x || 0), cy + (m.y || 0)); if (m.turn) g.rotate(m.turn);
      if (m.scale !== undefined) Array.isArray(m.scale) ? g.scale(...m.scale) : g.scale(m.scale, m.scale);
      g.translate(-cx, -cy); if (m.alpha !== undefined) g.globalAlpha *= clamp(m.alpha);
    }
    g.fillStyle = m?.color || color; g.beginPath(); trace(p, g, (a, b) => [ox + a * s, y - b * s]); g.fill(); g.restore();
  }));
  return l.width * s;
}
/** Parts fall into place one after the other. */
export const land = (t, a, { each = 0.035, from = -160, time = 0.45 } = {}) => (i, j) => {
  const k = seg(t, a + (i + j * 0.4) * each, a + (i + j * 0.4) * each + time, ease.back);
  return t < a + (i + j * 0.4) * each ? false : { y: (1 - k) * from, scale: [1, 1 + (1 - k) * 0.4] };
};

/**
 * The actors. `square` 0 is the human, 1 is the AI. Their eyes are the two bars of the logo.
 * look: where they look (-1 to 1), open: how far the eyes are open, squash: flatter when positive.
 */
export function actor(x, y, r, { square = 0, color, eye = C.ink, look = [0, 0], open = 1, squash = 0, turn = 0, eyes = 1, tilt = 0 } = {}) {
  at(x, y + r * squash * 0.9, turn, [1 + squash, 1 - squash], () => {
    g.fillStyle = color || (square > 0.5 ? C.amber : C.white);
    g.beginPath(); g.roundRect(-r * lerp(1, 0.94, square), -r * lerp(1, 0.94, square), 2 * r * lerp(1, 0.94, square), 2 * r * lerp(1, 0.94, square), r * lerp(1, 0.19, square)); g.fill();
    if (eyes <= 0) return;
    g.globalAlpha *= eyes; g.rotate(-turn + tilt);
    const h = r * 0.62 * Math.max(0.09, open), ex = look[0] * r * 0.3, ey = look[1] * r * 0.26 - r * 0.12;
    bar(ex - r * 0.33, ey - h / 2, r * 0.23, h, eye, r * 0.06);
    bar(ex + r * 0.17, ey - h / 2, r * 0.13, h, eye, r * 0.05);
  });
}
/** Eyes that close for a moment every now and then. */
export const blink = (t, seed = 0) => { const p = (t + seed * 1.7) % 2.9; return p < 0.13 ? Math.abs(p - 0.065) / 0.065 : 1; };
/** The baton: a thin bar, held by nobody. */
export const baton = (x, y, turn, length = 190, color = C.white) => at(x, y, turn, 1, () => { bar(-6, -length, 11, length, color, 5); dot(0, 0, 13, color); });

const pictures = {};
export async function load(names, folder) {
  await Promise.all(names.map(async (n) => { const i = new Image(); i.src = `${folder}/${n}.webp`; await i.decode(); pictures[n] = i; }));
}
export function photo(name, x, y, w, r = 16) {
  const i = pictures[name], h = (w * i.height) / i.width;
  g.save(); g.beginPath(); g.roundRect(x, y, w, h, r); g.clip(); g.imageSmoothingQuality = "high"; g.drawImage(i, x, y, w, h); g.restore();
  return h;
}
export function piece(name, sx, sy, sw, sh, x, y, w, h) { const i = pictures[name]; g.drawImage(i, sx * i.width, sy * i.height, sw * i.width, sh * i.height, x, y, w, h); }

/** Five lines across the screen that swing when somebody hits them. */
export function staff(y, gap, color, { width = 3, swing = 0, t = 0, from = 0, to = W, alpha = 1 } = {}) {
  g.save(); g.globalAlpha *= alpha; g.strokeStyle = color; g.lineWidth = width;
  for (let n = 0; n < 5; n++) {
    g.beginPath();
    for (let x = from; x <= to; x += 16) {
      const shape = Math.sin((Math.PI * (x - from)) / (to - from || 1));
      const yy = y + (n - 2) * gap + shape * swing * Math.sin(x * 0.008 * (n + 1) + t * (34 + n * 7));
      x === from ? g.moveTo(x, yy) : g.lineTo(x, yy);
    }
    g.stroke();
  }
  g.restore();
}

/** The outline of a part as 64 points, so that any letter can turn into any other. */
export function outline(p, ox, s, x, y) {
  const pts = [];
  const add = (a, b) => pts.push([x + (ox + a) * s, y - b * s]);
  if (p.curved) for (let c = 0; c < 4; c++) {
    const [a, b, d, e] = p.pts.slice(c * 4, c * 4 + 4);
    for (let i = 0; i < 16; i++) { const u = i / 15, v = 1 - u; add(v ** 3 * a[0] + 3 * v * v * u * b[0] + 3 * v * u * u * d[0] + u ** 3 * e[0], v ** 3 * a[1] + 3 * v * v * u * b[1] + 3 * v * u * u * d[1] + u ** 3 * e[1]); }
  } else {
    // Slanted bars start at the bottom left. Turned so that both kinds begin at the top left.
    const q = [p.pts[1], p.pts[2], p.pts[3], p.pts[0]];
    for (let c = 0; c < 4; c++) for (let i = 0; i < 16; i++) { const k = i / 16; add(lerp(q[c][0], q[(c + 1) % 4][0], k), lerp(q[c][1], q[(c + 1) % 4][1], k)); }
  }
  return pts;
}
export { glyph, line, trace, CAP };
