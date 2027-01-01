// SPDX-License-Identifier: GPL-3.0-or-later
// The big word at the top. Every part of every letter is a thing of its own: it can be plucked,
// falls back into place like something with weight, and turns from round to square and back.
import { line, trace } from "./glyphs.js";
import { play, motif } from "./sound.js";

const NS = "http://www.w3.org/2000/svg", W = 1600;
const make = (name, attributes = {}, into) => { const e = document.createElementNS(NS, name); for (const k in attributes) e.setAttribute(k, attributes[k]); into?.append(e); return e; };
const path = (part, s, x, y) => { let d = ""; const f = (n) => n.toFixed(1); trace(part, { moveTo: (a, b) => (d += `M${f(a)} ${f(b)}`), lineTo: (a, b) => (d += `L${f(a)} ${f(b)}`), bezierCurveTo: (...p) => (d += `C${p.map(f).join(" ")}`), closePath: () => (d += "Z") }, (a, b) => [x + a * s, y - b * s]); return d; };
const SCALE = [0, 2, 4, 7, 9, 12, 14, 16, 19, 21, 24];
export const PALETTES = [["var(--red)", "#F3E9D2", "#F2B01E", "#B63A22"], ["#2A43C0", "#FFC0CE", "#F4F6F9", "#2A43C0"], ["#1E6B4A", "#FFE08F", "#F3E9D2", "#1E6B4A"], ["#F2B01E", "#15171C", "#15171C", "#F2B01E"], ["#0E1230", "#DCE4FF", "#F2B01E", "#0E1230"], ["#1C5560", "#F3E9D2", "#F08A78", "#1C5560"], ["#FF9DB4", "#17183A", "#17183A", "#FF9DB4"]];

