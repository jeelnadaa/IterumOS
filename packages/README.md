# Packages

Turns this repository into an Arch package, so IterumOS installs, updates and rolls back like everything else on the system.

```bash
bash packages/build.sh       # as root on Arch: builds and puts it in /var/cache/iterum/repo
```

`image/build.sh` does this by itself.

| File | What it does |
|---|---|
| `iterum/PKGBUILD` | Name, version and what it needs |
| `install.sh` | Which file goes where. Also usable alone: `bash packages/install.sh /tmp/try` |
| `files/` | Files that aren't built: menu entries, icons, the script that starts a session |

The icons are drawn by [brand/build_icons.py](../brand/build_icons.py). Change them there.

**How to test it:** building the image and running [tests/vm/test_desktop.py](../tests/vm/test_desktop.py) uses the package the way a user gets it.
