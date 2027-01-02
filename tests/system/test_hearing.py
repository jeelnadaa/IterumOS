# SPDX-License-Identifier: GPL-3.0-or-later
"""SPEC section 14, step B: two hundred everyday sentences by voice, without the internet, in English, German and Spanish.

Run on Linux:  python3 tests/system/test_hearing.py [FOLDER WITH THE PROGRAMS]
It needs the models, about 130 MB, and fetches them once.
"""
import json
import os
import re
import subprocess
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).parents[2]
VOICE = ROOT / "tests/voice"
KEPT = Path(os.environ.get("ITERUM_VOICE_MODELS", Path.home() / ".cache/iterum-voice"))
BIN = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "debug"
NAMES = {"en": "vosk-model-small-en-us-0.15", "de": "vosk-model-small-de-0.15", "es": "vosk-model-small-es-0.42"}


def recordings(language):
    """Each file, what is said in it, and what has to come out."""
    lines = (VOICE / "list.txt").read_text(encoding="utf-8").splitlines()
    return [tuple(x.split("|")) for x in lines if x.startswith(language + "/")]


def models(*languages):
    """The folder with the models. The program fetches them itself, and checks them."""
    env = {**os.environ, "XDG_DATA_HOME": str(KEPT)}
    for l in languages:
        r = subprocess.run([BIN / "iterum-kuroko", "hear", l], env=env, capture_output=True, text=True, timeout=300)
        assert r.returncode == 0, r.stderr
    return KEPT / "iterum/kuroko/models"


