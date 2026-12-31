<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/logo-on-dark.svg">
    <img src="brand/logo-on-light.svg" alt="IterumOS" height="80">
  </picture>
</p>

<p align="center">A Linux desktop that starts out the way you know, and becomes whatever you want.</p>

> **Early development.** There is a working desktop with its own programs and an installer. All of it is tested in virtual machines only, so don't put it on a PC you need yet. **5 of 35 tasks done**, see [PROGRESS.md](PROGRESS.md).

## The idea

- **Feels like home.** At first start you choose a desktop: like Windows, like a Mac, or IterumOS's own. Shortcuts are a separate choice, so your fingers keep what they know.
- **Change anything, two ways.** Use the visual editor or edit the config file. Both change the same settings, so nobody is left out. The goal is the same level of control as Hyprland.
- **Real Linux underneath.** Linux kernel, drivers and packages, with a new desktop written in Rust.
- **Change packages too.** Edit a package, rebuild it, and keep your changes through updates.
- **Fast and secure by default.** Speed limits are checked on every change. Encryption, app permissions and automatic rollback are on from the start.

These describe the goal. PROGRESS.md shows what works today.

## What works today

The boot animation, recorded here from real Linux boot software:

<p align="center"><img src="boot/preview.gif" alt="The IterumOS boot animation" width="480"></p>

[How it works and what can be changed](boot/README.md)

The ISO, which starts to a login with network: [how to build and test it](image/README.md)

Settings, made automatically from one description of every setting, and the `iterumctl` command that does the same: [how it works](core/README.md)

## Plan

| Phase | Result |
|---|---|
| 1. Foundation | A bootable system with working windows |
| 2. Desktop | Windows-style and Mac-style themes, visual editor |
| 3. Apps and packages | Files, Settings, Terminal, Store and package tool |
| 4. Install and protect | Installer, updates, rollback, security, drivers |
| 5. Polish | Speed, accessibility, hardware testing, 1.0 |

## Documents

| File | What it is |
|---|---|
| [SPEC.md](SPEC.md) | What we are building and why |
| [PROGRESS.md](PROGRESS.md) | What is done, tested and next |
| [DECISIONS.md](DECISIONS.md) | Choices made while building, and why |
| [AGENTS.md](AGENTS.md) | Rules for everyone who changes the code |
| [DESIGN.md](DESIGN.md) | Logo, colours and wording |

## Checking a change

Needs Python with Pillow.

```
python tools/check_docs.py
python -m unittest discover tests
```

GitHub also runs the boot animation on real Plymouth.

## Licence

IterumOS is free software under the [GNU GPL, version 3 or later](LICENSE). You may use, change and share it. If you share a changed version, it must stay open under the same terms.

The component kit for add-ons, in the future `kit/` folder, will be under [MIT](LICENSES/MIT.txt) or [Apache-2.0](LICENSES/Apache-2.0.txt), whichever you prefer, so add-ons can use any licence.

These licences don't cover the IterumOS name and logo as trademarks. Please use your own for a changed version.

IterumOS is not connected to Microsoft, Apple or Arch Linux.
