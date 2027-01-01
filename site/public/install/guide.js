// SPDX-License-Identifier: GPL-3.0-or-later
// Copy buttons, ticks for finished steps, and a planner with the rules of core/install/src/plan.rs.
const $ = (s) => document.querySelector(s), $$ = (s) => [...document.querySelectorAll(s)];

$$("pre").forEach((p) => { const b = document.createElement("button"); b.type = "button"; b.textContent = "Copy"; b.addEventListener("click", async () => { try { await navigator.clipboard.writeText(p.querySelector("code").textContent); b.textContent = "Copied"; } catch { getSelection().selectAllChildren(p.querySelector("code")); b.textContent = "Press Ctrl+C"; } setTimeout(() => { b.textContent = "Copy"; }, 1800); }); p.prepend(b); });
$$(".check li").forEach((li) => { const c = document.createElement("input"); c.type = "checkbox"; c.className = "done-box"; c.setAttribute("aria-label", `Done: ${li.querySelector("h3").textContent}`); li.append(c); });

// IterumOS needs 24 GB, and Windows keeps at least 20 GB of free space for itself.
const NEEDED = 24, LEAVE = 20, size = $("#size"), used = $("#used"), take = $("#take");
let chosen = false;
export function plan(total, full, want) {
  const most = Math.max(0, total - full - LEAVE);
  if (most < NEEDED) return { ok: false, most, take: NEEDED };
  return { ok: true, most, take: Math.min(most, Math.max(NEEDED, want ?? Math.floor(most / 2))) };
}
function draw() {
  used.max = size.value; const total = +size.value, full = +used.value, p = plan(total, full, chosen ? +take.value : undefined);
  take.max = Math.max(NEEDED, p.most); take.disabled = !p.ok; take.value = p.take;
  $("#o-size").textContent = `${total} GB`; $("#o-used").textContent = `${full} GB`; $("#o-take").textContent = p.ok ? `${p.take} GB` : "–";
  const left = total - (p.ok ? p.take : 0), disk = $("#disk"); disk.classList.toggle("no", !p.ok); disk.children[0].style.flexGrow = left; disk.children[0].style.setProperty("--full", `${(100 * full) / left}%`); disk.children[1].style.flexGrow = p.ok ? p.take : 0; disk.children[1].hidden = !p.ok;
  $("#fits").textContent = p.ok ? `It fits. Windows keeps ${left} GB, of which ${left - full} GB are free. IterumOS can have up to ${p.most} GB.` : `It doesn’t fit. Only ${p.most} GB can be freed, and IterumOS needs ${NEEDED}. Delete at least ${NEEDED - p.most} GB in Windows first.`;
}
size.addEventListener("input", draw); used.addEventListener("input", draw); take.addEventListener("input", () => { chosen = true; draw(); }); $("#planner").addEventListener("submit", (e) => e.preventDefault()); draw();
