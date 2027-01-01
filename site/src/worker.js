// SPDX-License-Identifier: GPL-3.0-or-later
// Only for the trailer. Safari asks for a video in pieces and refuses it when it gets all at once,
// which is what plain files on Cloudflare do. Everything else never comes through here.

/** What "bytes=0-99" means for a file of `size` bytes. null: not understood, false: outside the file. */
export function piece(header, size) {
  const m = /^bytes=(\d*)-(\d*)$/.exec(header || "");
  if (!m || (!m[1] && !m[2])) return null;
  const first = m[1] ? +m[1] : Math.max(0, size - +m[2]);
  const last = m[1] && m[2] ? Math.min(+m[2], size - 1) : size - 1;
  return first > last || first >= size ? false : [first, last];
}

export default {
  async fetch(request, env) {
    const asked = request.headers.get("Range");
    const headers = new Headers(request.headers);
    headers.delete("Range");
    const file = await env.ASSETS.fetch(new Request(request.url, { method: request.method, headers }));
    const answer = new Headers(file.headers);
    answer.set("Accept-Ranges", "bytes");
    if (!asked || file.status !== 200 || request.method !== "GET") return new Response(file.body, { status: file.status, headers: answer });
    const all = await file.arrayBuffer(), part = piece(asked, all.byteLength);
    if (part === null) return new Response(all, { headers: answer });
    if (!part) return new Response(null, { status: 416, headers: { "Content-Range": `bytes */${all.byteLength}` } });
    answer.set("Content-Range", `bytes ${part[0]}-${part[1]}/${all.byteLength}`);
    answer.set("Content-Length", part[1] - part[0] + 1);
    return new Response(new Uint8Array(all, part[0], part[1] - part[0] + 1), { status: 206, headers: answer });
  },
};
