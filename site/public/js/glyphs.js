// SPDX-License-Identifier: GPL-3.0-or-later
// "Da Capo", the typeface of the website and the trailer.
//
// Every letter is made of the parts of the IterumOS logo: a thick bar, a thin bar, a circle, and
// the circle again as a square. Parts never touch, as in the logo. `round` goes from 1 (the first
// time) to 0 (again, changed), so a letter can be played twice and never look the same.
//
// This file is the only source of the shapes. `build_font.mjs` turns them into a font, and the
// trailer draws the parts one by one so that they can move on their own.
//
// Units: 1000 to the em, capitals are 700 high, y points up from the baseline.

export const CAP = 700;
export const DEFAULTS = { thick: 200, round: 1 };

/**
 * The outline of a box whose corners can be elliptic: four corners of four points each
 * (start, two handles, end), so any two boxes can be blended into each other.
 */
export function box(x, y, w, h, corners, round) {
  const small = Math.min(12, w / 2, h / 2), K = 0.5523;
  const size = (i) => {
    const full = corners[i] || [small, small];
    return [small + (full[0] - small) * round, small + (full[1] - small) * round];
  };
  const [tl, tr, br, bl] = [0, 1, 2, 3].map(size), r = x + w, t = y + h, k = 1 - K;
  return [
    [x, t - tl[1]], [x, t - tl[1] * k], [x + tl[0] * k, t], [x + tl[0], t],
    [r - tr[0], t], [r - tr[0] * k, t], [r, t - tr[1] * k], [r, t - tr[1]],
    [r, y + br[1]], [r, y + br[1] * k], [r - br[0] * k, y], [r - br[0], y],
    [x + bl[0], y], [x + bl[0] * k, y], [x, y + bl[1] * k], [x, y + bl[1]],
  ];
}

/** Draws the outline of a part. `to` has moveTo, lineTo, bezierCurveTo and closePath, like a canvas. */
export function trace(part, to, map = (x, y) => [x, y]) {
  const p = part.pts.map(([a, b]) => map(a, b));
  to.moveTo(...p[0]);
  if (part.curved) for (let i = 0; i < 16; i += 4) {
    if (i) to.lineTo(...p[i]);
    to.bezierCurveTo(...p[i + 1], ...p[i + 2], ...p[i + 3]);
  } else for (const q of p.slice(1)) to.lineTo(...q);
  to.closePath();
}

/** Builds the parts of one letter. `kind` is what the part is in the logo, for whoever animates it. */
function pen({ thick, round }) {
  const parts = [];
  const add = (kind, pts, x, y, w, h, curved = false) => parts.push({ kind, pts, x, y, w, h, curved });
  const rect = (kind, x, y, w, h, corners = []) => add(kind, box(x, y, w, h, corners, round), x, y, w, h, true);
  return {
    parts,
    T: thick, G: 32,
    bar: (x, y, w, h) => rect(w >= 120 && h > 300 ? "thick" : "thin", x, y, w, h),
    dot: (x, y, d) => rect("dot", x, y, d, d, Array(4).fill([d / 2, d / 2])),
    oval: (x, y, w, h) => rect("bowl", x, y, w, h, Array(4).fill([w / 2, h / 2])),
    left: (x, y, w, h) => rect("bowl", x, y, w, h, [[w, h / 2], 0, 0, [w, h / 2]]),
    right: (x, y, w, h) => rect("bowl", x, y, w, h, [0, [w, h / 2], [w, h / 2], 0]),
    cup: (x, y, w, h) => rect("bowl", x, y, w, h, [0, 0, [w / 2, h], [w / 2, h]]),
    // One round corner: tl, tr, br or bl.
    quarter: (x, y, w, h, which) => {
      const c = [0, 0, 0, 0];
      c[["tl", "tr", "br", "bl"].indexOf(which)] = [w, h];
      rect("bowl", x, y, w, h, c);
    },
    // A slanted bar from the bottom (x0) to the top (x1), cut level at both ends.
    slant: (x0, y0, x1, y1, w) => {
      const p = [[x0, y0], [x1, y1], [x1 + w, y1], [x0 + w, y0]];
      add(w >= 120 ? "thick" : "thin", p, Math.min(x0, x1), y0, Math.abs(x1 - x0) + w, y1 - y0);
    },
    poly: (p) => {
      const xs = p.map((q) => q[0]), ys = p.map((q) => q[1]);
      const x = Math.min(...xs), y = Math.min(...ys);
      add("bowl", p, x, y, Math.max(...xs) - x, Math.max(...ys) - y);
    },
  };
}

