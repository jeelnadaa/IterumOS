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

## Lock it

`Super+L` locks the PC (`Ctrl+Cmd+Q` in the Mac design). It also locks by itself; [when](setting:power.lock-after) is up to you. While it is locked, nobody sees what is open, and closing the lock screen by force doesn't help.

## What it can't do

No system protects you from a password somebody knows, or from a program you gave full access to. Get programs from the Store, and update when it says so.
