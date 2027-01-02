# SPDX-License-Identifier: GPL-3.0-or-later
"""Speaks every sentence of list.txt and wake.txt that has no recording yet:  python make.py FOLDER-WITH-VOICES [LANGUAGE]"""
import io
import subprocess
import sys
import wave
from pathlib import Path

from piper import PiperVoice

HERE = Path(__file__).parent
VOICES = {"en": "en_US-ljspeech-medium", "de": "de_DE-thorsten-medium", "es": "es_ES-davefx-medium"}

for language in sys.argv[2:] or VOICES:
    voice = PiperVoice.load(f"{sys.argv[1]}/{VOICES[language]}.onnx")
    (HERE / language).mkdir(exist_ok=True)
    for line in [x for n in ("list.txt", "wake.txt") for x in (HERE / n).read_text(encoding="utf-8").splitlines()]:
        if not line.startswith(language + "/"):
            continue
        file, sentence, _ = line.split("|")
        if (HERE / file).exists():
            continue
        sound = io.BytesIO()
        with wave.open(sound, "wb") as w:
            voice.synthesize_wav(sentence, w)
        # A moment of silence before and after, as with a real microphone.
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", "-", "-af", "adelay=250,apad=pad_dur=0.4", "-ar", "16000", "-ac", "1",
                        "-c:a", "libopus", "-b:a", "20k", str(HERE / file)], input=sound.getvalue(), check=True)