def heard(language):
    """What the real program makes of every recording: (what came out, what should have, the words, how long it took)."""
    folder = models(language)
    now = KEPT / f"now-{language}"
    recorder = KEPT / f"recorder-{language}"
    recorder.write_text(f'#!/bin/sh\nexec ffmpeg -loglevel error -i "$(cat {now})" -f s16le -ar 16000 -ac 1 -\n')
    recorder.chmod(0o755)
    ctl = lambda *a, text=None: subprocess.run([BIN / "iterumctl", "kuroko", *a], input=text, capture_output=True, text=True).stdout  # noqa: E731
    p = subprocess.Popen([BIN / "iterum-ears"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env={**os.environ, "ITERUM_RECORDER": str(recorder)})
    programs = ["firefox", "spotify", "files", "my files", "terminal", "dateien", "archivos", "text editor", "browser", "music", "musik", "música"]
    give = lambda o: (p.stdin.write(json.dumps(o) + "\n"), p.stdin.flush())  # noqa: E731
    give({"model": {"language": language, "path": str(folder / NAMES[language]), "sentences": ctl("sentences", language, *programs).splitlines()}})
    rows = []
    for file, sentence, want in recordings(language):
        now.write_text(str(VOICE / file))
        give({"listen": {"hold": True}})
        while True:
            news = json.loads(p.stdout.readline())
            if news == "nothing" or "heard" in news:
                h = {"told": "", "open": ""} if news == "nothing" else news["heard"][0]
                rows.append((sentence, want, h["told"], h["open"]))
                break
            assert "error" not in news, news
    p.stdin.close()
    means = ctl("heard", text="".join(f"{told}|{free}\n" for *_, told, free in rows)).split("\n")
    return [(s, w, f"{told} / {free}", m) for (s, w, told, free), m in zip(rows, means)]


class Stream:
    """A microphone that never stops, as in a room where somebody speaks now and then. Ten times as fast as a real one."""
    SPEED = 10
    SECOND = 32000

    def __init__(self, language):
        self.pipe = KEPT / f"room-{language}"
        self.pipe.unlink(missing_ok=True)
        os.mkfifo(self.pipe)
        # Reading and writing, so that it goes on when the program opens its microphone anew.
        self.out = os.open(self.pipe, os.O_RDWR)
        self.recorder = KEPT / f"recorder-room-{language}"
        self.recorder.write_text(f"#!/bin/sh\nexec cat {self.pipe}\n")
        self.recorder.chmod(0o755)

    @staticmethod
    def sound(files):
        """These recordings one after the other, each with a second of quiet after it, over the soft noise of a room."""
        each = "".join(f"[{i}:a]aresample=16000,apad=pad_dur=1.2[a{i}];" for i in range(len(files)))
        joined = "".join(f"[a{i}]" for i in range(len(files)))
        noise = f"anoisesrc=color=pink:amplitude=0.004:sample_rate=16000:seed=7[n];{joined}concat=n={len(files)}:v=0:a=1[s];[s][n]amix=inputs=2:duration=first:normalize=0"
        inputs = [x for f in files for x in ("-i", str(f))]
        return subprocess.run(["ffmpeg", "-loglevel", "error", *inputs, "-filter_complex", each + noise, "-f", "s16le", "-ar", "16000", "-ac", "1", "-"],
                              capture_output=True, check=True).stdout

    def play(self, sound, speed=SPEED):
        for i in range(0, len(sound), 3200):
            os.write(self.out, sound[i:i + 3200])
            time.sleep(0.1 / speed)

    def close(self):
        os.close(self.out)
        self.pipe.unlink()


def woken(language):
    """What is said to wake it and what comes of that, and then how often it wakes while others talk about other things."""
    folder = models(language)
    room = Stream(language)
    p = subprocess.Popen([BIN / "iterum-ears"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env={**os.environ, "ITERUM_RECORDER": str(room.recorder)})
    told = subprocess.run([BIN / "iterumctl", "kuroko", "sentences", language, "files", "dateien", "archivos"], capture_output=True, text=True).stdout.splitlines()
    names = json.loads(subprocess.run([BIN / "iterumctl", "kuroko", "name", language], capture_output=True, text=True, check=True).stdout)
    give = lambda o: (p.stdin.write(json.dumps(o) + "\n"), p.stdin.flush())  # noqa: E731
    news = []
    threading.Thread(target=lambda: news.extend(json.loads(x) for x in iter(p.stdout.readline, "")), daemon=True).start()
    give({"model": {"language": language, "path": str(folder / NAMES[language]), "sentences": told}})
    give({"wait": names})
    time.sleep(1.5)

    rows = []
    for line in (VOICE / "wake.txt").read_text(encoding="utf-8").splitlines():
        if not line.startswith(language + "/"):
            continue
        file, sentence, want = line.split("|")
        news.clear()
        # As fast as somebody speaks: what counts here is a pause, and the program measures that with a clock.
        room.play(Stream.sound([VOICE / file]), 1)
        over = time.monotonic() + 20
        while time.monotonic() < over and not any(n == "nothing" or "heard" in n for n in news if "woken" in news):
            # Somebody who said only the name is waited for.
            if not want and "listens" in news:
                break
            room.play(bytes(3200), 1)
        h = next((n["heard"][0] for n in news if "heard" in n), {"told": "", "open": ""})
        rows.append((sentence, want, "woken" in news, h["told"], h["open"]))
        give("cancel")
        room.play(bytes(Stream.SECOND))

    others = [VOICE / f for l in NAMES for f, said, _ in recordings(l) if "kuroko" not in said.lower()]
    news.clear()
    sound = Stream.sound(others)
    room.play(sound)
    wrong = news.count("woken")
    p.stdin.close()
    p.wait(10)
    room.close()
    means = subprocess.run([BIN / "iterumctl", "kuroko", "heard"], input="".join(f"{t}|{f}\n" for *_, t, f in rows), capture_output=True, text=True).stdout.split("\n")
    return [(s, w, ok, f"{t} / {f}", m) for (s, w, ok, t, f), m in zip(rows, means)], wrong, len(others), len(sound) / Stream.SECOND / 60


def same(want, got):
    """The list and the log write some steps differently: `click` and `press`, `timer 600` and `timer 600 s`."""
    def plain(t):
        t = re.sub(r"^(timer \d+) s\b", r"\1", t.lower()).replace("press enter", "keys enter")
        for a, b in (("click ", "press "), ("web http", "open http"), ("set ", ""), ("change ", ""), (" %", ""), ("scroll +", "scroll ")):
            t = t.replace(a, b)
        return "".join(c for c in t if c.isalnum() or c == "-")
    return plain(want) == plain(got)


all_of = all


def main():
    global BIN
    if len(sys.argv) > 1:
        BIN = Path(sys.argv[1])
    failed = []

    def check(ok, what, detail=""):
        print(f"{'ok  ' if ok else 'FAIL'} {what}  ({detail})", flush=True)
        if not ok:
            failed.append(what)
    began = time.monotonic()
    with ThreadPoolExecutor(3) as pool:
        all = dict(zip(NAMES, pool.map(heard, NAMES)))
    right = 0
    for language, rows in all.items():
        known = [r for r in rows if r[1] != "?"]
        good = [r for r in known if same(r[1], r[3])]
        right += len(good)
        for r in known:
            if r not in good:
                print(f"     {language}: {r[0]} | {r[2]} -> {r[3] or 'nothing'} (and not {r[1]})")
        check(len(good) >= len(known) * 0.85, f"{language}: at least 85 of 100 sentences are understood", f"{len(good)} of {len(known)}")
        strange = [r for r in rows if r[1] == "?" and r[3]]
        check(not strange, f"{language}: nothing is done for what isn't in the list", strange)
    check(right >= 200, "two hundred sentences work by voice, without the internet", right)
    with ThreadPoolExecutor(3) as pool:
        all = dict(zip(NAMES, pool.map(woken, NAMES)))
    for language, (rows, wrong, many, minutes) in all.items():
        check(all_of(r[2] for r in rows), f"{language}: its name wakes it", [r[0] for r in rows if not r[2]])
        bad = [r for r in rows if r[1] and not same(r[1], r[4])]
        check(not bad, f"{language}: and what is said after the name in the same breath is done", bad)
        check(wrong <= 1, f"{language}: while others talk it stays quiet", f"woke {wrong} times in {many} sentences, {minutes:.0f} minutes")
    print(f"     {time.monotonic() - began:.0f} s")
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
