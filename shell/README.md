# The shell

Everything around your windows: taskbar, Dock, menu bar, Start menu, search, quick settings, notifications, window switcher, overview, clipboard history, screenshots and the smaller menus.

It is one program, `iterum-shell`, separate from the compositor. If it crashes, your windows stay open and the compositor starts it again.

## How to use it

| To | With the Windows-style shortcuts | By command |
|---|---|---|
| Open the Start menu | `Win` | `iterumctl do start-menu` |
| Search, calculate, open a setting or file | `Win+S` | `iterumctl do search` |
| See all windows and desktops | `Win+Tab` | `iterumctl do overview` |
| Quick settings | `Win+A` | `iterumctl do quick-settings` |
| Notifications and calendar | `Win+N` | `iterumctl do notification-center` |
| Paste something copied earlier | `Win+V` | `iterumctl do clipboard-history` |
| Take a screenshot of an area | `Win+Shift+S` | `iterumctl do screenshot area` |
| Choose a layout for a window | `Win+Z` | `iterumctl do snap-layouts` |

`iterumctl actions` lists everything. How each part looks and what it contains is in Settings, or in the files `taskbar.kdl`, `dock.kdl` and so on, see [core/README.md](../core/README.md).

The clipboard history stays in memory only and is gone when you log out. It never remembers what a password manager marks as secret.

The lock and login screens are a separate program in [apps/lock](../apps/lock). The compositor starts it, so locking works even if the shell has a fault, and a crash of the lock screen never shows the desktop.

## How it is made

| File | What it holds |
|---|---|
| `desk.rs` | The connection to the compositor: which windows exist, and what the user asks for |
| `apps.rs`, `status.rs` | Installed programs; network, sound, battery and brightness |
| `panel.rs` | Windows that belong to the desktop, and menus that close when you click elsewhere |
| `bar.rs`, `dock.rs`, `menubar.rs`, `strip.rs` | What stays on the screen. `strip.rs` is the thin bar with the desktops, and the clock on the wallpaper |
| `style.rs` | How bars and panels look in each material: glass, flat, plain |
| the others | One file per menu |

With `desktop-frame { enabled #true }` the bar and the panels are pieces of a frame around the desktop. The compositor draws the frame; `panel.rs` puts each panel against it and adds the round inner corners where they meet.

To add a piece to the taskbar, add it to `BarItem` in `core/components/src/shell.rs` and to `item` in `bar.rs`. Settings and its config line then exist by themselves.

## How to test it

```bash
cargo test -p iterum-shell
python3 tests/desktop/test_shell.py            # everything, about two minutes
python3 tests/desktop/test_shell.py taskbar    # one group
python3 tests/desktop/test_designs.py          # the three designs, the change between them, and that all text fits
```

The second one opens a real desktop on a virtual screen, uses real key presses and clicks, and reads the result the way a screen reader does. Pictures are saved in `out/`.
