# Windows and desktops

## Put them where you want

- **Drag** the title bar, or hold `Super` and drag anywhere in the window.
- **To an edge**: the window fills that half. To a corner: a quarter. To the top: everything.
- **The size**: drag any edge.
- **Layouts**: rest the pointer on the maximize button and choose a place.

## Tiles

With tiles, windows never overlap: they share the screen. Turn it on for one desktop in quick settings, or [choose a layout](setting:tiling.layout) for all.

## Desktops

Each desktop has its own windows. [How many](setting:desktops.count) there are, and whether new ones appear by themselves, is up to you.

## One window is special

A rule can make a program always open at a place, on a desktop, or see-through:

```
window-rule app="org.gnome.Calculator" {
    floating #true
    width 360
    height 520
}
```

Put it into any file in `~/.config/iterum/`. Every part of a rule is under [rules](part:rules).
