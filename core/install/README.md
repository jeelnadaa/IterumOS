# The installer

Puts IterumOS on a PC: on a whole disk, next to Windows, or into one partition. This is the part that does the work, and the command `iterum-install`. The window uses the same code, so both can do the same.

## How to use it

Start the PC from the USB stick, open Terminal, and type:

```bash
sudo iterum-install                 # asks everything, step by step
sudo iterum-install disks           # which disks there are
sudo iterum-install plan where=next-to disk=/dev/nvme0n1 size=200GB user=ada password=secret
```

`plan` shows the disk before and after, and changes nothing. The same words after `run`, with `--yes`, install without asking. `iterum-install help` explains every answer.

To install many PCs the same way, put the answers into a file:

```kdl
install {
    where "whole-disk"
    disk "/dev/sda"
    user "ada"
    password "change-me"
    language "de_DE"
    keyboard "de"
    time-zone "Europe/Berlin"
}
```

```bash
sudo iterum-install run --answers my-pcs.kdl --yes
```

## What it promises

- Only what you chose is erased. The plan names everything that will be lost, before anything happens.
- If the disk changed since the plan was made, nothing is done.
- Windows is asked how small it can get. If it is only asleep, damaged or encrypted with BitLocker, the installer stops and says what to do.
- The recovery key and passwords never go into the log.

## What it makes

| Part | For |
|---|---|
| Start partition, 2 GB | Kernels, also older ones to go back to |
| System, btrfs | `@`, `@home`, `@snapshots`, `@log`, `@cache`, so a snapshot of the system never takes your files back |
| Encryption, LUKS2 | On unless you say no. Opens with your password or the recovery key. |

New PCs (UEFI) start with systemd-boot, which also lists Windows. Old ones (BIOS) use Limine.

## How to test it

```bash
cargo test -p iterum-install                            # plans for 20,000 random disks
python3 tests/vm/test_install.py FILE.iso               # installs on virtual disks and starts from them
```

**Never run it on a real disk you still need while testing.** The tests use disk images only.
