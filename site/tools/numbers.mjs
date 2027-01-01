// SPDX-License-Identifier: GPL-3.0-or-later
// Counts the lines of Rust, the hours and the commits up to one commit, and puts them on the page and
// into the trailer's pictures. What the narrator says is in trailer/script.json and has to be changed by hand.
//
//   node site/tools/numbers.mjs [COMMIT]        without COMMIT: the newest of origin/main
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath, pathToFileURL } from "node:url";

const at = (p) => fileURLToPath(new URL(`../${p}`, import.meta.url)), FILE = at("public/js/numbers.js");
const git = (args, input) => execFileSync("git", ["-C", at(".."), ...args], { input, encoding: "utf8", maxBuffer: 2 ** 29 });
const commit = git(["rev-parse", "--short=7", process.argv[2] || "origin/main"]).trim();

const files = git(["ls-tree", "-r", "--name-only", commit]).split("\n").filter((n) => n.endsWith(".rs"));
const count = (names) => names.reduce((sum, n) => sum + (git(["show", `${commit}:${n}`]).match(/\n/g) || []).length, 0);
const inside = (...folders) => count(files.filter((n) => folders.some((f) => n.startsWith(`${f}/`))));
const parts = { Compositor: inside("compositor"), Shell: inside("shell"), Settings: inside("apps/settings"), Files: inside("apps/files"), Terminal: inside("apps/terminal"), Store: inside("apps/store"), Tasks: inside("apps/tasks"), Guide: inside("apps/guide"), Installer: inside("apps/installer", "core/install"), iter: inside("core/iter") };

let start = 0;
const commits = git(["log", "--reverse", "--format=@%ct %s", "--numstat", commit]).split(/^@/m).filter(Boolean).map((c) => {
  const [head, ...rest] = c.split("\n"), [, time, subject] = /^(\d+) (.*)$/.exec(head); start ||= +time;
  const changed = rest.reduce((sum, l) => { const m = /^(\d+)\t(\d+)\t/.exec(l); return m ? sum + +m[1] + +m[2] : sum; }, 0);
  const text = subject.replace(/^[\d., ]+: /, "").replace(/;? ?\d\.\d+(, \d\.\d+)*: /g, "; ").replace(/^; /, "");
  return [+((time - start) / 3600).toFixed(2), changed, text[0].toUpperCase() + text.slice(1)];
});
const now = { commit, lines: count(files), hours: Math.round(commits.at(-1)[0]), from: start, commits, parts };
const before = existsSync(FILE) ? (await import(pathToFileURL(FILE))).NUMBERS : { lines: 62908, hours: 32, commits: { length: 23 }, commit: "dbae90b" };

writeFileSync(FILE, `// SPDX-License-Identifier: GPL-3.0-or-later
// Made by site/tools/numbers.mjs. Each commit: hours since the first one, lines changed, what it was.
export const NUMBERS = ${JSON.stringify(now, null, 1).replace(/\[\n\s+([\d.]+),\n\s+(\d+),\n\s+(".*")\n\s+\]/g, "[$1, $2, $3]")};
`);
const words = [[before.lines.toLocaleString("en-US"), now.lines.toLocaleString("en-US")], [`${before.hours} hours`, `${now.hours} hours`], [`all ${before.commits.length} commits`, `all ${now.commits.length} commits`]];
for (const page of ["public/index.html", "README.md", "MERGE.md", "DECISIONS.md"]) {
  let text = readFileSync(at(page), "utf8");
  for (const [a, b] of [...words, [before.commit, now.commit]]) if (page.endsWith(".html") || a !== before.commit) text = text.replaceAll(a, b);
  writeFileSync(at(page), text);
}
console.log(`${now.commit}: ${now.lines.toLocaleString("en-US")} lines of Rust, ${now.commits.length} commits, ${commits.at(-1)[0]} hours`);
