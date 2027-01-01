# SPDX-License-Identifier: GPL-3.0-or-later
"""Picks the best take of every line of the narrator, and writes into script.json when he says what.

Run:  python choose.py TAKES_FOLDER VOICE_FOLDER [LINE=NUMBER...]      LINE=NUMBER picks a take by hand
Needs faster-whisper, soundfile, scipy and numpy. A speech recogniser that doesn't know the script writes
down every take. One with wrong words is out. Of the others the one wins that fits into its scene, in
which a sigh or a chuckle can be heard where the script has one, and whose voice moves the most.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

import numpy as np
import soundfile as sf
from faster_whisper import WhisperModel
from scipy.signal import resample_poly

takes, out = Path(sys.argv[1]), Path(sys.argv[2])
by_hand = dict(a.split("=") for a in sys.argv[3:])
out.mkdir(parents=True, exist_ok=True)
script = Path(__file__).parent / "script.json"
data = json.loads(script.read_text(encoding="utf-8"))
ears = WhisperModel("small.en", device="cpu", compute_type="int8", cpu_threads=8)
SAME = {"30th": "thirtieth", "72000": "seventy two thousand", "72": "seventy two", "42": "forty two", "cant": "can't", "1": "one", "vibecode": "vibe code", "os": "o s", "itterum": "iterum", "iturum": "iterum", "iterrum": "iterum", "eterum": "iterum", "iterim": "iterum"}


def words(text):
    text = re.sub(r"\[[\w-]+\]", " ", text.lower()).replace(",000", "000").replace("vibe-code", "vibe code").replace("’", "'")
    return " ".join(SAME.get(w, w) for w in re.findall(r"[a-z0-9']+", text)).split()


def apart(a, b):
    """How many words are missing, wrong or too many."""
    row = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        last, row[0] = row[0], i
        for j, y in enumerate(b, 1):
            last, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, last + (x != y))
    return row[-1]


def strength(x, rate):
    step = rate // 100
    return np.array([np.sqrt((x[i:i + step] ** 2).mean()) for i in range(0, len(x) - step, step)])


def movement(x, rate):
    """How far the pitch of the voice moves, in semitones."""
    n, found = int(0.04 * rate), []
    for i in range(0, len(x) - n, n // 2):
        y = x[i:i + n] * np.hanning(n)
        if np.sqrt((y ** 2).mean()) < 0.012:
            continue
        a = np.fft.irfft(np.abs(np.fft.rfft(y, 2 * n)) ** 2)
        low, high = int(rate / 320), int(rate / 65)
        k = low + np.argmax(a[low:high])
        if a[k] / a[0] > 0.45:
            found.append(12 * np.log2(rate / k))
    found = np.array(found) - np.median(found) if len(found) > 5 else np.zeros(1)
    return float(found[np.abs(found) < 9].std())


def judge(path, say, room):
    """Everything about one take: how good it is, its sound, and which words are heard when."""
    want, tag = words(say), re.search(r"\[([\w-]+)\]", say)
    x, rate = sf.read(path, dtype="float32")
    loud = np.flatnonzero(strength(x, rate) > 0.008)
    if not len(loud) or len(x) / rate > room * 2 + 3:  # Silence, or a laugh that never ends.
        return None
    x = x[max(0, loud[0] * rate // 100 - rate // 50): (loud[-1] + 5) * rate // 100]
    heard = [w for s in ears.transcribe(resample_poly(x, 160, 441), language="en", beam_size=5, word_timestamps=True)[0] for w in s.words]
    heard = [w for w in heard if not re.fullmatch(r"(ha|huh|hm+|ah+|uh+|um+|erm*|oh|heh|hah)+", re.sub(r"\W", "", w.word.lower()))]
    wrong = apart(want, words(" ".join(w.word for w in heard)))
    # Sound between the words that isn't a word: breath, a sigh, a chuckle.
    power, between = strength(x, rate), np.ones(len(x) * 100 // rate + 2, bool)
    for w in heard:
        between[int(w.start * 100): int(w.end * 100) + 4] = False
    extra = float((power[between[:len(power)]] > 0.012).sum()) / 100
    seconds, lively = len(x) / rate, movement(x, rate)
    score = -6 * wrong - 4 * max(0, seconds - room) + min(lively, 5) * 0.5 + (min(extra, 0.9) * 2.5 if tag else -extra) - max(0, extra - 1.4) * 3
    return dict(score=score, take=path.stem.split("_")[-1], x=x, rate=rate, heard=heard, wrong=wrong, extra=extra, lively=lively)


for line in data["voice"]:
    cuts = re.split(r"\s*(\|\|?)\s*", line["say"])
    parts, pauses = cuts[::2], [0.62 if c == "||" else 0.3 for c in cuts[1::2]]
    names = [f"{line['id']}.{n}" for n in range(len(parts))] if len(parts) > 1 else [line["id"]]
    found = [[j for p in sorted(takes.glob(f"{name}_*.wav")) if (j := judge(p, part, line["room"] if len(parts) == 1 else 4))] for name, part in zip(names, parts)]
    if not all(found):
        if (out / f"{line['id']}.wav").exists():
            continue  # Not recorded again, so the old choice stays.
        sys.exit(f"Takes are missing for {line['id']} in {takes}")
    best = [next((t for t in f if t["take"] == by_hand.get(name)), max(f, key=lambda t: t["score"])) for name, f in zip(names, found)]
    rate = best[0]["rate"]
    # One after the other, equally loud, with the pauses of the script. Too long? Then shorter pauses first.
    spoken = sum(len(b["x"]) for b in best) / rate
    squeeze = min(1, max(0.35, (line["room"] - spoken) / sum(pauses))) if pauses else 1
    sound, times, at = [], [], 0.0
    for n, b in enumerate(best):
        part = b["x"] / np.sqrt((b["x"][np.abs(b["x"]) > 0.02] ** 2).mean()) * 0.1
        times += [at + w.start for w in b["heard"] for _ in words(w.word)]
        b["at"] = at
        gap = np.zeros(int(pauses[n] * squeeze * rate), "float32") if n < len(pauses) else np.zeros(0, "float32")
        sound += [part, gap]
        at += (len(part) + len(gap)) / rate
    x = np.concatenate(sound).astype("float32")
    x = x / max(1, np.abs(x).max() / 0.95)
    # What still doesn't fit is spoken a little faster, at the same pitch. More than a tenth would be heard.
    faster = min(1.1, max(1.0, len(x) / rate / line["room"]))
    target = str(out / f"{line['id']}.wav")
    if faster > 1.005:
        sf.write(target + ".tmp.wav", x, rate)
        subprocess.run(["ffmpeg", "-nostdin", "-loglevel", "error", "-y", "-i", target + ".tmp.wav", "-af", f"atempo={faster:.4f}", target], check=True)
        Path(target + ".tmp.wav").unlink()
        x = sf.read(target, dtype="float32")[0]
    else:
        faster = 1.0
        sf.write(target, x, rate)
    # Every sentence begins with its first word. Which word that is comes from counting.
    sentences = re.findall(r"[^.…?]+[.…?]+[”]?", line["text"])
    if len(sentences) == 1 and len(line["text"]) > 58:
        sentences = re.findall(r"[^,]+,?", line["text"])
    said, total, captions = 0, max(1, sum(len(words(s)) for s in sentences)), []
    times = times or [0]
    for n, s in enumerate(sentences):
        captions.append([round(times[min(len(times) - 1, round(said / total * len(times)))] / faster, 2) if n else 0, s.strip()])
        said += len(words(s))
    line["seconds"], line["captions"] = round(len(x) / rate, 2), captions
    print(f"{line['id']:8} takes {','.join(b['take'] for b in best)}: {line['seconds']:.1f} of {line['room']} s, {sum(b['wrong'] for b in best)} wrong words, {faster:.2f} times as fast, {sum(b['extra'] for b in best):.1f} s of breath and laughter, moves {np.mean([b['lively'] for b in best]):.1f}  | {' / '.join(' '.join(w.word.strip() for w in b['heard']) for b in best)}", flush=True)
script.write_text('{\n  "stretch": ' + json.dumps(data["stretch"]) + ',\n  "voice": [\n' + ",\n".join("    " + json.dumps(li, ensure_ascii=False) for li in data["voice"]) + "\n  ]\n}\n", encoding="utf-8", newline="\n")
