# Safe and private

## What protects this PC

- **Your disk**: with encryption, chosen when installing, nobody can read it without the password. [Security](setting:security) shows whether it is on.
- **The firewall**: nothing from outside gets in. What the PC asks for is always answered.
- **Changes need a password**: when a program wants more rights, a window says which program and shows the exact command. Close it if you didn't expect it.
- **Programs from Flathub** only reach what they ask for. The Store shows what that is.
- **No accounts, no counting**: IterumOS sends nothing about you anywhere.

## Let another PC in

Some things only work when others may reach this PC, such as sending files to it from a phone. Switch on just that under [Security](setting:security), or:

```
iter firewall
iter firewall allow phone
iter firewall allow 8080/tcp
iter firewall forbid 8080/tcp
```

## Secure Boot

With Secure Boot the PC starts only what is signed, so nobody can change the system while it is off. To start from the USB stick you had to switch it off. When IterumOS is installed, switch it on again:

1. `iter secure-boot on` signs the system with a key that only this PC has.
2. It then says what to do in the settings of the PC, which it opens with `systemctl reboot --firmware-setup`.

Windows keeps working. It asks for its **BitLocker recovery key** once, because the PC starts differently now. Have the key ready before you begin; it is in your Microsoft account.

## Keep a copy of your files

Everything on one drive can be lost with it. Under [Backup](setting:backup) choose a password and a folder on another drive. From then on your files are stored there by themselves, whenever the drive is connected. Only what is new takes room, and nobody can read it without the password.

**Remember the password.** Without it nobody can open the backup, not even you.

```
iterumctl backup to /run/media/ada/Drive/Backup
iterumctl backup now
iterumctl backup restore latest ~/back ~/Documents/letter.odt
```

## Lock it

`Super+L` locks the PC (`Ctrl+Cmd+Q` in the Mac design). It also locks by itself; [when](setting:power.lock-after) is up to you. While it is locked, nobody sees what is open, and closing the lock screen by force doesn't help.

## What it can't do

No system protects you from a password somebody knows, or from a program you gave full access to. Get programs from the Store, and update when it says so.

## When your settings break the desktop

If the desktop fails twice right after you log in, it starts in **safe mode**: with the settings it came with. Yours stay in `~/.config/iterum` and are only not read. A message leads you to them. After you log out, they are tried again.

You can also ask for it: hold `Shift` while you press `Enter` at the login screen.

## When the PC doesn't start any more

After two starts that failed, the PC goes back to the state before the last update by itself. If even that doesn't help, start from the IterumOS USB stick and open the installer: it finds the system on your PC and offers to **repair** it. Your files stay as they are. In a terminal it is `iterum-install repair`.
