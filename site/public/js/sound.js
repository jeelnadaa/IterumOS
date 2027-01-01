// SPDX-License-Identifier: GPL-3.0-or-later
// Real instruments, from VSCO 2 Community Edition (public domain). Nothing is loaded or heard
// until the visitor turns the sound on.
const NAMES = ["pizz", "violin", "glock", "piano", "timpani", "crash", "click", "trombone", "clarinet", "horn"];
let context, buffers = {}, on = false;

export const isOn = () => on;
export async function turn(value) {
  on = value;
  if (!on) return;
  context ||= new AudioContext();
  await context.resume();
  if (buffers.pizz) return;
  await Promise.all(NAMES.map(async (n) => {
    try { buffers[n] = await context.decodeAudioData(await (await fetch(`/sound/${n}.mp3`)).arrayBuffer()); }
    catch { /* One instrument stays silent. The page works without it. */ }
  }));
}
/** Plays an instrument `steps` semitones above its recorded note. */
export function play(name, steps = 0, loud = 0.6, wait = 0) {
  if (!on || !buffers[name]) return;
  const s = context.createBufferSource(), g = context.createGain();
  s.buffer = buffers[name]; s.playbackRate.value = 2 ** (steps / 12); g.gain.value = loud;
  s.connect(g).connect(context.destination); s.start(context.currentTime + wait);
}
/** The idea behind all the music: two notes, then the same two with the last one changed. */
export function motif(name = "violin", loud = 0.6) { [[0, 7], [0.2, 12], [0.6, 7], [0.8, 14]].forEach(([t, n]) => play(name, n, loud, t)); }
