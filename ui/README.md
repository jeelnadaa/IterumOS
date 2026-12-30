# Shared window parts

What every IterumOS program with a window uses.

| File | What it does |
|---|---|
| `src/live.rs` | Gives a program its settings and tells it when they change |
| `src/theme.rs` | Makes GTK 4 follow the chosen theme, accent, font and contrast |
| `src/controls.rs`, `src/records.rs` | Turn any setting into a control, with reset and "Show the code" |
| `icons/` | Our own symbols, drawn for IterumOS (GPL-3.0-or-later). Other icons come from the Papirus package (GPL-3.0). |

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
- Whatever accent colour the user picks, text keeps a contrast of 4.5:1, or 7:1 in high contrast. A test tries nine accents in every mode.
- Wrap text for the user in `tr("…")` so it can be translated.

## Testing

```
cargo test -p iterum-ui
python3 tests/ui/test_settings.py target/debug
```

The second one opens Settings on a virtual screen, and uses it through AT-SPI and the keyboard. It opens every page and checks that no setting is missing. Linux only.
