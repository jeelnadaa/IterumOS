# Change how it looks

Start in [Look](setting:look): the design, the colour, light or dark, and how clear the glass is.

## For everything, or only for one

At the top of the page stands **Applies to**:

- **Everything**
- **Only this design**: it comes back when you choose the design again
- **One program**: only Firefox is dark, for example

The narrowest choice wins. A right click on a program's button on the bar brings you there too.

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
