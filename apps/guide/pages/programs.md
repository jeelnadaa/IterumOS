# Install a program

Open the [Store](open:org.iterum.Store), find a program and click **Get**. It asks for the password of an administrator, because installing changes the PC for everyone.

## Sandboxed or full access?

- **Sandboxed**: the program only reaches what it asks for. Its page lists that.
- **Full access**: the program may do everything you may do. These are tested by Arch Linux.

If a program exists as both, take the sandboxed one when it handles files from strangers.

## Updates

The number beside **Updates** shows how many are ready. The state before is kept, so an update that goes wrong can be taken back. See [when something doesn't work](page:trouble).

## In the terminal

```
iter search paint
iter install gimp
iter remove gimp
iter update
```

## Which program opens what

Choose your browser, music player and others under [Standard programs](setting:file-manager).

## Firefox and VS Code in your design

Both have pages of their own under [Programs](setting:programs): where the tabs are, how much room bars take, the menus, and the colours of your design. Switch on **Enabled** first. Switched off again, each has the settings from before.

```
firefox {
    enabled #true
    tabs "left"
}
```

Write it to `~/.config/iterum/adapters.kdl`. Firefox reads it when it starts, VS Code at once.

## Add-ons

Add-ons are small extras for the bar, such as a second clock, a timer or an exchange rate. They come with IterumOS or from anyone who makes one. Switch them on in [Settings](setting:addons).

Each runs shut in and can do only what you allow. Before one starts for the first time, a window says what it wants in plain words, and you can take each right back later. One that calculates too much or breaks is stopped, and the rest of the desktop doesn't notice.
