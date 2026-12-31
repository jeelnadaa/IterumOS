# Shared window parts

What every IterumOS program with a window uses.

| File | What it does |
|---|---|
| `src/live.rs` | Gives a program its settings and tells it when they change |
| `src/theme.rs` | Makes GTK 4 follow the chosen theme, material, wallpaper colours, font and contrast |
| `src/program.rs` | Every part of a program in each design: buttons, fields, switches, cards, side bar. The sizes are those of `design/prototype` |
| `src/others.rs` | The same parts for programs that aren't ours: GTK 3, GTK 4 and libadwaita, and the colours for Qt |
| `src/kvantum.rs` | Every part of Qt programs, drawn from the theme |
| `src/parts.rs` | What the user chose for single parts |
| `src/mini.rs` | The small picture of each design, colour dots, and a row of words to choose from |
| `src/head.rs` | The top row of a program, with room for the window's buttons in designs without a title bar |
| `src/pictures.rs` | Choosing a wallpaper by its picture |
| `src/fit.rs` | Finds text that is cut, for tests |
| `src/controls.rs`, `src/records.rs` | Turn any setting into a control, with reset and "Show the code" |
| `icons/` | Our own symbols, drawn for IterumOS (GPL-3.0-or-later). The icon theme is in `brand/icons`. For what it doesn't have, icons come from the Papirus package (GPL-3.0). |

```rust
let live = iterum_ui::start("org.iterum.Example");
iterum_ui::theme::install(&live);
let taskbar: Taskbar = live.get();
```

## Why GTK 4

The plan was iced, if a test confirmed it. The same small window was built with both and read through AT-SPI, the interface Linux screen readers use:

| | iced 0.14 | GTK 4.24 |
|---|---|---|
| Visible to screen readers | No | Yes, every control |
| Name and help of each control | – | Yes |
| Can be used by assistive tools | – | Yes |

## Rules

- Every control needs a name and help for screen readers. `controls.rs` does this for settings.
- Whatever accent colour the user picks, text keeps a contrast of 4.5:1, or 7:1 in high contrast. A test tries nine accents and all wallpapers in every mode, and the worst picture that can lie behind glass.
- Wrap text for the user in `tr("…")` so it can be translated.
- Text of ours is never cut. Run a program with `ITERUM_CHECK_TEXT=1` and it writes every such text to its log; `tests/desktop/test_designs.py` does this for all of them. Names of files and windows may end in "…".
- Put what belongs at the top of a window into `head::row`, so the window can be moved there and its buttons have room.

## Programs that aren't ours

They get the design by themselves (SPEC section 6.1). `others.rs` and `kvantum.rs` make the styles, and `shell/src/dress.rs` puts them where programs look for them:

| For | Where |
|---|---|
| libadwaita | `~/.config/gtk-4.0/iterum.css`, with one `@import` line in the user's `gtk.css` |
| GTK 3 and GTK 4 | A theme in `~/.local/share/themes`, chosen through the settings of GNOME |
| Qt 5 and Qt 6 | `~/.config/qt6ct`, `~/.config/qt5ct` and `~/.config/Kvantum/Iterum` |
| Browsers, Electron, Flatpaks | Light or dark, the nearest accent, fonts and icons, through the portal |

To see it: change the accent in Settings while a GTK or Qt program is open. To turn it off: `iterumctl set theme.other-programs off`. What the user wrote in those files stays.

A look for one program is in `~/.config/iterum/apps/NAME.kdl`, and `iterumctl set --app NAME theme.accent "#18B7A6"` writes it. Single parts, in all programs or in one:

```kdl
parts {
    part "button" corners=99 color="#18B7A6"
    part "list" text-size=13
}
```

## Testing

```
cargo test -p iterum-ui
python3 tests/ui/test_settings.py target/debug
```

`tests/desktop/test_others.py` starts programs of GTK 3, GTK 4, libadwaita and Qt that nobody prepared, and looks at their colours and at what shines through.

The second one opens Settings on a virtual screen, and uses it through AT-SPI and the keyboard. It opens every page and checks that no setting is missing. Linux only.
