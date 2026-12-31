# Wallpapers

Nine pictures, each for light and for dark, 3840 × 2400. All are our own, drawn by code, under the licence of this folder (GPL-3.0-or-later).

| Group | Names |
|---|---|
| Cool | `silk`, `snow`, `moonrise` |
| Warm | `apricot`, `dune`, `evening` |
| Instruments | `cello`, `piano`, `horn` |

**To use one:** Settings → Wallpaper, or `iterumctl set wallpaper.picture dune`, or `wallpaper { picture "dune" }` in `~/.config/iterum/wallpaper.kdl`. The system picks the light or dark version by itself. A path to a file of your own works in the same places.

**To change one:** the drawings are in [design/prototype/walls.js](../../design/prototype/walls.js). Make the files again with `node brand/build_wallpapers.mjs`, which needs Chrome, Chromium or Edge. The colours that go with each picture are in `core/components/src/palette.rs`.
