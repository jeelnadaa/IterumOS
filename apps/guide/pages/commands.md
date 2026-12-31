# Commands

Everything in a window also works as a command. Open the [Terminal](open:org.iterum.Terminal).

| Command | What it does |
|---|---|
| `iterumctl` | The desktop: settings, windows, sound, Bluetooth |
| `iter` | Programs, updates, older states, people, language |

Each explains itself: `iterumctl help`, `iter help`, and `iterumctl help taskbar.height` for one setting.

## Some to begin with

```
iterumctl set taskbar.position top
iterumctl theme mac
iterumctl do snap left
iterumctl windows
iterumctl screenshot picture.png
```

Add `--json` for output that scripts can read. `iterumctl events` prints everything that happens, one line each.
