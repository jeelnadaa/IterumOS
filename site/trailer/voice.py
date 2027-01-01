# SPDX-License-Identifier: GPL-3.0-or-later
"""Records the narrator of the trailer with Ming 3.0, a free voice model (MIT) that laughs and sighs.

Run:  python voice.py PROGRAM MODEL TAKES_FOLDER FIRST COUNT [ID...]
PROGRAM is a copy of https://github.com/inclusionAI/Ming-3.0-tts, and MODEL one of
https://huggingface.co/inclusionAI/Ming-3.0-tts-0.5B. Needs what its requirements.txt lists, and a
graphics card with 4 GB. Records the takes FIRST to FIRST + COUNT - 1 of every line, or only of some.
With 8 GB two of these can run side by side, each with takes of its own. Then choose.py picks the best.

The voice is "UK_George", one that comes with the model. `say` in script.json is what he says: [Laughter],
[Sigh], [Breathing] and [Uhm] are heard, "..." is a pause, and | or || is a cut with a short or a long one.
A laugh or a sigh works best behind a few words.
"""
import json
import os
import sys
import time
from pathlib import Path

import soundfile as sf
import torch

program, model, out = (Path(p).resolve() for p in sys.argv[1:4])
first, count, only = int(sys.argv[4]), int(sys.argv[5]), sys.argv[6:]
script = json.loads((Path(__file__).parent / "script.json").read_text(encoding="utf-8"))["voice"]
out.mkdir(parents=True, exist_ok=True)
os.chdir(program)
sys.path.insert(0, str(program))
from ming_tts import MingTTS  # noqa: E402

torch.set_grad_enabled(False)
torch.set_num_threads(2)
george = MingTTS(str(model))
for take in range(first, first + count):
    for line in script:
        if only and line["id"] not in only:
            continue
        # He leaves things out when many short sentences sound alike, so those are recorded one by one.
        parts = [p.strip() for p in line["say"].replace("||", "|").split("|")]
        for n, text in enumerate(parts):
            name = f"{line['id']}.{n}_{take}" if len(parts) > 1 else f"{line['id']}_{take}"
            path, began = out / f"{name}.wav", time.time()
            torch.manual_seed(100 * take + n)
            # A laugh at the beginning of a line sometimes never ends. There are 12.5 steps in a second.
            longest = int(12.5 * (len(text) / 10 + 3))
            # A little more freedom with every take, so that they don't all sound alike.
            george.synthesize(task="IP", controls={"ip": "UK_George"}, text=text, language_id="en", raw_text=True, sigma=0.25 + 0.06 * (take % 4), max_decode_steps=longest, output_path=str(path))
            print(f"TAKE {name:12} {sf.info(str(path)).duration:5.2f} s, took {time.time() - began:.0f} s", flush=True)
