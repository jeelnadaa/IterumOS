// SPDX-License-Identifier: GPL-3.0-or-later
// The trailer, as one function of time. Every frame can be drawn on its own, in any order.
// The scenes follow script.json (the narrator) and score.py (the music: a beat is half a second).
//
// Jokes need time, and some were put in later. `stretch` in script.json lists pairs: a moment on the clock of
// the film, and the moment in the scenes as they were first drawn. Between two pairs a scene runs slower.
import { W, H, C, clamp, lerp, ease, seg, ring, chance, g, fill, at, bar, dot, say, measure, fit, big, land, actor, blink, baton, photo, piece, staff, outline, line } from "./kit.js";
import { NUMBERS } from "../public/js/numbers.js";

export const PICTURES = ["windows-work", "mac-work", "iterum-work", "iterum-desk", "windows-start", "set-dark-bottom", "set-dark-left", "set-dark-top", "mac-start"];

const { sin, cos, PI, floor, max, min, abs } = Math;
const FLOOR = 850, PAUSE = 2;
let said = () => 0, now = 0;
/** Goes through a list of pairs [from, to], in straight lines. */
const along = (pairs, x, a = 0, b = 1) => { const i = Math.max(1, pairs.findIndex((p) => p[a] >= x)); const [p, q] = [pairs[i - 1], pairs[i]]; return p[b] + ((x - p[a]) / (q[a] - p[a])) * (q[b] - p[b]); };

/** The two bars of the logo sweep over the screen, and the next scene is behind them. */
function sweep(t, a, first, second, before, after, seconds = 0.7) {
  const k = seg(t, a, a + seconds, ease.both);
  if (k <= 0) return before();
  if (k >= 1) return after();
  const x = lerp(-900, W + 300, k);
  before();
  g.save(); g.beginPath(); g.rect(0, 0, max(0, x), H); g.clip(); after(); g.restore();
  bar(x, -20, 420, H + 40, first, 0); bar(x + 520, -20, 130, H + 40, second, 0);
}

// 0 to 2 s --------------------------------------------------------------------
function tuning(t) {
  fill(C.ink);
  staff(H / 2, 74, C.white, { width: 2, swing: 26 * seg(t, 0.1, 1.2) * (1 - seg(t, 1.5, 2)), t, alpha: 0.32 });
  const show = seg(t, 0.15, 0.5) * (1 - seg(t, 1.75, 1.95));
  g.save(); g.globalAlpha = show; bar(W / 2 - 520, H / 2 - 82, 1040, 158, C.ink, 0); g.restore();
  say("The following operating system was vibe-coded.", W / 2, H / 2 - 14, 44, C.white, { align: "center", alpha: show });
  say("Listener discretion is advised.", W / 2, H / 2 + 46, 34, C.amber, { align: "center", alpha: seg(t, 0.8, 1.1) * show });
}

// 2 to 16 s: a human asks -------------------------------------------------------
const ASK = "make me an operating system.", ASK2 = " no mistakes.";
function ask(t) {
  fill(C.cobalt);
  // The day it really happened: the first commit of the project.
  const away = seg(t, 6.1, 6.7, ease.in);
  at(0, -away * 1000, 0, 1, () => {
    big("30", 1830, 560, 420, C.pink, { align: "right", move: land(t, 3.1, { from: -700, each: 0.07 }) });
    big("DEC", 1830, 800, 170, C.white, { align: "right", move: land(t, 3.6, { from: -500, each: 0.04 }) });
    say("18:39, says the first commit", 1830, 888, 34, C.white, { align: "right", alpha: seg(t, 4.3, 4.7) * 0.9 });
  });
  bar(0, FLOOR + 80, W, 400, C.navy, 0);
  // The podium is the thick bar of the logo, lying down.
  const px = lerp(-500, 180, seg(t, 2.1, 2.7, ease.back));
  bar(px, FLOOR - 10, 420, 90, C.pink, 12); bar(px + 40, FLOOR + 92, 340, 26, "#C95F7C", 6);
  // The human rolls in and jumps onto it.
  const roll = seg(t, 2.6, 3.9, ease.out), hop = seg(t, 4.0, 4.5, ease.line), R = 92;
  const cx = lerp(-140, 390, roll), top = lerp(FLOOR + 80 - R, FLOOR - 10 - R, seg(t, 4.0, 4.45));
  const cy = top - sin(hop * PI) * 150 - (t < 4 ? 0 : 0);
  const early = t < 4 ? 80 : 0;
  // A box to talk to.
  const up = seg(t, 6.3, 6.9, ease.back);
  if (up > 0) {
    const bx = 700, by = lerp(H + 100, 300, up), bw = 1060, bh = 330;
    bar(bx + 16, by + 18, bw, bh, C.navy, 26); bar(bx, by, bw, bh, C.paper, 26);
    say("What should I make?", bx + 54, by + 76, 32, "#7A7060", { weight: 600 });
    const n = floor((t - 7) / 0.075), n2 = floor((t - 12.6) / 0.07);
    const one = ASK.slice(0, clamp(n, 0, ASK.length)), two = ASK2.trim().slice(0, clamp(n2, 0, ASK2.length));
    say(one, bx + 54, by + 170, 52, C.ink, { mono: true, weight: 600 });
    say(two, bx + 54, by + 246, 52, C.red, { mono: true, weight: 600 });
    const typed = two ? measure(two, 52, { mono: true, weight: 600 }) : measure(one, 52, { mono: true, weight: 600 });
    if ((t * 2) % 1 < 0.6 || t < 9.2) bar(bx + 62 + typed, by + (two || t > 12.3 ? 204 : 128), 24, 52, C.cobalt, 3);
    const press = seg(t, 13.5, 13.65) - seg(t, 13.7, 13.9);
    at(bx + bw - 92, by + bh - 82, 0, 1 - press * 0.16, () => { bar(-42, -42, 84, 84, C.cobalt, 16); g.fillStyle = C.white; g.beginPath(); g.moveTo(0, -20); g.lineTo(20, 4); g.lineTo(7, 4); g.lineTo(7, 22); g.lineTo(-7, 22); g.lineTo(-7, 4); g.lineTo(-20, 4); g.fill(); });
  }
  // The plan. It has two points, and then it is gone too.
  const page = seg(t, 9.5, 9.8, ease.back), nopants = said.clock("vibe", 2), gone = seg(now, nopants + 1.5, nopants + 1.95, ease.in);
  if (page > 0 && gone < 1) at(560 + gone * 300, 545 - page * 40 + gone * 700, -0.1 + gone * 2.4, page, () => {
    bar(-128, -158, 256, 316, C.white, 8); big("PLAN", 0, -88, 42, C.ink, { align: "center" }); bar(-98, -66, 196, 6, C.ink, 0);
    say("1. ???", -98, -14, 38, C.ink, { mono: true, weight: 700 }); say("2. an OS", -98, 46, 38, C.ink, { mono: true, weight: 700 }); say("pants: no", -98, 116, 30, C.red, { mono: true, weight: 700, alpha: seg(now, nopants, nopants + 0.12) });
  });
  // "Only a vibe."
  const vibe = seg(now, said.clock("vibe", 3) - 0.35, said.clock("vibe", 3) + 0.2) * (1 - seg(t, 13.6, 14.1));
  if (vibe > 0) for (let n = 0; n < 3; n++) {
    g.save(); g.globalAlpha = vibe * (1 - n * 0.25); g.strokeStyle = C.pink; g.lineWidth = 15; g.lineCap = "round"; g.beginPath();
    for (let i = 0; i <= 40; i++) { const a = -PI * 0.92 + (i / 40) * PI * 0.84, r = 150 + n * 48 + sin(i * 0.9 + t * 11 + n) * 9; g[i ? "lineTo" : "moveTo"](390 + cos(a) * r, cy + sin(a) * r); }
    g.stroke(); g.restore();
  }
  // The AI turns up, ready for anything.
  const pop = seg(t, 13.9, 14.35, ease.back);
  if (pop > 0) actor(1230, lerp(FLOOR + 260, FLOOR - 6, pop), 88, { square: 1, look: [-0.8, -0.3], open: 1.15 * blink(t, 3), squash: -ring(t, 14.0, 16, 6) * 0.18 });
  const look = t < 6.4 ? [roll < 1 ? 1 : 0.7, -0.4] : t < 9.4 ? [1, -0.6] : t < 11.4 ? [0.7, -0.5] : t < 12.5 ? [0, -0.9] : [1, -0.3];
  actor(cx, cy + early * (1 - seg(t, 4.0, 4.2)) * 0, R, { turn: t < 4 ? (cx / R) : 0, look, open: blink(t, 1) * (t > 11.6 && t < 12.6 ? 0.45 : 1), squash: ring(t, 4.5, 20, 7) * 0.2, eyes: seg(t, 3.3, 3.6) });
  // Tap, tap, tap.
  if (t > 13.0) {
    const lift = seg(t, 13.0, 13.4, ease.back);
    const tap = [14.5, 15, 15.5].reduce((s, b) => s + max(0, 1 - abs(t - b) * 9), 0), big_ = seg(t, 15.62, 15.95, ease.in);
    baton(545, cy + 10, lerp(-0.2, 0.62, lift) + tap * 0.35 - (lift > 0.9 ? 0.25 : 0) - seg(t, 15.55, 15.75) * 1.0 + big_ * 2.6, 200 * lift);
    [14.5, 15, 15.5].forEach((b) => { const k = seg(t, b, b + 0.28); if (k > 0 && k < 1) for (let n = 0; n < 5; n++) { const a = -1.9 + n * 0.55; at(700, FLOOR - 190, a, 1, () => bar(30 + k * 70, -7, 60 * (1 - k), 14, C.amber, 6)); } });
  }
}