const H = CAP, t = 84, S = 122; // thin upright, lying bar

/** Every letter: draws itself and returns its width. */
const LETTERS = {
  A: (p) => { const a = p.T; p.slant(0, 0, 190, H, t); p.slant(330, 0, 190 + t + p.G - 10, H, a); p.dot(168, 0, 150); return 330 + a; },
  B: (p) => { const x = p.T + p.G; p.bar(0, 0, p.T, H); p.right(x, 369, 214, 331); p.right(x, 0, 244, 331); return x + 244; },
  C: (p) => { p.left(0, 0, 310, H); p.quarter(348, 452, 176, 248, "tr"); p.quarter(348, 0, 176, 248, "br"); return 524; },
  D: (p) => { const x = p.T + p.G; p.bar(0, 0, p.T, H); p.right(x, 0, 300, H); return x + 300; },
  E: (p) => { const x = p.T + p.G; p.bar(0, 0, p.T, H); p.bar(x, H - S, 222, S); p.dot(x, 268, 164); p.bar(x, 0, 222, S); return x + 222; },
  F: (p) => { const x = p.T + p.G; p.bar(0, 0, p.T, H); p.bar(x, H - S, 222, S); p.dot(x, 268, 164); return x + 222; },
  G: (p) => { p.left(0, 0, 310, H); p.quarter(348, 452, 200, 248, "tr"); p.quarter(348, 0, 200, 340, "br"); return 548; },
  H: (p) => { const x = p.T + p.G; p.bar(0, 0, p.T, H); p.dot(x, 268, 164); p.bar(x + 164 + p.G, 0, t + 26, H); return x + 164 + p.G + t + 26; },
  I: (p) => { p.bar(0, 0, p.T, H); return p.T; },
  J: (p) => { p.quarter(0, 0, 190, 250, "bl"); p.bar(190 + p.G, 0, p.T, H); return 190 + p.G + p.T; },
  K: (p) => { const x = p.T + p.G; p.bar(0, 0, p.T, H); p.quarter(x, 369, 250, 331, "br"); p.quarter(x, 0, 250, 331, "tr"); return x + 250; },
  L: (p) => { const x = p.T + p.G; p.bar(0, 0, p.T, H); p.bar(x, 0, 214, S + 20); return x + 214; },
  M: (p) => { const x = p.T + p.G, m = 250; p.bar(0, 0, p.T, H); p.poly([[x, H], [x + m, H], [x + m / 2 + 20, 210], [x + m / 2 - 20, 210]]); p.bar(x + m + p.G, 0, p.T, H); return x + m + p.G + p.T; },
  N: (p) => { const w = p.T + 170; p.bar(0, 0, t + 20, H); p.slant(t + 20 + p.G + 170, 0, t + 20 + p.G, H, p.T); p.bar(t + 20 + p.G * 2 + w, 0, t + 20, H); return 2 * (t + 20 + p.G) + w; },
  O: (p) => { p.left(0, 0, 306, H); p.right(306 + p.G, 0, 306, H); return 612 + p.G; },
  P: (p) => { const x = p.T + p.G; p.bar(0, 0, p.T, H); p.right(x, 290, 250, 410); return x + 250; },
  Q: (p) => { p.left(0, 0, 306, H); p.quarter(306 + p.G, 236, 306, 464, "tr"); p.dot(306 + p.G + 60, 0, 198); return 612 + p.G; },
  R: (p) => { const x = p.T + p.G; p.bar(0, 0, p.T, H); p.right(x, 330, 246, 370); p.quarter(x, 0, 256, 292, "tr"); return x + 256; },
  S: (p) => { p.left(0, 369, 262, 331); p.bar(262 + p.G, H - S - 16, 180, S + 16); p.right(218, 0, 262, 331); p.bar(0, 0, 180, S + 16); return 480; },
  T: (p) => { const w = p.T + 320; p.bar(0, H - S - 14, w, S + 14); p.bar(160, 0, p.T, H - S - 14 - p.G); return w; },
  U: (p) => { const w = p.T + 240, b = 250; p.bar(0, b + p.G, p.T, H - b - p.G); p.bar(w - t - 26, b + p.G, t + 26, H - b - p.G); p.cup(0, 0, w, b); return w; },
  V: (p) => { const a = p.T; p.slant(196, 0, 0, H, a); p.slant(196 + a + p.G - 24, 0, a + p.G + 330, H, t); return a + p.G + 330 + t; },
  W: (p) => { const a = p.T; let x = 0; p.slant(130, 0, 0, H, a); x = 130 + a + 20; p.slant(x, 0, x + 86, H, t); x += t + 24; p.slant(x + 96, 0, x + 86, H, a); x += 96 + a + 20; p.slant(x, 0, x + 120, H, t); return x + 120 + t; },
  X: (p) => { const a = p.T; p.slant(330, 0, 0, H, a); p.slant(0, 0, 118, 284, t + 30); p.slant(a + 176, 416, a + 294, H, t + 30); return 330 + a; },
  Y: (p) => { const a = p.T, w = 230; p.quarter(0, 330, w, 370, "bl"); p.quarter(w + p.G, 330, w, 370, "br"); p.bar(w + p.G / 2 - a / 2, 0, a, 292); return 2 * w + p.G; },
  Z: (p) => { const w = p.T + 260; p.bar(0, H - S, w, S); p.slant(0, S + p.G, w - p.T, H - S - p.G, p.T); p.bar(0, 0, w, S); return w; },
  0: (p) => { p.left(0, 0, 236, H); p.right(236 + p.G, 0, 236, H); return 472 + p.G; },
  1: (p) => { p.quarter(0, 452, 130, 248, "bl"); p.bar(130 + p.G, 0, p.T, H); return 130 + p.G + p.T; },
  2: (p) => { p.bar(0, H - S - 16, 170, S + 16); p.right(170 + p.G, 369, 256, 331); p.quarter(0, S + p.G, 300, 331 - S, "tl"); p.bar(0, 0, 464, S); return 464; },
  3: (p) => { p.bar(0, H - S - 16, 164, S + 16); p.right(164 + p.G, 369, 230, 331); p.right(164 + p.G, 0, 262, 331); p.bar(0, 0, 164, S + 16); return 464; },
  4: (p) => { const w = 250; p.poly([[0, 230], [0, 300], [w - 60, H], [w, H], [w, 230]]); p.bar(w + p.G, 0, p.T, H); p.bar(0, 92, w, 100); return w + p.G + p.T; },
  5: (p) => { p.bar(0, H - S, 440, S); p.bar(0, 372, 176, H - S - p.G - 372); p.right(176 + p.G, 0, 256, 440); p.bar(0, 0, 176, S + 10); return 464; },
  6: (p) => { p.left(0, 0, 230, H); p.right(230 + p.G, 0, 226, 410); p.quarter(230 + p.G, 500, 180, 200, "tr"); return 456 + p.G; },
  7: (p) => { const w = 470; p.bar(0, H - S - 10, w, S + 10); p.slant(70, 0, w - p.T, H - S - 10 - p.G, p.T); return w; },
  8: (p) => { p.oval(28, 385, 408, 315); p.oval(0, 0, 464, 347); return 464; },
  9: (p) => { p.right(226 + p.G, 0, 230, H); p.left(0, 290, 226, 410); p.quarter(46, 0, 180, 200, "bl"); return 456 + p.G; },
  ".": (p) => { p.dot(0, 0, 164); return 164; },
  ",": (p) => { p.dot(0, 0, 164); p.slant(10, -110, 66, -22, 74); return 164; },
  ":": (p) => { p.dot(0, 60, 164); p.dot(0, 400, 164); return 164; },
  "!": (p) => { p.bar(0, 164 + p.G + 10, p.T, H - 174 - p.G); p.dot(p.T / 2 - 82, 0, 164); return p.T; },
  "?": (p) => { p.bar(0, H - S - 16, 150, S + 16); p.right(150 + p.G, 330, 250, 370); p.bar(100, 164 + p.G, 150, 128); p.dot(93, 0, 164); return 438; },
  "-": (p) => { p.bar(0, 290, 240, S); return 240; },
  "–": (p) => { p.bar(0, 290, 420, S); return 420; },
  "+": (p) => { p.bar(0, 290, 420, S); p.bar(149, 141, S, 420); return 420; },
  "=": (p) => { p.bar(0, 390, 400, S); p.bar(0, 190, 400, S); return 400; },
  "/": (p) => { p.slant(0, -40, 230, H + 40, 110); return 340; },
  "'": (p) => { p.bar(0, 440, 110, 260); return 110; },
  '"': (p) => { p.bar(0, 440, 110, 260); p.bar(110 + p.G, 440, 110, 260); return 220 + p.G; },
  "%": (p) => { p.dot(0, 470, 230); p.slant(110, 0, 330, H, 110); p.dot(330, 0, 230); return 560; },
  "&": (p) => { p.oval(60, 400, 300, 300); p.left(0, 0, 250, 362); p.quarter(250 + p.G, 0, 230, 362, "tr"); return 518; },
  "(": (p) => { p.left(0, -60, 200, 820); return 200; },
  ")": (p) => { p.right(0, -60, 200, 820); return 200; },
  "#": (p) => { p.bar(80, 0, 90, H); p.bar(290, 0, 90, H); p.bar(0, 430, 460, 90); p.bar(0, 180, 460, 90); return 460; },
  // The repeat sign itself, as in the logo: end of the piece, back to the beginning.
  "|": (p) => { p.bar(0, 0, t, H); return t; },
  " ": () => 170,
};
// Quotation marks and the apostrophe people really type.
LETTERS["’"] = LETTERS["'"];
LETTERS["“"] = LETTERS["”"] = LETTERS['"'];

