# The IterumOS image

One command builds the ISO you can write to a USB stick or start in a virtual machine.

## Building

On Arch Linux, as root:

```
bash tools/setup-dev.sh     # once, or after image/snapshot changes
bash image/build.sh
```

On Windows, install Arch in WSL2 with `wsl --install archlinux`, then run from the project folder:

```
wsl -d archlinux -u root -- bash tools/setup-dev.sh
wsl -d archlinux -u root -- bash image/build.sh
```

The ISO and its checksum appear in `image/out/`. `--quick` compresses less, for testing.

`setup-dev.sh` changes that Arch system to use the dated package snapshot below. The original mirror list is kept as `/etc/pacman.d/mirrorlist.before-iterum`.

## What is inside

| File | What it does |
|---|---|
| `snapshot` | The date of the Arch package versions used |
| `profile/packages.x86_64` | Packages in the image |
| `services` | Services that are switched on |
| `profile/airootfs/` | Settings copied into the image |
| `profile/efiboot/`, `profile/syslinux/` | Start menus for new (UEFI) and old (BIOS) PCs |
| `build.sh` | Puts it together with archiso |

Versions come only from the dated snapshot, and pacman checks every signature. The same commit gives the same package versions each time.

**Live user:** log in as `live`, with no password. It can do admin tasks. The root account is locked. This applies to the live system only.

**Network safety:** no program accepts connections from the network. A test fails if that changes.

## Testing

```
python3 tests/vm/test_iso.py image/out/iterumos-*.iso out
```

Needs Linux with KVM, as root or in the `kvm` group. It starts three virtual machines at once and saves screenshots in `out/`:

| Machine | Checks |
|---|---|
| UEFI and BIOS | Boot animation, login by keyboard, admin rights, locked root, network, no open ports, no failed services, clean shutdown |
| Password | The disk password screen during a real start, Caps Lock warning on and off, and the typed password |

The test adds a helper service through the virtual firmware, so the tested ISO is exactly the one users get.

## Known limits

- **BIOS PCs:** the boot animation shows once the graphics driver has loaded. Virtual machines have it from the start.
- **Secure Boot** has to be off to start from the stick, because that needs a signature of Microsoft (SPEC section 10). After installing, `iter secure-boot on` signs the system with a key of the PC's own, and Secure Boot can be on again. Windows on the same PC keeps starting.
