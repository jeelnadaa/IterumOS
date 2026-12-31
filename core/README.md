# Core

The parts every IterumOS program shares.

| Folder | What it is |
|---|---|
| `schema/`, `schema-derive/` | Lets a setting be declared once: its type, limits, default and help |
| `components/` | The list of every customizable part and action, over 350 settings |
| `pictures/` | Makes a wallpaper and its soft copy ready for a screen and remembers them. Test: `cargo test -p iterum-pictures` |
| `bluetooth/` | Finds, pairs and connects devices through BlueZ, for Settings and `iterumctl bluetooth`. Test: `cargo test -p iterum-bluetooth` |
| `config/` | Reads and edits the config files, with themes, undo and live reload |

## Adding a setting

Add a field to the right struct in `components/src/`:

```rust
/// How high the taskbar is.
#[setting(default = 48u32, range = 24..=96, unit = "px")]
pub height: u32,
```

That gives it a line in the config file, a control in Settings, a command, checks with clear messages, and a help page. The `///` text is required: without it the code doesn't compile. Add `advanced` to put it under **Advanced**.

A program reads it with `config.get::<Taskbar>().height`.

## How the files work

User files are in `~/.config/iterum/`. They can be split or joined freely: every file ending in `.kdl` is read, and later names win.

- **Order:** built-in defaults, then the theme, then a look, then your files. Themes are in [`themes/`](../themes).
- **Only differences are saved.** Setting something back to the theme's value removes the line.
- **Shortcuts merge with the theme.** Your file only holds what you changed. A shortcut with nothing after the keys, such as `bind "Super+E"`, removes the theme's one.
- **An edit changes only its own line.** Comments, order and spacing stay.
- **Mistakes don't break anything.** A wrong setting keeps its last good value. A file that can't be read keeps its last working version. Both are reported with the line and a suggestion.
- **Undo** covers changes from Settings, commands and a text editor. Quick changes to one setting, such as moving a slider, count as one.

## Testing

```
cargo test --workspace
```

| Test | Checks |
|---|---|
| `config/tests/config.rs` | Layers, edits, undo, broken files, plain error messages, links to a dotfiles folder, noticing a change within 50 ms |
| `random_edits_round_trip` in the same file | 3,200 random edits to 400 random files. Each must give the value asked for, change nothing else, lose no comment, and undo exactly |
| `components/tests/catalogue.rs` | Every default is allowed, every setting has help and limits, names are unique, and the themes have no mistakes |
