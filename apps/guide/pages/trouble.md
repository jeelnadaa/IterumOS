# When something doesn't work

## A program hangs

Press `Ctrl+Shift+Esc` (`Cmd+Option+Esc` in the Mac design) and end it.

## I changed something and don't like it

`iterumctl undo` takes back the last change of the settings, again and again. `iterumctl history` lists them. To start over with one part:

```
iterumctl reset taskbar
```

## An update went wrong

If the PC doesn't start twice in a row, it goes back to the state before by itself. You can do it too: choose an older state when the PC starts, or

```
iter snapshots
iter rollback
```

Your own files are never changed by this.

## The screen stays black or the desktop is broken

Press `Ctrl+Alt+F3`. A plain login appears. Log in and move your settings aside; the next login begins with the design as it was made:

```
mv ~/.config/iterum ~/.config/iterum-old
```

## A device doesn't work

`iterumctl devices` and `iterumctl screens` show what the PC sees. For everything else, [report it](https://github.com/jeelnadaa/IterumOS/issues) with the output of `iterumctl about`.

## Games are slow

With a graphics card of NVIDIA, install its own driver under [Drivers](setting:drivers), or with `iter drivers install`. If the PC doesn't start with it, it goes back by itself after two tries.