// 16 to 22 s: the first draft ----------------------------------------------------
const SLOP = ["Seamless", "10x", "AI-powered", "Unlock", "Next-gen", "Effortless", "Elevate", "Supercharge", "Magical", "Reimagined", "Blazing fast", "Delight"];
function sparkle(x, y, r, color) { g.fillStyle = color; g.beginPath(); for (let i = 0; i < 4; i++) { const a = (i * PI) / 2 - PI / 2; g[i ? "lineTo" : "moveTo"](x + cos(a) * r, y + sin(a) * r); g.quadraticCurveTo(x, y, x + cos(a + PI / 2) * r, y + sin(a + PI / 2) * r); } g.fill(); }
const slop = (text, x, y, size, weight, color, align = "center") => { g.font = `${weight} ${size}px Slop`; g.fillStyle = color; g.textAlign = align; g.fillText(text, x, y); };
function draft(t) {
  const stop = seg(t, 21.5, 22.4, ease.in), v = min(t, 21.5) - 16;
  const sky = g.createLinearGradient(0, 0, W, H); sky.addColorStop(0, "#5B21F0"); sky.addColorStop(0.5, "#B026E8"); sky.addColorStop(1, "#FF4FA0");
  g.fillStyle = sky; g.fillRect(0, 0, W, H);
  for (let n = 0; n < 7; n++) { const x = chance(n) * W + sin(v * 1.7 + n) * 140, y = chance(n + 9) * H + cos(v * 1.3 + n * 2) * 110, r = 260 + chance(n + 4) * 220, o = g.createRadialGradient(x, y, 0, x, y, r); o.addColorStop(0, n % 2 ? "#22D3FFAA" : "#FFFFFF66"); o.addColorStop(1, "#FFFFFF00"); g.fillStyle = o; g.fillRect(0, 0, W, H); }
  const fall = (n) => stop * stop * (900 + chance(n) * 900);
  // The window of the future.
  at(W / 2, 470 + fall(1) * 0.9, sin(v * 2.2) * 0.02 + stop * 0.5, 0.75 + 0.25 * seg(t, 16, 16.4, ease.back), () => {
    g.shadowColor = "#FF5BF0"; g.shadowBlur = 90;
    const edge = g.createLinearGradient(-520, -280, 520, 280); edge.addColorStop(0, "#22D3FF"); edge.addColorStop(0.5, "#FF5BF0"); edge.addColorStop(1, "#FFC24B");
    g.fillStyle = edge; g.beginPath(); g.roundRect(-528, -288, 1056, 576, 56); g.fill(); g.shadowBlur = 0;
    g.fillStyle = "#1B0F3BEE"; g.beginPath(); g.roundRect(-520, -280, 1040, 560, 50); g.fill();
    sparkle(-250, -190, 26, "#FFD75E"); slop("Your OS, reimagined", 26, -174, 44, 700, "#FFFFFF");
    slop("Revolutionize", 0, -48, 124, 800, edge); slop("your everything", 0, 58, 92, 800, "#FFFFFF");
    slop("The world’s first agentic, quantum-ready vibe layer.", 0, 118, 31, 400, "#CFC3FF");
    g.fillStyle = edge; g.beginPath(); g.roundRect(-300, 158, 290, 76, 38); g.fill(); slop("Get started", -155, 207, 31, 700, "#FFFFFF");
    g.strokeStyle = "#FFFFFF88"; g.lineWidth = 3; g.beginPath(); g.roundRect(14, 158, 290, 76, 38); g.stroke(); slop("Watch the magic", 159, 207, 31, 600, "#FFFFFF");
  });
  // And pills. So many pills.
  SLOP.concat(SLOP.slice(0, 8)).forEach((word, n) => {
    const a = 0.25 + n * 0.17; if (v < a) return;
    const k = seg(v, a, a + 0.35, ease.back), side = n % 2 ? 1 : -1;
    const x = W / 2 + side * (560 + chance(n * 3) * 330) + sin(v * 2.6 + n) * 26, y = 90 + chance(n * 7 + 1) * 850 + cos(v * 3 + n * 1.3) * 28 + fall(n + 3);
    g.font = "700 34px Slop"; const w = g.measureText(word).width + 96;
    at(x, y, sin(v * 3 + n) * 0.09 + stop * (chance(n) - 0.5) * 5, k, () => {
      g.shadowColor = "#FFFFFF"; g.shadowBlur = 34; g.fillStyle = ["#FFFFFF44", "#22D3FF77", "#FF5BF099"][n % 3]; g.beginPath(); g.roundRect(-w / 2, -36, w, 72, 36); g.fill(); g.shadowBlur = 0;
      g.strokeStyle = "#FFFFFFBB"; g.lineWidth = 2; g.stroke(); sparkle(-w / 2 + 38, 0, 15, "#FFF3B0"); slop(word, 16, 12, 34, 700, "#FFFFFF");
    });
  });
  for (let n = 0; n < 26; n++) sparkle(chance(n + 50) * W, ((chance(n + 80) * H + v * 60) % H) + fall(n), 10 + 16 * abs(sin(v * 5 + n)), "#FFFFFF");
  // The maker is very proud.
  actor(1010, 906 - abs(sin(v * 6.3)) * 26 * (1 - stop), 84, { square: 1, look: [t > 20.8 ? -1 : sin(v * 2) * 0.6, -0.5], open: 1.25, squash: sin(v * 12.6) * 0.06 * (1 - stop) });
  actor(560, 902, 88, { look: [t > 18.5 ? 0.9 : 0.6, -0.5], open: (t > 20 ? 0.32 : t > 18 ? 0.6 : 1.2) * blink(t, 2) });
}

