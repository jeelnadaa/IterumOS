// SPDX-License-Identifier: GPL-3.0-or-later
// Everything on the page works without this file; it adds the playing.
import { Stage } from "./stage.js";
import * as sound from "./sound.js";
import { startPrompt } from "./prompt.js";
import { line } from "./glyphs.js";
import { NUMBERS } from "./numbers.js";

const $ = (s, from = document) => from.querySelector(s), $$ = (s, from = document) => [...from.querySelectorAll(s)];
const root = document.documentElement, calm = matchMedia("(prefers-reduced-motion: reduce)");
let moving = !calm.matches;
export const still = () => !moving;
const press = (all, one) => all.forEach((b) => b.setAttribute("aria-pressed", b === one));

// -- sound and motion
$("#sound").addEventListener("click", async (e) => { const b = e.currentTarget, on = b.getAttribute("aria-pressed") !== "true"; b.setAttribute("aria-pressed", on); await sound.turn(on); if (on) sound.motif(); });
const setMotion = (on) => { moving = on; root.classList.toggle("still", !on); $("#motion").setAttribute("aria-pressed", on); };
$("#motion").addEventListener("click", () => setMotion(!moving)); calm.addEventListener("change", () => setMotion(!calm.matches)); setMotion(moving);

// -- headings: letters near the pointer turn square
$$(".dc").forEach((h) => {
  const words = h.textContent.trim().split(/\s+/); let i = 0;
  const hidden = document.createElement("span"); hidden.setAttribute("aria-hidden", "true");
  words.forEach((w, n) => { const box = document.createElement("span"); box.className = "word"; for (const c of w) { const l = document.createElement("span"); l.className = "l"; l.style.setProperty("--i", i++); l.textContent = c; box.append(l); } hidden.append(box, n < words.length - 1 ? " " : ""); });
  const spoken = document.createElement("span"); spoken.textContent = h.textContent.trim(); spoken.style.cssText = "position:absolute;width:1px;height:1px;overflow:hidden;clip-path:inset(50%);font-size:1rem";
  h.replaceChildren(spoken, hidden);
  h.addEventListener("pointermove", (e) => { if (!moving) return; $$(".l", h).forEach((l) => { const r = l.getBoundingClientRect(), d = Math.hypot(e.clientX - r.left - r.width / 2, e.clientY - r.top - r.height / 2), k = Math.max(0, 1 - d / 210); l.style.setProperty("--sq", k.toFixed(2)); l.style.setProperty("--wt", Math.round(900 - k * 650)); l.style.translate = `0 ${(-k * 9).toFixed(1)}px`; }); });
  h.addEventListener("pointerleave", () => $$(".l", h).forEach((l) => { l.style.removeProperty("--sq"); l.style.removeProperty("--wt"); l.style.translate = ""; }));
});

// -- the big word
const stage = new Stage($("#stage"), still);

