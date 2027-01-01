# SPDX-License-Identifier: GPL-3.0-or-later
"""Plays the music and the sounds of the trailer, and mixes them with the narrator.

Run:  python score.py SAMPLES VOICE_FOLDER OUTPUT.wav
SAMPLES is a copy of VSCO 2 Community Edition (public domain, CC0):
https://github.com/sgossner/VSCO-2-CE

Everything grows out of one idea from DESIGN.md, the startup sound: two short notes, then the same
two with the last one changed. 120 beats a minute, so a beat is half a second and a bar two.
"""
import json
import re
import sys
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
import soundfile as sf
from scipy.signal import butter, fftconvolve, sosfilt

RATE, LENGTH = 44100, 121.0
SAMPLES, VOICE, OUT = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
HERE = Path(__file__).parent
SCRIPT = json.loads((HERE / "script.json").read_text(encoding="utf-8"))["voice"]
rng = np.random.default_rng(7)
STEP = {"C": 0, "D": 2, "E": 4, "F": 5, "G": 7, "A": 9, "B": 11}


def midi(name):
    """The number of a note such as A4 or F#3, with middle C as C4 = 60."""
    m = re.fullmatch(r"([A-G])([#b]?)(-?\d)", name)
    return STEP[m[1]] + {"#": 1, "b": -1, "": 0}[m[2]] + 12 * (int(m[3]) + 1)


# Instrument: files, how far their labels are from the real pitch, loudness, place from left to right.
INSTRUMENTS = {
    "vspic": ("Strings/Violin Section/Spic/*_v2_rr*.wav", 12, 0.55, -0.35),
    "vpizz": ("Strings/Violin Section/Pizz/*_v2_rr*.wav", 12, 0.75, -0.35),
    "vsus": ("Strings/Violin Section/susVib/*_v2.wav", 12, 0.42, -0.3),
    "vtrem": ("Strings/Violin Section/Trem/*_v2*.wav", 12, 0.4, -0.3),
    "cspic": ("Strings/Cello Section/spic/*_v2_rr*.wav", 12, 0.65, 0.35),
    "cpizz": ("Strings/Cello Section/pizzT/*_v2_*.wav", 12, 0.55, 0.35),
    "csus": ("Strings/Cello Section/susvib/*_v3*.wav", 12, 0.5, 0.3),
    "bpizz": ("Strings/Solo Contrabass/Pizz/*.wav", 12, 0.42, 0.2),
    "harp": ("Strings/Harp/*_mf.wav", 0, 0.7, -0.5),
    "glock": ("Percussion/Glock/*.wav", 12, 0.32, -0.15),
    "horn": ("Brass/F Horn/sus/*_v2*.wav", 12, 0.5, -0.1),
    "hornst": ("Brass/F Horn/stac/*_v2*.wav", 12, 0.6, -0.1),
    "tbn": ("Brass/Tenor Trombone/sus/*_v3*.wav", 12, 0.5, 0.25),
    "tpst": ("Brass/Trumpet/stac/*_v2*.wav", 12, 0.5, 0.1),
    "tp": ("Brass/Trumpet/sus/*_v3*.wav", 12, 0.42, 0.1),
    "tuba": ("Brass/Tuba/stac/*_v2*.wav", 12, 0.7, 0.3),
    "bsn": ("Woodwinds/Bassoon/stac/*_v2*.wav", 12, 0.75, 0.12),
    "cl": ("Woodwinds/Clarinet/stac/*_v2*.wav", 12, 0.6, -0.08),
    "fl": ("Woodwinds/Flute/stac/*_v2*.wav", 12, 0.55, -0.12),
    "pno": ("Keys/Upright Nr1/*_mf_RR*.wav", 0, 0.9, 0.0),
}
HITS = {
    "bd": ("VSCO 1 Percussion/drums/bass/bdrum_ff_1.wav", 0.9),
    "boom": ("VSCO 1 Percussion/drums/bass/bdrum3_fff_1.wav", 1.0),
    "sd": ("VSCO 1 Percussion/drums/snare/drum1/snare1_mp_1.wav", 0.35),
    "sdf": ("VSCO 1 Percussion/drums/snare/drum1/snare1_ff_1.wav", 0.5),
    "click": ("VSCO 1 Percussion/drums/snare/drum1/snare1_click.wav", 0.6),
    "click2": ("VSCO 1 Percussion/drums/snare/drum1/snare1_click3.wav", 0.6),
    "rim": ("VSCO 1 Percussion/drums/snare/drum1/snare1_rimshot_mf.wav", 0.5),
    "crash": ("VSCO 1 Percussion/varMetal/Cymbals/clash/crash_hit_ff_loose.wav", 0.6),
    "crash2": ("VSCO 1 Percussion/varMetal/Cymbals/clash/crash_hit_fff_loose.wav", 0.6),
    "swell": ("VSCO 1 Percussion/varMetal/Cymbals/susp/susp_hit_softmall_roll2_cresc.wav", 0.6),
    "ting": ("VSCO 1 Percussion/varMetal/triangle/1/triangle1_hit_mp.wav", 0.5),
    "roll": ("Percussion/Timpani/Rolls/Timpani3_Roll_v5_rr1_Sum.wav", 0.6),
}


