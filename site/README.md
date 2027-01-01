# The website and the trailer

One page that explains IterumOS, a guide for installing it, and a film of 2 minutes. The idea of all three: *iterum* means "again", and "again" is what people say to an AI. So the circle in the logo is the human, and the square is the AI that repeats the idea, changed.

The page is **vibe-coded by its visitors**. A box at the bottom takes wishes such as "make the logo bigger" and really changes the page, with undo. There is no AI behind it, only a list of words in `public/js/prompt.js`.

## Put it online

Cloudflare serves it for free: it is files, and a few lines for the trailer. Needs Node.

```bash
cd site
npm install
npx wrangler login      # once, opens the browser
npm run deploy
```

The address is `iterumos.YOUR-NAME.workers.dev`. For your own domain, open the Worker in the Cloudflare dashboard, then **Settings → Domains & Routes → Add**.

| Command | What it does |
|---|---|
| `npm run dev` | Shows the site on this PC, with Cloudflare's own server |
| `npm run deploy` | Puts it online |
| `npm test` | Runs all tests |

## What is where

| Path | What it is |
|---|---|
| `public/` | Everything that goes online |
| `public/js/glyphs.js` | Da Capo, the typeface: each letter from the bars, circle and square of the logo |
| `public/install/` | Risks, dual boot, removing it again |
| `type/` | Makes the font file from `glyphs.js` |
| `trailer/` | The film as code, the script, the music and the voice |
| `tools/numbers.mjs`, `tools/release.mjs` | Put new numbers, or a new ISO, on the page |
| `tools/capture.sh` | Photographs the real desktop for the page and the film |
| `tests/test_site.py` | The tests |
| `src/worker.js` | Sends the trailer in pieces, which Safari needs |
| `wrangler.jsonc` | Settings for Cloudflare |
| [DECISIONS.md](DECISIONS.md) | What was chosen, and why |

## A new ISO

The page says that there is no ISO until this has run. It writes the address, size, date, commit and checksum into both pages:

```bash
node site/tools/release.mjs TAG COMMIT FILE.iso      # after publishing it on GitHub
node site/tools/release.mjs none                     # there is none
```

How to build, test and publish the first one: [MERGE.md](MERGE.md).

## Making the pieces again

**Font.** Needs `fonttools` and `brotli`:

```bash
cd site/type
node build_font.mjs | python build_font.py ../public/fonts/DaCapo.woff2
```

**Photographs.** On Linux, with the programs built for release. Runs under a neutral PC name, so nothing private gets into a public picture:

```bash
sudo CARGO_TARGET_DIR=$PWD/target bash site/tools/capture.sh out/shots windows mac iterum settings
```

**Numbers.** Lines, hours and commits, for the page and the film:

```bash
node site/tools/numbers.mjs             # up to the newest commit of main
```

**Trailer.** Needs `playwright`, `faster-whisper`, `scipy`, `soundfile`, ffmpeg, the voice [Ming 3.0](https://github.com/inclusionAI/Ming-3.0-tts) with [its model](https://huggingface.co/inclusionAI/Ming-3.0-tts-0.5B), and the [orchestra](https://github.com/sgossner/VSCO-2-CE):

```bash
cd site/trailer
python voice.py MING MODEL takes 0 4            # every line, four times
python choose.py takes voice                    # the best take of each, and when he says what
python score.py VSCO_FOLDER voice mix.wav       # the music, and the mix
python render.py mix.wav trailer.mp4            # every frame, about 6 minutes
python render.py --stills stills 23.5 40 95     # or only some moments
```

To change a line, edit `text` and `say` in `script.json`. `[Laughter]`, `[Sigh]`, `[Breathing]` and `[Uhm]` are heard, `...` is a pause. Pictures, captions and music follow the voice by themselves. If you like another take better: `python choose.py takes voice rust=2`.

`film.html` also plays in a browser, without sound: start `python -m http.server` in the project folder and open `/site/trailer/film.html`. Space plays, the arrows step.

## Testing

```bash
python site/tests/test_site.py              # everything, about half a minute
python site/tests/test_site.py prompts      # one group
```

| Group | Checks |
|---|---|
| `files`, `quiet` | Links, sizes, licences, no faults, nobody else is contacted |
| `sizes`, `readable` | Seven widths from 320 to 1920, contrast in every colour scheme |
| `prompts`, `three_ways`, `broken` | The box, the demo and the breaking page do what they say, and undo brings back exactly what was there |
| `calm`, `keyboard` | Less motion, no scripts, no mouse |
| `guide`, `facts` | Limits and words of the real installer; lines of code, commits and the Hyprland count from this repository |
| `test_worker.mjs` | The trailer in pieces: exactly the bytes a browser asks for |
| `trailer` | Format, loudness, and never more than three flashes in a second |

**Not tested:** Safari, Firefox, a real screen reader, and how the jokes land.

## Licences

| What | From | Licence |
|---|---|---|
| Page, film, typeface, music, drawings | Made here | GPL-3.0-or-later, like the rest |
| Atkinson Hyperlegible Next and Mono, Hanken Grotesk | [brand/fonts](../brand/fonts/README.md) | SIL Open Font License 1.1 |
| Recordings of single notes in `public/sound/` and the film | [VSCO 2 Community Edition](https://github.com/sgossner/VSCO-2-CE) | CC0, public domain |
| Voice of the narrator | [Ming 3.0](https://huggingface.co/inclusionAI/Ming-3.0-tts-0.5B), its voice "George", computed on this PC | MIT |
