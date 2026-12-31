# The compositor

Puts windows on the screen and brings keys, mouse and touch to them. It is built on [Smithay](https://github.com/Smithay/smithay). Everything with menus is in the [shell](../shell), a separate program.

## How to use it

It starts by itself when you log in. To try it in a window of another Linux desktop:

```bash
cargo run -p iterum-compositor -- --window -- target/debug/iterum-shell
```

You control it with `iterumctl`. These all work while it runs:

```bash
iterumctl windows                 # what is open
iterumctl do snap left            # anything a shortcut can do
iterumctl events                  # one line for everything that happens, for scripts
```

## How it is made

| File | What it holds |
|---|---|
| `windows.rs`, `geometry.rs`, `layout.rs` | Where windows are: free, snapped, tiled, in tabs |
| `input.rs`, `binds.rs`, `grabs.rs` | Keys, mouse, gestures; moving and resizing |
| `actions.rs` | What every action does |
| `rules.rs` | Window, panel and desktop rules |
| `render/`, `anim.rs` | Drawing: shadows, corners, blur, wallpaper, animations |
| `render/looks.rs` | What the designs add: the frame around the desktop, panels that move when they open and close, and one look turning into another |
| `backend/screen.rs` | Real screens. A second graphics card is supported by copying the picture to it. |
| `backend/window.rs` | Running inside a window, for development and tests |
| `ipc.rs` | The control socket that `iterumctl` and the shell use |

**Changing the look.** Before new settings apply, each screen keeps a picture of the old look and shows it on top. Once the wallpaper has been read and the programs had 0.26 s to change their colours, that picture is uncovered by a formula on the graphics card (`shaders/turn.frag`): slanted panes, a drop, or the repeat sign. Windows, keys and mouse work all the time. The most it waits is 1.5 s. Programs that record the screen never get the old picture, because it may show a window that is hidden from them.

**Glass** is one blurred copy of the wallpaper, made once and drawn behind panels, title bars and our own programs. The copy is kept darker than 75 % (or lighter than 25 % in light colours), so text on it can be read over any picture.

It draws only when something changes. An idle desktop uses no processor time, and a test checks that.

Programs for X11 run through `xwayland-satellite`, which starts when the first one needs it.

## How to test it

```bash
cargo test -p iterum-compositor
python3 tests/desktop/test_windows.py            # real keys and mouse on a virtual screen
python3 tests/vm/test_desktop.py FILE.iso        # on virtual display hardware, from the finished image
```

**Not tested:** a second graphics card, more than one real screen at once, and physical hardware.