def load(path):
    x, rate = sf.read(path, always_2d=True, dtype="float32")
    x = np.repeat(x, 2, axis=1) if x.shape[1] == 1 else x[:, :2]
    if rate != RATE:
        at = np.arange(int(len(x) * RATE / rate)) * rate / RATE
        x = np.stack([np.interp(at, np.arange(len(x)), x[:, c]) for c in (0, 1)], 1).astype("float32")
    top = np.abs(x).max()
    loud = np.flatnonzero(np.abs(x).max(1) > top * 0.06)
    return x[max(0, loud[0] - 90):] / top


def said(name, n):
    """When the narrator begins a sentence, in the time of the bars that are being written."""
    line = next(li for li in SCRIPT if li["id"] == name)
    return line["at"] + line["captions"][n][0] - LATER


def shelf():
    files = {n: sorted(SAMPLES.glob(v[0])) for n, v in INSTRUMENTS.items()}
    if missing := [n for n, f in files.items() if not f]:
        sys.exit(f"No samples for {', '.join(missing)} in {SAMPLES}")
    with ThreadPoolExecutor(12) as pool:
        sounds = {n: list(pool.map(load, f)) for n, f in files.items()}
        hits = dict(zip(HITS, pool.map(lambda v: load(SAMPLES / v[0]), HITS.values())))
        timp = [load(p) for p in sorted(SAMPLES.glob("Percussion/Timpani/*_v3_rr1*.wav"))]
    found = {}
    for n, fs in files.items():
        found[n] = defaultdict(list)
        for f, x in zip(fs, sounds[n]):
            label = next(t for t in re.split(r"[_ .]", f.name) if re.fullmatch(r"[A-G]#?-?\d", t))
            found[n][midi(label) + INSTRUMENTS[n][1]].append(x)
    found["timp"] = defaultdict(list)
    for x in timp:  # Drums have no label, so their pitch is measured.
        y = x[4000:40000].mean(1) * np.hanning(36000)
        spectrum = np.abs(np.fft.rfft(y, 1 << 18))
        lo, hi = int(60 * (1 << 18) / RATE), int(200 * (1 << 18) / RATE)
        hz = (lo + np.argmax(spectrum[lo:hi])) * RATE / (1 << 18)
        found["timp"][69 + 12 * np.log2(hz / 440)].append(x)
    return found, hits


SOUNDS, HIT = shelf()
INSTRUMENTS["timp"] = (None, 0, 0.62, 0.05)
size = int(LENGTH * RATE)
dry, wet, effects = (np.zeros((size + RATE * 8, 2), "float32") for _ in range(3))
turn = defaultdict(int)


