# SPDX-License-Identifier: GPL-3.0-or-later
"""The natural voices say what they should: what they speak is understood by the part that hears, which knows nothing of it.

Run on Linux:  python3 tests/system/test_speaking.py [FOLDER WITH THE PROGRAMS]
It needs the models and the voices, about 320 MB, and fetches them once.
"""
import json
import os
import subprocess
import sys
import time

import test_hearing as hearing

SAYS = {
    "en": ["Open the files.", "Move this window to the left.", "Close this window. Make everything dark."],
    "de": ["Öffne die Dateien.", "Mach das lauter.", "Schließ das Fenster. Mach alles dunkel."],
    "es": ["Abre los archivos.", "Sube el volumen.", "Cierra esta ventana."],
}
RATE = 22050


def main():
    if len(sys.argv) > 1:
        hearing.BIN = hearing.Path(sys.argv[1])
    bin = hearing.BIN
    failed = []

    def check(ok, what, detail=""):
        print(f"{'ok  ' if ok else 'FAIL'} {what}  ({detail})", flush=True)
        if not ok:
            failed.append(what)
    env = {**os.environ, "XDG_DATA_HOME": str(hearing.KEPT)}
    for l, texts in SAYS.items():
        folder = hearing.models(l)
        r = subprocess.run([bin / "iterum-kuroko", "voice", l], env=env, capture_output=True, text=True, timeout=600)
        check(r.returncode == 0, f"{l}: the voice is fetched, and is the one it should be", r.stderr)
        for text in texts:
            began = time.monotonic()
            p = subprocess.Popen([bin / "iterum-voice", folder / f"voice-{l}.onnx", l], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            p.stdin.write(text.encode())
            p.stdin.close()
            first = p.stdout.read(4096)
            waited = time.monotonic() - began
            sound = first + p.stdout.read()
            check(p.wait(20) == 0 and len(sound) > RATE, f"{l}: it speaks", p.stderr.read().decode()[-300:])
            # A PC of ten years ago is several times slower, and two seconds would feel like an answer that never comes.
            check(waited < 1.5, "and begins soon", f"{waited * 1000:.0f} ms, {len(sound) / 2 / RATE:.1f} s of speech in {time.monotonic() - began:.1f} s")
            raw = hearing.KEPT / f"spoken-{l}"
            raw.write_bytes(sound)
            recorder = hearing.KEPT / f"recorder-spoken-{l}"
            recorder.write_text(f"#!/bin/sh\nexec ffmpeg -loglevel error -f s16le -ar {RATE} -ac 1 -i {raw} -f s16le -ar 16000 -ac 1 -\n")
            recorder.chmod(0o755)
            told = subprocess.run([bin / "iterumctl", "kuroko", "sentences", l, "files", "dateien", "archivos"], capture_output=True, text=True).stdout.splitlines()
            orders = [{"model": {"language": l, "path": str(folder / hearing.NAMES[l]), "sentences": told}}, {"listen": {"hold": True}}]
            e = subprocess.Popen([bin / "iterum-ears"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env={**os.environ, "ITERUM_RECORDER": str(recorder)})
            e.stdin.write("".join(json.dumps(o) + "\n" for o in orders))
            e.stdin.flush()
            news = {}
            while "heard" not in news and news != "nothing":
                news = json.loads(e.stdout.readline())
            e.stdin.close()
            told, free = ("", "") if news == "nothing" else (news["heard"][0]["told"], news["heard"][0]["open"])
            # Its voice is a little different each time, and "open files" is as good as "open the files". So what counts for a
            # sentence is that it means the same. Two of them in one go mean nothing to it, and there the words are counted.
            means = lambda said: subprocess.run([bin / "iterumctl", "kuroko", "heard"], input=said + "\n", capture_output=True, text=True).stdout.strip()  # noqa: E731
            want = means(f"{text}|{text}") if text.count(".") == 1 else ""
            words = [w.strip(".,").lower() for w in text.split()]
            there = [w for w in words if w in f"{told} {free}".lower().split()]
            right = means(f"{told}|{free}") == want if want else len(there) >= len(words) * 0.75
            check(bool(want) or text.count(".") > 1, f"{l}: the sentence means something", text)
            check(right, f"{l}: and is understood", f"{text} -> {told} / {free} -> {means(f'{told}|{free}')}")
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