// 22 to 24 s: one word --------------------------------------------------------------
function verdict(t) {
  fill(C.paper);
  const hit = t >= 23;
  bar(0, 1022, W, 80, C.ink, 0);
  actor(560, 934, 88, { color: C.ink, eye: C.paper, look: [0.9, hit ? -0.1 : 0], open: t < 23 ? 0.32 * (t > 22.45 && t < 22.6 ? 0.15 : 1) : 1, squash: ring(t, 23, 20, 6) * 0.16 });
  actor(1010, 938, 84, { square: 1, look: [-0.9, 0], open: hit ? 1.4 : 1.15 * (t > 22.7 && t < 22.82 ? 0.1 : 1), squash: hit ? -ring(t, 23, 22, 6) * 0.12 : 0 });
  if (hit) big("AGAIN.", W / 2, 720, fit("AGAIN.", 1680), C.red, { align: "center", move: (i, j) => { const k = seg(t, 23, 23.16, ease.out); return { scale: lerp(1.5, 1, k), x: ring(t, 23, 60, 9) * 14 * (chance(i * 5 + j) - 0.5) * 3 }; } });
}

// 24 to 34 s: and again -------------------------------------------------------------
function takes(t) {
  const n = floor((t - 24) / 0.5), v = t - 24 - n * 0.5, k = seg(v, 0, 0.2), mid = W / 2;
  const colors = [[C.red, C.paper], [C.teal, C.paper], [C.paper, C.ink], [C.amber, C.ink], [C.cobalt, C.pink], [C.pink, C.navy], [C.green, C.gold], [C.navy, C.amber], [C.gold, C.brown], [C.white, C.cobalt]];
  const [back, front] = colors[n % 10]; fill(back);
  const c = { align: "center" }, two = (a, b, col = front) => { big(a, mid, 500, min(330, fit(a, 1650)), col, { ...c, move: () => ({ x: (1 - k) * -500 }) }); big(b, mid, 890, min(330, fit(b, 1650)), col, { ...c, move: () => ({ x: (1 - k) * 500 }) }); };
  const scenes = [
    () => { big("AGAIN,", mid, 760, fit("AGAIN,", 1760), front, { ...c, move: (i, j) => ({ y: (1 - k) * (j % 2 ? -600 : 600) }) }); },
    () => two("BUT", "BETTER."),
    () => { big("LESS", mid, 440, 300, front, c); big("PURPLE.", mid, 860, fit("PURPLE.", 1660), "#8B35F0", c); bar(100, 640, 1740 * seg(v, 0.1, 0.32), 90, C.red, 4); },
    () => big("AGAIN.", mid, 780, fit("AGAIN.", 1700), front, { ...c, round: 1 - seg(v, 0.05, 0.4) }),
    () => { for (let i = 0; i < 14; i++) dot(mid + cos(i * 0.45) * k * 860, 560 + sin(i * 0.45) * k * 440, 46 * (1 - v), i % 2 ? C.amber : C.white); at(mid, 540, 0, 0.55 + 0.45 * ease.back(k), () => { big("MAKE IT", 0, -40, 260, front, c); big("POP.", 0, 330, 300, C.white, c); }); },
    () => big("TOO MUCH POP.", mid, 562, 46, front, c),
    () => { for (let r = 0; r < 6; r++) big("AGAIN AGAIN AGAIN AGAIN", mid + (r % 2 ? 1 : -1) * (v * 700 - 160), 160 + r * 178, 140, r % 2 ? front : C.paper, { ...c, round: r % 2 }); },
    () => { big("WHY IS IT", mid, 470, 260, front, { ...c, move: (i) => ({ y: sin(v * 38 + i * 1.6) * 34 }) }); big("BEEPING?", mid, 860, fit("BEEPING?", 1500), C.white, { ...c, move: (i) => ({ y: sin(v * 38 + i * 1.6 + 2) * 40, turn: sin(v * 44 + i) * 0.07 }) }); },
    () => at(mid, 540, 0, 1 + v * 2.6, () => big("BIGGER", 0, 190, fit("BIGGER", 1700), front, c)),
    () => at(mid, 540, 0, max(0.08, 1 - v * 1.9), () => big("NO, SMALLER", 0, 90, fit("NO, SMALLER", 1500), front, c)),
    () => { g.save(); g.translate(mid, 540); g.rotate(-PI / 2 * ease.back(k)); big("AGAIN.", 0, 170, fit("AGAIN.", 980), front, c); g.restore(); say("(it is sideways now)", 1560, 560, 40, front, { ...c, alpha: seg(v, 0.15, 0.2) }); },
    () => two("AS I SAID", "BEFORE:"),
    () => { big("YOU’RE", mid, 330, 190, front, c); big("ABSOLUTELY", mid, 600, fit("ABSOLUTELY", 1560), front, c); big("RIGHT!", mid, 860, 200, C.amber, { ...c, move: () => ({ scale: ease.back(k), turn: sin(v * 30) * 0.03 }) }); },
    () => two("IT WORKS.", "DON’T TOUCH."),
    () => two("WHO", "TOUCHED IT?"),
    () => { big("FINAL FINAL", mid, 480, fit("FINAL FINAL", 1700), front, c); big("(REAL)", mid, 860, 270, C.red, { ...c, move: () => ({ scale: ease.back(k) }) }); },
  ];
  if (n < 16) scenes[n]();
  else {
    // Faster than anybody can read. Only the letters are fast: the background changes twice a second,
    // because more than three flashes a second can cause seizures.
    const f = floor((t - 32) / 0.125), [b, a] = colors[[1, 4, 6, 7][n - 16]]; fill(b);
    const s = 1 + ((t - 32) / 1.75) * 0.5;
    if (t < 33.75) at(mid, 540, (f % 2 ? 1 : -1) * 0.03, s, () => big("AGAIN", 0, 220, fit("AGAIN", 1240), a, { ...c, round: f % 2, thick: 130 + (f % 4) * 40 }));
    else fill(C.ink);
  }
  // Who has to do it all.
  if (n < 16) actor(1842, 1003, 50, { square: 1, color: back === C.amber || back === C.gold ? C.ink : C.amber, eye: back === C.amber || back === C.gold ? C.amber : C.ink, look: [sin(t * 25), cos(t * 19) * 0.6], open: 1.2, turn: sin(t * 31) * 0.12 });
}

// 34 to 42 s: the word, and the sign ---------------------------------------------------
function partsOf(text, width, y) {
  const s = fit(text, width) / 700, l = line(text), x = (W - l.width * s) / 2;
  return l.letters.flatMap((q) => q.parts.map((p) => outline(p, q.x, s, x, y)));
}
let FROM, TO;
const LOGO = [["M0,-42 V0", 0, 0, 7], ["M0,-39 V-11 A7.5,7.5 0 0 0 7.5,-3.5 H12 M-7,-26.5 H12", -4, 10, 7], ["M-11.5,-14.2 H11.5 A11.5,11.7 0 1 0 8.6,-7.2", -11.5, 11.5, 7], ["M0,-30 V0 M0,-14 A12.5,12.5 0 0 1 12.5,-26.5 H14", 0, 11, 7], ["M0,-30 V-14 A10.5,10.5 0 0 0 21,-14 V-30 M21,-30 V0", 0, 21, 7], ["M0,-30 V0 M0,-17 A9.25,9.5 0 0 1 18.5,-17 V0 M18.5,-17 A9.25,9.5 0 0 1 37,-17 V0", 0, 37, 7], ["M-18,-21 A18,18.9 0 1 1 18,-21 A18,18.9 0 1 1 -18,-21 Z", -18, 18, 4.2], ["M11.5,-32 C9.8,-37 5.5,-39.9 0,-39.9 C-7,-39.9 -12,-36 -12,-30.6 C-12,-24.2 -6,-22.6 0,-21.2 C6.6,-19.7 13,-17.8 13,-11.3 C13,-5.6 7.6,-2.1 0,-2.1 C-6.6,-2.1 -11.6,-5.2 -13.2,-10.8", -12.5, 13, 4.2]];
const GAPS = [12, 10.5, 12, 9.5, 14.5, 14, 11.5];
/** The real lettering of the logo, from brand/build_logo.py, drawn stroke by stroke. */
function wordmark(x, y, s, color, t, a) {
  let pen = 3.5;
  LOGO.forEach(([d, l, r, w], i) => {
    const k = seg(t, a + i * 0.07, a + i * 0.07 + 0.5, ease.both);
    if (k > 0) at(x + (pen - l) * s, y, 0, s, () => { g.strokeStyle = color; g.lineWidth = w; if (k < 1) g.setLineDash([k * 170, 400]); g.stroke(new Path2D(d)); g.setLineDash([]); });
    pen += r - l + (GAPS[i] || 0);
  });
}
/** The sign at any size. (x, y) is its upper left corner on a grid of 64. */
function sign(x, y, s, { fg = C.white, accent = C.amber } = {}) { bar(x + 8 * s, y + 8 * s, 14 * s, 48 * s, fg, 2.5 * s); bar(x + 28 * s, y + 8 * s, 6 * s, 48 * s, fg, 2 * s); dot(x + 49 * s, y + 20.5 * s, 7.5 * s, fg); bar(x + 42 * s, y + 36.5 * s, 14 * s, 14 * s, accent, 2.5 * s); }