// -- the orchestra
const lines = (part) => `${NUMBERS.parts[part].toLocaleString("en-US")} lines of Rust`;
const PLAYERS = [
  ["Compositor", 1, lines("Compositor"), "Draws every window, and handles every key and click. Built on Smithay, a Rust library.", "pizz", 0],
  ["Shell", 1, lines("Shell"), "Taskbar, Dock, menus, notifications and quick settings. If it crashes, it starts again and your windows stay.", "pizz", 4],
  ["Settings", 1, lines("Settings"), "Every control is made from one description of the setting. So nothing can exist in the code and be missing here.", "pizz", 7],
  ["Files", 1, lines("Files"), "Copies, moves and previews. Tested hard on one thing: never losing yours.", "pizz", 12],
  ["Terminal", 1, lines("Terminal"), "For everything you can also do with the mouse.", "violin", 0],
  ["Store", 1, lines("Store"), "Programs from Arch and Flathub, marked “Sandboxed” or “Full access”. A search never leaves the PC.", "violin", 2],
  ["Tasks", 1, lines("Tasks"), "The task manager. It opens with the shortcut your hands already try.", "violin", 4],
  ["Guide", 1, lines("Guide"), "The manual, made from the settings themselves, offline.", "violin", 7],
  ["Installer", 1, lines("Installer"), "Next to Windows, on a whole disk, or into one partition. Its plans were tested on 20,000 made-up disks.", "violin", 9],
  ["iter", 1, lines("iter"), "Installs, updates, goes back in time, and keeps the packages you changed changed.", "violin", 12],
  ["Linux", 0, "Mostly C", "The kernel. It knows your hardware, and it has had thirty-five years of practice.", "timpani", 0],
  ["systemd", 0, "C", "Starts everything, in the right order.", "horn", 0],
  ["PipeWire", 0, "C", "Sound, and sharing your screen.", "clarinet", 0],
  ["Arch", 0, "Packages", "Thousands of programs, from one tested date. IterumOS is based on Arch Linux, and isn’t connected to it.", "horn", 7],
  ["GTK 4", 0, "C", "Buttons, lists and text. We tried a toolkit written in Rust first. Screen readers couldn’t see it at all, so it had to go.", "clarinet", 5],
  ["Mesa", 0, "C and C++", "Talks to the graphics card.", "timpani", 5],
];
const seats = $("#seats"), who = $("#who");
seats.innerHTML = `<svg viewBox="0 0 100 62" aria-hidden="true"><g fill="none" stroke="#123C45" stroke-width="8.4">${[21, 33.5, 46].map((r) => `<path d="M${50 - r} 57A${r} ${r} 0 0 1 ${50 + r} 57"/>`).join("")}</g><circle cx="50" cy="55" r="4.6" fill="#F4F6F9"/><rect x="48.4" y="51.6" width="1.1" height="3" rx=".3"/><rect x="50.8" y="51.6" width=".6" height="3" rx=".3"/><path id="tip" d="M56.5 56L60 45" stroke="#F4F6F9" stroke-width=".8" stroke-linecap="round"/></svg>`;
PLAYERS.forEach(([name, ours, , , instrument, step], i) => {
  const row = ours ? (i < 4 ? [i, 4, 21] : [i - 4, 6, 33.5]) : [i - 10, 6, 46], a = Math.PI * (1.08 + (0.84 * row[0]) / (row[1] - 1));
  const b = document.createElement("button"); b.type = "button"; b.className = ours ? "" : "circle"; b.setAttribute("aria-pressed", "false"); b.innerHTML = `<span>${name}</span>`;
  b.style.left = `${50 + Math.cos(a) * row[2]}%`; b.style.top = `${((57 + Math.sin(a) * row[2]) / 62) * 100}%`;
  const solo = () => { press($$("button", seats), b); const [n, , how, text] = PLAYERS[i]; who.innerHTML = `<h3></h3><p><b></b></p><p></p>`; who.children[0].textContent = n; who.children[1].firstChild.textContent = how; who.children[2].textContent = text; };
  b.addEventListener("click", () => { solo(); sound.play(instrument, step, 0.7); if (moving) { b.classList.remove("play"); void b.offsetWidth; b.classList.add("play"); } });
  b.addEventListener("pointerenter", (e) => { if (e.pointerType === "mouse") sound.play(instrument, step, 0.35); });
  seats.append(b);
});

