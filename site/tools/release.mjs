// SPDX-License-Identifier: GPL-3.0-or-later
// Puts an ISO on the website: its address, size, date, commit and checksum, on both pages.
//
//   node site/tools/release.mjs TAG COMMIT FILE.iso      after publishing FILE.iso on GitHub under TAG
//   node site/tools/release.mjs none                     there is no ISO to download
import { createHash } from "node:crypto";
import { createReadStream, readFileSync, statSync, writeFileSync } from "node:fs";
import { basename } from "node:path";

const REPO = "https://github.com/jeelnadaa/IterumOS", here = (p) => new URL(`../public/${p}`, import.meta.url);
const [tag, commit, file] = process.argv.slice(2);
if (!tag || (tag !== "none" && (!/^[0-9a-f]{7,40}$/.test(commit || "") || !file?.endsWith(".iso")))) {
  console.error("Use: node site/tools/release.mjs TAG COMMIT FILE.iso     or: node site/tools/release.mjs none");
  process.exit(2);
}

const PARTS = {};
if (tag === "none") {
  PARTS["index.html"] = `<h3>IterumOS, early preview</h3>
      <p>For 64-bit Intel and AMD PCs. Free and open source. The ISO isn’t published yet. When it is, it will be on GitHub. Until then you can build it yourself with one command.</p>
      <p class="actions"><a class="button" href="${REPO}/releases">See releases on GitHub</a> <a class="button plain" href="${REPO}/blob/main/image/README.md">Build it yourself</a></p>`;
  PARTS["install/index.html"] = `<pre><code>Get-FileHash iterumos.iso</code></pre><p>On Linux:</p><pre><code>sha256sum iterumos.iso</code></pre>`;
} else {
  const name = basename(file), size = statSync(file).size, hash = createHash("sha256");
  // GitHub refuses larger files, and the visitor would find a dead link.
  if (size >= 2 ** 31) { console.error(`${name} is ${(size / 2 ** 30).toFixed(2)} GiB. GitHub takes less than 2 GiB for each file.`); process.exit(1); }
  for await (const piece of createReadStream(file)) hash.update(piece);
  const sum = hash.digest("hex"), day = /(\d{4})\.(\d\d)\.(\d\d)/.exec(name), date = day ? new Date(Date.UTC(day[1], day[2] - 1, day[3])).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" }) : null;
  PARTS["index.html"] = `<h3>IterumOS, early preview</h3>
      <p>${date ? `Built on ${date} from` : "Built from"} commit <a href="${REPO}/tree/${commit}"><code>${commit.slice(0, 7)}</code></a>, ${(size / 1e9).toFixed(2)} GB. For 64-bit Intel and AMD PCs. Free and open source.</p>
      <p class="actions"><a class="button" href="${REPO}/releases/download/${tag}/${name}">Download the ISO</a> <a class="button plain" href="/install/">How to install it</a></p>
      <p class="small"><a href="${REPO}/releases/tag/${tag}">What is in it, and what is known to be broken</a></p>
      <details><summary>Check that the download is complete</summary><p>This is its SHA-256 checksum. <a href="/install/#stick">How to compare it</a></p><pre><code>${sum}</code></pre></details>`;
  PARTS["install/index.html"] = `<pre><code>Get-FileHash ${name}</code></pre><p>On Linux:</p><pre><code>sha256sum ${name}</code></pre>`;
  console.log(`${name}\n${sum}`);
}
for (const [page, text] of Object.entries(PARTS)) {
  const old = readFileSync(here(page), "utf8"), now = old.replace(/(<!-- release -->)[\s\S]*?(<!-- \/release -->)/, (_, a, b) => `${a}${text}${b}`);
  if (!old.includes("<!-- release -->")) { console.error(`${page} has lost its <!-- release --> marks.`); process.exit(1); }
  writeFileSync(here(page), now);
}
console.log(tag === "none" ? "The website says that there is no ISO yet." : "Done. Now: npm test, then npm run deploy.");