function latin(t) {
  fill(C.ink);
  FROM ||= partsOf("AGAIN", 1300, 690); TO ||= partsOf("ITERUM", 1500, 690);
  if (t < 38) {
    const out = seg(t, 37.55, 37.95, ease.in);
    // A drum roll, the letters change places, and at 35.5: ta-daa. Nobody has to explain it.
    const da = 35.68, burst = seg(t, da, da + 1.1), tremble = t < 35.5 ? seg(t, 34.1, 35.5, ease.in) * 9 : 0;
    staff(560, 90, C.white, { width: 2, alpha: (0.14 + 0.2 * Math.exp(-max(0, t - da) * 2) * (t > da)) * (1 - out), swing: t < da ? 4 + tremble * 3 : 10 + 90 * Math.exp(-(t - da) * 2.6), t });
    if (t > da && out < 1) for (let i = 0; i < 40; i++) {
      // Circles and squares fly out from behind the word, and fall.
      const a = (i / 40) * PI * 2 + chance(i) * 0.3, far = (520 + chance(i + 7) * 620) * burst, size = (16 + chance(i + 3) * 24) * (1 - seg(t, da + 0.8, 37.5, ease.line));
      const x = W / 2 + cos(a) * far * 1.25, y = 530 + sin(a) * far * 0.72 + 260 * (t - da) ** 2, color = [C.amber, C.white, C.pink, C.red][i % 4];
      if (i % 2) at(x, y, t * 5 + i, 1, () => bar(-size, -size, size * 2, size * 2, color, 6)); else dot(x, y, size, color);
    }
    TO.forEach((to, i) => {
      const from = FROM[floor((i / TO.length) * FROM.length)], a = 34.75 + i * 0.016, k = seg(t, a, a + 0.5, ease.both), show = seg(t, 33.95, 34.15);
      const grow = 1 + 0.16 * (t > 35.5 ? Math.exp(-(t - 35.5) * 9) : 0) + (t > da ? 0.2 * Math.exp(-(t - da) * 6) : 0);
      g.save(); g.translate(W / 2 + (chance(i + t * 60) - 0.5) * tremble, 560 + (chance(i * 3 + t * 60) - 0.5) * tremble); g.scale(grow, grow); g.translate(-W / 2, -560);
      g.globalAlpha = show; g.fillStyle = k > 0.5 ? C.amber : C.white; g.beginPath();
      const lift = -sin(k * PI) * (90 + 120 * chance(i)), cy = 540;
      to.forEach((q, p) => { const x = lerp(from[p][0], q[0], k), y = lerp(from[p][1], q[1], k) + lift; g[p ? "lineTo" : "moveTo"](lerp(x, W / 2 - 60, out), lerp(y, cy, out)); });
      g.fill(); g.restore();
    });
    say("English", W / 2, 860, 44, C.white, { align: "center", alpha: 0.7 * seg(t, 34.1, 34.3) * (1 - seg(t, 34.7, 34.9)) });
    say("Latin", W / 2, 860, 44, C.amber, { align: "center", alpha: seg(t, 35.9, 36.2) * (1 - seg(t, 37.4, 37.7)) });
    return;
  }
  // Bar. Bar. Circle. And the circle again, changed.
  const slide = seg(t, 39.85, 40.25, ease.both), s0 = 9, s1 = 4.6, s = lerp(s0, s1, slide), x = lerp(W / 2 - 32 * s0, 180, slide), y = lerp(540 - 32 * s0, 540 - 32 * s1 - 40, slide);
  const hit = t >= 40;
  if (hit) for (let r = 0; r < 3; r++) { const k = seg(t, 40 + r * 0.09, 41.2 + r * 0.09); g.save(); g.globalAlpha = (1 - k) * 0.8; g.strokeStyle = r === 1 ? C.amber : C.white; g.lineWidth = 26 * (1 - k); g.beginPath(); g.arc(x + 49 * s, y + 43 * s, 60 + k * 1500, 0, 7); g.stroke(); g.restore(); }
  staff(500, 96, C.white, { width: 3, swing: 80 * Math.exp(-(t - 40) * 2.4), t, alpha: hit ? 0.2 : 0 });
  const fall = (a) => (t < a ? -1300 : ring(t, a, 40, 10) * 16);
  const k1 = seg(t, 37.9, 38), k2 = seg(t, 38.4, 38.5);
  bar(x + 8 * s, y + 8 * s + lerp(-1100, 0, k1) + (k1 === 1 ? ring(t, 38, 40, 10) * 16 : 0), 14 * s, 48 * s, C.white, 2.5 * s);
  bar(x + 28 * s, y + 8 * s + lerp(-1100, 0, k2) + (k2 === 1 ? ring(t, 38.5, 40, 10) * 16 : 0), 6 * s, 48 * s, C.white, 2 * s);
  void fall;
  const shut = seg(t, 39.8, 39.95), ck = seg(t, 38.62, 39, ease.line), sk = seg(t, 39.1, 39.5, ease.line);
  if (ck > 0) actor(x + 49 * s + (1 - ck) * 900, y + 20.5 * s - sin(ck * PI) * 260, 7.5 * s, { color: C.white, look: [t > 39.1 ? 0.3 : -0.8, t > 39.4 ? 0.9 : 0], squash: ring(t, 39, 24, 7) * 0.2, eyes: 1 - shut });
  if (sk > 0) actor(x + 49 * s + (1 - sk) * 900, y + 43.5 * s - sin(sk * PI) * 200, 7.45 * s, { square: 1, look: [-0.2, -0.9], squash: ring(t, 39.5, 24, 7) * 0.2, eyes: 1 - shut });
  if (hit) {
    wordmark(180 + 74 * s1, 540 - 40 - 32 * s1 + 53 * s1, s1, C.white, t, 40);
    say("The operating system that starts out the way you know,", W / 2, 800, 46, C.white, { align: "center", alpha: seg(t, 40.7, 41.1) });
    say("and becomes whatever you want.", W / 2, 862, 46, C.amber, { align: "center", alpha: seg(t, 40.95, 41.35) });
  }
}

