# IterumOS design

**Status:** draft, waiting for approval. This covers the brand only. Interface design starts in Phase 1 in [SPEC.md](SPEC.md).

## Brand

**Position:** for people who want a PC that feels familiar but is truly theirs, IterumOS is a desktop system where everything can be changed, visually or in code.

**Character:** capable, not complicated. Friendly, not childish. Honest, not boastful.

**Name:** always written **IterumOS**, one word, capital I, O and S. Short form: Iterum.

### Logo idea

The symbol is a **repeat sign** from sheet music: a thick bar, a thin bar and two dots. It tells a musician to play the part again, and *iterum* means "again".

The first dot is a circle. When it comes back, it is a square in a new colour: **the same thing again, changed your way.** The bars also look like panels on a screen, and the dots like the colon in a config file, so the visual and code sides are both there.

The lettering is drawn for this logo. "Iterum" is thick and "OS" is thin, matching the two bars.

**Avoided on purpose:** circular arrows, infinity signs, penguins, gears, hexagons, blue gradients, and orange, which people connect with Ubuntu and Rust.

### Files

| File in `brand/` | Use |
|---|---|
| `logo-on-light.svg`, `logo-on-dark.svg` | Main logo |
| `mark-*.svg` | Symbol alone |
| `wordmark-*.svg` | Name alone |
| `*-mono-black.svg`, `*-mono-white.svg` | One-colour printing, engraving, busy backgrounds |
| `app-icon.svg` | App icon, website and social profile |
| `favicon.svg`, `start-button-on-*.svg` | Redrawn for 16 px |
| `symbolic.svg` | Takes the colour of the text around it |
| `png/` | Ready-made PNG copies |
| `build_logo.py` | Creates every SVG. Change shapes here, not in the files. |

### Rules

- Keep clear space around the logo equal to the width of the thick bar.
- Smallest size: full logo 24 px high, symbol 16 px. Below 32 px use the 16 px redraw.
- Don't stretch, rotate, outline, add effects, change colours or make both dots the same shape.

### Colours

| Role | Light | Dark |
|---|---|---|
| Background | `#F6FAFC` | `#111619` |
| Surface | `#FCFEFF` | `#1A1F23` |
| Text | `#111619` | `#F6FAFC` |
| Muted text | `#555C61` | `#9EA6AB` |
| Button and link accent | `#946B0E` | `#F2B01E` |
| Logo dark / light | `#15171C` | `#F4F6F9` |
| Logo square | `#C27A00` | `#F2B01E` |

The amber comes from the lamp on a conductor's music stand. Use it only for the main action and selection. Errors, warnings and success have their own colours, to be chosen with the interface. All text pairs pass 4.5:1. The logo square is 3.46:1 on white and 9.4:1 on the dark logo colour, above the 3:1 needed for graphics, so `#C27A00` is not for text.

### Fonts for the interface

| Use | Font | Licence |
|---|---|---|
| Interface | Atkinson Hyperlegible Next | Open source, to be confirmed before bundling |
| Code | Atkinson Hyperlegible Mono | Open source, to be confirmed before bundling |
| Other scripts | Noto families | Open source, to be confirmed before bundling |

Chosen because its letters are designed to be hard to confuse. These are proposals and have not been tested in the interface. The logo uses no font.

### Voice

Plain and direct. Say what happened and what to do next.

- Yes: "The update didn't start. Your previous system is back."
- No: "Oops! Something went wrong."

### Startup sound (idea only)

Two short notes, then the same two with the last one changed. Under two seconds, off by default.

## Decisions

| Decision | Why | Source |
|---|---|---|
| Name IterumOS | Requested | User |
| Repeat sign with a changed second dot | Means "again", changed | Agent judgment |
| Amber on near-black | Stands apart from other systems' blue, green and orange | DENT colour method, agent judgment |
| Own lettering | No font licence, matches the bars | Agent judgment |
| Atkinson Hyperlegible | Readable, not overused | DENT font check |

## Changes

- 2026-12-30: first brand draft.
