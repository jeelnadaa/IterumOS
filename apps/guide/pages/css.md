# Your own CSS

Whoever can change a web page can change this desktop. Write into `~/.config/iterum/style.css`, or open [Your own CSS](setting:css) in Settings. What is written counts the moment it is saved, and the editor saves while you type.

```
:root {
    --accent: #ff7a59;
    --radius: 18px;
}

.taskbar {
    background: linear-gradient(to right, #1b1f3b, #3b1b3a);
    --position: left;
    --height: 52px;
}

.taskbar .app:hover { transform: scale(1.12); }

window.focused { border: 2px solid gold; border-radius: 14px; }

app.firefox { --tabs: left; }
```

## Names

Every part has a fixed name: `.taskbar`, `.dock`, `.start-menu`, `.quick-settings`, `.notification`, `.switcher`, `window`, `titlebar`, `button`, `input`, `switch` and many more. All of them stand below the editor, and `iterumctl css names` lists them. `iterumctl css names taskbar` shows what is inside of one.

## Settings in CSS

Every setting of a part is a property with two dashes: what `taskbar.position` is in a file is `.taskbar { --position: left; }` here. **A part as it is now**, below the editor, writes all of them for you.

What starts programs or opens the PC to others has no property: shortcuts, commands, the network and the like. So a style from somebody else can look bad, but not do harm.

## For one program or one design

- `app.firefox { … }` and `window.firefox { … }` are only for Firefox
- `~/.config/iterum/apps/firefox.css` is a whole file for it
- `~/.config/iterum/designs/mac.css` counts only in that design

## Hide, move and rename single pieces

```
.taskbar .search { display: none; }
.taskbar .clock { order: -1; }
app.files sidebar { order: 1; }
```

`display`, `order`, `align-self`, `flex`, `text-align`, `content` and `tooltip` work for every piece of the desktop and of our programs.

## Colours that follow the wallpaper

`var(--accent)`, `var(--surface)`, `var(--text)` and others are those of your design. Written in `:root`, they change everything that uses them. `@media (prefers-color-scheme: dark) { … }` is for the dark only.

## When something is wrong

A line that can't be read is left out, and its number stands below the editor with the nearest right word. Everything else counts.

If you can't see or click anything any more, press **Super+Ctrl+Shift+Esc**. It turns your CSS off at once and changes nothing in the file. `iterumctl css on` turns it on again.