export const SPACING = 82;
export const characters = Object.keys(LETTERS);

/** The parts and the width of one letter. */
export function glyph(char, options = {}) {
  const o = { ...DEFAULTS, ...options };
  const draw = LETTERS[char.toUpperCase()] || LETTERS["?"];
  const p = pen(o);
  const width = draw(p);
  return { width, parts: p.parts };
}

/** Pairs that need to stand closer, in units. */
const CLOSER = { AT: 110, TA: 110, AV: 150, VA: 150, AY: 100, YA: 100, LT: 130, LY: 110, TO: 40, OT: 40, "T.": 120, "Y.": 90, "P.": 90, "V.": 120, "F.": 90, PA: 90, RA: 0, AW: 120, WA: 120, TS: 30, CT: 30, LV: 120, "7.": 110, AG: 30, GA: 10, AO: 40, OA: 40, AC: 40, "L'": 90, FA: 80, KA: 0, TJ: 90 };
export const kerning = (a, b) => -(CLOSER[(a + b).toUpperCase()] || 0);

/** Lays a line of text out. Returns every letter with its place, and the width of the line in units. */
export function line(text, options = {}) {
  const { spacing = SPACING, styles } = options;
  let x = 0;
  const letters = [];
  [...text].forEach((char, i) => {
    if (i) x += kerning(text[i - 1], char);
    const g = glyph(char, styles ? { ...options, ...styles(i, char) } : options);
    letters.push({ char, x, ...g });
    x += g.width + spacing;
  });
  return { letters, width: Math.max(0, x - spacing) };
}