export class Stage {
  constructor(host, still) {
    this.host = host; this.still = still; this.word = "AGAIN."; this.pointer = [0, 0]; this.parts = []; this.strings = []; this.running = false; this.take = 1;
    this.svg = make("svg", {}, host);
    new ResizeObserver(() => { const narrow = host.clientWidth / Math.max(1, host.clientHeight) < 1.5; if (narrow !== this.narrow || Math.abs(host.clientHeight - this.high) > 60) this.build(); }).observe(host);
    addEventListener("pointermove", (e) => this.watch(e), { passive: true });
  }
  build() {
    const { host, svg } = this;
    this.narrow = host.clientWidth / Math.max(1, host.clientHeight) < 1.5; this.high = host.clientHeight;
    const rows = this.narrow && this.word.length > 4 ? [this.word.slice(0, Math.ceil(this.word.length / 2)), this.word.slice(Math.ceil(this.word.length / 2))] : [this.word];
    // The word is as large as the place allows, with room below for the two actors.
    const w = this.narrow ? 900 : W, h = Math.round((w * host.clientHeight) / host.clientWidth);
    svg.replaceChildren(); svg.setAttribute("viewBox", `0 0 ${w} ${h}`); this.w = w; this.h = h; this.parts = []; this.strings = [];
    const lines = make("g", { fill: "none", stroke: "currentColor", "stroke-width": 2.5, opacity: 0.34 }, svg), floor = h - 14, actor = this.narrow ? 62 : 58;
    for (let i = 0; i < 5; i++) { const y = h * 0.16 + (i * h * 0.6) / 4; this.strings.push({ el: make("path", { d: `M0 ${y}H${w}` }, lines), y, x: w / 2, a: 0, t: 0 }); }
    const gap = 40, room = h - 20 - actor * 2 - (rows.length - 1) * gap;
    const size = Math.max(60, Math.min(room / rows.length, ...rows.map((r) => ((w * 0.93) / line(r).width) * 700)));
    rows.forEach((text, r) => {
      const l = line(text), s = size / 700, x0 = (w - l.width * s) / 2, y = 10 + size * (r + 1) + r * gap;
      l.letters.forEach((g, i) => g.parts.forEach((part, j) => {
        const el = make("path", { class: "p", fill: "currentColor", d: path(part, s, x0 + g.x * s, y) }, svg);
        const p = { el, char: g.char, i, j, s, x: x0 + g.x * s, y, cx: x0 + (g.x + part.x + part.w / 2) * s, cy: y - (part.y + part.h / 2) * s, dx: 0, dy: 0, vx: 0, vy: 0, turn: 0, vt: 0, round: 1, want: 1, n: this.parts.length };
        el.addEventListener("pointerenter", () => this.pluck(p)); el.addEventListener("pointerdown", () => this.pluck(p, 2));
        this.parts.push(p);
      }));
    });
    this.floor = floor;
    this.actors = [this.actor(this.narrow ? 90 : 120, floor - actor, actor, false), this.actor(w - (this.narrow ? 90 : 120), floor - actor, actor, true)];
    this.speech = make("text", { x: this.narrow ? 180 : 210, y: floor - actor + 12, fill: "currentColor", opacity: 0 }, svg);
    this.actors[0].el.addEventListener("click", () => this.onagain?.()); this.actors[1].el.addEventListener("click", () => this.onwork?.());
    if (!this.still()) this.enter();
  }
  actor(x, y, r, square) {
    const el = make("g", { class: "actor" }, this.svg), body = square ? make("rect", { x: -r, y: -r, width: 2 * r, height: 2 * r, rx: r * 0.19, fill: "var(--square, var(--amber))" }, el) : make("circle", { r, fill: "var(--circle, var(--white))" }, el);
    const eyes = make("g", { fill: "#15171C" }, el); make("rect", { x: -r * 0.33, y: -r * 0.43, width: r * 0.23, height: r * 0.62, rx: 4 }, eyes); make("rect", { x: r * 0.17, y: -r * 0.43, width: r * 0.13, height: r * 0.62, rx: 3 }, eyes);
    const a = { el, body, eyes, x, y, r, square, hop: 0, v: 0, open: 1, lx: 0, ly: 0 }; el.setAttribute("transform", `translate(${x} ${y})`); return a;
  }
  /** Everything falls into place, in a new order each time. */
  enter() {
    this.parts.forEach((p) => { const a = Math.random() * 6.3; p.dx = Math.cos(a) * 180; p.dy = -this.h * (0.5 + Math.random() * 0.7); p.turn = (Math.random() - 0.5) * 90; p.vx = p.vy = p.vt = 0; });
    this.go();
  }
  pluck(p, strong = 1) {
    p.want = p.want ? 0 : 1; play(["pizz", "violin", "glock"][p.i % 3], SCALE[(p.i * 2 + p.j) % SCALE.length] - (p.i % 3 === 2 ? 7 : 0), 0.5);
    if (this.still()) { p.round = p.want; p.el.setAttribute("d", this.shape(p)); return; }
    p.vy -= 520 * strong; p.vx += (Math.random() - 0.5) * 260 * strong; p.vt += (Math.random() - 0.5) * 260 * strong; this.go();
  }
  shape(p) { const g = line(p.char, { round: p.round }).letters[0].parts[p.j]; return path(g, p.s, p.x, p.y); }
  again(take) {
    this.take = take; const [bg, fg, second] = PALETTES[(take - 1) % PALETTES.length], root = document.documentElement.style;
    root.setProperty("--hero", bg); root.setProperty("--hero-fg", fg); root.setProperty("--hero-2", second);
    const yellow = bg === "#F2B01E"; root.setProperty("--square", yellow ? "#B63A22" : "var(--amber)"); root.setProperty("--circle", bg === "#FF9DB4" ? "#F4F6F9" : "var(--white)");
    const pattern = [() => 1, () => 0, (p) => p.i % 2, (p) => (p.j ? 0 : 1), () => +(Math.random() > 0.5)][(take - 1) % 5];
    this.parts.forEach((p) => { p.want = pattern(p); if (this.still()) { p.round = p.want; p.el.setAttribute("d", this.shape(p)); } });
    motif(["violin", "clarinet", "piano", "glock"][take % 4]); if (!this.still()) this.enter();
    this.say(["again.", "again, but better.", "hmm. again.", "one more time.", "no, the other one.", "again, please.", "perfect. again."][(take - 1) % 7]); this.hop(1);
  }
  say(words) { clearTimeout(this.quiet); this.speech.textContent = words; this.speech.setAttribute("opacity", 1); this.quiet = setTimeout(() => this.speech.setAttribute("opacity", 0), 2600); }
  hop(n) { if (this.still()) return; const a = this.actors[n]; a.v = -620; this.go(); }
  set(word) { this.word = word; this.build(); }
  watch(e) {
    if (e.pointerType === "touch" && e.buttons === 0) return;
    const r = this.svg.getBoundingClientRect(); if (r.bottom < -50 || !r.width || !this.actors) return;
    const x = ((e.clientX - r.left) / r.width) * this.w, y = ((e.clientY - r.top) / r.height) * this.h;
    // A string that the pointer crosses is plucked.
    if (!this.still()) this.strings.forEach((s, i) => { if ((this.pointer[1] - s.y) * (y - s.y) < 0 && Math.abs(y - this.pointer[1]) < 400) { s.x = x; s.a = Math.max(-46, Math.min(46, (y - this.pointer[1]) * 1.6)); s.t = 0; play("violin", [19, 14, 9, 4, 0][i] - 5, 0.3); } });
    this.pointer = [x, y]; this.looking = true; this.go();
  }
  go() { if (this.running || document.hidden) return; this.running = true; this.last = performance.now(); requestAnimationFrame((t) => this.frame(t)); }
  frame(now) {
    const dt = Math.min(0.032, (now - this.last) / 1000 || 0.016); this.last = now; let busy = false;
    for (const p of this.parts) {
      const moving = Math.abs(p.dx) + Math.abs(p.dy) + Math.abs(p.turn) > 0.15 || Math.abs(p.vx) + Math.abs(p.vy) + Math.abs(p.vt) > 2;
      if (moving) {
        p.vx += (-p.dx * 190 - p.vx * 15) * dt; p.vy += (-p.dy * 190 - p.vy * 15) * dt; p.vt += (-p.turn * 190 - p.vt * 14) * dt;
        p.dx += p.vx * dt; p.dy += p.vy * dt; p.turn += p.vt * dt; busy = true;
        p.el.setAttribute("transform", `translate(${p.dx.toFixed(2)} ${p.dy.toFixed(2)}) rotate(${p.turn.toFixed(2)} ${p.cx.toFixed(1)} ${p.cy.toFixed(1)})`);
      } else if (p.dx) { p.dx = p.dy = p.turn = p.vx = p.vy = p.vt = 0; p.el.removeAttribute("transform"); }
      if (p.round !== p.want) { p.round += Math.sign(p.want - p.round) * Math.min(Math.abs(p.want - p.round), dt * 5); p.el.setAttribute("d", this.shape(p)); busy = true; }
    }
    for (const s of this.strings) if (s.a) {
      s.t += dt; const a = s.a * Math.cos(s.t * 46) * Math.exp(-s.t * 2.6); busy = true;
      if (s.t > 1.9) s.a = 0;
      s.el.setAttribute("d", s.a ? `M0 ${s.y}Q${s.x.toFixed(0)} ${(s.y + a * 2).toFixed(1)} ${this.w} ${s.y}` : `M0 ${s.y}H${this.w}`);
    }
    for (const a of this.actors) {
      const tx = Math.max(-1, Math.min(1, (this.pointer[0] - a.x) / 420)), ty = Math.max(-1, Math.min(1, (this.pointer[1] - a.y) / 300));
      a.lx += (tx - a.lx) * Math.min(1, dt * 12); a.ly += (ty - a.ly) * Math.min(1, dt * 12); if (Math.abs(tx - a.lx) + Math.abs(ty - a.ly) > 0.01) busy = true;
      if (a.v || a.hop) { a.v += 2600 * dt; a.hop += a.v * dt; if (a.hop >= 0) { a.hop = 0; a.v = a.v > 260 ? -a.v * 0.38 : 0; } busy = true; }
      const blink = (now / 1000 + (a.square ? 1.4 : 0)) % 3.7 < 0.13 ? 0.12 : 1;
      a.eyes.setAttribute("transform", `translate(${(a.lx * a.r * 0.3).toFixed(1)} ${(a.ly * a.r * 0.26).toFixed(1)}) scale(1 ${blink})`);
      const sq = Math.max(-0.12, Math.min(0.2, -a.v / 5000)); a.el.setAttribute("transform", `translate(${a.x} ${(a.y + a.hop).toFixed(1)}) scale(${1 - sq * 0.6} ${1 + sq})`);
    }
    if (busy && !document.hidden) requestAnimationFrame((t) => this.frame(t)); else this.running = false;
  }
}