// 42 to 56 s: what it is, seated like an orchestra ----------------------------------------
const OURS = ["Compositor", "Shell", "Settings", "Files", "Terminal", "Store", "Tasks", "Guide", "Installer", "iter"];
const THEIRS = [["Linux", "mostly C"], ["systemd", "C"], ["PipeWire", "C"], ["Arch", "packages"], ["GTK 4", "C"], ["Mesa", "C and C++"]];
// What the questions are about: a headline, and who it is. From the third on, question and answer are two sentences. Three are Rust, three are not.
const QUIZ = [["DESKTOP", "ours", "RUST."], ["KERNEL", "Linux", "NOT RUST."], ["FILE MANAGER", "Files", "RUST."], ["BUTTONS", "GTK 4", "NOT RUST."], ["INSTALLER", "Installer", "RUST."], ["THIS TRAILER", "film", "LOL NO."]];
function seats(t) {
  fill(C.teal);
  const cx = W / 2, cy = 938, ask = said.clock("rust", 0), times = [0, 1, 2, 4, 6, 8, 10].map((n) => said.clock("rust", n) - 0.06), q = times.filter((a) => now >= a).length - 1, done = q === 6;
  // From the third on he asks first. The answer waits for him.
  const told = [0, 1, 3, 5, 7, 9].map((n) => said.clock("rust", n) - 0.06), known = q >= 0 && q < 6 && now >= told[q];
  for (let r = 0; r < 3; r++) { g.strokeStyle = C.deep; g.lineWidth = 92; g.beginPath(); g.arc(cx, cy, 300 + r * 155, PI * 1.02, PI * 1.98); g.stroke(); }
  // How much somebody is meant right now, and how much everybody else steps back.
  const lit = (name, mine) => QUIZ.reduce((m, [, who], n) => (who === name || (who === "ours" && mine) ? max(m, seg(now, times[n], times[n] + 0.18) * (1 - seg(now, times[n + 1] - 0.05, times[n + 1] + 0.1))) : m), 0);
  const quiet = seg(now, times[0], times[0] + 0.2) * (1 - seg(now, times[6], times[6] + 0.3)), fed = seg(now, times[6], times[6] + 0.3);
  const place = (i, n, r) => { const a = PI * (1.07 + (0.86 * i) / (n - 1)); return [cx + cos(a) * r, cy + sin(a) * r]; };
  const player = (name, what, x, y, r, square, seed, came) => {
    const all = lit("", true) * square, me = max(all ? 0 : lit(name, false), 0), on = max(me, all);
    g.save(); g.globalAlpha = 1 - 0.62 * quiet * (1 - on);
    actor(x, y - me * 26 - all * max(0, sin(now * PI * 2 + seed)) * 10, r * came * (1 + me * 0.5 + all * 0.12), { square, color: square ? undefined : C.paper, look: [(cx - x) / 600, 0.8], open: blink(now, seed) * (1 - fed * 0.55) });
    say(me > 0.4 && known ? `${name}: ${what}` : name, x, square && me < 0.4 ? y + 72 : y - 62 - me * 50, 25 + me * 24, me > 0.4 ? C.amber : C.paper, { align: "center", weight: 700 }); g.restore();
  };
  THEIRS.forEach(([name, what], i) => { const k = seg(t, 44.4 + i * 0.12, 44.8 + i * 0.12, ease.back); if (k > 0) player(name, what, ...place(i, THEIRS.length, 610), 46, 0, i, k); });
  OURS.forEach((name, i) => { const k = seg(t, 42.5 + i * 0.13, 42.9 + i * 0.13, ease.back); if (k > 0) player(name, "Rust", ...(i < 4 ? place(i, 4, 300) : place(i - 4, 6, 455)), 42, 1, i + 4, k); });
  actor(cx, cy - 14, 62, { look: [sin(now * 1.4) * 0.8, -0.9], open: blink(now, 9) * (done ? 1.3 : 1) }); baton(cx + 88, cy - 20, sin(now * PI) * 0.7, 130);
  // "This trailer": the film looks at itself, in a viewfinder.
  const film = lit("film", false);
  if (film > 0) { g.save(); g.globalAlpha = film; g.strokeStyle = C.paper; g.lineWidth = 9; for (const [x, y, a, b] of [[70, 250, 1, 1], [W - 70, 250, -1, 1], [70, 985, 1, -1], [W - 70, 985, -1, -1]]) { g.beginPath(); g.moveTo(x + a * 110, y); g.lineTo(x, y); g.lineTo(x, y + b * 110); g.stroke(); } if ((now * 2) % 1 < 0.6) dot(130, 310, 16, C.red); say("REC  JavaScript, 65 KB of regret", 160, 322, 34, C.paper, { mono: true, weight: 700 }); g.restore(); }
  const head = (text, a, b, color, size = 124) => { if (now >= a && now < b) big(text, cx, 190, min(size, fit(text, 1700)), color, { align: "center", move: (i, j) => ({ y: (1 - seg(now, a + i * 0.01, a + i * 0.01 + 0.24)) * -260 }) }); };
  const [w1, w2] = [said.clock("what", 1), said.clock("what", 2)];
  head("A RUST DESKTOP", said.clock("what", 0) - 0.1, w1, C.amber); head("ON A LINUX KERNEL", w1, w2, C.paper); head("BECAUSE WHY NOT.", w2, ask - 0.06, C.pink);
  QUIZ.forEach(([text, , answer], n) => {
    if (n < 2) return head(`${text}: ${answer}`, times[n], times[n + 1], n % 2 ? C.paper : C.amber);
    head(`${text}?`, times[n], told[n], C.white);
    if (now >= told[n] && now < times[n + 1]) big(`${text}: ${answer}`, cx, 190, min(124, fit(`${text}: ${answer}`, 1700)), n % 2 ? C.paper : C.amber, { align: "center", move: (i) => ({ scale: i > text.length ? ease.back(seg(now, told[n], told[n] + 0.28, ease.line)) : 1 }) });
  }); head("PLEASE STOP ASKING.", times[6], 999, C.red === C.teal ? C.paper : C.coral);
}

// 56 to 64 s: all the hours ---------------------------------------------------------------
const COMMITS = NUMBERS.commits.map(([h]) => h), HOURS = COMMITS.at(-1);
const clock = (h) => { const d = new Date((NUMBERS.from + h * 3600 + 19800) * 1000); return `${d.getUTCDate()} ${d.getUTCMonth() ? "Dec" : "Jan"}, ${String(d.getUTCHours()).padStart(2, "0")}:${String(d.getUTCMinutes()).padStart(2, "0")}`; };
// What can be read in the code that pours down, if somebody is quick.
const CODE = ["// trust me", ".unwrap()", "// it works, don't ask", "unsafe {}", "// TODO: understand this", "let pants = None;", "// the AI said so", "panic!(\"again\")", "// do not touch", "loop { again(); }"];
function hours(t) {
  fill(C.red);
  const k = seg(t, 56.4, 60.6, ease.both), lines = Math.round(NUMBERS.lines * k), h = HOURS * k;
  // Code pours down behind it.
  for (let n = 0; n < 46; n++) { const y = ((n * 57 + t * 520) % 1240) - 80; bar(60 + chance(n) * 60, y, 120 + chance(n * 3) * 330, 16, "#A83722", 4); bar(1420 + chance(n + 7) * 80, y + 20, 100 + chance(n * 5) * 330, 16, "#A83722", 4); }
  CODE.forEach((c, n) => { const y = ((n * 127 + t * 300) % 1300) - 60; if (y < 690) say(c, n % 2 ? 1560 : 50, y, 25, C.paper, { mono: true, weight: 700, alpha: 0.6 }); });
  big(lines.toLocaleString("en-US"), W / 2, 440, 300, C.paper, { align: "center", move: (i, j) => ({ y: k < 1 && k > 0 ? sin(t * 60 + i * 2 + j) * 7 : 0 }) });
  big("LINES OF RUST", W / 2, 616, 84, C.paper, { align: "center" });
  // Thirty-two hours as a line of music. Each note is a real commit.
  const x0 = 210, x1 = 1710, y = 772;
  staff(y, 26, C.paper, { width: 3, from: x0 - 60, to: x1 + 60, alpha: 0.75 });
  COMMITS.forEach((c, i) => { if (c > h + 0.01 && k < 1) return; const x = lerp(x0, x1, c / HOURS), ny = y + 52 - ((i * 5) % 9) * 13; bar(x + 11, ny - 84, 5, 84, C.ink, 2); at(x, ny, -0.35, [1.25, 0.95], () => (i % 2 ? bar(-13, -12, 26, 24, C.ink, 5) : dot(0, 0, 13, C.ink))); });
  const px = lerp(x0, x1, k); bar(px - 4, y - 110, 8, 220, C.amber, 4);
  say(clock(0), x0 - 60, y + 128, 30, C.paper, { weight: 600 }); say(clock(HOURS), x1 + 60, y + 128, 30, C.paper, { align: "right", weight: 600 });
  big(`${floor(h + 0.1)} HOURS`, W / 2, y + 140, 54, C.amber, { align: "center" });
  if (NUMBERS.hours === 42) say("(yes, that 42)", W / 2, y + 190, 32, C.paper, { align: "center", weight: 600, alpha: seg(t, 60.5, 60.8) });
  // The division of work.
  if (t < 63.9) actor(1590, 985, 60, { square: 1, look: [sin(t * 34) * 0.8, 0.8], open: 1.25, turn: sin(t * 47) * 0.05, squash: sin(t * 50) * 0.05 });
  actor(330, 985 + sin(t * 3.4) * 3, 62, { color: C.paper, look: [0.2, 0.6], open: t < 57 ? 0.5 : 0.1, squash: sin(t * 3.4) * 0.05 });
  // The human sleeps. What the one word was comes in the next scene, so nothing here may tell it.
  for (let n = 0; n < 3; n++) { const v = ((t + n * 0.62) % 1.86) / 1.86; if (t > 57) say("z", 405 + v * 90 + n * 6, 950 - v * 130, 34 + v * 34, C.paper, { mono: true, weight: 700, alpha: sin(v * PI) }); }
}

