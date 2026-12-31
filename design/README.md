# Designs

Three complete designs for IterumOS, to look at and approve before anything is built (tasks 5.7 and 5.8 in [SPEC.md](../SPEC.md)).

`prototype/` is a desktop that works in a browser: windows can be dragged, snapped, tiled and minimized, and every panel opens. The strip below it switches between the designs, the shortcuts, light and dark, and less motion.

```bash
python -m http.server --directory design/prototype 8000     # then open http://localhost:8000
```

| Design | What is special |
|---|---|
| **Windows-style** | A floating glass taskbar with a drop of light that glides between buttons; Start, controls and notifications rise from it |
| **Mac-style** | A clear menu bar, a glass Dock that magnifies like water, floating sidebars, windows that are poured into the Dock |
| **IterumOS** | Built from the logo: a thick bar with everything on it, a thin bar with the desktops, panels that are the frame growing. Flat colours taken from the wallpaper, no glass |

Changing the look is animated, differently in each design. There are nine wallpapers: cool, warm and instruments.

The owner approved them on 2026-12-31. The OS follows them from task 5.8 on; where the two differ, the prototype shows what was meant. Its content is made up. All drawings, icons and wallpapers are our own and drawn by code.

| File | What it holds |
|---|---|
| `style.css` | The look: first what all share, then one part for each design |
| `desk.js` | Windows, panels and animations |
| `apps.js` | What is inside the programs |
| `walls.js`, `icons.js` | Wallpapers and icons |

## How to test it

`check/` measures the prototype in a real browser: every text and every bar, in all three designs, at eight window sizes and on every page of Settings. It fails when a text is cut, wraps inside a button, or lies under something else.

```bash
node design/check/run.mjs
```

`check/pictures.mjs` photographs the prototype for `tests/desktop/test_pictures.py`, which puts the OS into the same scenes and compares both. Run it again after the owner approved a change of the prototype:

```bash
node design/check/pictures.mjs
```

Both scripts need Node 22 or newer and Chrome, Chromium or Edge. They can't judge whether something looks good; that is for eyes.
