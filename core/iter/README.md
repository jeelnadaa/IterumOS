# iter

Programs, updates, older states of the system, and your own versions of packages. The Store uses the same code.

## How to use it

```bash
iter search paint            # find a program
iter install gimp            # from Arch
iter install org.gimp.GIMP   # the sandboxed one from Flathub
iter remove gimp
iter check                   # look for updates
iter update                  # install them
```

**Going back.** Before every change the system is kept as it was, also when you use `pacman` yourself. Your own files aren't part of it.

```bash
iter snapshots
iter rollback                # back to the newest, after a restart
iter rollback 7
```

If a changed system fails to start twice, the PC starts the one from before by itself. You can also pick it in the start menu of the PC: hold the space bar while it starts.

**Your own version of a program.**

```bash
iter edit foot               # gets the recipe
iter build foot              # builds it in a sandbox and installs it
iter diff foot               # what you changed
iter reset foot              # back to the original
```

An update takes your changes along. If they don't fit the new version, your working one stays and you are told.

**Where updates come from.** `iter channel` chooses: *stable*, *fast* and *dev* follow a date that was tested together, from [channels/](../../channels). *arch* follows Arch directly. `pacman` checks the signature of every package in all of them.

## How it is made

| File | What it holds |
|---|---|
| `packages.rs` | Finding, installing and removing |
| `update.rs` | Channels and updating |
| `snapshots.rs` | btrfs snapshots, and switching back to one |
| `boot.rs` | The start menu of the PC, with two tries for a changed system |
| `custom.rs` | Recipes, the build sandbox, and bringing changes to a new version |

`pacman` runs `iter hook before` and `iter hook after` around every change, see `packages/files/hooks/`. `iterum-started-well.service` says when a changed system works.

**Known limits:** old PCs (BIOS) can't go back by themselves; pick the older system in their start menu. IterumOS itself has no signing key yet, so its updates are checked by the checksum in the channel file.

## How to test it

```bash
cargo test -p iter
python3 tests/vm/test_updates.py FILE.iso     # installs, breaks the system on purpose, and goes back
```
