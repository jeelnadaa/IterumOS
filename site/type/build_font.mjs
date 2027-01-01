// SPDX-License-Identifier: GPL-3.0-or-later
// Writes the outlines of every letter in the extreme forms of the typeface, for build_font.py.
//   node build_font.mjs > outlines.json
import { characters, glyph, kerning, SPACING } from "../public/js/glyphs.js";

const MASTERS = { thin_round: [110, 1], thick_round: [230, 1], thin_square: [110, 0], thick_square: [230, 0] };
const out = { spacing: SPACING, masters: {}, kerning: [] };
for (const [name, [thick, round]] of Object.entries(MASTERS)) {
  out.masters[name] = {};
  for (const c of characters) {
    const g = glyph(c, { thick, round });
    out.masters[name][c] = { width: g.width, parts: g.parts.map(({ pts, curved }) => ({ pts, curved })) };
  }
}
for (const a of characters) for (const b of characters) if (kerning(a, b)) out.kerning.push([a, b, kerning(a, b)]);
process.stdout.write(JSON.stringify(out));