// -- the three designs, each with its own way to arrive
const LOOKS = { windows: "Taskbar, Start, <kbd>Win</kbd>+<kbd>V</kbd>, <kbd>Alt</kbd>+<kbd>Tab</kbd> and snapping, where your hands expect them. The glass, icons and wallpapers are our own.", mac: "Menu bar, Dock, <kbd>Cmd</kbd>+<kbd>Space</kbd> and <kbd>Space</kbd> to look into a file. <kbd>Cmd</kbd> is the key beside the space bar, so your thumb is right.", iterum: "Our own, so nobody can sue us for it. Built from the logo: a thick bar holds everything, a thin bar shows the desktops, and every colour comes from the wallpaper. No glass, no glow." };
const NAMES = { windows: "Windows-style", mac: "Mac-style", iterum: "IterumOS" }, SCENES = { work: "with Files and Terminal open", start: "with the menu of programs open", quick: "with the quick controls open", settings: "with Settings open", lock: "while it is locked" };
let look = "windows", scene = "work";
const comb = (k) => { const n = 7, s = 22, w = 100 / (n - 1), p = []; for (let i = 0; i < n; i++) { const x = i * w - s / 2, v = w * 1.02 * k; p.push(`${x + s / 2}% 0%`, `${x + s / 2 + v}% 0%`, `${x - s / 2 + v}% 100%`, `${x - s / 2}% 100%`, `${x + s / 2}% 0%`); } return `polygon(${p.join(",")})`; };
export async function arrive(box, src, alt, style) {
  const old = $$("img", box).at(-1), img = new Image(1600, 900); img.src = src; img.alt = alt;
  try { await img.decode(); } catch { return; }
  $$("i", box).forEach((i) => i.remove()); box.append(img);
  if (moving) {
    const time = { duration: 720, easing: "cubic-bezier(.7,0,.2,1)", fill: "both" };
    let a;
    if (style === "windows") a = img.animate({ clipPath: [comb(0), comb(1)] }, time);
    else if (style === "mac") a = img.animate({ clipPath: ["circle(0% at 62% 45%)", "circle(120% at 62% 45%)"] }, { ...time, duration: 850 });
    else if (style === "iterum") { box.append(document.createElement("i"), document.createElement("i")); const [x, y] = $$("i", box); x.animate({ left: ["-32%", "112%"] }, time); y.animate({ left: ["-8%", "136%"] }, time); a = img.animate({ clipPath: ["inset(0 132% 0 0)", "inset(0 -12% 0 0)"] }, time); }
    else a = img.animate({ opacity: [0, 1] }, 260);
    await a.finished.catch(() => {}); a.cancel(); $$("i", box).forEach((i) => i.remove());
  }
  $$("img", box).forEach((i) => i !== img && $$("img", box).at(-1) === img && i.remove()); void old;
}
export function setLook(next, nextScene = scene) {
  const changed = next !== look; look = next; scene = nextScene;
  press($$("[data-look]"), $(`[data-look="${look}"]`)); press($$("[data-scene]"), $(`[data-scene="${scene}"]`)); $("#look-text").innerHTML = LOOKS[look];
  sound.play(changed ? "timpani" : "pizz", changed ? 0 : 7, 0.6);
  return arrive($("#screen"), `/shots/${look}-${scene}.webp`, `The ${NAMES[look]} desktop, ${SCENES[scene]}.`, changed ? look : "");
}
$$("[data-look]").forEach((b) => b.addEventListener("click", () => setLook(b.dataset.look))); $$("[data-scene]").forEach((b) => b.addEventListener("click", () => setLook(look, b.dataset.scene)));

