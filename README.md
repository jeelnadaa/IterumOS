<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/logo-on-dark.svg">
    <img src="brand/logo-on-light.svg" alt="IterumOS" height="80">
  </picture>
</p>

<p align="center">A Linux desktop that starts out the way you know, and becomes whatever you want.</p>

> **Early development.** There is a working desktop with its own programs and an installer. It has been installed on one real PC. Everything else is tested in virtual machines only, so don't put it on a PC you need yet. **8 of 39 tasks done**, see [PROGRESS.md](PROGRESS.md).

## The idea

- **Feels like home.** At first start you choose a desktop: like Windows, like a Mac, or IterumOS's own. Shortcuts are a separate choice, so your fingers keep what they know.
- **Change anything, two ways.** Use the visual editor or edit the config file. Both change the same settings, so nobody is left out. The goal is the same level of control as Hyprland.
- **Real Linux underneath.** Linux kernel, drivers and packages, with a new desktop written in Rust.
- **Change packages too.** Edit a package, rebuild it, and keep your changes through updates.
- **Fast and secure by default.** Speed limits are checked on every change. Encryption, app permissions and automatic rollback are on from the start.

These describe the goal. PROGRESS.md shows what works today.

## What works today

Everything here is used by automatic tests with real keys and a real mouse on every change. What isn't tested, and what is still open, stands in [PROGRESS.md](PROGRESS.md).

- **Three desktops**: one like Windows, one like a Mac, and one of our own. All three show glass or flat colours that follow the wallpaper, and programs made with GTK or Qt take the same look.
- **Windows that overlap, snap or tile.** Layouts are there when you want them, with a key or for one desktop.
- **Settings with a page for everything**, and the same as files and as commands: `iterumctl set taskbar.height 60`. Hyprland configs can be [brought over](docs/hyprland.md).
- **Kuroko, an assistant** that does what you say or write: "Kuroko, move this to the left and make everything dark". Everyday sentences in English, German and Spanish work without the internet and without a model. For the rest it talks to a model on your PC or in the cloud, draws on the screen to show you things, works in the background while you go on, and asks before it sends, pays or deletes. It is off until you switch it on. No real cloud service has been tried yet, and on this PC a small model managed 78 of our 100 tasks.
- **Your own CSS** for the whole desktop and every program, with the mistakes named, and a key that always brings the old look back.
- **Shortcuts that stay yours.** Press new keys in Settings, make your own, and see all of them with one key. Another theme never changes them.
- **Its own programs**: Files, Terminal, Task Manager, Store, Settings and a guide.
- **Everyday things**: several screens, any speaker and microphone, Bluetooth, printers, Wi-Fi with a hotspot, VPN, cameras, backups, recording the screen, warmer colours in the evening.
- **An installer** for a whole disk, for one partition, or beside Windows, in a window or as a command.
- **Updates that go back by themselves** when the PC doesn't start any more.
- **Add-ons** for the bar that can do only what you allowed. [Make your own](kit/README.md)

The boot animation, recorded here from real Linux boot software:

<p align="center"><img src="boot/preview.gif" alt="The IterumOS boot animation" width="480"></p>

[How it works and what can be changed](boot/README.md)

To try it, [build the ISO](image/README.md) and start it in a virtual machine. To put it on a PC, follow [Installing IterumOS](docs/install.md).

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
| [site/README.md](site/README.md) | The website and the trailer |

## Checking a change

On Arch Linux, or in WSL with Arch: `bash tools/setup-dev.sh` once, then

```
bash tools/check.sh
```

It checks the documents, builds everything and uses the desktop for about ten minutes. GitHub does the same after every push. The tests of the finished image run in virtual machines, see [image/README.md](image/README.md).

## Licence

IterumOS is free software under the [GNU GPL, version 3 or later](LICENSE). You may use, change and share it. If you share a changed version, it must stay open under the same terms.

The [kit for add-ons](kit/README.md) is under [MIT](LICENSES/MIT.txt) or [Apache-2.0](LICENSES/Apache-2.0.txt), whichever you prefer, so add-ons can use any licence.

These licences don't cover the IterumOS name and logo as trademarks. Please use your own for a changed version.

IterumOS is not connected to Microsoft, Apple or Arch Linux.
