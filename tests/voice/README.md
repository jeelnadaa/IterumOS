# Sentences for the tests of hearing

`list.txt` says what is spoken in each file, and what Kuroko has to make of it. They are synthetic voices, so that nobody's own voice is here. The voices were trained on recordings that are free for everybody:

| Language | Voice of [Piper](https://huggingface.co/rhasspy/piper-voices) | Recordings |
|---|---|---|
| English | en_US-ljspeech-medium | [LJ Speech](https://keithito.com/LJ-Speech-Dataset/), public domain |
| German | de_DE-thorsten-medium | [Thorsten-Voice](https://github.com/thorstenMueller/Thorsten-Voice), CC0 |
| Spanish | es_ES-davefx-medium | [davefx](https://github.com/NabuCasa/voice-datasets), CC0 |

`wake.txt` is the same for waking it by its name. The syllables that Kuroko listens for were chosen with these voices, so the numbers for them are better than they will be for people.

`python make.py` makes those that are missing. It needs `piper-tts` and the three voices.
