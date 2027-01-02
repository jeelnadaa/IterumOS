# Change how it looks

Start in [Look](setting:look): the design, the colour, light or dark, and how clear the glass is.

## For everything, or only for one

At the top of the page stands **Applies to**:

- **Everything**
- **Only this design**: it comes back when you choose the design again
- **One program**: only Firefox is dark, for example

The narrowest choice wins. A right click on a program's button on the bar brings you there too.

## See it before you choose it

Rest the pointer on a design, a colour or a wallpaper: the real desktop shows it. Move away, and everything is as before. Only a click keeps it.

Under [Wallpaper](setting:wallpaper) are **Six looks from this picture**: finished looks with its colours, from calm to strong.

## My looks

At the bottom of [Look](setting:look), **Keep this look** keeps how everything looks now, with a name and a small picture. A click goes back to it, and one Undo takes that back. By command: `iterumctl looks keep Evening`, `iterumctl looks use Evening`, `iterumctl looks next`.

What you do with the PC is no matter of looks: shortcuts, programs on the bar and files stay as they are.

## Look inside

Press **Super+Shift+I** and click on anything: a button on the bar, a row in a program, a panel. A window shows its name, its size and colours, and which line of your CSS made it look like that. Its dials change the colour, the corners, the distances, the words, or hide it, for all pieces like it or for **Only this one**. **Copy style** and **Paste style** take a style from one piece to another.

What is hidden stands in a list, with a button that shows it again. All of it is written to [your CSS](page:css).

## Single parts

Buttons, switches, lists and others can look different from the rest:

```
parts {
    part "button" corners=99 color="#18B7A6"
}
```

Write it to `~/.config/iterum/parts.kdl` for everything, or to `~/.config/iterum/apps/firefox.kdl` for one program.

## Share it

A design is a folder with files. `iterumctl list` shows every part there is, and **Show code** in Settings shows the lines for what you just changed.

## Too much movement?

[Reduce motion](setting:theme.reduce-motion) turns nearly all of it off. [Effects](setting:theme.effects) chooses less glass and shadow for slow PCs, which usually happens by itself.
