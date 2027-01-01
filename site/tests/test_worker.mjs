// SPDX-License-Identifier: GPL-3.0-or-later
// Run:  node --test site/tests/test_worker.mjs
import test from "node:test";
import assert from "node:assert/strict";
import worker, { piece } from "../src/worker.js";

const film = Uint8Array.from({ length: 1000 }, (_, i) => i % 251);
const env = { ASSETS: { fetch: async (r) => { assert.equal(r.headers.get("Range"), null); return new URL(r.url).pathname === "/trailer.mp4" ? new Response(film, { headers: { "Content-Type": "video/mp4" } }) : new Response("no", { status: 404 }); } } };
const get = (range, path = "/trailer.mp4") => worker.fetch(new Request(`https://x.test${path}`, { headers: range ? { Range: range } : {} }), env);

test("a piece is exactly the bytes that were asked for", async () => {
  for (const [range, a, b] of [["bytes=0-1", 0, 1], ["bytes=100-199", 100, 199], ["bytes=900-", 900, 999], ["bytes=-10", 990, 999], ["bytes=990-5000", 990, 999]]) {
    const r = await get(range);
    assert.equal(r.status, 206, range);
    assert.equal(r.headers.get("Content-Range"), `bytes ${a}-${b}/1000`);
    assert.equal(r.headers.get("Content-Type"), "video/mp4");
    assert.deepEqual(new Uint8Array(await r.arrayBuffer()), film.slice(a, b + 1));
  }
});
test("without a range it is the whole film", async () => {
  const r = await get();
  assert.equal(r.status, 200);
  assert.equal(r.headers.get("Accept-Ranges"), "bytes");
  assert.equal((await r.arrayBuffer()).byteLength, 1000);
});
test("outside the film is an error, and nonsense is ignored", async () => {
  assert.equal((await get("bytes=1000-")).status, 416);
  assert.equal((await get("bytes=5-2")).status, 416);
  assert.equal((await get("lines=1-2")).status, 200);
  assert.equal(piece("bytes=-", 10), null);
});
test("a missing file stays missing", async () => assert.equal((await get("bytes=0-1", "/nothing")).status, 404));