// -- one setting, three ways
const VALUES = { "taskbar.position": ["bottom", "left", "top", "right"], "theme.scheme": ["dark", "light"] };
let now = { "taskbar.position": "bottom", "theme.scheme": "dark" }; const history = [], kdl = $("#kdl"), cmd = $("#cmd"), say = $("#ways-say");
const near = (word, all) => all.map((v) => [v, [...v].filter((c) => word.includes(c)).length - Math.abs(v.length - word.length)]).sort((a, b) => b[1] - a[1])[0][0];
function change(next, how, keep = true) {
  const key = Object.keys(next).find((k) => next[k] !== now[k]); if (!key) return;
  if (keep) history.push(now); now = { ...next };
  $(`[name=place][value="${now["taskbar.position"]}"]`).checked = true; $(`[name=scheme][value="${now["theme.scheme"]}"]`).checked = true;
  if (how !== "file") kdl.value = `taskbar { position "${now["taskbar.position"]}" }\ntheme { scheme "${now["theme.scheme"]}" }`;
  kdl.removeAttribute("aria-invalid"); cmd.removeAttribute("aria-invalid"); $("#ways-undo").disabled = !history.length;
  say.textContent = { click: "Clicked. The file and the command know already.", file: "The file changed, so the desktop did too. No logging out.", command: "Done. The file has the new line.", undo: "Taken back. The file too." }[how]; sound.play(how === "undo" ? "clarinet" : "pizz", 7, 0.6);
  arrive($("#ways-screen"), `/shots/set-${now["theme.scheme"]}-${now["taskbar.position"]}.webp`, `The desktop, ${now["theme.scheme"]}, with the taskbar at the ${now["taskbar.position"]}.`, key === "theme.scheme" ? "windows" : "");
}
$$("[name=place]").forEach((r) => r.addEventListener("change", () => change({ ...now, "taskbar.position": r.value }, "click"))); $$("[name=scheme]").forEach((r) => r.addEventListener("change", () => change({ ...now, "theme.scheme": r.value }, "click")));
let typing; kdl.addEventListener("input", () => { clearTimeout(typing); typing = setTimeout(() => {
  const next = { ...now }; let bad = "";
  kdl.value.split("\n").forEach((text, n) => { if (!text.trim() || text.trim().startsWith("//")) return; const m = text.match(/^\s*(\w[\w-]*)\s*\{\s*(\w[\w-]*)\s+"([^"]*)"\s*;?\s*\}\s*$/); if (!m) { bad ||= `mine.kdl, line ${n + 1}: this isn’t finished. The last working version stays.`; return; } const k = `${m[1]}.${m[2]}`; if (!VALUES[k]) bad ||= `mine.kdl, line ${n + 1}: there is no ${k} in this demo. The real system has hundreds.`; else if (!VALUES[k].includes(m[3])) bad ||= `mine.kdl, line ${n + 1}: “${m[3]}” isn’t possible. Did you mean “${near(m[3], VALUES[k])}”? The last working version stays.`; else next[k] = m[3]; });
  kdl.toggleAttribute("aria-invalid", !!bad); if (bad) { kdl.setAttribute("aria-invalid", "true"); say.textContent = bad; } else change(next, "file");
}, 350); });
$("#command").addEventListener("submit", (e) => { e.preventDefault(); const w = cmd.value.trim().split(/\s+/); if (w[0] === "iterumctl") w.shift();
  const fail = (t) => { cmd.setAttribute("aria-invalid", "true"); say.textContent = t; };
  if (w[0] === "undo") return void undoWay(); if (w[0] === "get" && now[w[1]]) return void (say.textContent = `${w[1]} is “${now[w[1]]}”.`);
  if (w[0] !== "set" || w.length < 3) return fail("Try: iterumctl set taskbar.position top"); const v = w[2].replace(/["']/g, "");
  if (!VALUES[w[1]]) return fail(`There is no ${w[1]} in this demo. Try taskbar.position or theme.scheme.`); if (!VALUES[w[1]].includes(v)) return fail(`“${v}” isn’t possible. Did you mean “${near(v, VALUES[w[1]])}”?`);
  if (now[w[1]] === v) return void (say.textContent = `It already is “${v}”.`); change({ ...now, [w[1]]: v }, "command"); });
const undoWay = () => history.length ? change(history.pop(), "undo", false) : (say.textContent = "Nothing left to take back."); $("#ways-undo").addEventListener("click", undoWay);

// -- break the page, and get it back
let breaking = false; const sleep = (t) => new Promise((r) => setTimeout(r, t));
export async function breakPage() {
  if (breaking) return; breaking = true; const focus = document.activeElement;
  const all = $$("header a, header button, .dc .word, h1, h3, p, .button, .screen, .stage, .choice label, textarea, #cmd, tr, .seats button, .score button, li, video").filter((e) => { const r = e.getBoundingClientRect(); return r.width && r.bottom > 0 && r.top < innerHeight && !e.closest(".prompt"); });
  sound.play("crash", 0, 0.9); sound.play("trombone", 0, 0.8, 0.1); const falls = [];
  if (moving) { root.style.overflow = "hidden"; all.forEach((e) => { const r = e.getBoundingClientRect(), x = (Math.random() - 0.5) * 240; falls.push(e.animate([{ transform: "none", easing: "cubic-bezier(.3,-.3,.8,.4)" }, { transform: `translate(${x}px, ${innerHeight - r.top + 160}px) rotate(${(Math.random() - 0.5) * 260}deg)` }], { duration: 900 + Math.random() * 700, delay: Math.random() * 260, fill: "both" })); }); await sleep(1500); }
  const c = document.createElement("div"); c.className = "curtain"; c.setAttribute("role", "status"); document.body.append(c);
  const tell = async (t, wait, ok) => { const p = document.createElement("p"); p.textContent = t; if (ok) p.className = "ok"; c.append(p); sound.play("click", 0, 0.6); await sleep(moving ? wait : 900); };
  await tell("Start 1: failed", 650); await tell("Start 2: failed", 650); await tell("Going back to the state before.", 900, true);
  c.remove(); if (moving) { falls.forEach((a) => { a.updatePlaybackRate(-2.2); a.play(); }); sound.play("glock", 0, 0.6); sound.play("glock", 7, 0.6, 0.2); await Promise.all(falls.map((a) => a.finished.catch(() => {}))); falls.forEach((a) => a.cancel()); root.style.overflow = ""; }
  sound.motif("piano"); focus?.focus?.({ preventScroll: true }); breaking = false;
}
$("#break").addEventListener("click", breakPage);

// -- the project as music. Hours since the first commit, lines changed, what it was.
const COMMITS = NUMBERS.commits, HOURS = COMMITS.at(-1)[0], MOST = Math.max(...COMMITS.map(([, n]) => n));
// The clock of the PC where it was made, as git wrote it down.
const when = (h) => { const d = new Date((NUMBERS.from + h * 3600 + 19800) * 1000); return `${d.getUTCDate()} ${["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][d.getUTCMonth()]}, ${d.toISOString().slice(11, 16)}`; };
const score = $("#score"), playing = $("#playing"), staffTop = 24, staffGap = 11;
score.innerHTML = `<svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true"><g stroke="currentColor" vector-effect="non-scaling-stroke" opacity=".55">${[0, 1, 2, 3, 4].map((i) => `<path vector-effect="non-scaling-stroke" stroke-width="2.5" d="M0 ${staffTop + i * staffGap}H100"/>`).join("")}</g><path id="head" d="M0 8V84" stroke="#F2B01E" stroke-width="5" vector-effect="non-scaling-stroke"/></svg><time style="left:var(--side)">${when(0)}</time><time style="right:var(--side)">${when(HOURS)}</time>`;
let lastX = -9, lane = 0;
const notes = COMMITS.map(([h, lines, text], i) => {
  // Notes that would lie on each other step aside. Their order stays right.
  let x = 6 + (h / HOURS) * 74; x = Math.max(x, lastX + 1.55); lastX = x; void lane;
  const pitch = Math.log2(Math.max(2, lines)) / Math.log2(MOST), b = document.createElement("button"); b.type = "button"; b.className = i % 2 ? "square" : ""; b.style.left = `${Math.min(x, 96)}%`; b.style.top = `${74 - pitch * 52}%`;
  const time = when(h);
  b.setAttribute("aria-label", `Commit ${i + 1}, ${time}: ${text}`);
  const hit = () => { notes.forEach((n) => n.b.classList.toggle("on", n.b === b)); playing.innerHTML = "<b></b> "; playing.firstChild.textContent = `${time}, ${lines.toLocaleString("en")} lines.`; playing.append(` ${text}.`); $("#head").setAttribute("transform", `translate(${Math.min(x, 96)} 0)`); sound.play(i % 2 ? "piano" : "pizz", [0, 2, 4, 7, 9, 12, 14, 16, 19, 21, 24][Math.round(pitch * 10)] - (i % 2 ? 5 : 0), 0.75); };
  b.addEventListener("click", hit); b.addEventListener("pointerenter", (e) => e.pointerType === "mouse" && !score.classList.contains("conducting") && hit()); score.append(b); return { b, hit, h };
});
let run = 0; const playButton = $("#play");
async function playAll() { if (run) { run = 0; return; } const me = (run = Date.now()); playButton.textContent = "Stop"; if (!sound.isOn()) { await sound.turn(true); $("#sound").setAttribute("aria-pressed", "true"); } sound.motif();
  await sleep(900); for (let i = 0; i < notes.length && run === me; i++) { notes[i].hit(); await sleep(Math.min(700, 190 + ((notes[i + 1]?.h ?? notes[i].h) - notes[i].h) * 150)); } if (run === me) { sound.play("timpani", 0, 0.8); sound.play("crash", 0, 0.5); playing.textContent = `That was ${NUMBERS.hours} hours. The human said: again.`; } run = 0; playButton.textContent = "Play the project"; }
playButton.addEventListener("click", playAll);
// Conducting: each time the hand turns around is a beat.
const conduct = $("#conduct"); let beat = 0, way = 0, turnAt = 0, lastPos = 0;
const next = () => { notes[beat % notes.length].hit(); beat++; if (beat % notes.length === 0) playing.append(" From the top."); };
conduct.addEventListener("click", async () => { const on = !score.classList.contains("conducting"); score.classList.toggle("conducting", on); conduct.setAttribute("aria-pressed", on); beat = 0; playing.textContent = on ? "Swing left and right over the staff. Every turn is a beat. Or press the space bar." : "Pick a note to see the commit."; if (on) { score.focus({ preventScroll: true }); if (!sound.isOn()) { await sound.turn(true); $("#sound").setAttribute("aria-pressed", "true"); } } });
score.addEventListener("pointermove", (e) => { if (!score.classList.contains("conducting")) return; const d = e.clientX - lastPos; if (Math.abs(d) < 3) return; const w = Math.sign(d); if (w !== way && Math.abs(e.clientX - turnAt) > 34) { next(); turnAt = e.clientX; } way = w; lastPos = e.clientX; });
score.addEventListener("keydown", (e) => { if (score.classList.contains("conducting") && e.key === " " && e.target === score) { e.preventDefault(); next(); } if (e.key === "Escape" && score.classList.contains("conducting")) { conduct.click(); conduct.focus(); } });

// -- the empty hall
const map = $("#hallmap"), ink = map.getContext("2d"); let mouse = null;
function hall() {
  const r = map.getBoundingClientRect(), d = Math.min(2, devicePixelRatio), w = r.width, h = r.height; if (!w) return; map.width = w * d; map.height = h * d; ink.setTransform(d, 0, 0, d, 0, 0);
  const rows = 11, mine = 6; let one;
  for (let y = 0; y < rows; y++) { const s = (w < 700 ? 0.42 : 0.62) + y * (w < 700 ? 0.05 : 0.1), py = h * 0.13 + ((y * y) / (rows * rows)) * h * 0.42 + (y / rows) * h * 0.4, step = 74 * s, n = Math.ceil(w / step / 2) + 1;
    for (let x = -n; x <= n; x++) { const px = w / 2 + x * step; if (y === mine && !x) { one = [px, py, s]; continue; } const near = mouse && Math.hypot(mouse[0] - px, mouse[1] - py) < 34 * s; ink.fillStyle = near ? "#F2B01E" : "#1E2558"; ink.beginPath(); ink.roundRect(px - 24 * s, py - 24 * s, 48 * s, 40 * s, 11 * s); ink.fill(); ink.fillStyle = near ? "#C98F10" : "#161B47"; ink.beginPath(); ink.roundRect(px - 28 * s, py + 12 * s, 56 * s, 14 * s, 5 * s); ink.fill(); } }
  const [x, y, s0] = one, s = s0 * 1.25, g = ink.createRadialGradient(x, y, 5, x, y, 190 * s); g.addColorStop(0, "#F2B01E88"); g.addColorStop(1, "#F2B01E00"); ink.fillStyle = g; ink.fillRect(x - 190 * s, y - 190 * s, 380 * s, 380 * s);
  const box = (a, b, c, e, f, q) => { ink.fillStyle = f; ink.beginPath(); ink.roundRect(x + a * s, y + b * s, c * s, e * s, q * s); ink.fill(); }; box(-36, -34, 72, 50, "#F2B01E", 6); box(-31, -29, 62, 40, "#15171C", 3); box(-46, 16, 92, 9, "#F2B01E", 4);
  const lx = mouse ? Math.max(-7, Math.min(7, (mouse[0] - x) / 40)) : 0, ly = mouse ? Math.max(-5, Math.min(5, (mouse[1] - y) / 40)) : 0; box(-13 + lx, -18 + ly, 7, 18, "#F2B01E", 2); box(6 + lx, -18 + ly, 4, 18, "#F2B01E", 1.5);
}
new ResizeObserver(hall).observe(map); $("#hall").addEventListener("pointermove", (e) => { const r = map.getBoundingClientRect(); mouse = [e.clientX - r.left, e.clientY - r.top]; requestAnimationFrame(hall); }); $("#hall").addEventListener("pointerleave", () => { mouse = null; hall(); });

startPrompt({ stage, still, setLook, breakPage, sound, look: () => look });
root.classList.add("ready"); void line;