// 62.4 to 65.6 s, by the clock of the film: which word? ------------------------------------------------
function word(t) {
  fill(C.cobalt); const hit = said("word", 0) + 0.04, now = t >= hit;
  bar(0, 1000, W, 90, C.navy, 0);
  // Nothing moves but the cursor. Everybody waits for the human.
  const letters = "again".slice(0, clamp(floor((t - hit + 0.5) / 0.09), 0, 5));
  if (!now) { say(letters, W / 2 - 250, 560, 170, C.paper, { mono: true, weight: 600 }); if ((t * 2.4) % 1 < 0.6 || letters) bar(W / 2 - 236 + measure(letters, 170, { mono: true, weight: 600 }), 420, 78, 166, C.pink, 6); }
  else big("AGAIN.", W / 2, 720, fit("AGAIN.", 1660), C.paper, { align: "center", move: (i, j) => ({ scale: lerp(1.5, 1, seg(t, hit, hit + 0.16)), x: ring(t, hit, 60, 9) * 40 * (chance(i * 5 + j) - 0.5) }) });
  const side = t < 62.95 ? -0.8 : t < 63.4 ? 0.8 : 0.4;
  actor(420, 908, 92, { look: [now ? 0.9 : side, now ? 0 : -0.3], open: now ? 0.55 : blink(t, 1), squash: ring(t, hit, 20, 6) * 0.18 });
  actor(1500, 912, 88, { square: 1, look: [-0.9, 0], open: now ? 1.4 : 1.2 * blink(t, 3), squash: now ? -ring(t, hit, 22, 6) * 0.14 : sin(t * 9) * 0.015 });
}

// 64 to 70 s: three looks, each with its own way to appear, as in the real system ------------------
function looks(t) {
  const [w, m, i3] = [1, 2, 3].map((n) => said("looks", n) - 0.1);
  if (t < w) {
    fill(C.gold); const k = seg(t, 64, 64.5, ease.back);
    big("LIKE WHAT", W / 2, 330, 210, C.brown, { align: "center", move: land(t, 64.05, { from: -300, each: 0.02 }) }); big("YOU KNOW", W / 2, 590, 210, C.brown, { align: "center", move: land(t, 64.35, { from: -300, each: 0.02 }) });
    ["windows-work", "mac-work", "iterum-work"].forEach((p, i) => at(W / 2 + (i - 1) * 470, 830 + (1 - k) * 500 + sin(t * 3 + i) * 8, (i - 1) * 0.05, 1, () => { bar(-214, -120, 440, 252, C.brown, 14); photo(p, -220, -128, 440, 12); }));
    return;
  }
  const full = (p, a) => { const z = 1.04 + (t - a) * 0.018; at(W / 2, H / 2, 0, z, () => photo(p, -W / 2, -H / 2, W, 0)); };
  const label = (text, a, b, color, back) => { if (t < a || t >= b) return; const w = (line(text).width * 100) / 700 + 90, x = seg(t, a + 0.15, a + 0.5); bar(-20, 850, (w + 40) * x, 150, back, 0); g.save(); g.beginPath(); g.rect(0, 850, (w + 20) * x, 150); g.clip(); big(text, 50, 975, 100, color); g.restore(); };
  if (t < m) { // Slanted panes of glass.
    fill(C.gold); const p = seg(t, w, w + 0.5, ease.both);
    g.save(); g.beginPath(); for (let i = 0; i < 7; i++) { const x = -340 + i * 340, w = 341 * clamp(p * 1.6 - i * 0.1); if (w > 0) { g.moveTo(x + 340, 0); g.lineTo(x + 340 + w, 0); g.lineTo(x + w, H); g.lineTo(x, H); g.closePath(); } } g.clip(); full("windows-work", w); g.restore();
    label("LIKE WINDOWS", w, 99, C.white, C.cobalt);
  } else if (t < i3) { // A drop falls and spreads.
    full("windows-work", w); const p = seg(t, m, m + 0.6, ease.both); g.save(); g.beginPath(); g.ellipse(W * 0.62, H * 0.45, p * 1500, p * 1350, 0, 0, 7); g.clip(); full("mac-work", m); g.restore();
    if (p < 1) { g.strokeStyle = "#FFFFFFAA"; g.lineWidth = 14 * (1 - p); g.beginPath(); g.ellipse(W * 0.62, H * 0.45, p * 1500, p * 1350, 0, 0, 7); g.stroke(); }
    label("LIKE A MAC", m, 99, C.white, C.dusk);
  } else sweep(t, i3, C.red, C.amber, () => full("mac-work", m), () => { full("iterum-work", i3); label("LIKE NO LAWSUIT", i3 + 0.45, 99, C.ink, C.amber); }, 0.75);
}

// 70 to 76 s: three ways ------------------------------------------------------------------------------
function ways(t) {
  fill(C.green);
  const on = [1, 2, 3].map((n) => said("ways", n)), back_ = said("ways", 4), undo = t >= back_, step = undo ? -1 : on.filter((a) => t >= a).length - 1;
  const shot = undo ? "set-dark-bottom" : ["set-dark-left", "set-dark-top", "set-dark-left"][step] || "set-dark-bottom", since = undo ? back_ : step < 0 ? 70 : on[step];
  const px = 80, py = 300, pw = 1010, lift = seg(t, 70, 70.6, ease.back);
  at(px + pw / 2, py + 285 + (1 - lift) * 700, 0, 1 + ring(t, since, 24, 8) * 0.016, () => { bar(-pw / 2 + 18, -266, pw, 568, "#14492F", 18); photo(shot, -pw / 2, -284, pw, 16); });
  big("ONE SETTING,", 80, 210, 100, C.gold, { move: land(t, 70.1, { from: -200, each: 0.015 }) }); big("THREE WAYS.", 1850, 210, 100, C.paper, { align: "right", move: land(t, 70.5, { from: -200, each: 0.015 }) });
  const card = (i, title, draw) => {
    const y = 300 + i * 196, k = seg(t, 70.7 + i * 0.12, 71.2 + i * 0.12, ease.back), lit = step === i && !undo;
    at((1 - k) * 900 + (lit ? -24 : 0), 0, 0, 1, () => { bar(1140, y, 710, 176, lit ? C.amber : C.paper, 16); say(title, 1172, y + 50, 30, lit ? C.ink : "#6B604A", { weight: 700 }); draw(y, lit); });
  };
  const value = undo ? "bottom" : ["left", "top", "left"][max(0, step)] || "bottom", shown = (i) => (undo || step < i ? (step >= 0 && !undo ? ["left", "top", "left"][step] : "bottom") : value);
  card(0, "Click it", (y) => ["bottom", "left", "top"].forEach((o, i) => { const sel = o === shown(0), x = 1172 + i * 222; bar(x, y + 78, 206, 68, sel ? C.ink : "#D8CBAE", 12); say(o, x + 103, y + 122, 32, sel ? C.paper : C.ink, { align: "center", weight: 600 }); }));
  card(1, "Write it", (y) => { say(`taskbar { position "${shown(1)}" }`, 1172, y + 122, 34, C.ink, { mono: true, weight: 600 }); });
  card(2, "Command it", (y) => { say(`iterumctl set taskbar.position ${shown(2)}`, 1172, y + 120, 28, C.ink, { mono: true, weight: 600 }); });
  if (undo) { const k = seg(t, back_, back_ + 0.3, ease.back); at(px + pw / 2, py + 270, -0.06, k, () => { bar(-330, -110, 660, 200, C.red, 18); big("UNDO.", 0, 56, 134, C.paper, { align: "center" }); }); }
  const pt = step < 0 ? [1500, 1040] : [[1497, 436], [1500, 622], [1500, 820]][step], pr = step <= 0 ? [1500, 1040] : [[1497, 436], [1500, 622]][step - 1] || [1500, 1040], m = seg(t, since - 0.05, since + 0.2);
  if (!undo) actor(lerp(pr[0], pt[0], m) + 340, lerp(pr[1], pt[1], m) + 62, 42, { look: [-1, 0], open: blink(t, 2), squash: ring(t, since, 24, 7) * 0.2 });
}

