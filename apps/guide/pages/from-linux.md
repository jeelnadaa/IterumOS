# Coming from Linux

IterumOS uses the packages of Arch Linux. `pacman` works, but `iter` does more: it keeps the state before every change, and it also knows Flathub.

| You know | Here |
|---|---|
| `pacman -S`, `-Rs`, `-Syu` | `iter install`, `iter remove`, `iter update` |
| `~/.config/hypr/hyprland.conf` | `~/.config/iterum/*.kdl` |
| `hyprctl` | `iterumctl` |
| `hyprctl dispatch` | `iterumctl do` |
| `hyprctl clients` | `iterumctl windows` |
| waybar, wofi, mako, swaylock | Built in: Taskbar, Search, Notifications, Lock screen |

## Tiling

Windows overlap unless you say otherwise. Quick settings have a button for tiles on this desktop, and [the layout](setting:tiling.layout) changes it for all of them. The set of shortcuts called tiling is made for people who come from Hyprland.

## Files

Every file in `~/.config/iterum/` that ends in `.kdl` is read, and changes count as soon as you save. `iterumctl check` finds mistakes and says in which line.

```
windows {
    gap-inner 8
    corner-radius 14
    border-active "#F2B01E" "#C27A00" angle=45
}
```

See [every part and setting](page:reference), or `iterumctl list`.