LATER = 0.0  # Bars were put in later for more jokes. What comes behind them moves along by this much.


def put(bus, x, at, gain=1.0):
    i = int((at + LATER) * RATE)
    if i < 0:
        x, i = x[-i:], 0
    x = x[: len(bus) - i]
    bus[i:i + len(x)] += x * gain


def note(who, pitch, at, length=0.4, loud=1.0, cents=0, room=0.35):
    """One note. The nearest recorded pitch is played faster or slower."""
    want = (midi(pitch) if isinstance(pitch, str) else pitch) + cents / 100
    base = min(SOUNDS[who], key=lambda k: abs(k - want))
    takes = SOUNDS[who][base]
    turn[who] += 1
    x = takes[turn[who] % len(takes)]
    speed = 2 ** ((want - base) / 12)
    n = min(int(len(x) / speed), int((length + 0.45) * RATE))
    where = np.arange(n) * speed
    y = np.stack([np.interp(where, np.arange(len(x)), x[:, c]) for c in (0, 1)], 1).astype("float32")
    hold = min(n, int(length * RATE))
    y[hold:] *= np.exp(-np.arange(n - hold) / (0.11 * RATE))[:, None]
    y[-64:] *= np.linspace(1, 0, 64)[:, None][-len(y[-64:]):]
    pan = INSTRUMENTS[who][3]
    y = y.mean(1, keepdims=True) * 0.6 * np.array([[np.cos((pan + 1) * np.pi / 4), np.sin((pan + 1) * np.pi / 4)]]) * 1.41 + y * 0.4
    g = INSTRUMENTS[who][2] * loud * rng.uniform(0.93, 1.03)
    at += rng.uniform(0, 0.007)
    put(dry, y, at, g)
    put(wet, y, at, g * room)


def hit(what, at, loud=1.0, length=None, room=0.3, bus=None):
    x = HIT[what]
    if length:
        x = x[: int(length * RATE)] * np.linspace(1, 0, min(len(x), int(length * RATE)))[:, None] ** 0.6
    put(dry if bus is None else bus, x, at, HITS[what][1] * loud)
    put(wet, x, at, HITS[what][1] * loud * room)


def chord(who, notes, at, length, loud=1.0, **more):
    for n in notes.split():
        note(who, n, at, length, loud, **more)


# -- sounds that no orchestra makes
def noise(seconds, low, high, shape):
    n = int(seconds * RATE)
    x = sosfilt(butter(2, [low, high], "band", fs=RATE, output="sos"), rng.standard_normal((n, 2)), axis=0)
    return (x * shape(np.linspace(0, 1, n))[:, None] / 3).astype("float32")


def whoosh(at, seconds=0.45, loud=0.5, low=400, high=5000):
    put(effects, noise(seconds, low, high, lambda t: np.sin(np.pi * t) ** 2 * t), at - seconds * 0.7, loud)


def pop(at, pitch=520, loud=0.35, up=1.8):
    t = np.arange(int(0.09 * RATE)) / RATE
    y = np.sin(2 * np.pi * np.cumsum(pitch * (1 + (up - 1) * t / 0.09)) / RATE) * np.exp(-t * 38)
    put(effects, np.stack([y, y], 1).astype("float32"), at, loud)


def key(at, loud=0.16):
    put(effects, noise(0.028, 1800, 7500, lambda t: (1 - t) ** 3), at, loud * rng.uniform(0.7, 1.1))
    pop(at, rng.uniform(170, 210), loud * 0.5, 0.6)