// 76 to 82 s: broken, and back -------------------------------------------------------------------------
function back(t) {
  fill(C.dusk);
  const pw = 1440, ph = 810, x0 = (W - pw) / 2, y0 = 70, broken = t > 77.9 && t < 80, cols = 16, rows = 9;
  if (!broken) { const p = seg(t, 76, 76.5, ease.back); at(W / 2, y0 + ph / 2 + (1 - p) * 900, 0, 1 + ring(t, 80, 20, 6) * 0.02, () => photo("iterum-desk", -pw / 2, -ph / 2, pw, 18)); if (t < 77.9 && t > 76.9) { const w = 520, k = seg(t, 76.9, 77.3); bar(W / 2 - w / 2 - 30, 400, w + 60, 150, C.ink, 14); say("Installing update", W / 2, 460, 36, C.white, { align: "center", weight: 600 }); bar(W / 2 - w / 2, 494, w, 20, "#3A4048", 6); bar(W / 2 - w / 2, 494, w * min(0.93, k * 0.5 + seg(t, 77.2, 77.9, ease.line) * 0.43), 20, C.amber, 6); } }
  else {
    // The film simply runs backwards.
    const v = t < 78.9 ? t - 77.9 : 1 * (1 - seg(t, 78.9, 80, ease.both));
    for (let r = 0; r < rows; r++) for (let c = 0; c < cols; c++) {
      const n = r * cols + c, w = pw / cols, h = ph / rows, dx = (chance(n) - 0.5) * 900 * v, dy = -420 * v * chance(n + 40) + 1900 * v * v, turn = (chance(n + 90) - 0.5) * 9 * v;
      at(x0 + (c + 0.5) * w + dx, y0 + (r + 0.5) * h + dy, turn, 1, () => piece("iterum-desk", c / cols, r / rows, 1 / cols, 1 / rows, -w / 2, -h / 2, w + 0.6, h + 0.6));
    }
    if (t > 78.15) say("Start 1: failed", W / 2, 440, 54, C.coral, { align: "center", mono: true, weight: 700, alpha: 1 - seg(t, 79.2, 79.5) });
    if (t > 78.5) say("Start 2: failed", W / 2, 520, 54, C.coral, { align: "center", mono: true, weight: 700, alpha: 1 - seg(t, 79.2, 79.5) });
    if (t > 78.85) say("Then the one that worked.", W / 2, 600, 54, C.white, { align: "center", mono: true, weight: 700, alpha: 1 - seg(t, 79.4, 79.7) });
  }
  if (t > 80) { const k = seg(t, 80, 80.35, ease.back); at(W / 2, 480, -0.04, k, () => { bar(-560, -130, 1120, 240, C.amber, 18); big("YESTERDAY, AGAIN.", 0, 44, fit("YESTERDAY, AGAIN.", 1010), C.ink, { align: "center" }); }); }
}

// The laptop is being cooked. u: seconds since "cook it" ------------------------------------------------
const COOK = 106.5;
function cook(u) {
  fill(C.amber);
  big("COOK IT.", W / 2, 330, fit("COOK IT.", 1240), C.ink, { align: "center", move: (i, j) => ({ scale: lerp(1.35, 1, seg(u, 0, 0.16)), x: ring(u, 0, 60, 9) * 40 * (chance(i * 3 + j) - 0.5) }) });
  // Flames are drops made of the circle, and they never stand still.
  for (let n = 0; n < 9; n++) { const x = 690 + n * 62, h = 90 + 46 * sin(u * 17 + n * 2.1) + chance(n) * 30, w = 34; for (const [c, k] of [[C.red, 1], [C.coral, 0.55]]) { g.fillStyle = c; g.beginPath(); g.moveTo(x, 985 - h * k); g.quadraticCurveTo(x + w * k * 1.6, 985 - h * k * 0.35, x, 990); g.quadraticCurveTo(x - w * k * 1.6, 985 - h * k * 0.35, x, 985 - h * k); g.fill(); } }
  // The pan is the thick bar, its handle the thin one. It throws on every beat.
  const beat = (u % 1) / 1, toss = sin(min(1, beat / 0.8) * PI), dip = beat > 0.8 ? sin(((beat - 0.8) / 0.2) * PI) * 26 : 0, tilt = -0.07 * toss;
  at(930, 850 + dip, tilt, 1, () => { bar(-270, -32, 540, 64, C.ink, 30); bar(250, -18, 400, 26, C.ink, 12); });
  const y = 770 - toss * 250 + dip;
  at(930, y, beat < 0.8 ? (beat / 0.8) * PI * 2 : 0, 1.5, () => { bar(-58, -52, 116, 78, C.cobalt, 9); bar(-50, -44, 100, 62, C.navy, 5); bar(-74, 26, 148, 14, C.cobalt, 6); const o = toss > 0.1 ? 1.25 : 1; bar(-22, -13 - 14 * o, 11, 28 * o, C.paper, 3); bar(12, -13 - 14 * o, 6, 28 * o, C.paper, 2); });
  for (let n = 0; n < 5; n++) { const v = (u * 0.7 + n / 5) % 1; g.save(); g.globalAlpha = (1 - v) * 0.5; dot(760 + n * 80 + sin(u * 3 + n) * 22, 760 - v * 330, 14 + v * 34, C.paper); g.restore(); }
  // Two chefs. One knows what it does.
  const hat = (x, top) => { bar(x - 52, top - 34, 104, 44, C.white, 8); dot(x - 38, top - 50, 33, C.white); dot(x + 38, top - 50, 33, C.white); dot(x, top - 64, 40, C.white); };
  const hop = abs(sin(u * PI)) * 12; actor(1640, 900 - hop, 84, { square: 1, color: C.ink, eye: C.amber, look: [-0.9, -0.4 - toss * 0.5], open: 1.2 }); hat(1640, 826 - hop);
  actor(330, 900, 88, { color: C.ink, eye: C.amber, look: [0.9, -0.3 - toss * 0.5], open: 1.3 });
}

