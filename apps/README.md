# Programs

The programs that come with IterumOS. Each is a separate crate and uses [ui/](../ui) for settings, theme and controls.

| Program | Command | What it does | The same without a window |
|---|---|---|---|
| Files | `iterum-files [FOLDER]`, `--select FILE` | List, icons, columns; tabs, preview, search, undo, packing | `cp`, `mv`, `gio trash` |
| Settings | `iterum-settings [PAGE or PART[.SETTING]] [--app PROGRAM]` | Changes everything, for all programs, one design or one program. **Show code** has the same as lines for a file | `iterumctl set`, or the files; `iterumctl sound`, `bluetooth`, `drives`, `printers`, `standard`; `iter language` |
| Terminal | `iterum-terminal [--directory FOLDER] [-- COMMAND]` | Tabs, search, links with `Ctrl`+click. Bash gets a prompt in the colours of the design, and `fetch` shows what the PC is. A prompt of your own stays | – |
| Task Manager | `iterum-tasks` | Programs, performance, what starts at login | `iterumctl load`, `processes`, `end`, `startup` |
| Guide | `iterum-guide [PAGE or WORDS]` | How to do things, for people from Windows, a Mac or Linux. The pages about settings and shortcuts are made from those of this PC. Pages: [guide/pages/](guide/pages) | `iterumctl help` |
| Store | `iterum-store [PAGE or PROGRAM]` | Finds, installs, updates and removes programs of Arch Linux and Flathub, and says which run in a sandbox. The names and pictures come from the package `archlinux-appstream-data` and from Flathub | `iter programs`, `search`, `about`, `install`, `remove`, `check`, `known`, `update` |
| Lock screen | `iterum-lock` | Asks for the password. With `--login` it is the login screen. | `iterumctl do lock` |

How each looks and behaves is under **Programs** in Settings, and in `terminal.kdl`, `task-manager.kdl` and so on.

**Files never loses data:** a copy gets its real name only when it is complete, moving to another disk deletes the original only after checking the copy, and nothing is replaced without asking. The tests in [files/src/ops.rs](files/src/ops.rs) check each of these.

## How to test them

```bash
cargo test -p iterum-files -p iterum-terminal -p iterum-tasks -p iterum-store -p iterum-guide -p iterum-lock
python3 tests/desktop/test_apps.py      # real keys and mouse on a virtual screen
python3 tests/ui/test_settings.py       # Settings, the way a screen reader uses it
```

The lock screen accepting the right password is tested in a virtual machine by [tests/vm/test_desktop.py](../tests/vm/test_desktop.py), because that needs a real account.