# -- the piece ------------------------------------------------------------------
CHORDS = {
    "Dm": ("D2", "A2", "F3 A3 D4", "D5 F5 A5"), "Gm": ("G2", "D3", "G3 Bb3 D4", "D5 G5 Bb5"), "Bb": ("Bb1", "F2", "F3 Bb3 D4", "D5 F5 Bb5"), "Am": ("A2", "E3", "E3 A3 C#4", "C#5 E5 A5"),
    "D": ("D2", "A2", "F#3 A3 D4", "D5 F#5 A5"), "G": ("G2", "D3", "G3 B3 D4", "D5 G5 B5"), "Em": ("E2", "B2", "G3 B3 E4", "E5 G5 B5"), "A": ("A2", "E3", "E3 A3 C#4", "C#5 E5 A5"), "Bm": ("B1", "F#2", "F#3 B3 D4", "D5 F#5 B5"),
}


def tune(who, at, minor=False, loud=1.0, up=0, answer=True, length=0.22):
    """The idea: two notes, then the same two with the last one changed."""
    last = "F5" if minor else "F#5"
    for beat, n in ((0, "A4"), (1, "D5"), (4, "A4"), (5, "E5")) + (((8, "A4"), (9, last), (10, "E5"), (11, "D5"), (12, "E5")) if answer else ()):
        note(who, midi(n) + up, at + beat * 0.25, length if beat not in (5, 12) else length * 2, loud)


def tiptoe(at, names, loud=1.0, winds=True):
    """Plucked strings that walk on their toes."""
    for i, c in enumerate(names):
        low, fifth, mid, _ = CHORDS[c]
        t = at + i * 2
        note("bpizz", low, t, 0.4, 0.95 * loud)
        note("bpizz", fifth, t + 1, 0.4, 0.8 * loud)
        for beat in (0.5, 1.5):
            chord("cpizz", mid, t + beat, 0.25, 0.42 * loud)
        chord("vpizz", mid.split()[-1], t + 1.75, 0.2, 0.4 * loud)
        if winds and i % 2:
            note("bsn", low if midi(low) > 34 else fifth, t + 1.5, 0.15, 0.5 * loud)
            note("bsn", fifth, t + 1.75, 0.15, 0.5 * loud)


