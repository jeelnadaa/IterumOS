// SPDX-License-Identifier: GPL-3.0-or-later
// The box at the bottom: visitors change this page by asking, as this whole system was made.
// There is no AI in here. It looks for words and answers from a list, and nothing leaves the browser.
const $ = (s) => document.querySelector(s), root = document.documentElement;

export function startPrompt({ stage, still, setLook, breakPage, sound, look }) {
  const form = $("#prompt"), ask = $("#ask"), reply = $("#reply"), undo = $("#undo"), ideas = $("#ideas"), past = [];
  let take = 1, zoom = 1, quiet;
  form.hidden = false;
  const toggle = (name, on) => root.classList.toggle(name, on);
  const setZoom = (z) => { zoom = z; $(".stage").style.setProperty("--zoom", z); };
  const setTake = (n) => { take = n; $("#take").textContent = n; stage.again(n); };
  const flip = (name, others = []) => () => { const before = [name, ...others].filter((c) => root.classList.contains(c)); [name, ...others].forEach((c) => toggle(c, c === name)); return () => [name, ...others].forEach((c) => toggle(c, before.includes(c))); };
  const top = () => scrollTo({ top: 0, behavior: still() ? "auto" : "smooth" });
  const show = (id) => $(id).scrollIntoView({ behavior: still() ? "auto" : "smooth" });
  function confetti() {
    if (still()) return;
    for (let i = 0; i < 44; i++) { const c = document.createElement("i"); c.className = "confetti"; c.style.background = ["#F2B01E", "#F4F6F9", "#FF9DB4", "#1C5560"][i % 4]; c.style.borderRadius = i % 2 ? "4px" : "50%"; document.body.append(c); const a = (-Math.PI * (0.12 + 0.76 * Math.random())), r = innerHeight * (0.4 + Math.random() * 0.6); c.animate([{ transform: "scale(.2)" }, { transform: `translate(${Math.cos(a) * r}px, ${Math.sin(a) * r}px) rotate(400deg)`, easing: "ease-in", offset: 0.45 }, { transform: `translate(${Math.cos(a) * r * 1.2}px, 40vh) rotate(900deg)` }], { duration: 1700 + Math.random() * 700, easing: "cubic-bezier(.1,.8,.3,1)" }).onfinish = () => c.remove(); }
  }

  // What to listen for, what to answer, which line "changes", and what happens. `act` returns how to take it back.
  const RULES = [
    [/^(undo|take (it|that) back|ctrl.?z|revert)/, () => { goBack(); return null; }],
    [/less purple|no purple|not purple|un.?purple/, () => root.classList.contains("slop") ? { say: "Purple removed. You were right, as always.", del: 'theme { accent "purple"; glow #true; pills 14 }', act: () => { toggle("slop", false); return () => toggle("slop", true); } } : { say: "There was no purple. I added some, so that I can remove it.", add: 'theme { accent "purple" }', del: 'theme { accent "purple" }', act: () => { toggle("slop", true); setTimeout(() => toggle("slop", false), 2200); return () => toggle("slop", false); } }],
    [/purple|modern|gradient|glow|sleek|startup|saas|\bai\b|futur|premium/, { say: "I have reimagined your everything. (This is what the first design of IterumOS felt like. It was thrown away.)", add: 'theme { accent "purple"; glow #true; pills 14 }', act: flip("slop") }],
    [/(logo|it|text|bigger|larger|huge).*(big|large|huge)|^bigger|^larger|bigger|larger/, () => zoom >= 2.6 ? { say: "It is as big as the screen. The screen is the problem now.", add: 'screen { size "bigger" }', act: () => () => {} } : { say: ["Bigger.", "Even bigger. The designers have left the room.", "It is mostly logo now."][Math.min(2, Math.floor((zoom - 1) / 0.5))], del: `logo { size ${Math.round(zoom * 100)} }`, add: `logo { size ${Math.round((zoom + 0.55) * 100)} }`, act: () => { const z = zoom; top(); setZoom(z + 0.55); return () => setZoom(z); } }],
    [/small|tiny|subtle/, () => ({ say: "Smaller. I also made it more timeless, which can’t be seen.", del: `logo { size ${Math.round(zoom * 100)} }`, add: `logo { size ${Math.round(zoom * 55)} }`, act: () => { const z = zoom; top(); setZoom(Math.max(0.15, z * 0.55)); return () => setZoom(z); } })],
    [/pop|fun|wow|exciting|confetti|party/, { say: "It pops. It will calm down in a moment, unlike the client.", add: 'animations { pop #true; amount "too much" }', act: () => { toggle("popping", true); confetti(); sound.play("crash", 0, 0.5); sound.motif("glock"); setTimeout(() => toggle("popping", false), 1900); return () => toggle("popping", false); } }],
    [/break|crash|bug|destroy|rm -rf|delete/, { say: "I was told “no mistakes”, but fine.", add: 'update "untested"', act: () => { breakPage(); return () => {}; } }],
    [/windows|start menu|taskbar/, () => looks("windows", "Windows-style. Our own icons, our own glass, no lawyers.")], [/\bmac\b|macos|apple|dock/, () => looks("mac", "Mac-style. The buttons are on the left now. You’ll cope.")], [/iterum|sheet music|lawsuit|lawyer|own design|original/, () => looks("iterum", "Our own design. No glass, no glow, and no pills.")],
    [/square|corner|sharp|minecraft|brutal/, { say: "All corners have been informed.", del: "windows { corner-radius 12 }", add: "windows { corner-radius 0 }", act: flip("squares") }],
    [/sideways|rotate|turn|tilt/, { say: "It is sideways now. I consider this shipped.", add: "logo { turn -90 }", act: () => { top(); $(".stage").style.setProperty("--turn", "-90deg"); return () => $(".stage").style.removeProperty("--turn"); } }],
    [/beep|loud|quiet|silen|mute|sound|noise|music/, () => sound.isOn() ? { say: "The beeping has stopped. It was never fully explained.", add: 'sound { output "none" }', act: () => { $("#sound").click(); return () => $("#sound").click(); } } : { say: "It wasn’t beeping. It is now. Move over the big word.", add: 'sound { output "everywhere" }', act: () => { $("#sound").click(); return () => $("#sound").click(); } }],
    [/rust/, { say: "This page is HTML, and browsers insist on that. But the word at the top is now in Rust, technically.", del: 'word "AGAIN."', add: 'word "RUST."', act: () => word("RUST.") }],
    [/cent(er|re)/, { say: "Centred. It took four attempts and changed the build system.", add: 'div { align "center" }', act: () => { document.body.style.textAlign = "center"; return () => { document.body.style.textAlign = ""; }; } }],
    [/dark|light/, { say: "Dark and light live in the demo further up. I scrolled you there, which I call a feature.", act: () => { show("#ways"); return () => {}; } }],
    [/no mistakes|perfect|bug.?free|flawless/, { say: "Noted. There will be none that I mention.", add: "mistakes 0  // as far as we know", act: () => () => {} }],
    [/test|safe|secure|hack/, { say: "It was tested on one real computer. Here it is.", act: () => { show("#hall"); return () => {}; } }],
    [/ship|deploy|download|install|done|final|finish/, { say: "Shipping. Please have a backup, and then have another one.", act: () => { show("#download"); return () => {}; } }],
    [/who|human|claude|author|made/, { say: "One human, one word, one AI. The evidence is right here.", act: () => { show("#making"); return () => {}; } }],
    [/hello|^hi\b|hey|thank|please/, { say: "You’re welcome. Being polite to the machine is wise.", act: () => { stage.hop(1); return () => {}; } }],
    [/help|what can|\?$/, { say: "Try: bigger, less purple, make it pop, like a Mac, square corners, sideways, rewrite it in Rust, break it, undo.", act: () => () => {} }],
  ];
  const word = (w) => { const old = stage.word; top(); stage.set(w); return () => stage.set(old); };
  const looks = (name, say) => ({ say, del: `theme { base "${look()}" }`, add: `theme { base "${name}" }`, act: () => { const old = look(); show("#looks"); setLook(name); return () => setLook(old); } });
  const AGAIN = () => ({ say: ["Again. A new take, in the colours of another wallpaper.", "Again. I changed one thing and I won’t say which.", "Again. This is the one. (It isn’t.)", "Again. My context window is getting warm."][take % 4], del: `take ${take}`, add: `take ${take + 1}`, act: () => { const old = take; top(); setTake(take + 1); return () => setTake(old); } });
  const LOST = ["Great idea. I changed nothing and wrote a long summary about it.", "Done! (It isn’t done.)", "I refactored the footer instead.", "You’re absolutely right. I have no idea what that means, so here is another take."]; let lost = 0;

  // The answer and the ideas take turns, so that together they never cover the page.
  const hush = () => { reply.hidden = true; form.classList.remove("answered"); };
  ask.addEventListener("input", hush);
  function tell(r) {
    clearTimeout(quiet); reply.hidden = false; form.classList.add("answered"); reply.replaceChildren(document.createTextNode(r.say));
    if (r.del || r.add) { const c = document.createElement("code"); for (const [k, sign] of [["del", "- "], ["add", "+ "]]) if (r[k]) { const s = document.createElement("span"); s.className = k; s.textContent = sign + r[k] + (k === "del" && r.add ? "\n" : ""); c.append(s); } reply.append(c); }
    quiet = setTimeout(hush, 7500);
  }
  function goBack() {
    const f = past.pop(); if (!f) return tell({ say: "Nothing left to take back. This is how it was made." });
    f(); undo.disabled = !past.length; sound.play("clarinet", 0, 0.6); tell({ say: past.length ? `Taken back. ${past.length} more to go.` : "Taken back. Everything is as it was." });
  }
  function obey(text) {
    const t = text.trim().toLowerCase().replace(/^again,?\s*(but)?\s*/, ""); let r;
    if (!t) r = AGAIN(); else { const rule = RULES.find(([like]) => like.test(t)); r = rule ? (typeof rule[1] === "function" ? rule[1]() : rule[1]) : { ...AGAIN(), say: LOST[lost++ % LOST.length] }; }
    if (!r) return; tell(r); past.push(r.act()); undo.disabled = false; stage.actors && stage.hop(1);
  }
  form.addEventListener("submit", (e) => { e.preventDefault(); const text = ask.value; ask.value = ""; obey(text); });
  undo.addEventListener("click", goBack);
  ["Make the logo bigger", "Less purple", "Make it pop", "Like a Mac", "Rewrite it in Rust", "Break it"].forEach((t) => { const b = document.createElement("button"); b.type = "button"; b.textContent = t; b.addEventListener("click", () => obey(t)); ideas.append(b); });
  stage.onagain = () => obey(""); stage.onwork = () => obey(["make it pop", "bigger", "sideways", "purple", "less purple"][Math.floor(Math.random() * 5)]);
  const hints = ["make the logo bigger", "less purple", "make it pop", "like a Mac", "no mistakes", "why is it beeping", "square corners", "rewrite it in Rust", "break it"]; let h = 0;
  setInterval(() => { if (document.activeElement !== ask && !document.hidden && !still()) ask.placeholder = hints[++h % hints.length]; }, 3200);
  addEventListener("keydown", (e) => { if (e.key === "/" && !/INPUT|TEXTAREA/.test(document.activeElement.tagName)) { e.preventDefault(); ask.focus(); } if (e.key === "Escape") { hush(); if (form.contains(document.activeElement)) document.activeElement.blur(); } });
}