// 82 to 96 s: the one computer ----------------------------------------------------------------------------
function hall(t) {
  fill(C.night);
  const cam = seg(t, 82, 87.5, ease.both), z = lerp(1.9, 1, cam);
  at(W / 2, 560, 0, z, () => {
    g.translate(-W / 2, -560);
    for (let r = 0; r < 11; r++) { const s = 0.5 + r * 0.075, y = 360 + r * r * 3.4 + r * 28, n = 25; for (let c = 0; c < n; c++) { const x = W / 2 + (c - (n - 1) / 2) * 118 * s; if (r === 6 && c === 12) continue; bar(x - 38 * s, y - 34 * s, 76 * s, 62 * s, "#1B2150", 16 * s); bar(x - 44 * s, y + 20 * s, 88 * s, 22 * s, "#151A42", 8 * s); } }
    const x = W / 2, y = 360 + 36 * 3.4 + 6 * 28 - 6, wave = t > 88 && t < 91 ? sin((t - 88) * 14) * 0.5 : 0, gl = g.createRadialGradient(x, y, 10, x, y, 260); gl.addColorStop(0, "#F2B01E66"); gl.addColorStop(1, "#F2B01E00"); g.fillStyle = gl; g.fillRect(x - 260, y - 260, 520, 520);
    // A laptop with feelings.
    bar(x - 58, y - 52, 116, 78, C.amber, 9); bar(x - 50, y - 44, 100, 62, C.ink, 5); bar(x - 74, y + 26, 148, 14, C.amber, 6);
    const o = blink(t, 1); bar(x - 22, y - 13 - 14 * o, 11, 28 * o, C.amber, 3); bar(x + 12, y - 13 - 14 * o, 6, 28 * o, C.amber, 2);
    if (t > 87.8 && t < 91.2) at(x + 74, y + 4, 0.5 + wave, seg(t, 87.8, 88.1, ease.back), () => bar(-5, -62, 10, 62, C.amber, 5));
  });
  if (t < 91) {
    big("TESTED ON", W / 2, 170, 100, C.moon, { align: "center", move: land(t, 83.3, { from: -200, each: 0.03 }) });
    const n = seg(t, 85.4, 85.8, ease.back); if (n > 0) big("1 COMPUTER", W / 2, 320, 110, C.amber, { align: "center", move: () => ({ scale: n }) });
  } else {
    g.save(); g.globalAlpha = 0.72 * seg(t, 91, 91.4); fill(C.night); g.restore();
    big("BACK UP", W / 2, 400, 230, C.moon, { align: "center", move: land(t, 91.2, { from: -300, each: 0.03 }) }); big("YOUR FILES.", W / 2, 680, fit("YOUR FILES.", 1500), C.moon, { align: "center", move: land(t, 91.6, { from: -300, each: 0.02 }) });
    if (now >= COOK) cook(now - COOK);
  }
}

// 96 to 102 s: the name -----------------------------------------------------------------------------------
function finale(t) {
  fill(C.ink);
  staff(400, 58, C.white, { width: 3, swing: 60 * Math.exp(-(t - 96) * 1.3) + 50 * Math.exp(-max(0, t - 100) * 2) * (t > 100), t, alpha: 0.16 });
  const s = 4.6, x = (W - 339 * s) / 2; sign(x, 400 - 32 * s, s); wordmark(x + 74 * s, 400 - 32 * s + 53 * s, s, C.white, t + 9, 96);
  const c = seg(t, 98.5, 99);
  g.save(); g.globalAlpha = c; say("github.com/jeelnadaa/IterumOS", W / 2, 700, 50, C.white, { align: "center", mono: true, weight: 600 });
// Centred by measuring: two faces, two names, and the gaps between them.
  const names = ["jeelnadaa, conductor", "Claude, the entire orchestra"], wide = names.map((n) => measure(n, 38, { weight: 600 })), face = 38, gap = 20, apart = 90;
  let x0 = (W - (4 * face + 2 * gap + wide[0] + wide[1] + apart)) / 2;
  names.forEach((n, i) => { actor(x0 + face, 850, i ? 36 : face, { square: i, look: [i ? -0.5 : 0.5, 0], open: blink(now, 1 + i * 3) }); say(n, x0 + 2 * face + gap, 863, 38, C.white, { weight: 600 }); x0 += 2 * face + gap + wide[i] + apart; });
  say("No kernels were vibe-coded in the making of this film. Pants not included.", W / 2, 950, 30, C.white, { align: "center", alpha: 0.75 }); g.restore();
}

// 104 to 109 s: one more thing -----------------------------------------------------------------------------------
function encore(t) {
  fill(C.ink);
  const grow = seg(t, 105.8, 107.2, ease.in), s = 2 * (1 + grow * 60), typed = "make the logo bigger".slice(0, max(0, floor((t - 104.6) / 0.05)));
  // It grows into its own amber square.
  sign(W / 2 - lerp(32, 49, seg(grow, 0, 0.25)) * s, 480 - lerp(32, 43.5, seg(grow, 0, 0.25)) * s, s);
  if (grow < 0.5) { say(typed, W / 2 - measure("make the logo bigger", 48, { mono: true }) / 2, 760, 48, C.white, { mono: true, alpha: 1 - grow * 3 }); }
  if (t >= 107.2) {
    fill(C.amber); const k = seg(t, 107.45, 107.8, ease.back);
    actor(W / 2, lerp(H + 120, H - 40, k), 90, { color: C.ink, eye: C.amber, look: [0, -0.9], open: blink(t, 0) });
    if (t >= 108) say("again.", W / 2, 840, 62, C.ink, { align: "center", mono: true, weight: 700 });
  }
}

/** What the narrator says, one sentence at a time, so that no caption gives a joke away. */
function captions(t, script) {
  for (const l of script.voice) {
    if (l.shown) continue; // The word itself fills the screen.
    if (t < l.at - 0.05 || t > l.at + l.seconds + 0.25) continue;
    const text = l.captions.filter(([a]) => t >= l.at + a - 0.05).at(-1)[1], w = measure(text, 36, { weight: 600 }) + 44;
    bar(W / 2 - w / 2, 1012, w, 56, "#15171CE6", 6); say(text, W / 2, 1051, 36, C.white, { align: "center", weight: 600 });
  }
}

export function film(time, script) {
  now = time;
  const clock = along(script.stretch, time), begin = (id, n) => { const l = script.voice.find((v) => v.id === id); return l.at + l.captions[n][0]; };
  // `said` answers in the time of the scenes, `said.clock` on the clock of the film.
  said = (id, n) => { const c = along(script.stretch, begin(id, n)); return c - (c > 65 ? PAUSE : 0); };
  said.clock = begin;
  // Before the pause the times are those of the clock, behind it two seconds less, and the last scene fits again.
  const t = clock < 65.6 || clock >= 104 ? clock : clock - PAUSE;
  if (clock >= 62.4 && clock < 65.6) clock < 62.75 ? sweep(clock, 62.3, C.pink, C.navy, () => hours(clock), () => word(clock), 0.45) : word(clock);
  else if (t < 2.4) sweep(t, 1.75, C.cobalt, C.pink, () => tuning(t), () => ask(t), 0.6);
  else if (t < 16) ask(t);
  else if (t < 22) draft(t);
  else if (t < 22.45) { draft(t); g.save(); g.beginPath(); g.rect(0, 0, W, H * seg(t, 22.05, 22.35, ease.both)); g.clip(); verdict(t); g.restore(); }
  else if (t < 24) verdict(t);
  else if (t < 34) takes(t);
  else if (t < 41.7) latin(t);
  else if (t < 42.4) sweep(t, 41.7, C.red, C.paper, () => latin(t), () => seats(t));
  else if (t < 55.75) seats(t);
  else if (t < 56.45) sweep(t, 55.75, C.amber, C.paper, () => seats(t), () => hours(t));
  else if (t < 63.6) hours(t);
  else if (t < 64.3) sweep(t, 63.6, C.brown, C.green, () => word(65.6), () => looks(t));
  else if (t < 69.75) looks(t);
  else if (t < 70.4) sweep(t, 69.75, C.gold, C.paper, () => looks(t), () => ways(t), 0.6);
  else if (t < 75.75) ways(t);
  else if (t < 76.4) sweep(t, 75.75, C.coral, C.paper, () => ways(t), () => back(t), 0.6);
  else if (t < 81.8) back(t);
  else if (t < 82.6) sweep(t, 81.8, C.night, C.moon, () => back(t), () => hall(t), 0.75);
  else if (t < 95.75) hall(t);
  else if (t < 96.3) sweep(t, 95.75, C.ink, C.white, () => hall(t), () => finale(t), 0.5);
  else if (clock < 104) finale(t);
  else encore(t);
  captions(time, script);
}