def drive(at, names, loud=1.0, drums=True, fast=False):
    """Bowed eighths with drums below."""
    for i, c in enumerate(names):
        low, fifth, mid, high = CHORDS[c]
        t, m = at + i * 2, mid.split()
        for e in range(16 if fast else 8):
            step = 0.125 if fast else 0.25
            accent = 1.0 if e % 4 == 0 else 0.62
            note("cspic", low if e % 2 == 0 else fifth, t + e * step, 0.15, 0.75 * accent * loud)
            note("vspic", midi(m[(e * 2 + e // 3) % 3]) + 12, t + e * step, 0.12, 0.62 * accent * loud)
        note("bpizz", low, t, 0.5, loud)
        note("bpizz", low, t + 1, 0.5, 0.8 * loud)
        if drums:
            hit("bd", t, 0.5 * loud)
            hit("bd", t + 1, 0.35 * loud)
            for e in (0.5, 1.25, 1.5, 1.75):
                hit("sd", t + e, (0.7 if e == 0.5 or e == 1.5 else 0.35) * loud)


def tutti(at, name, length=1.8, loud=1.0):
    low, fifth, mid, high = CHORDS[name]
    chord("csus", f"{low} {fifth}", at, length, 0.8 * loud)
    chord("tbn", f"{low} {fifth}", at, length, 0.55 * loud)
    chord("horn", mid, at, length, 0.6 * loud)
    chord("vsus", high, at, length, 0.6 * loud)
    note("timp", low, at, 1.2, loud)
    note("tuba", low, at, 0.5, 0.7 * loud)


# 0 to 2: the orchestra tunes.
for i, (who, n) in enumerate((("csus", "A3"), ("vsus", "A4"), ("csus", "D3"), ("vsus", "E5"), ("vsus", "D4"), ("csus", "A2"))):
    note(who, n, 0.1 + i * 0.22, 2.0 - i * 0.12, 0.34, cents=(-1) ** i * 9)
note("fl", "A5", 0.9, 0.2, 0.3)
note("cl", "E4", 1.3, 0.2, 0.3)

# 2 to 16: someone walks onto the stage.
tiptoe(2, ["Dm", "Dm", "Gm", "Am", "Dm", "Bb", "Gm"])
tune("cl", 4, minor=True, loud=0.55)
tune("cl", 10, minor=True, loud=0.5, up=0, answer=False)
note("tuba", "D2", said("vibe", 2) + 0.75, 0.25, 0.7)  # No pants.
note("tuba", "A1", said("vibe", 2) + 1.0, 0.35, 0.7)
for t in (2.0, 2.5, 3.0):
    pop(t + 0.02, 300, 0.22)
for i in range(len("make me an operating system.")):
    key(7.0 + i * 0.075)
LATER = 2.0
for i in range(len("no mistakes.")):
    key(12.6 + i * 0.07)
for t, w in ((14.5, "click"), (15.0, "click2"), (15.5, "click")):
    hit(w, t, 1.1)
whoosh(16.0, 0.5, 0.5)

# 16 to 22: the first draft. Everybody plays, nobody together.
wrong = [0, 1, 3, 4, 6, 7, 9, 10, 11]
for who, base, every, loud in (("tpst", 74, 0.31, 0.5), ("cl", 77, 0.23, 0.42), ("fl", 84, 0.19, 0.4), ("tuba", 38, 0.5, 0.5), ("bsn", 50, 0.37, 0.5), ("vpizz", 72, 0.17, 0.4), ("glock", 86, 0.41, 0.5), ("hornst", 60, 0.61, 0.5)):
    t = 16.0
    while t < 21.5:
        note(who, base + int(rng.choice(wrong)), t, 0.15, loud * rng.uniform(0.3, 0.6), cents=rng.uniform(-35, 35))
        t += every * rng.uniform(0.8, 1.2)
for i in range(11):
    hit("sd" if i % 3 else "bd", 16 + i * 0.5 + rng.uniform(-0.05, 0.05), 0.5)
    pop(16.1 + i * 0.47, rng.uniform(400, 1400), 0.16)
hit("crash", 16.0, 0.6)
hit("crash", 21.5, 0.5)
slide = load(SAMPLES / "Brass/OldTrombone/Fall/Trombone_Fall_D2_2.wav")
put(dry, slide, 21.5, 0.55)
put(wet, slide, 21.5, 0.2)

# 22 to 24: nothing. Then one note.
note("bpizz", "D2", 23.0, 0.8, 1.1)
chord("cpizz", "D3 A3", 23.0, 0.5, 0.9)
hit("ting", 23.0, 0.7)

# 24 to 34: again, and again.
drive(24, ["Dm", "Bb", "Gm", "Am", "Am"], 0.95)
for i in range(20):
    t = 24 + i * 0.5
    hit(("rim", "sdf", "click", "sdf")[i % 4], t, 0.5 + i * 0.02)
    whoosh(t, 0.2, 0.22, 700, 7000)
tune("tpst", 26, minor=True, loud=0.7)
tune("hornst", 28, minor=True, loud=0.7, up=-12)
for i, n in enumerate(("C#5", "E5", "A5", "C#6", "E5", "A5", "C#6", "E6")):
    note("tpst", n, 32 + i * 0.25, 0.14, 0.6 + i * 0.05)
hit("swell", 30.6, 0.7)
hit("roll", 32.0, 0.5, 2.0)
tutti(33.75, "Am", 0.2, 0.9)

# 34 to 40: the word, and the sign.
# A drum roll that grows, and then: ta-daa.
for i in range(34):
    hit("sd", 34.1 + i * 0.04, 0.45 + i * 0.03)
hit("roll", 34.1, 0.8, 1.4)
hit("swell", 33.9, 0.6, 1.7)
for who, notes, loud in (("tpst", "D5 F#5 A5", 0.75), ("hornst", "D4 A4", 0.7), ("tuba", "D2", 0.7)):
    chord(who, notes, 35.5, 0.11, loud)
for who, notes, loud in (("tp", "D5 F#5 A5", 0.56), ("horn", "D4 F#4 A4", 0.44), ("tbn", "D3 A3", 0.34), ("vsus", "D5 F#5 D6", 0.32), ("csus", "D2 A2", 0.34)):
    chord(who, notes, 35.68, 1.35, loud)
note("timp", "D2", 35.68, 1.0, 0.9)
hit("bd", 35.5, 0.4)
hit("bd", 35.68, 0.6)
hit("crash", 35.68, 0.65)
for i, n in enumerate(("D6", "F#6", "A6", "D7")):
    note("glock", n, 35.75 + i * 0.07, 0.7, 0.6)
for i, n in enumerate(("A3", "C#4", "E4", "A4", "C#5", "E5", "A5")):
    note("harp", n, 37.0 + i * 0.12, 1.2, 0.5)
note("timp", "A2", 38.0, 0.9, 1.0)
hit("bd", 38.0, 0.8)
note("timp", "A2", 38.5, 0.9, 0.7)
note("cpizz", "A3", 38.5, 0.4, 1.0)
note("pno", "A5", 39.0, 0.4, 0.8)
note("glock", "A6", 39.0, 0.6, 0.8)
hit("swell", 38.0, 0.55, 2.0)
pop(39.0, 620, 0.3)
note("pno", "D6", 39.5, 0.4, 0.9)

# 40 to 42: everybody, together this time.
tutti(40, "D", 1.9)
hit("crash2", 40, 0.85)
hit("boom", 40, 0.8)
tune("tp", 40, loud=0.75, answer=False, length=0.24)
tune("horn", 40, loud=0.6, up=-12, answer=False, length=0.24)

# 42 to 56: what it is.
tiptoe(42, ["D", "G", "Em"], 0.8)
tiptoe(48, ["A", "Bm", "G", "A", "Bm", "G", "A"], 0.8)
tune("fl", 44, loud=0.4)
for i in range(5):
    note("glock", ("D5", "F#5", "A5", "D6", "F#6")[i], 43.0 + i * 0.5, 0.5, 0.55)
    pop(43.0 + i * 0.5, 260 + i * 60, 0.22)
# Rust: a small fanfare. Not Rust: a tuba. The film about itself: a trombone gives up.
for n in (0, 3, 7):
    chord("tpst", "A4 D5 F#5", said("rust", n) + 0.45, 0.14, 0.5)
for n in (1, 5):
    note("tuba", "D2", said("rust", n) + 0.6, 0.22, 0.9)
put(dry, load(SAMPLES / "Brass/OldTrombone/Fall/Trombone_Fall_D2_2.wav"), said("rust", 9) + 0.5, 0.28)
chord("bsn", "D3", said("rust", 10) + 1.6, 0.15, 0.9)
chord("bsn", "C#3", said("rust", 10) + 1.9, 0.3, 0.9)
hit("ting", said("what", 2), 0.5)

LATER = 8.0
# 56 to 64: all the hours.
drive(56, ["Bm", "G", "D"], 0.72, fast=True)
tune("hornst", 58, loud=0.5, up=-12)
for i in range(60):
    key(56.5 + i * 0.085, 0.06)

# 62.4 to 65.6: which word? Everybody stops, and a clock ticks.
the_word = said("word", 0)
hit("click", 62.7, 0.35)
hit("click2", 63.2, 0.35)
for i in range(5):
    key(the_word - 0.45 + i * 0.09, 0.3)
note("bpizz", "D2", the_word, 0.8, 1.1)
chord("cpizz", "D3 A3", the_word, 0.5, 0.9)
hit("ting", the_word, 0.6)
LATER = 10.0

# 64 to 76: how it looks and how it works.
drive(64, ["D", "A", "Bm", "G"], 0.62)
chord("horn", "D4 F#4", 64, 1.8, 0.3)
tune("tpst", 65.5, loud=0.5, answer=False)
for i, n in enumerate(("D6", "A5", "D6", "F#6")):
    note("glock", n, said("looks", 2) + 0.15 + i * 0.2, 0.4, 0.5)
for i, n in enumerate(("A3", "D4", "A3", "E4")):
    note("csus", n, said("looks", 3) + 0.2 + i * 0.25 + (i > 1) * 0.25, 0.3, 0.7)
for n in (1, 2, 3):
    whoosh(said("looks", n), 0.5, 0.42)
LATER = 12.0
drive(70, ["G", "Em", "A"], 0.62)
for i, t in enumerate(said("ways", n) for n in (1, 2, 3)):
    chord("vpizz", ("D5", "F#5", "A5")[i], t, 0.3, 1.0)
    pop(t, 420 + i * 130, 0.3)
whoosh(said("ways", 4) + 0.1, 0.6, 0.45)
for i, n in enumerate(("A5", "F#5", "D5", "A4")):
    note("harp", n, said("ways", 4) + i * 0.1, 0.5, 0.8)

# 76 to 82: it breaks, and it comes back.
tiptoe(76, ["D"], 0.7)
hit("crash", 77.9, 0.45)
hit("boom", 77.9, 0.5)
for i in range(22):  # Everything falls down the stairs.
    note(("pno", "cpizz", "bsn")[i % 3], 76 - i * 1.6, 77.95 + i * 0.05, 0.12, 0.36)
back = HIT["crash2"][: int(1.3 * RATE)][::-1]
put(dry, back, 78.7, 0.35)
for i in range(14):
    note("harp", 50 + [0, 4, 7, 12][i % 4] + 12 * (i // 4), 79.0 + i * 0.07, 0.5, 0.6)
tutti(80, "D", 0.5, 0.75)
drive(80, ["D"], 0.55)

# 82 to 95: the one computer.
for t, n, l in ((82.2, "D4", 0.6), (82.7, "A4", 0.55), (84.2, "D4", 0.5), (84.7, "B4", 0.5), (87.2, "D5", 0.5), (87.45, "A4", 0.4), (90.7, "A4", 0.45), (90.95, "D5", 0.5)):
    note("pno", n, t, 1.7, l * 0.8, room=0.7)
for t, n in ((82.2, "D2 A2"), (86.2, "Bb1 F2"), (90.2, "A2 E3")):
    chord("csus", n, t, 3.7, 0.26, room=0.6)
note("glock", "A6", 88.0, 1.0, 0.35, room=0.7)
# 94.5: cook it. A kitchen with a pan, a flame and far too much confidence. It lasts until the clock says 110.
for n in ("D2", "D3", "A3"):
    note("cpizz", n, 94.5, 0.4, 1.1)
note("timp", "D2", 94.5, 0.9, 1.0)
hit("bd", 94.5, 0.8)
put(effects, noise(3.4, 2500, 12000, lambda t: (0.5 + 0.5 * np.sin(t * 190) * np.sin(t * 71)) * np.minimum(1, t * 12) * np.minimum(1, (1 - t) * 8)), 94.5, 0.3)
for b in range(7):
    t = 94.5 + b * 0.5
    note("bpizz", ("D2", "A2", "F2", "A2")[b % 4], t, 0.3, 0.9)
    hit("click" if b % 2 else "rim", t + 0.25, 0.35)
    chord("vpizz", "F4 A4" if b % 2 else "D4 F4", t + 0.25, 0.15, 0.55)
for b in range(3):  # Up goes the laptop, down comes the laptop.
    whoosh(94.75 + b, 0.35, 0.35, 500, 3000)
    hit("click2", 95.3 + b, 0.9)
    note("pno", "D3", 95.3 + b, 0.12, 0.5)
for i, n in enumerate(("A4", "D5", "A4", "E5", "F5", "E5")):
    note("cl", n, 95.5 + (0, 0.25, 0.75, 1.0, 1.5, 1.75)[i], 0.16, 0.7)
LATER = 14.0

# 96 to 102: the name. Nobody says it, so the orchestra does.
tutti(96, "D", 0.8, 0.7)
hit("crash2", 96, 0.55, 0.9, room=0.1)
tutti(98, "A", 1.7, 0.62)
drive(96, ["D", "A"], 0.55)
tune("tp", 98, loud=0.6, answer=False)
tutti(100, "D", 2.6, 1.0)
tune("tp", 100, loud=0.7, answer=False)
hit("crash2", 100, 0.8)
hit("boom", 100, 0.8)

LATER = 12.0
# 104 to 109: one more thing.
for i in range(len("make the logo bigger")):
    key(104.6 + i * 0.05)
hit("roll", 105.8, 0.7, 1.4)
hit("swell", 105.2, 0.9, 2.0)
hit("boom", 107.2, 1.1)
note("bpizz", "D2", 108.0, 0.6, 0.9)

# -- the room and the mix ------------------------------------------------------
t = np.arange(int(1.9 * RATE)) / RATE
room = rng.standard_normal((len(t), 2)) * np.exp(-t * 3.4)[:, None]
room = sosfilt(butter(1, [180, 5200], "band", fs=RATE, output="sos"), room, axis=0)
room = np.concatenate([np.zeros((int(0.018 * RATE), 2)), room]) / np.sqrt((room ** 2).sum(0))
echo = np.stack([fftconvolve(wet[:, c], room[:, c])[: len(wet)] for c in (0, 1)], 1)
music = (dry + echo * 0.9)[:size]
music /= np.percentile(np.abs(music), 99.9)
music = np.tanh(music * 0.8)

voice = np.zeros(size, "float32")
for line in SCRIPT:
    x, rate = sf.read(VOICE / f"{line['id']}.wav", dtype="float32")
    x = np.interp(np.arange(int(len(x) * RATE / rate)) * rate / RATE, np.arange(len(x)), x)
    i = int(line["at"] * RATE)
    voice[i:i + len(x)] += x / np.sqrt((x[np.abs(x) > 0.02] ** 2).mean()) * 0.13
voice = sosfilt(butter(2, 85, "high", fs=RATE, output="sos"), voice)
voice = np.tanh(voice * 1.5) / 1.35

loud = lambda x: 20 * np.log10(np.sqrt((x ** 2).mean()) + 1e-9)  # noqa: E731


# The music makes way while somebody speaks.
follow = np.convolve(np.abs(voice)[::64], np.ones(180) / 180, "same")
speaking = np.clip(np.interp(np.arange(size), np.arange(len(follow)) * 64, follow) * 28, 0, 1)
quiet = 1 - 0.85 * speaking
for line in SCRIPT:
    a = int(line["at"] * RATE)
    b = a + int(sf.info(str(VOICE / f"{line['id']}.wav")).duration * RATE)
    over = loud(voice[a:b] * 1.25) - loud((music * 0.85 * quiet[:, None] + effects[:size] * 0.5)[a:b])
    print(f"{line['id']:8} {line['at']:5.1f} to {b / RATE:5.1f} s, {over:4.1f} dB above the music")
if "--levels" in sys.argv:
    print(" ".join(f"{i}:{loud(music[i * RATE:(i + 2) * RATE]):.0f}" for i in range(0, 108, 2)))
mix = music * 0.85 * quiet[:, None] + effects[:size] * 0.8 * (1 - 0.35 * speaking)[:, None] + np.stack([voice, voice], 1) * 1.25
mix = np.tanh(mix * 1.15)
fade = int(0.4 * RATE)
mix[-fade:] *= np.linspace(1, 0, fade)[:, None]
sf.write(OUT, mix / np.abs(mix).max() * 0.94, RATE)
print(f"{OUT}: {LENGTH} s; drums tuned to {[round(k, 1) for k in SOUNDS['timp']]}")
