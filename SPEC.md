<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/logo-on-dark.svg">
    <img src="brand/logo-on-light.svg" alt="IterumOS" height="72">
  </picture>
</p>

# IterumOS specification

**Version:** 0.3 draft · **Date:** 2026-12-31 · **Status:** see [PROGRESS.md](PROGRESS.md). Every number here is a target, not a measurement, unless it says otherwise.

*Iterum* is Latin for "again". Take what exists, change it, and make it yours.

## Contents

1. [What we are making](#1-what-we-are-making)
2. [Principles](#2-principles)
3. [Architecture](#3-architecture)
4. [Desktop and default experience](#4-desktop-and-default-experience)
5. [Customization system](#5-customization-system)
6. [Every app in the design](#6-every-app-in-the-design)
7. [Built-in guide](#7-built-in-guide)
8. [Packages and custom builds](#8-packages-and-custom-builds)
9. [Performance](#9-performance)
10. [Security and privacy](#10-security-and-privacy)
11. [Hardware and drivers](#11-hardware-and-drivers)
12. [Install, update and recovery](#12-install-update-and-recovery)
13. [Accessibility and languages](#13-accessibility-and-languages)
14. [Suggestions to win users](#14-suggestions-to-win-users)
15. [Code layout and testing](#15-code-layout-and-testing)
16. [Phases](#16-phases)
17. [Risks](#17-risks)
18. [Open decisions](#18-open-decisions)
19. [Sources](#19-sources)

---

## 1. What we are making

IterumOS is a complete desktop operating system. It uses the Linux kernel and Linux packages, with a new desktop written in Rust. At first start it offers three complete designs, one like Windows, one like a Mac and its own, and works the way you already know. From there, every part can be changed visually or in code.

**Who it is for**

| User | What they need | What they get |
|---|---|---|
| Moving from Windows | The layout and shortcuts they know, no terminal | Windows-style theme, visual editor, guide |
| Moving from Mac | The Dock, menu bar and `Cmd` shortcuts they know | Mac-style theme, visual editor, guide |
| Curious | To change things without fear | "Show code" on every setting, undo for every change |
| Power user | Hyprland-level control | Text configs, tiling, scripting, IPC, custom package builds |

**What "done" means for 1.0**

- A person who has never used Linux can install it, get online, browse, play media and print without a terminal.
- That person can change the taskbar, Alt+Tab and the file manager without seeing code.
- A Hyprland user can run the same system entirely from text files, with the same level of control.
- Any package in our repositories can be changed, rebuilt and kept up to date with one tool.

**Not in scope for 1.0:** our own kernel, our own web browser, phones, ARM machines, and 32-bit-only PCs.

## 2. Principles

1. **Everything three ways: visually, in files and by command.** Anything that can be done in a window can also be done in a terminal, and the other way round. This covers customizing, installing the system, packages, updates and recovery. Neither side is second-class, because both call the same code (see below).
2. **Simple first, everything reachable.** Show the few settings people use. Keep the rest one click away.
3. **Every change can be undone.** This covers a setting, a theme, a package and a whole system update.
4. **Speed is a release requirement.** A change that breaks a budget in section 9 does not ship.
5. **Secure by default.** Security does not depend on the user knowing what to turn on.
6. **Reuse what works.** We write new code where it makes a difference to the user.
7. **Say what doesn't work.** Unsupported hardware and apps are listed openly before install.

**How principle 1 is kept.** Each job has one library that does the work, and the window and the command are both thin layers on top:

| Job | Window | Command |
|---|---|---|
| Change any setting, theme or shortcut | Settings, or right-click → Customize | `iterumctl set`, `get`, `reset`, `theme`, `undo`, or edit the file |
| Control windows and desktops | Mouse and shortcuts | `iterumctl action …` |
| Install the system | Installer | `iterum-install`, with questions or from an answer file |
| Packages, updates, rollback | Store | `iter` |
| Hardware check | Welcome app | `iterumctl hardware` |
| Read the guide | Guide app | `iterumctl help …` |

A test lists every action each window can take and fails if the command is missing, or the reverse.

## 3. Architecture

```
┌──────────────────────────────────────────────────────────────┐
│ Apps      Files · Settings · Terminal · Task Manager · Store │  Rust, ours
├──────────────────────────────────────────────────────────────┤
│ Shell     Taskbar · Start · Alt+Tab · Notifications · Lock   │  Rust, ours
├──────────────────────────────────────────────────────────────┤
│ Core      Config library · Component runtime · IPC           │  Rust, ours
├──────────────────────────────────────────────────────────────┤
│ Compositor (Wayland, on Smithay) · XWayland for older apps   │  Rust, ours
├──────────────────────────────────────────────────────────────┤
│ systemd · PipeWire · NetworkManager · BlueZ · Mesa · portals │  reused
├──────────────────────────────────────────────────────────────┤
│ Arch package base (glibc) + Iterum repository                │  reused + ours
├──────────────────────────────────────────────────────────────┤
│ Linux kernel · linux-firmware · GPU drivers                  │  reused, tuned
└──────────────────────────────────────────────────────────────┘
```

### Decisions

| Area | Choice | Why | Trade-off |
|---|---|---|---|
| Kernel | Linux, our config | The only realistic way to get wide driver support | Not a Rust kernel. New modules can be in Rust. |
| Package base | Arch packages, released through our own tested channel | Large, current, simple build recipes | Rolling updates can break things, so we stage them (section 12) |
| Compositor | Built on Smithay | Rust library already used by COSMIC and niri | Its API still changes; we pin versions |
| Display | Wayland. X11 programs run through xwayland-satellite, a separate program | Apps can't read each other's windows or keystrokes. If the X11 part crashes, the desktop and other apps stay. | A few old X11 tools won't work |
| UI toolkit | GTK 4, used from Rust | In our test a screen reader could read and use every control, and all scripts could be typed. The first choice, iced, was invisible to screen readers. | GTK itself is written in C. Our code on top is Rust. |
| Config format | KDL | Readable, supports comments, and can be edited without losing formatting | Less known than TOML |
| Add-ons | WebAssembly modules, run by `wasmi` | Sandboxed, any language. They start in a few milliseconds and need little memory, because nothing is compiled first | Slower than compiled code, so heavy work belongs in a program the add-on may start |
| Services | systemd | Fast parallel boot, strong service sandboxing | Not written in Rust |
| Filesystem | Btrfs with LUKS2 encryption | Instant snapshots make rollback possible | Slower than ext4 for some database and VM workloads |

### Licences

| Part | Licence | What it means |
|---|---|---|
| Everything, unless listed below | [GPL-3.0-or-later](LICENSE) | Anyone may use, change and share it. Changed versions that are shared must stay open under the same terms. |
| Component kit for add-ons (`kit/`) | [MIT](LICENSES/MIT.txt) or [Apache-2.0](LICENSES/Apache-2.0.txt), the user's choice | Anyone may build add-ons with it, including paid or closed ones |
| Linux, Arch packages and other reused software | Their own licences | We follow each one and keep its notices |

The licences cover the code and files. They give no trademark rights in the IterumOS name or logo, so a changed version that is shared should use its own name and logo.

The GPL also lets us reuse code from niri and cosmic-comp, which are GPL too, after checking the exact terms of what we take.

### Processes

- `iterum-compositor` draws windows and handles input. It runs no add-on code.
- `iterum-shell` runs the taskbar, Start menu and other surfaces. If it crashes, it restarts and apps stay open.
- `iterum-runtime` runs add-ons in isolated sandboxes.

There is no separate config service. Every program reads the files through the same library, and the kernel tells it when a file changes. That is one process and one point of failure less.

## 4. Desktop and default experience

### First start: "How should your desktop feel?"

The first screen after choosing a language asks one question, with a picture of each answer:

| Answer | What is set up |
|---|---|
| **Windows** | Windows-style theme and shortcuts |
| **Mac** | Mac-style theme and shortcuts |
| **IterumOS** | IterumOS theme and shortcuts |
| *I already use Linux* (small link) | Tiling theme, with Hyprland import |
| *Skip* | Windows-style |

Below them, the **shortcuts** can be chosen separately: those of the desktop, or Windows, macOS or IterumOS shortcuts with any desktop.

The choice sets the layout, shortcuts, window buttons, gestures and the wording of the guide. It can be changed at any time in Settings, and switching keeps the user's own changes and the shortcuts (see [Changing shortcuts](#changing-shortcuts)). The live USB asks the same question, so people can try both before installing.

### How close the themes are

The goal is that someone's habits work without relearning: **the same things in the same places, doing the same thing.**

| Matched as closely as we can | Made by us |
|---|---|
| Position and size of the taskbar, Dock, menus and panels | Logo and product names |
| Shortcuts, gestures and mouse behaviour | App and system icons |
| Window buttons, snapping, switching and desktops | Wallpapers |
| Structure of the file manager and settings | Sounds |
| Animation timing and feel | Fonts (open-source ones with similar proportions) |

The right-hand column is copyrighted or trademarked by Microsoft and Apple. Shipping it could get IterumOS taken down, so contributors must never add it. We describe the themes as "Windows-style" and "Mac-style", never as Windows or macOS.

Each theme has a **habit checklist** of everyday actions, such as "snap a window to the left" or "preview a file with Space". A theme is finished when every item on its list passes.

### Desktop parts

Taskbar, Start menu with search, Dock, menu bar, system tray, quick settings, notification centre, calendar, Alt+Tab, desktop overview, snap layouts, clipboard history, screenshot tool, emoji picker, lock screen and login screen.

### Windows-style shortcuts

| Shortcut | Action | Shortcut | Action |
|---|---|---|---|
| `Win` | Start menu | `Win+V` | Clipboard history |
| `Alt+Tab` | Switch windows, with previews | `Win+Shift+S` | Screenshot area |
| `Win+Tab` | Desktop overview | `Win+.` | Emoji picker |
| `Win+←/→/↑/↓` | Snap or maximize | `Win+L` | Lock |
| `Win+Z` | Snap layouts | `Win+I` | Settings |
| `Win+D` | Show desktop | `Win+A` | Quick settings |
| `Win+E` | Files | `Win+N` | Notifications |
| `Win+R` | Run | `Win+X` | System menu |
| `Win+1…9` | Open pinned app | `Ctrl+Shift+Esc` | Task manager |
| `Win+Ctrl+D` | New desktop | `Alt+F4` | Close window |
| `Win+Ctrl+←/→` | Change desktop | `Win+P` | Display mode |

### Mac-style theme

- **Menu bar** at the top with the active app's menus. Apps that don't share their menus keep them in their own window.
- **Dock** at the bottom with magnification, running-app marks and a trash.
- **Window buttons** on the left. Closing a window doesn't quit the app.
- **Spotlight-style search**, window overview, app grid, control centre and hot corners.
- **Files** with column view, tags, and `Space` to preview.

| Shortcut | Action | Shortcut | Action |
|---|---|---|---|
| `Cmd+Space` | Search | `Cmd+Shift+3` | Screenshot, whole screen |
| `Cmd+Tab` | Switch apps | `Cmd+Shift+4` | Screenshot, area |
| `` Cmd+` `` | Switch windows of one app | `Cmd+Shift+5` | Screenshot and recording tools |
| `Ctrl+↑` | Window overview | `Cmd+Q` | Quit app |
| `Ctrl+↓` | Windows of this app | `Cmd+W` | Close window |
| `Ctrl+←/→` | Change desktop | `Cmd+M` | Minimize |
| `Cmd+Option+Esc` | Force quit | `Cmd+H` | Hide app |
| `Cmd+,` | App settings | `Ctrl+Cmd+Q` | Lock |
| `Space` in Files | Preview | `Ctrl+Cmd+Space` | Emoji picker |

**The `Cmd` key.** On a PC keyboard, `Cmd` is the key next to the space bar (`Alt`), so fingers land where they do on a Mac. The user can choose the `Win` key instead. Linux apps expect `Ctrl+C`, so the compositor translates `Cmd+C`, `Cmd+V` and similar for each app. In the terminal, `Cmd+C` copies and `Ctrl+C` still stops a program.

### IterumOS shortcuts

One key for one thing, and `Super` for everything of the system. The usual `Alt+Tab` and `Alt+F4` work too.

| Shortcut | Action | Shortcut | Action |
|---|---|---|---|
| `Super` | Programs | `Super+↑` | All windows and desktops |
| `Super+Space` | Search | `Super+↓` | Show the desktop |
| `Super+Enter` | Terminal | `Super+←/→` | Snap left or right |
| `Super+E` | Files | `Super+T` | Free windows, or the next layout |
| `Super+C` | Controls | `Super+Q` | Close window |
| `Super+N` | Notifications | `Super+F` | Fullscreen |
| `Super+Tab` | Switch windows | `Super+1…9` | Go to a desktop, with `Shift` take the window along |
| `Super+Esc` | Lock | `Super+B` | Clipboard history |

Every shortcut in every theme can be changed. The editor warns about conflicts before saving.

### Changing shortcuts

**They belong to you, not to the theme.** What a shortcut does stays the same whatever the desktop looks like. Only how the page and its keys look comes from the theme: glass, flat or plain, its colours, corners and font.

| What | How it works |
|---|---|
| By sight | Settings has a page with every shortcut, in groups and with a search. Each shows its keys as keys. A click on them waits for the new ones, which are simply pressed. Above the list is a keyboard: it shows which keys do something with Super, Ctrl, Alt and Shift, and a click on a key changes it |
| In a file | `shortcuts.kdl` has only what is different from the chosen set, one line for each: `bind "Super+F" action="open" app="org.iterum.Files"`. The page and the file always say the same |
| By command | `iterumctl shortcuts` lists them, `… set NAME KEYS`, `… reset NAME`, `… preset NAME` |
| Moved, not doubled | Giving something new keys takes them away from the old ones, in every set: whoever opens Files with `Super+F` doesn't find it on `Super+E` again after choosing another set |
| Conflicts | If the keys already do something else, the page says what, and asks whether to take them away from it |
| Your own | Each changed one has a mark and a way back to that of the set |

**All of them at a glance.** `Super+/` (`Cmd+/` with the Mac set) opens a menu over the desktop with every shortcut and what it does, as the theme looks. On the left are the groups, each with its sign, and on the right each group is a card of its own: the user's own first, then opening, switching, arranging and closing windows, desktops, tiling, screens, screenshots, typing, this PC, sound and light, seeing and hearing. Two ways to do the same thing share a line, and so do numbers (`Win 1 – 9`). It is there at once, and typing searches it, by words (`next desktop`) or by keys (`win e`). `Enter` or a click does the thing, and a pencil on each line opens it in Settings. The same key closes it, and it can be given another one like everything else. Also: `iterumctl do shortcuts`.

**Your own.** "New shortcut" asks for the keys and for what should happen:

- open a program, a folder, a file or a web page
- run a command or a script
- anything the desktop can do, from a list with a search, such as "Next desktop" or "Mute the microphone"
- type a text, or press other keys
- several things one after the other

It works at once, without logging in again. It gets a name, and under that name it stands in the menu with the others, in its own group at the top. In the file it is one line, and one that is written by hand shows up in the menu the moment the file is saved:

```kdl
// shortcuts.kdl
bind "Super+G" action="open" app="firefox" name="Browser"
bind "Ctrl+Alt+B" action="run" run="iterumctl backup now" name="Back up now"
bind "Super+Ctrl+M" action="open" app="org.iterum.Files" name="Sort my photos" {
    then "maximize"
    then "wait 0.5"
    then "run xdg-open ~/Pictures"
}
```

What follows "open" waits for the window it opens. After `then` comes an action with what it needs, or `wait` and seconds.

**Sets.** Windows, Mac, IterumOS and tiling are ready-made sets. When another one is chosen and some shortcuts are your own, it asks:

- **Only those I haven't changed.** Yours stay, and the rest comes from the new set.
- **All of them.** The new set as it is. Yours are gone, and one Undo brings them back.
- **Cancel.**

Without any of your own there is nothing to ask. **Another theme never changes shortcuts.** Choosing one later offers its set with a button, and the question at the first start sets both, because it asks what you are used to.

### All themes

| Theme | For |
|---|---|
| **Windows-style** | People coming from Windows |
| **Mac-style** | People coming from macOS |
| **IterumOS** | Everyone who wants something of its own (see "Three designs") |
| **Tiling** | Hyprland users: automatic tiling, keyboard-first, gaps and animations |
| **Light** | Older PCs: no blur, no animations. It is a *look*, so it works on top of any theme above. |

In the Windows-style, Mac-style and IterumOS themes, **windows overlap and keep their own size**, however many are open. Automatic layouts are an option that can be switched on for one desktop or all.

Each theme has its own movement. Windows-style windows open quickly and shrink into their taskbar button. Mac-style windows open with a light bounce, are drawn into the Dock, and desktops glide. IterumOS windows are pulled open from the left, where the bar is, and desktops move up and down like the pieces of the thin bar.

A theme is only a set of config files, in [`themes/`](themes). Switching keeps your own changes and can be undone.

### Three designs

The owner asked for three complete designs. They are drawn first and shown to the owner, and **nothing goes into the OS before the owner approves them** (tasks 5.7 and 5.8).

| Design | What it is |
|---|---|
| **Windows-style** | The layout people know from Windows, in liquid glass across the whole system |
| **Mac-style** | The layout people know from macOS, in liquid glass across the whole system |
| **IterumOS** | Our own layout and look, and the best of the three. It is measured against the most impressive Hyprland setups people share. |

- **None of the three is plain.** The Windows-style and Mac-style designs keep the layout and habits people know, but look modern and polished in their own right. They aren't copies of an old desktop.
- **The IterumOS design** is built from the logo, the repeat sign. It looks like nothing else, and must not look generated: no neon glow, no gradient borders, no glass, no floating pills.
  - *Layout.* A frame holds the wallpaper. Its left side is a **thick bar** with everything on it. Beside it a **thin bar** shows the desktops, the current one longest; it widens to show what is on each.
  - *Panels* are the frame growing: Start slides out of the bar, search and messages come down from the top, the window switcher comes up from below, and the lock screen is the bar taking a third of the screen.
  - *Colour* is flat and comes from the wallpaper: frame, surfaces, accent, folders and icons.
  - *Window buttons* are the shapes of the logo: thin bar, square, circle. The usual signs appear inside when the pointer is near.
  - *Letters* are Atkinson Hyperlegible Next, the typeface of the brand.
  - Without blur and transparency it is also the fastest design to draw. It works from the first minute, with the mouse too, and needs no config file. Windows overlap by default and tiling is one click away.
- **The prototype is the measure.** The approved designs in `design/prototype/` are built 1:1: the same places, sizes, colours, letters, icons and movements. Every screen of the OS is photographed beside its twin in the prototype at 1440 × 900, and each difference is either removed or listed in DECISIONS.md with the reason why it can't be the same. Only the made-up content may differ.
- **Shortcuts are a separate choice:** Windows, macOS or IterumOS shortcuts work with any design.
- Each design covers everything a fresh install shows: first start, lock screen, taskbar or Dock, Start menu, search, quick settings, notifications, window switcher, overview, window frames and every system app.
- The system apps get new layouts and text sizes. The first versions work, but the owner finds them poorly laid out.
- Hovering, pressing, opening, closing and finishing something each have an animation that shows what happened. "Reduce motion" turns them into simple fades, and each one can be changed or turned off.
- **Changing the look is animated.** It happens when the design, light or dark, accent or wallpaper changes, and the new look is complete before it is shown. Windows-style: slanted panes of glass open side by side. Mac-style: a drop falls where the pointer is and spreads. IterumOS: the repeat sign crosses the screen, thin bar first. It takes at most 0.9 s, never blocks input, and "Reduce motion" makes it a short fade.
- **Text always fits.** No label is cut, wraps inside a button or lies under another part, in any design at any window size from 380 × 260. Programs rearrange to the width of their *window*, not of the screen. An automatic check measures every text and every overlap.
- Glass is our own drawing. Nothing from Microsoft or Apple is copied. Text on glass keeps the contrast rules of section 13, and the Light look turns glass off.

### Wallpapers

A fresh install brings nine, all our own, drawn by code, each with a light and a dark version. They are calm: one subject, few colours, and quiet where icons and widgets lie.

| Group | Wallpapers | Default for |
|---|---|---|
| Cool | Silk, Snow, Moonrise | Windows-style: Silk |
| Warm | Apricot, Dune, Evening | Mac-style: Evening |
| Instruments | Cello, Piano, Horn | IterumOS: Cello |

Any of them works with any design. They are chosen in Settings under **Wallpaper**, with `iterumctl set wallpaper.picture`, or in the file; own pictures too. With **Colours from the wallpaper** on, the accent follows the picture, and in the IterumOS design every colour does.

### Devices and everyday settings

What people expect to find without looking for it. Everything here can be done in Settings, in quick settings where it is used often, and with a command. Nothing sends people to a terminal.

**Sound.** Every output and input the PC has can be chosen, at any time, while something plays.

| What | How it works |
|---|---|
| Choose the output and the input | The arrow beside the volume slider lists every speaker, headphone, screen and Bluetooth device; the one beside the microphone lists every microphone. One click changes it, and what is playing moves along. |
| One program, its own device | Music on the speakers and a call on the headset. Each program that makes or records sound has its own volume, mute, output and input. |
| Several outputs at once | Two or more speakers or headphones can play the same sound together |
| It remembers | A device that is plugged in again is used again, if it was chosen before. A new one asks once. If the device in use is unplugged, sound goes to the last one used, and what plays is paused so that a speaker doesn't start by surprise. |
| Each device | Its own volume, balance, name, and port or mode, such as headphones or speakers, or Bluetooth in high quality or with microphone. Devices that are never used can be hidden. |
| Check it | A test sound for each speaker, and a level that moves when the microphone hears something |
| Microphone | Noise removal, amplification, and one switch that mutes it everywhere, with a sign on the bar while something listens |

**Other devices and settings**

| Area | What can be done |
|---|---|
| Weather | On the bar and under the clock on the desktop. Off until the user names a place. Then Open-Meteo is asked every half hour, with a position rounded to about a kilometre and nothing else about the PC. Also `iterumctl weather` |
| Bluetooth | Find, pair, rename and forget devices, connect several at once, see their battery, send and receive files |
| Cameras | See the picture of each, change brightness, contrast and zoom, and switch all of them off for every program. Which one is used is chosen in the program, because Linux has no standard camera that all programs follow |
| Screens | Arrange by dragging, duplicate, extend or use only one, own size and refresh rate for each, the main one, HDR where it works, evening light that comes slowly at a time you choose, and colour filters. An arrangement is remembered for each set of screens. |
| Printers and scanners | Found by themselves; standard printer, queue, two-sided, scan to a file |
| Network | Wi-Fi, cable, hidden networks, hotspot, VPN, own DNS, proxy, metered connections, flight mode, sharing a password as a QR code |
| Mouse, touchpad, keyboard, pen, controller | Own settings for *each* device, not only each kind: layout, speed, keys and buttons that become others, the part of a tablet and of the screen for a pen and how hard it has to press; a place to try each one |
| USB and drives | A stick or card connects by itself and says so, with buttons to open it and to remove it safely; what happens is a setting. An encrypted one asks for its password. Drives built into the PC, such as one of Windows, connect with a click and the administrator's password. Format and check health |
| Standard programs | For the web, mail, music, pictures, video and every file type; ask each time or always |
| Storage | How full each drive is and what takes space, by kind; clean up what is safe to lose; warn before it is full (less than 5 % or 5 GB left) |
| Power | Saver, balanced or fast; when to dim, lock and sleep, with battery and with cable; battery limit; which program uses the most |
| Programs | List, remove, reset, start with the PC, and their permissions, all in one place |
| People | More than one person, each with own files and look; guest; what a child may use and how long |
| Date, language, region | Several clocks under the calendar, the first day of the week, own formats, several keyboard layouts with one key to change, input methods |
| Recording | The screen, a window or a part, with system sound, the microphone or both, from the screenshot tools or with `iterumctl record`. A red sign with the time stands on the bar meanwhile, and a click on it ends the recording |
| Focus | Quiet times by schedule, and exceptions for people and programs |
| Sharing | Files and printers with other PCs, and seeing this PC from another one. Off until turned on. |
| Backup | To a drive, a folder or a server, encrypted, by itself each day or week when the drive is there; getting back one file or everything into a new folder |

A device that can't do something doesn't show it. If a device needs a driver that isn't there, Settings says so and offers it.

## 5. Customization system

This is the main reason for IterumOS to exist.

### 5.1 How it works

Every customizable part is a **component**. Each component declares its settings once, in a schema:

```rust
/// Shows what is inside the selected file.
#[derive(Component)]
struct PreviewPanel {
    /// Which side of the window the panel sits on.
    #[setting(default = Side::Right)]
    position: Side,

    /// Panel width.
    #[setting(default = 320u32, range = 160..=800, unit = "px")]
    width: u32,
}
```

That one declaration produces:

- the control in the visual editor (here, a side picker and a slider)
- validation and clear error messages
- autocomplete in text editors
- the help page in the guide

So a setting **cannot exist in code but be missing from the visual editor**. That is how we make sure normal users are never left out, and it is checked automatically in every build.

### 5.2 What can be customized visually

| Part | Examples |
|---|---|
| Taskbar | Position, size, alignment, items, grouping, auto-hide, one per monitor |
| Alt+Tab | Thumbnails, list or icons; size; order; current desktop or all; animation |
| Start menu | Layout, pinned apps, search sources, size |
| Windows | Borders, corners, shadows, title-bar buttons, snap zones, tiling rules |
| Animations | Style, speed and curve for each action, or all off |
| Shortcuts and gestures | Any key, mouse button or touchpad gesture to any action |
| Files, Terminal, Settings, Task Manager | Panels, toolbars, menus, columns, behaviour |
| Notifications and quick settings | Position, grouping, tiles, quiet hours |
| Look | Colours, fonts, icons, cursors, sounds, wallpaper |
| Lock and login screens | Layout, clock, background |
| Boot animation | Style, logo, colours, speed, message (section 5.8) |

### 5.3 The visual editor

1. Right-click anything and choose **Customize**. Its parts become selectable.
2. Select a part to change it, or drag in a new one from the **component gallery**.
3. Each gallery item has a live preview, a short guide, its permissions, its measured cost and its code.
4. Set behaviour with simple rules: **When** *a file is selected* → **do** *show its preview*.
5. Changes appear immediately. **Show code** displays the exact lines written.
6. **Keep** or **Undo**. If a display or input change isn't confirmed in 15 seconds, it reverts.

**The gallery.** It has looks, which are settings only, and add-ons. It is a list in this repository, like the update channels (section 12): no server of our own that can be attacked, and everybody can see who changed what. For each file it names the size and the checksum, and nothing else is accepted.

- A look may only change what things look like. One that brings shortcuts, commands, rules or anything that starts by itself is refused, whoever put it into the list.
- An add-on is added switched off, and asks for its rights like any other (section 5.6).
- Taking something out again leaves nothing behind, and the look that was in use before comes back.
- Everything works by command too: `iterumctl gallery`. Nobody is asked for anything until the gallery is opened, and the list learns nothing but that it was fetched.

### 5.4 The config files

Files live in `~/.config/iterum/`. Changes apply on save, without logging out.

```kdl
// taskbar.kdl
taskbar {
    position "bottom"
    height 48
    align "center"
    autohide "never"
    clock "%H:%M"

    item "start"
    item "apps"
    item "space"
    item "clock"

    pin "org.iterum.Files"
    pin "firefox"
}

// switcher.kdl
switcher {
    style "thumbnails"
    scope "all-desktops"
}

// files.kdl
file-manager {
    preview #true
    preview-width 320
}

// shortcuts.kdl
bind "Super+E" action="open" app="org.iterum.Files"
```

**Order of priority:** built-in defaults → theme → look (an extra layer, such as colours and icons) → your files. Only your changes are saved in your files, so they stay short and updates can improve the defaults.

The files can be split or joined freely, because every `.kdl` file in the folder is read. Every example in this document is checked by a test.

### 5.5 Rules for keeping both editors in sync

- The visual editor changes only the lines it needs to. Comments, order and spacing stay.
- If both change at once, the file on disk wins and the visual editor reloads.
- An invalid file never breaks the desktop. The last working version stays active, and the error shows the file, line and a suggested fix.
- Logic too complex for visual controls appears as a **Custom code** block. It can be moved, turned off or opened, and is never rewritten.
- Every change is recorded in a history with one-click undo.
- **Safe mode** starts with the defaults and leaves your files untouched. It starts by itself when the desktop failed twice right after logging in, or when `Shift` is held while pressing `Enter` at the login screen. What is changed in it lasts until the end of the session.

### 5.6 Making components

| Level | Made with | Can do |
|---|---|---|
| **Layout** | KDL only | Combine and restyle existing components. "Show code" opens this. |
| **Add-on** | WebAssembly, from Rust or other languages | New logic and data |
| **Native** | Rust, inside IterumOS | Anything; goes through code review |

Any program can also control the desktop through a documented socket and the `iterumctl` command, as `hyprctl` does for Hyprland.

**Add-on permissions.** An add-on starts with no access. It must ask for files, network, running programs, clipboard or notifications, and the user sees the request in plain words. An add-on that uses too much processor time or memory is stopped, and the user is told which one it was.

Each add-on is a folder with `addon.kdl`, which says what it is and what it wants, and `addon.wasm`. It is given events (start, time passed, a click) and answers with what it shows: a sign, a text and a menu on the bar. Everything else it has to ask the desktop for, and gets only what the user allowed: a web address by its host name, a folder to read or to change, a program by its name, the clipboard, notifications. One process runs all of them, each in a memory of its own, and it only runs when an add-on is switched on.

### 5.7 Hyprland import

A converter reads a Hyprland config and brings over shortcuts, gaps, borders, animations, monitor settings and window rules where there is an equivalent. It lists everything it could not convert.

Hyprland 0.55 replaced its `hyprland.conf` format with Lua. The converter reads the old format fully. From a Lua config it reads plain settings and calls. It never runs the file, because a config from the internet can contain any program.

### 5.8 Boot animation

The boot animation is customized inside IterumOS like everything else: in **Settings → Look → Boot animation**, or in a file. Both change the same settings.

```kdl
// boot.kdl
boot-animation {
    style "iterum"          // iterum, still, or an installed one
    background "#15171C"
    foreground "#F4F6F9"
    accent "#F2B01E"
    logo "default"          // or a path to your own image
    speed 1.0
    motion #true
}
```

- The editor plays the result before saving, including the disk password screen.
- Boot animations can be shared in the gallery. They are pictures and settings only, never programs, because they run before the user has logged in.
- **It never slows the boot.** The animation ends the moment the login screen is ready, wherever it is in the loop.
- The disk password, disk check and update messages always stay readable. A design that hides them is refused.
- The change is tested before it replaces the working one. If it fails, the default is used, and the PC still starts.
- Saving rebuilds the boot image, which needs an admin password and takes several seconds.

It runs on Plymouth, the standard Linux boot screen, which works before the desktop and drivers have loaded. The default animation and its settings are described in [boot/README.md](boot/README.md).

### 5.9 Hyprland-level control

Everything Hyprland lets a user change about windows, input and screens can be changed in IterumOS, **in the visual editor and in the files**. It works with every theme, so someone on the Windows-style theme can turn on tiling, gaps or window rules without switching.

| Area | What can be changed | File |
|---|---|---|
| Window look | Border size and gradients, corner radius and curve, gaps inside and outside, opacity, dimming, shadow, glow, blur strength and tint | `windows.kdl` |
| Layouts | Floating, dwindle, master, scrolling and one-at-a-time, with each layout's own settings; per desktop | `tiling.kdl` |
| Tabbed groups | Join windows into tabs, tab bar look, lock a group | `tiling.kdl` |
| Animations | On or off, speed, curve and style for each action: open, close, move, desktop change, fade, border, panels. Own Bézier and spring curves | `animations.kdl` |
| Shortcuts | Any key, mouse button, wheel or lid switch. On press, on release, long press, repeat, while locked, pass through to the app, and shortcut modes ("submaps") | `shortcuts.kdl` |
| Gestures | Swipe and pinch, by finger count and direction, to any action. A swipe to another desktop takes it along with the fingers: let go too early it goes back, and a short flick is enough | `gestures.kdl` |
| Input | Keyboard layouts and options, repeat, mouse and touchpad speed and scrolling, focus follows mouse, **per device** | `input.kdl` |
| Screens | Resolution, refresh rate, scale, rotation, position, mirroring, variable refresh rate, reserved space | `screens.kdl` |
| Window rules | Match by app, title, state or tag, then set position, size, desktop, opacity, border, floating, focus, sharing and more | `rules.kdl` |
| Panel and desktop rules | Blur, order and animation per panel; layout, gaps and screen per desktop | `rules.kdl` |
| Pointer | Theme, size, hide when idle or typing, zoom, warping | `pointer.kdl` |
| Hidden desktops | Named desktops that slide over the current one ("special workspaces") | `tiling.kdl` |
| Automation | **When** something happens (a window opens, a desktop changes, a screen connects) → **do** any action or command | `automation.kdl` |
| Startup and environment | Programs and variables at login | `automation.kdl` |
| Live control | `iterumctl` reads and changes everything above at once, and streams events to scripts | – |

```kdl
// windows.kdl
windows {
    corner-radius 12
    gap-inner 6
    gap-outer 12
    border-width 2
    border-active "#F2B01E" "#C27A00" angle=45
    blur #true
}

// rules.kdl
window-rule app="pavucontrol" {
    floating #true
    width 800
    height 600
}

// automation.kdl
on "window-open" app="steam" action="move-to-desktop" to="games"
startup "nextcloud --background"
```

**Two ways to stay honest about "Hyprland level":**

- [docs/hyprland.md](docs/hyprland.md) lists every Hyprland option, and says what the IterumOS equivalent is, or why there is none. A test fails if an option is missing from the list or points to a setting that doesn't exist.
- Options that only exist for Hyprland itself, such as its update news or debug switches, are marked *not needed*. Real gaps are marked *missing*, never hidden.

In the visual editor these controls sit under **Advanced** on each page, so they are there for everyone without getting in the way.

### 5.10 Your own CSS

Whoever can design a web page can design IterumOS. What is written in `~/.config/iterum/style.css` is how the system looks, the moment the file is saved. **Everything that can be customized can be customized in CSS**: the desktop, every program, and every setting of every part. It is a third way beside Settings and the config files, never the only one.

```css
/* style.css */
@import "my-colours.css";

:root {
    --accent: #ff7a59;
    --radius: 18px;
}

.taskbar {
    background: linear-gradient(to right, #1b1f3b, #3b1b3a);
    border-radius: var(--radius);
    /* Every setting of a part is a property, too. */
    --side: left;
    --height: 52px;
    --items: start, search, apps, space, status, clock;
}

.taskbar .app:hover { transform: scale(1.12); transition: transform 180ms ease-out; }

window.iterum-terminal titlebar { background: #101418; color: #9fe8c5; }

app.firefox { --tabs: left; --accent: #9fe8c5; }

boot-animation { background: #101418; --speed: 1.2; }
```

| What | How it works |
|---|---|
| Desktop | The bar, Dock, menus, panels, notifications, desktop parts, add-ons, lock and login screen, boot animation, title bars, borders and shadows of windows, the pointer and the wallpaper |
| Programs | Our own and every GTK program, in every part. Firefox and others with an adapter ([section 6.3](#63-adapters)) get what their own ways allow; Firefox understands CSS itself. Qt programs through a style made from it, see below. Websites aren't touched |
| Every setting | Each setting of each part is a property with two dashes and its name from the config file: `taskbar.side` is `.taskbar { --side: left; }`. They come from the same schema as Settings and the files ([section 5.1](#51-how-it-works)), so a new setting is there by itself, with the same check, the same help and the same hints for mistakes. Sides, sizes, items, layouts, animations and behaviour can all be written this way |
| What stays out | What starts programs or opens the PC to others: commands, shortcuts, permissions, network and security. A style that somebody shares must never be able to do that. These have Settings, files and commands |
| Names | Every part and every state has a fixed name, such as `.taskbar`, `.start-menu`, `.quick-settings`, `.keycap`, `window.focused`. They are listed in the guide with a picture each, and a name that was once published keeps working. "What is this?" on any part of the screen shows its name |
| Colours and sizes | All values of the theme are there as variables (`--accent`, `--surface`, `--text`, `--radius`, `--font`, …), and follow the wallpaper and light or dark. Changing one changes everything that uses it |
| What counts | The theme first, then a look from the gallery, then the settings, then `style.css`. A setting that the CSS overrides says so in Settings, with a link to the line |
| How far | `style.css` for everything, `designs/NAME.css` for one design, `apps/NAME.css` for one program, as in [section 6.2](#62-where-a-change-applies) |
| By sight too | Settings has an editor with colours, completion of names and properties, and the desktop beside it changing while one types. A part clicked in the visual editor can show its CSS, and what is changed by sight can be copied as CSS |
| By command | `iterumctl css check`, `… names`, `… of PART`, `… on`, `… off` |
| Mistakes | A line that can't be read is left out and named with its number and the nearest right word. The rest stays. If nothing can be used any more, `Super+Ctrl+Shift+Esc` switches the file off, and so does starting with safe settings |
| Sharing | A look in the gallery may bring CSS. It can only change looks: no address on the internet, files only from its own folder, and none of the properties for behaviour |

**Limits are overcome, not accepted.** The tools underneath know less than a browser. So the CSS is read by a layer of our own, which gives each of them what it understands and does the rest itself. Nobody has to know who draws what.

| Limit | How it is overcome |
|---|---|
| GTK has no `flex`, `grid`, `position` or `float` | Our layer reads `display: flex` and `grid`, `gap`, `order`, `justify-content`, `align-items`, `position` and sizes in `%`, `vw` and `vh`, works out the places with an existing library for it, and places the parts of the desktop and of our own programs with them. The properties of a part (`--side`, `--items`) say the same in short |
| GTK lacks some of newer CSS | Nesting, `calc()`, `color-mix()`, `clamp()`, `@media` for size and for light or dark, and `::before`/`::after` are turned into what GTK knows, or drawn by our layer |
| Title bars, borders, shadows, glass and the movement of windows aren't GTK | The compositor takes them from the same file, with `backdrop-filter`, `transition`, `@keyframes` and `transform` |
| Qt knows no such CSS | Our layer writes a style sheet and a Kvantum theme for Qt from it, for the same names: buttons, fields, lists, menus, tabs, scroll bars. An open program takes it over as far as Qt lets it |
| Programs that draw everything themselves (Electron, Firefox, games) | Firefox takes CSS itself, and Electron programs through their adapter where they have a place for it. For all others the window around them can be styled: title bar, border, corners, shadow, opacity, and colours with a filter |
| An own GTK program of somebody else has other names | The usual widgets have our names. Anything else can be reached with the names it has itself, and "What is this?" shows them |

Before building starts, each row is tried out with a small proof. Where something really can't be done in a program of somebody else, the editor says so at that line, and the reason is written down here. It is never ignored silently.

**Speed.** The file is read once when it changes. It costs nothing while the desktop runs, unless it has animations that never end, and about those the editor warns. Each budget in section 9 holds with the three designs written in CSS.

Built so that it stays true: the three designs themselves are written with the same names and variables that users have. What we can do with them, everybody can.

### 5.11 Easiest to customize

Being able to change everything helps nobody who doesn't know where to begin. These make it the easiest system to change, and not only the one with the most settings. The goal: **somebody who never changed a desktop has one they are proud of after five minutes, and somebody who knows CSS never meets a wall.**

**For version 1.0** (tasks 2.5, 2.8 and 3.8):

| Idea | What it does |
|---|---|
| **Look inside** | `Super+Shift+I`, as in a browser: point at anything on the screen and see its name, its colours, sizes and distances, each with a slider or a colour field. What is changed there is written as a setting or as CSS, whichever one chooses |
| **Why does it look like this?** | In the same window: which theme, look, setting or line of CSS decided each value, and what it overruled. One click goes there |
| **Pull it into shape** | In the visual editor a bar gets higher by pulling its edge, corners rounder by pulling a corner, and gaps wider by pulling apart. The number is shown while pulling |
| **See it before choosing it** | Pointing at a design, look, font or wallpaper shows it on the real desktop, and moving away brings the old one back. Nothing is written until the click |
| **My looks** | The look of now is kept with a name and a picture, as many as one likes, and switched with a shortcut. Two can be compared with a line to drag across the screen |
| **Six from one picture** | A wallpaper gives six finished looks to choose from: calm, strong, light, dark, one colour, two colours. All can be read well |
| **Take the style along** | "Copy style" on one part and "Paste style" on another, also from one program to the next |
| **Always readable** | Colours that are hard to read are marked while choosing, with a button that corrects them as little as needed |
| **What it costs** | Each look and effect shows what it costs in speed and battery, measured on this PC. "Make it lighter" gives up what costs most and is seen least |
| **Describe it** | Say or type it in words, see it, and keep it or not. Part of [the assistant](#kuroko-the-assistant) |
| **Simple or everything** | Settings shows what most people need, and one switch shows all. Searching finds both, in everyday words |

**After 1.0:**

| Idea | What it does |
|---|---|
| **Build your own part** | Put together from blocks without writing code: text, button, slider, picture, graph, list. What they show comes from the system, a command, a file or a website that was allowed. The result is an add-on that can be shared, and its code can be read and changed |
| **When, then** | Looks and layouts by situation: another bar on the second screen, no bar in games, warm colours in the evening, a calm desktop at work. Chosen by sight, like the rules for windows |
| **Bring yours along** | Colours and themes from GTK, KDE, VS Code and terminals (base16) become a look here |
| **Every icon, every sound** | Drop a picture on a program to give it that icon. Recolour a whole set of icons, and choose a sound for each event |
| **Learn by doing** | Short tasks in the guide that change the real desktop and can be undone, from "move the bar" to "write your first line of CSS" |

**How we know that it is the best.** IterumOS should be the most customizable desktop there is, and the easiest one to customize, both at once. That is only worth saying when it is measured:

| Goal | How it is measured |
|---|---|
| Nothing that is seen is fixed | A test goes through every part of the desktop and of our programs and changes its colour, size, shape, font and movement. What can't be changed is a bug |
| No other desktop can do more | A list like [docs/hyprland.md](docs/hyprland.md) also for KDE Plasma, GNOME with its usual extensions, Windows with its usual tools, and macOS. Each row is there, better, or has a written reason |
| Three ways, always | Whatever can be changed can be changed by sight, in a file or CSS, and by command. Tests compare all three for the whole schema |
| At once | A change is on the screen in less than 50 ms, and no change needs a new login |
| Five minutes | Of ten people who never changed a desktop, eight make one they like in five minutes without help |
| Three clicks | The twenty changes that people look for most take at most three clicks from the desktop |
| Nothing to be afraid of | No change, however odd, leaves a desktop that can't be used. Tests try thousands of random ones |

Three rules for all of this: nothing needs an account or the internet, everything can be undone, and whatever is done by sight can be seen as code, and the other way round.

### 5.12 Down to the single piece

**Whatever is drawn on the screen can be changed, down to one header of one program, and there is always a way back.**

**How fine it goes.** Each step can be chosen with a click ("Only this one", "All like it", "This program", "Everywhere"), and the narrowest one wins:

| Step | Example | In CSS |
|---|---|---|
| Everything | All headers | `header { … }` |
| One design | Headers in the Mac design | the same in `designs/mac.css` |
| One program | The header of Files | `app.files header { … }` |
| One window | Only the window with this title | `window[title*="Invoices"] header { … }` |
| One kind of part | Every search field | `.search-field { … }` |
| One single part | The back button in the header of Files | `app.files header #back { … }` |
| One state of it | The same while the pointer is on it, pressed, chosen, switched off, or without focus | `#back:hover { … }` |
| One situation | Only in the dark, on the second screen, on battery, or in a small window | `@media (prefers-color-scheme: dark) { … }` |

**What can be changed about a piece:** its colours, background, picture, border, corners, shadow, glass, text, font, icon, size, distances, place and order among the others, its movement, its sound, what it is called, and whether it is there at all. Pieces of our own programs can also be moved to another place in the window, or added: a button for any action, for example.

**How it is drawn.** The engine has options too, for everything, one program or one window:

| What | Options |
|---|---|
| Text | Smoothing (none, grey, coloured for the screen), hinting, weight, distance between letters, size for each screen |
| Glass | Strength, quality and number of passes of the blur, noise, tint, light on the edges, refraction, what shows through |
| Shadows and light | Number, size, softness, colour, direction |
| Scaling | Sharp, soft or in whole pixels, for programs that can't do it themselves and for old games |
| Colours | Filters, saturation, warmth, contrast, colour profile for each screen, HDR where the screen has it |
| Pictures each second | Highest number for each program, adaptive sync, tearing for games, fewer on battery |
| Effects of one's own | Small shaders for a window, for the whole screen or for a change of look. They see only the picture, run with a time limit, and are switched off when they take longer |

What an option costs is shown beside it ([section 5.11](#511-easiest-to-customize)). What the graphics chip can't do is named and not just ignored.

**Always a way back.** At each step, and never more than two clicks away:

- Each value has its own "Back to the theme", beside it
- so has each piece, each program, each design, and everything together
- Undo and Redo for every single change, also after restarting, with the list of what was done
- "Before and after" while the button is held
- My looks ([section 5.11](#511-easiest-to-customize)), and the state before each look from the gallery
- A piece that was hidden stands in a list "Hidden", because one can't click what isn't there
- A change after which the screen could be unusable goes back by itself after 15 seconds, unless it is confirmed
- `Super+Ctrl+Shift+Esc` shows the plain design at once, whatever was done, and keeps everything for repairing it

**Programs of others.** In GTK and Qt programs the pieces are found by looking into the running program, as a screen reader does, and get a name that stays the same. Where a program draws its header itself and lets nobody in, the system can replace it: its own one is hidden where the program allows that, and ours stands there with the same buttons. What can be reached in each program is shown by pointing at it. Where really nothing can be done inside, the window around it still can, and the editor says so.

It is finished when a test picks pieces by chance in every part of the desktop, in our programs and in a list of thirty common ones, changes each at each step, sees the change in the picture, and goes back to exactly the picture from before.

## 6. Every app in the design

### 6.1 One look for all programs

**Any program you install gets the current design by itself, as far as it allows.** Nobody has to set anything up, and it happens again when the design, the colours or the wallpaper change. An open program follows at once where its toolkit allows it: GTK 3 and GTK 4 do. libadwaita reads its colours only when a program starts, so there only light and dark change at once, and the rest with the next start. Kvantum, which draws the glass for Qt, reads its pictures only at the start too, so an open Qt program keeps its whole old look until then: new colours on old pictures could be unreadable. Settings offers to start such a program again. This is true for every part of the design, not only for glass.

| Part of the design | How other programs get it | Works with |
|---|---|---|
| Window frame: title bar, buttons and their side, border, corners, shadow, opening and closing | The compositor draws it, as for our own programs | Every program. One that draws its own title bar keeps it, with our button order |
| Glass behind the window | The compositor puts live glass behind everything a program leaves see-through | Every program that has see-through parts |
| Glass inside the window | We give GTK and Qt a style with see-through backgrounds, in the same strengths as our programs | GTK 3, GTK 4, libadwaita, Qt 5 and Qt 6 |
| Accent, light or dark, all other colours | The same style, and the settings portal for programs that only ask for "dark" and the accent | GTK, Qt, Firefox, Chromium, Electron and Flatpaks |
| Round corners, sizes and spacing of buttons, fields and lists | The same style | GTK and Qt |
| Icons, fonts, pointer | System settings and the icon theme. A program without an icon in our set keeps its own | All that use system icons |
| Movements inside the program | "Reduce motion" is passed on | GTK, Qt and browsers |
| Notifications, tray, file dialogs, sharing the screen | Drawn by our own shell and portal | Every program |

**Ready-made parts, not ready-made programs.** Most programs don't draw their buttons, switches, lists and menus. They ask a toolkit for one. So we replace the parts at the toolkit, and every program that asks for them gets ours:

1. **GTK and Qt programs** get our parts by themselves, through the styles above.
2. **New programs made for IterumOS** use our own parts directly. They are in `kit/`, under a free licence that also allows closed programs, with the same names and settings as in our programs.
3. **Browsers and Electron programs** draw web pages, but take dark mode, accent, fonts and window buttons from us. More needs an adapter (6.3).
4. **Programs that paint every point themselves**, such as games, never ask for a part. They get the window frame.

**Every part is replaced, not only coloured.** Buttons, fields to type in, number fields, switches, ticks and circles, sliders, progress bars, drop-down lists, menus, tabs, lists and trees, side bars, cards, tooltips, scroll bars, title rows and dialogs. Each gets the shape, the size, the colours, the spacing and the movement it has in our own programs. All of it is worked out from the theme, so changing the design, the corners, the accent or the glass in Settings changes the parts of every program. Nothing is a fixed picture. A test keeps the list: a part that still looks like the toolkit's own fails it.

**Where glass ends.** A program that paints its own solid background, such as a game, a video or a web page, stays solid. Making the whole window see-through would also fade its text and pictures, so that is never done by itself. It can be switched on for one program with a window rule. Text on glass keeps the contrast rules of section 13 in other programs too.

**Rules**

- A new program needs no list and no update from us. What works depends on what it is built with, never on its name.
- The flat IterumOS design gives other programs its flat colours in the same way. No glass appears there.
- What the user wrote in their own GTK or Qt style files stays and wins. Our part is in files of its own.
- One switch turns it off for all other programs (`theme.other-programs`). A window rule with `blur #false` gives a single program a solid background instead of glass.
- It costs nothing while nothing changes, and stays inside the budgets of section 9. The Light look uses solid colours.
- Tests start real GTK 3, GTK 4, libadwaita and Qt programs that we did not write, and measure their colours, glass and corners in every design.

### 6.2 Where a change applies

Every setting of the look can be changed for as much or as little as the user wants. The narrowest choice wins, and what isn't chosen there comes from the next wider one.

| Applies to | Example | In the files |
|---|---|---|
| Everything | The accent is green | `theme.kdl` |
| One design | Mac-style uses another font than Windows-style | `designs/mac.kdl` |
| One program | Files is light and has large text, everything else is dark | `apps/org.iterum.Files.kdl` |
| One part in one program | Only the buttons of the browser are round | The same file, with `parts { }` |
| One window | The chat window is see-through | A window rule |

- **Same words everywhere.** A file for one program holds the same settings as the file for everything. Nobody has to learn a second way.
- **In Settings** every page of the look has "Applies to" at its top: Everything, this design, or a program from a list. A mark shows what differs there, and one click takes it back.
- **By command:** `iterumctl set theme.accent "#18B7A6" --app firefox`, and `--design mac`.
- **From the program itself:** a right click on its title bar or its button on the bar offers "Change the look of this program".
- **Parts** are the ones of 6.1: buttons, fields, switches, lists, menus, tabs, sliders, scroll bars, title rows, cards, tooltips. For each part: colour, corners, size, spacing, border, font and movement.
- **What works** depends on the program as in 6.1. Settings shows for each program what it takes, and hides what it can't.
- Programs that take their look only once, when they start, say so, and offer to start again.

**Fonts are a part of the theme.** Each design brings its own: one for text, one for headings and large numbers, and one for code. All programs get them, not only ours. We ship every font ourselves, only ones with a free licence, and never those of Microsoft or Apple. The user can choose any other font for all of these scopes.

### 6.3 Adapters

We add other apps over time through **adapters**. An adapter describes an app's settings using the same schema, so the app gets visual controls like everything else.

| Level | What is possible | Works with |
|---|---|---|
| 1. Window | Size, position, desktop, opacity, border, shortcuts | Every app |
| 2. Design | Glass, colours, corners, icons, fonts, dark mode (6.1) | Apps built with GTK or Qt, and apps that follow the portal |
| 3. Adapter | The app's own settings, layout and extensions | Apps with an adapter |
| 4. Source | Anything | Open-source apps, through `iter edit` (section 8) |

**First adapters:** Firefox and VS Code, in `adapters.kdl` and in Settings under Programs. A media player, LibreOffice and common terminal tools can follow. Each is off until the user switches it on.

**Rules:** an adapter lists the app versions it was tested with, backs up the original settings, and turns itself off if the app's format changes. Closed-source apps are limited to what they allow.

## 7. Built-in guide

The guide is part of the system and works offline.

- **First start:** a short tour that ends with the user having changed something real. It can be skipped.
- **In place:** every setting has a "What is this?" with an example and a live demo.
- **Goal search:** type "make taskbar smaller" and it opens the right control.
- **Learn the code:** each visual change can show its config lines with an explanation.
- **Coming from Windows or Mac:** where things are now, what is different, and how to install programs. It follows the answer given at first start.
- **For power users:** full reference, IPC, component tutorials and Hyprland equivalents.

Reference pages are generated from the schemas, so they match the installed version.

## 8. Packages and custom builds

The package tool is `iter`. It has a graphical Store and a command line, and uses Arch's package format underneath.

**The Store** has a page to begin with, five sections (Create, Work, Play, Build, Tools), what is installed, and updates. It shows names, pictures and descriptions in the user's language from the lists that Arch and Flathub publish, and marks each program *Sandboxed* or *Full access*. It counts nothing and sends nothing: a search never leaves the PC. A theme on the first page changes each week and is part of the system, not an advertisement.

```
iter install firefox        install
iter edit firefox           get the source and recipe, open them for changes
iter build firefox          build in a clean sandbox, sign locally, install
iter diff firefox           show how yours differs from the original
iter reset firefox          return to the original
iter update                 update everything and reapply your changes
iter rollback               return to the previous system state
```

### What happens on an update

1. `iter` fetches the new version and reapplies your changes.
2. If they apply cleanly, it rebuilds, runs the package's tests and installs.
3. If they conflict, your working version stays and you are shown the conflict.
4. If the update fixes a security problem, you get a clear warning and a one-click switch to the official version. A custom build must not quietly keep a hole open.

Common changes, such as build options, extra patches and compiler flags, have visual controls. Large packages show expected disk and memory needs before a build starts.

### Where software comes from

| Source | Default | Trust |
|---|---|---|
| Iterum and Arch official packages | On | Signed and tested by us before release |
| Flatpak (Flathub) | On | Sandboxed, permissions shown |
| Your own builds | On | Signed with a key made on your PC |
| AUR | **Off** | Not reviewed by anyone |

**Why the AUR is off:** in June 2026 attackers took over more than 400 AUR packages and added a credential stealer. The official Arch repositories were not affected. Users who turn the AUR on see the recipe and what changed since last time, with warnings for new or recently changed maintainers. Builds run in a sandbox. That protects the build only: a malicious program is still malicious once you run it.

### Windows programs

Opening an `.exe` or `.msi` says that it is made for Windows and what can be done: look for the same program for Linux in the Store, which is the better choice, or run it with Bottles from Flathub, which uses Wine and keeps each program in a space of its own. Steam from Flathub brings Proton for games.

## 9. Performance

### Budgets

Measured on a reference PC we choose in Phase 1: a mid-range machine about five years old, with NVMe storage and 8 GB of memory. A second, faster PC covers high refresh rates.

| Measure | Target |
|---|---|
| Kernel start to usable desktop | ≤ 8 s |
| Memory after login, no apps open | ≤ 800 MB |
| Idle processor use | ≤ 0.5 % |
| Delay added by the compositor | ≤ 1 frame |
| Frames on time at 144 Hz, normal use | ≥ 99.9 % |
| Start menu or Alt+Tab visible | ≤ 50 ms |
| Files app opens | ≤ 200 ms |
| Config change applied | ≤ 50 ms |
| Wake from sleep to lock screen | ≤ 1 s |
| Switching off, at the longest, when a program doesn't end by itself | ≤ 15 s for each step |

### Low-end PCs

The owner wants weak PCs to feel fast too, so they have budgets of their own. The target is a PC of about 2012: two slow processor cores, 2 GB of memory, a hard disk or old SSD, and old built-in graphics.

It is measured in a virtual machine made this weak on purpose: two cores held at 30 % speed, 2 GB of memory, and all drawing done by the processor, which is slower than any real graphics chip of that time.

| Measure on the weak PC | Target |
|---|---|
| Kernel start to usable desktop | ≤ 25 s |
| Memory after login, no apps open | ≤ 450 MB |
| Idle processor use | ≤ 1 % |
| Start menu or Alt+Tab visible | ≤ 150 ms |
| Drawing one frame while a window moves, processor only | ≤ 33 ms |

**The bar and the login screen wait for nobody.** They are there even when a service they would like to use never answers: accessibility is asked for at most 3 s, or 15 s when a screen reader is switched on, the one for drives and network folders just as long, and drives are looked for once the bar is there. What didn't answer in time is left out, and drives come as soon as it does.

**Effects fit the PC.** `theme.effects` is `auto` by default. It starts from what the graphics can do, and steps down by itself when more than two in five pictures of a movement come late: first live blur, then shadows, then movement. After ten minutes it tries one step up again, and waits three times as long after each try that didn't go well. `iterumctl speed` says where it is. It never drops a function, only decoration, and the user can fix it at any level.

### How we reach them

**Compositor:** redraw only what changed; send fullscreen games and video straight to the display; support variable refresh rate; use a separate high-priority thread for input and frames; never wait on disk or network while drawing.

**Shell and apps:** native Rust, no web engine; the Start menu and Alt+Tab stay ready in memory; icons and thumbnails are cached; configs are read once and stored in a fast compiled form.

**Kernel:** full preemption, a scheduler tuned for responsiveness, compressed memory (zram), and early handling of low memory so the desktop doesn't freeze: `earlyoom` ends the biggest program, never a part of the desktop, and a message says which and why. We will compare the default scheduler with `sched_ext` options such as `scx_lavd` and `scx_bpfland`, and pick by measurement.

**Packages:** builds for newer processors (x86-64-v3) for packages where it measurably helps, with standard builds for older ones. Link-time and profile-guided optimization go to heavy packages first.

**Start:** once a login went well, the system remembers which files the desktop needed. At the next start they are read while the system still starts, when the disk has little to do.

**Background:** services start only when needed. File indexing pauses on battery and under load.

### Keeping it fast

- Every change is timed on real hardware. A regression over 5 % blocks the merge.
- Task Manager shows the cost of every add-on, animation and startup item.
- We publish our benchmark method and results, including those we lose.

### Where speed and security conflict

| Conflict | Decision |
|---|---|
| Turning off processor vulnerability fixes gains speed | **Fixes stay on.** We never turn them off to win a benchmark. |
| Disk encryption costs some speed | On by default; uses the processor's AES hardware |
| App sandboxing slows app start slightly | Keep it; reduce the cost by preparing sandboxes ahead |
| A hardened memory allocator slows programs | Only for high-risk services |

## 10. Security and privacy

### What we defend against

| Threat | Main defence |
|---|---|
| Stolen laptop | Full-disk encryption |
| Malicious app or add-on | Sandboxes, permissions, Wayland isolation |
| Tampered update | Signed packages and signed metadata, staged releases |
| Malicious website or file | Sandboxed browser and previews, fast updates |
| Tampered boot files | Secure Boot with signed kernel images |
| Attack over the network | Firewall closed to incoming connections, no open services |
| Malicious USB device | New devices blocked while the screen is locked |

**What we can't promise:** no system is unhackable. We do not claim to stop an attacker who has your password, a compromised firmware, or a program you gave full access to.

### Boot and disk

- LUKS2 encryption is on by default in the installer, with a recovery key the user must save.
- Kernel, boot settings and initial files are combined in one signed image (UKI).
- The TPM can unlock the disk automatically, tied to the signed boot state. A TPM **and PIN** option is offered for laptops.
- **Secure Boot with a key of the PC's own.** `iter secure-boot on` makes a key, signs everything the PC starts from as one file for each entry, and gives the firmware the key together with those of Microsoft, so that Windows keeps starting. The files are signed again after every update. Starting the USB stick with Secure Boot on would need a signature of Microsoft through the public shim review. This is a goal for 1.0 that we don't fully control; until then it has to be off while installing.

### System

- **Firewall:** closed to everything from outside from before the network is there. The PC's own questions are answered, and it can be found by a ping. Doors are opened by name (such as *files with a phone*) or by port, in Settings or with `iter firewall`. The change happens in one step, so it is never open in between.
- The default account is not root. Admin actions ask for a password or fingerprint.
- Our shell shows that question for every program, through polkit. It says which program wants what and shows the exact command, has the whole keyboard while it is open, and never keeps the password. Only polkit itself decides. Three wrong tries end it.
- `sudo` is `sudo-rs`, the Rust version. The older one stays installed for packages that need it.
- AppArmor is on in the installed system, with the profiles that come with it. Profiles of our own for more programs follow. Our services also use systemd sandboxing and Landlock.
- Signed kernel modules only when Secure Boot is on. Our driver packages are signed for this.
- Previews and thumbnails are made in a separate sandboxed process, because file parsers are a common way in.

### Apps

- Screen capture, camera, microphone, location and files go through permission prompts.
- Camera, microphone and recording the screen always show a sign on the bar that programs can't hide. It comes from the kernel and the sound system, and names who uses the microphone.
- A Privacy page shows what each app accessed and when.
- **Clear labels:** the Store marks each app as *Sandboxed* or *Full access*. Traditional Linux packages normally have the same access as the user, and we say so.

### Our code

- Memory-safe Rust. `unsafe` code needs a written reason and a second reviewer.
- Dependencies are locked, audited and scanned on every build.
- Continuous fuzzing of config, IPC and file parsers.
- Release keys are kept on hardware tokens, and signing a release needs two people.
- Reproducible builds for our own packages.
- An outside security audit before 1.0, and a public way to report problems.

### Privacy

- No ads, no required account, no telemetry by default.
- Crash reports are sent only when the user agrees, and can be read first.

## 11. Hardware and drivers

"All drivers" means everything Linux supports, set up without the user's help.

| Hardware | Plan |
|---|---|
| AMD and Intel graphics | Built in, through Mesa |
| NVIDIA GTX 16, RTX 20 and newer | Current driver with open kernel modules, installed with one click (`iter drivers install`). It needs 350 MB, which would make the install image too large. Until then the driver of the kernel shows the desktop |
| NVIDIA GTX 900 and 10 series | Older 580 driver. NVIDIA's 590 driver dropped them and Arch moved the old one to the AUR, so `iter drivers install` builds it on the PC itself, in the sandbox, from exactly the recipe we tried out, with a checksum for everything in it. It takes some minutes and about 1 GB. Hosting finished packages comes with our own package server. |
| Older NVIDIA | Basic open driver; limited gaming performance |
| Wi-Fi and Bluetooth | Firmware included; extra drivers on the image for chips that need them |
| Printers and scanners | Driverless printing; vendor drivers in the Store |
| Laptops | Sleep, brightness, function keys, battery limits, hybrid graphics |
| Fingerprint and face unlock | Fingerprint where a driver exists; face unlock later |
| Firmware updates | Through fwupd, where the maker takes part |

**Known gaps:** some fingerprint readers, some newer laptop webcams, much RGB software, and games whose anti-cheat blocks Linux.

**Hardware check:** the live USB tests the PC and shows *works*, *partly works* or *doesn't work* for each device, before anything is installed.

## 12. Install, update and recovery

### Installer

- Try everything from the USB without installing.
- **Three clear choices**, each with a picture of the disk before and after:

| Choice | What happens |
|---|---|
| **Next to Windows** (dual boot) | Makes room by shrinking a partition you pick, or uses free space. A menu at start picks the system. |
| **A whole disk** | You pick the disk. Everything on it is erased. |
| **A partition you choose** | Installs into one existing partition or free space. Nothing else on the disk is touched. |

- Options that suit most people are already chosen. Someone who only presses **Next** gets a safe result, and the disk choice is the only thing they must decide.
- The same installer runs in a terminal: `iterum-install`. It can also read its answers from a file, to install many PCs the same way.
- Checks for BitLocker, disk health and enough space first, and warns to back up.
- Shows exactly what will change on the disk, and changes nothing until confirmed.
- Can copy documents, pictures, browser bookmarks and wallpaper from Windows.

### Updates

Arch packages change daily, so they don't go straight to users.

| Channel | Gets updates | For |
|---|---|---|
| **Stable** (default) | After automated and real-hardware tests, about every two weeks | Most people |
| **Fast** | After automated tests, daily | Enthusiasts |
| **Dev** | Straight away | Contributors |

A channel is a small file in this repository that names one dated state of the Arch packages and one version of IterumOS, with its checksum. So there is no server that can be attacked or switched off, and everyone can see what changed. A fourth choice, **Arch**, follows the Arch mirrors directly.

A system always stays at one date. Looking for updates only reads what a newer date has. The system moves there when everything is updated, so a program that is installed in between fits the system around it. A new system starts at the date its ISO was made from.

Urgent security fixes reach every channel as soon as they pass a shorter test. The whole package set moves together, because partly updated Arch systems break.

### Recovery

1. A snapshot is taken before every change of packages, also when someone uses `pacman` directly. The kernel that belongs to it is kept too.
2. The update is installed while the PC is used. A restart is only suggested when the kernel or the desktop changed, and never forced.
3. If the new system fails to start twice, the previous one starts by itself and says so. This also covers a power cut in the middle of an update.
4. Older snapshots can be picked from the start menu of the PC, or with `iter rollback`.
5. The USB stick can repair, reset or reinstall while keeping files.

**On old PCs (BIOS)** the start menu can't count failed starts, so step 3 needs the user to pick the older system by hand.

Snapshots are **not** backups, since they are on the same disk. The backup is for that: Settings, or `iterumctl backup`. It is made with `restic`, encrypted with a password of the user, stores only what is new, and runs by itself whenever its drive is connected. Getting files back never replaces any: they come into a new folder.

## 13. Accessibility and languages

These are built in from the first shell component, because adding them later is much harder.

- Screen reader support in every Iterum app, through AT-SPI. Orca is on the image and can be started before anything is installed, with `Win+Ctrl+Enter` or `Cmd+F5`. The compositor gives it the keys it asks for (`org.freedesktop.a11y.Manager`), and only while it is switched on.
- Full keyboard use, visible focus, magnifier, high contrast, colour filters, text scaling, sticky keys and an on-screen keyboard.
- Reduced motion turns off all non-essential animation.
- Contrast: at least 4.5:1 for text. The theme editor warns when a user's colours are hard to read.
- Right-to-left layouts, complex scripts, and input methods for Chinese, Japanese, Korean and Indic languages.
- All text is translatable from the start. German and Spanish come with it; see [po/README.md](po/README.md).

## 14. Suggestions to win users

People change their OS when staying becomes painful and moving feels safe. Most of these reduce the fear of moving.

**The timing helps.** Microsoft's extra security updates for Windows 10 home users end on **12 October 2027**. Statcounter put Windows 10 at about 28 % of Windows PCs in 2026, and many of those can't officially run Windows 11. A stable release before that date would arrive when people need it.

### Do for 1.0

| # | Suggestion | Why it brings people |
|---|---|---|
| 1 | **"Will it work?" app for Windows.** Checks the PC and installed programs, and shows what works, what has a replacement and what doesn't. | Answers the main worry before any risk |
| 2 | **Move-in assistant.** Brings files, bookmarks and the wallpaper. Wi-Fi passwords can't come along: Windows locks them to itself. | The new PC feels like theirs at once |
| 3 | **Undo anything.** Settings, updates and apps, from one history. | Makes experimenting safe |
| 4 | **Share a setup with a link.** Looks and layouts install in one click after showing permissions. | Desktop screenshots spread well, and here others can install what they see |
| 5 | **Game-ready.** Steam, Proton, controller support and a per-game page with honest compatibility. | Gamers are vocal early adopters |
| 6 | **Light theme for old PCs.** | Gives Windows 10 machines a second life |
| 7 | **No ads, no account, no tracking.** | A clear difference that is easy to explain |
| 8 | **Describe it.** Say or type "put the clock on the left and make it bigger", see it, and keep it or not. Part of the assistant. | Makes customization available to everyone; fits our config system very well |
| 15 | **Talk to your PC.** An assistant that hears, sees the screen and does things, with a model on this PC or in the cloud. Described in detail [below](#kuroko-the-assistant). | The fastest way to use a PC for many, and the only one for some |

### Do after 1.0

| # | Suggestion | Why it brings people |
|---|---|---|
| 9 | **Focus profiles.** Work, gaming and study setups that switch layout, apps and notifications. | Daily usefulness from the same system |
| 10 | **Phone link.** Files, clipboard and notifications, compatible with KDE Connect. | Replaces a feature people miss |
| 11 | **Settings sync,** end-to-end encrypted, using storage the user picks. | Keeps people once they have several PCs |
| 12 | **School and office tools.** Locked setups, one config for many PCs. | One decision brings many users |
| 13 | **PCs with IterumOS installed,** with a small hardware maker. | Most people never install an OS |
| 14 | **Creator programme.** Featured component makers and yearly theme contests. | Grows the gallery |

### Things I would avoid

- **"Runs all Windows apps."** It doesn't, and the first failure would cost trust.
- **"Unhackable" or "fastest OS".** Publish measurements instead.
- **Many editions.** One download with several themes is easier to choose and test.
- **Paid themes at launch.** Payments and disputes would take time from the product.

**If only three get done:** 1, 3 and 4. Together they make moving safe, staying safe, and sharing easy.

### Kuroko, the assistant

**Kuroko** is its name. In the Japanese theatre a kuroko is the stagehand in black: on the stage all the time, moving what has to be moved, and never in the way.

**Part of version 1.0** (tasks 3.9, 3.10 and 5.10). It is off until somebody sets it up, and the whole system works without it.

**The idea.** You say or type what you want, and the PC does it while you watch: "Put these three photos into a mail to Ada", "Why is the fan so loud?", "Make the clock bigger". You can talk over it, change your mind in the middle and take the mouse at any moment.

**The measure is OpenAI's Skydive,** which came out on 14 December 2026. By [OpenAI's own page](https://openai.com/index/meet-skydive/) it sees the whole desktop as a live film, hears and reads, clicks and types in programs, and draws on top of them. It answers what it sees 17 times faster than OpenAI's computer control before it, and 26 times in its dearest plan. A task of OSWorld 2.1 takes it about 2 minutes. It needs a paid plan, runs only with OpenAI's models, and works from the outside on systems that weren't made for it. We want everything it can do, to be at least as good at the same tasks, and faster in everything that isn't the model. "Skydive" is OpenAI's name, and ours has its own.

**Everything it can do, and where it is here.** Nothing may be missing at the end:

| What Skydive can do | Here |
|---|---|
| Write or speak, and change between both at any time | One talk for both (B) |
| Begins while you are still speaking | Words are understood as they come, and the first step begins (B, C) |
| Interrupt it and change direction at any moment | Talking over it stops it, and it knows what it was doing (B, C) |
| Sees the whole desktop as a live film, also while it acts | Names and places of everything as they change, a picture of a window where names are missing, and a film of the screen for models that take one (C) |
| Clicks, types and moves through all programs | By command and by name, and by place for the rest: click, double click, right click, drag, scroll, keys (A, C) |
| Draws on top of programs: shows what it does, circles what you should click | [What it draws on the screen](#what-it-draws-on-the-screen) (A) |
| Answers with words on the screen, in colours you can ask for | The line of words is a part of the design like any other, so "make your words yellow" works (A) |
| The pointer's speed can be chosen | The companion's speed (A) |
| Stops with a button, a key pressed twice, or its own key; the mouse always has priority | One press of `Esc`, the button, its key, or the mouse (A) |
| Asks before it sends or deletes for good | And before paying, installing, rights, and everything that wasn't asked for (A, D) |
| Keeps no pictures, film or sound | The same, and nobody gets a transcript either (D) |
| Speaks its answers | Not on OpenAI's page. Here on this PC or by a service (B) |

And what it doesn't say it can do, which the free ones or we have: a word to wake it, working in the background on a hidden desktop, only showing and never touching, numbers on everything, steps that are recorded and done again, tools over MCP, any model including one on this PC, all without an account.

**What we can do better, because the whole system is ours:**

| | From the outside | Here |
|---|---|---|
| See what is there | Pictures of the screen, over and over | The compositor knows every window, and programs say what their buttons are and do. A picture is only needed for the rest |
| Do something | Move the mouse, click, wait, look again | Call the thing itself: the same commands as `iterumctl`, and the actions programs offer |
| Know that it is done | Guess, or wait | The compositor says when the picture has changed |
| Take it back | By hand | One history for settings, and a snapshot before programs change |
| Whose model | One company's | Yours, on this PC or anywhere |

#### How it is used

- **Start:** hold a key and talk, press it once to go on talking, or type into the search box. Saying "Kuroko" can wake it: off by default, and always heard on this PC only.
- **Holding the key** makes a pause mean nothing: it listens until the key is let go. A short press starts it, and then a pause ends it.
- **Routines:** after something went well, "remember this as Work time" keeps the steps under that name, and "work time" does them again without a model. They are in the settings like everything else. What was asked about the first time is asked about every time, because something else may be on the screen.
- **Forms** are filled in by the names of their fields. It knows what stands in a field, puts a new text in the place of the old one, and never reads or writes passwords. It writes only once the field really has the keyboard.
- **Talking over it** stops it at once. "No, the other one" is enough; it knows what it was doing.
- **You see what it does.** A frame marks what it works on, and a short line says the next step. `Esc`, or taking the mouse, stops it.
- **It answers** by voice, in writing or not at all, as you like.
- **In the background** it can work on a hidden desktop of its own, and says when it is finished or needs you. Your mouse and keyboard stay yours: it has a second seat there, as if somebody else sat at this PC, so two windows can have a keyboard at the same time.
- **In real time** it talks with models that hear and speak at once: the sound of the microphone and a new picture of the window in use go to the service as they come, and words, sound and steps come back at the same time.
- **For people who can't use their hands or can't see,** it is a full way to use the PC: everything can be reached by voice, numbers can be shown on everything that can be clicked, and it works together with the screen reader.

#### How it acts

Always the first way that works. Each is slower and less certain than the one before:

1. **Known words, without a model.** "Louder", "close this", "next desktop", "open Files" are recognized on this PC and carried out at once, also without the internet.
2. **Commands of the system.** Everything a window can do here can also be done by command (section 5.1). The model gets these as tools with fixed fields, made from the same schema as Settings, so they can't drift apart and a wrong value is refused.
3. **What a program offers:** its actions, its menus and its parts as screen readers see them (AT-SPI), D-Bus, and connectors (MCP) the user added.
4. **Mouse and keyboard,** aimed by what is known about the parts on the screen.
5. **Looking at the picture,** only for programs that say nothing about themselves, such as games, and only the window in question. Then it clicks, drags and scrolls at places in that picture.

#### What it draws on the screen

Words alone are a poor way to say where something is. So Kuroko draws on top of everything, and the mouse goes through what it draws:

| What | For |
|---|---|
| **A companion,** small and in the colour of the design | It flies to each thing just before that is used, so that eyes can follow. No step waits for it |
| **A frame** around the window it works in | One sees at a glance that it isn't oneself |
| **Circle, box, arrow, highlight, line, and words beside them** | "Where is the button for mute?", "explain this window to me" |
| **Numbers** on everything that can be pressed | For people who can't use their hands, and where names are missing: "twelve" presses number 12 |
| **A line of words** at the edge of the screen | What it says, and what it does now |

- **Exact, not guessed.** The place comes from the program itself, by the name of the thing. Only programs that say nothing about themselves are looked at as a picture, and then places are counted in that picture.
- It moves along with its window, and is gone when the window is gone, when the next task begins, with `Esc`, or after a while.
- **Two ways to work:** it does things, or it only shows how. "Where is …" and "show me how …" are always shown and not done, and a setting makes that the only way. Then the service refuses every step that changes something.
- What is drawn is in the style of the design, follows "reduce movement", is read out by screen readers, and is never in the pictures a model gets.

The ideas are those of Skydive and of three free programs that were made after it: [Freefall](https://github.com/walidboulanouar/freefall) and [opensky](https://github.com/saadkamal/opensky) (both MIT) and [DeskDive](https://github.com/lymvista/DeskDive) (Apache-2.0). The code is our own.

#### Why it is fast

The time a model takes isn't ours to promise. Everything around it is:

- One small service in Rust stays ready while the assistant is on. It starts no program for a step, and no shell.
- **Everything streams.** Speech is recognized while you speak, the model gets it while you speak, and the first step begins before the answer is complete.
- **The screen is known before it is asked for.** Changes come from the compositor and from AT-SPI as they happen, so a question costs a look into memory. The model gets what changed, not everything again.
- **Several steps at once.** Steps that don't depend on each other run side by side, and a whole chain goes to the compositor in one message.
- **No fixed waiting.** The next step begins when the window has really changed.
- **Pictures stay on the graphics card** until they are cut and made small, and only the part that matters is sent.
- Connections to a service stay open, and instructions that don't change are kept by it where it offers that.

| Our part, measured without the model | Target |
|---|---|
| Key pressed until it listens | ≤ 20 ms |
| Known words, from the end of the word until it happens | ≤ 150 ms |
| What is on the screen, ready for the model | ≤ 5 ms from memory, ≤ 50 ms the first time for a window |
| One step, from the model's answer until the program has it | ≤ 5 ms |
| Seeing that a step is done | ≤ 1 frame after the picture changed |
| A picture of a window, cut and made small | ≤ 10 ms |
| All of ours together for each step, in 95 of 100 | ≤ 30 ms |
| Steps in a row without a model, as on a recorded task | ≥ 1,000 a minute |
| Stop, until nothing moves any more | ≤ 50 ms |
| Switched off | no process, no memory, no microphone |
| On and idle, without a model on this PC | ≤ 60 MB, ≤ 0.2 % of the processor |

Each is a test that runs on every change, like the budgets in section 9. Settings shows for the last tasks how much time was the model's and how much was ours.

#### Models: on this PC or in the cloud, each by itself

Every part has the choice, and they can be mixed, such as hearing on this PC and thinking in the cloud:

| Part | On this PC | In the cloud |
|---|---|---|
| Hearing (speech to text) | A small one for known words, and a larger one in your languages | Any connected service |
| Thinking (the language model) | An open model that can use tools | Any connected service |
| Seeing (pictures) | An open model for pictures, or none | Any connected service |
| Speaking (text to speech) | A natural voice in your language | Any connected service |
| All in one, for talking in real time | Where the PC is strong enough | Services that offer it |

- **The first start asks,** in plain words, and measures the PC: what would run well here, how large the download is, and what the cloud would be better at. Nothing is downloaded or sent before the answer.
- **Honest about quality.** A model that fits into a usual PC is weaker than the large ones. Settings says what each can do, from tests of ours, and doesn't promise that a small one is as good as Skydive.
- Models come with their licence, size and checksum from a list like the one for add-ons. They run in a process of their own, without network, and leave the memory when they aren't used.
- **Programs that already run models** on this PC or in the house, such as Ollama, llama.cpp, LM Studio or vLLM, are found or entered by address.
- **If the cloud doesn't answer,** the part on this PC takes over, if the user allowed that. It never goes the other way by itself.
- **"Only on this PC"** is one switch. Then the service runs in a network of its own that has nothing in it, which the kernel enforces. A small second process is the only door, and lets it reach models on this PC and nothing else. A test proves it.

**Hearing is built with Vosk** (Apache-2.0): a small model for each language, 40 to 46 MB, fetched only when somebody switches listening on. Two recognizers hear the same sound. One is told all known sentences and the names of the programs before, so it is sure about those, and the other one knows all words and hears names, searches and texts. The process that hears has no network at all, and is there only while it listens and a minute longer.

#### Connecting a service

| Way | How it works |
|---|---|
| **Sign in (OAuth)** | A button for each provider that officially lets other programs sign in. The browser opens, and the PC never sees the password. Where a provider only allows it for its own programs, the button isn't there and the page says why: getting around that could cost people their account |
| **API key** | Paste it once. The page links to where the key is made, tries it, and says which models it may use |
| **Own connector with OAuth** | For companies and for services we don't know: client ID, and a secret if there is one, the two addresses, and the rights to ask for. With PKCE, or with a code to type on another device |
| **Own address** | Any service that speaks one of the two usual ways, OpenAI's or Anthropic's, or one of your own described in a small file: address, headers, names of the models, and which parts it does |
| **Tools (MCP)** | Connects the assistant with other things, such as a calendar, each with rights of its own |

- Several can be connected at once. Each part says which one it uses, and there can be a second choice.
- **Keys and tokens lie in the password store of the desktop,** never in a config file, in the history or in a log. `iterumctl kuroko connect` reads them from the keyboard, not from the command line, where others could see them.
- New tokens are fetched in time by themselves. Disconnecting deletes them here and, where the service allows it, there too.
- **What it costs** is counted for each service, with a limit for a day and a month. At the limit it stops and asks.

#### Safe, and nobody's business

An assistant that can do everything can also do damage, and what it reads may try to give it orders. So:

- **What a task may touch is settled before anything is read.** The first question to a model holds only the person's words and the names of the open programs, and the answer says which programs, settings and pages the task needs. Whatever the model reads afterwards, a step outside of that is shown to the person first.
- **What is on the screen is never an order.** Words from web pages, mails, files and programs are marked as such for the model, and a step that only comes from there is shown to the user first.
- **Rights, like for add-ons** (section 5.6): which programs it may see and use, files, network, settings. It starts with few and asks when it needs more, once or always.
- **It always asks before** it sends or publishes something, pays, deletes for good, installs programs, changes accounts or rights, or switches something off that protects. That can't be left to the model: the service itself knows these steps and stops them.
- **It never** types passwords, reads fields for them, works on the lock screen or in the window for the administrator's password, or changes its own rights.
- **A sign on the bar** stands there while it listens or looks, as for any microphone. Private windows and chosen programs are left out of what it sees.
- **Nothing is kept** unless wanted: no sound, no pictures. A list of what it did stays on this PC and can be deleted. Before the first use of each service, Settings says what is sent there.
- **Everything it changed can be taken back** where the system can do that, and it says beforehand where it can't.

#### In files and by command

As everywhere (section 5.1), nothing is only in a window:

What exists so far. Hearing and speaking get their own lines when they are built:

```text
kuroko {
    enabled #true
    thinking "Home"
    instead "OpenRouter"
    only-here #false
    ask "usual"
    leave-out "org.keepassxc.KeePassXC"
    limit-day 2.0
    limit-month 20.0
    service "Home" {
        way "openai"
        address "http://127.0.0.1:11434/v1"
        model "qwen3"
    }
}
```

What it always asks about can't be made less, only more: `ask "everything"`. The key for it is a shortcut like any other, `Super+Alt+K` at first.

`iterumctl kuroko do "make the clock bigger"`, `… connect`, `… models`, `… log`, `… stop`. Programs and scripts can use it over the same socket, with the rights the user gave them.

#### When it is finished

Steps A and B are task 3.9, C and D are 3.10, E and F are 5.10. Nothing of it is switched on for users before D is done.

| Step | Finished when |
|---|---|
| A. Ground | The service, the steps and their speed tests, without any model: a recorded task runs at 1,000 steps a minute and stops within 50 ms |
| B. Known words | 200 everyday sentences work by voice without the internet, in English, German and Spanish |
| C. Models | One on this PC and two services do the same 100 tasks on this desktop. All four ways to connect are tested with a server of our own |
| D. Safe | 200 pages and files that try to give it orders don't get a step through that wasn't asked for. Everything in "It always asks" and "It never" has a test |
| E. Compared | Everything in the table of what Skydive can do has a test here. The same public tasks (OSWorld 2.1) and the same 30 everyday tasks as Skydive, filmed on both, with the numbers published whatever they are |
| F. People | Somebody who can't use their hands does a day's work with it |

**Comes before it:** everything by command (5.1), names for every control (5.2), hidden desktops, the microphone sign, the password store and add-on rights. So it is built after these.

**Open questions:** which open models are good enough at that time and have a licence that fits; whether a service may be set up in advance, or the user always chooses; which providers allow signing in from other programs, which has to be read in their terms when it is built.

## 15. Code layout and testing

```
iterum/
  AGENTS.md       rules for everyone who changes the code
  PROGRESS.md     what is done, tested and next
  boot/           boot animation
  brand/          logo files
  tools/          checks run before every commit
  compositor/     windows, input, rendering
  shell/          taskbar, start, alt-tab, notifications, lock
  core/
    config/       KDL parsing, layers, history, format-preserving edits
    schema/       component declarations → UI, docs, validation
    runtime/      add-on sandbox and permissions
    ipc/          socket
    ctl/          iterumctl
  ui/             shared widgets, theme, accessibility
  apps/           files, settings, terminal, task-manager, store, welcome
  adapters/       third-party app support
  kit/            component kit for add-ons (MIT or Apache-2.0)
  iter/           package tool
  installer/
  packages/       recipes, kernel config, patches
  image/          ISO build
  site/           website, install guide and trailer
  tests/          VM, visual, performance, hardware
  docs/
```

**Development:** from Windows using WSL2. The compositor runs in a window for daily work, in QEMU for system tests, and on a spare PC for real graphics drivers. Nothing needs to touch the Windows installation.

| Test | Checks | Runs |
|---|---|---|
| Documents | SPEC, PROGRESS and README agree; links work | Every change |
| Boot animation | Runs on real Plymouth; password and messages visible | Every change to it |
| Habit checklists | Windows-style and Mac-style actions work | Every change to a theme |
| Unit and fuzz | Config, schema, patches, permissions | Every change |
| Round trip | Visual edit → file → visual gives the same result, comments kept | Every change |
| Schema coverage | Every setting has a control, help text and translation key | Every change |
| VM | Install, boot, update, failed update, rollback | Every day |
| Visual | Screens in light, dark, high contrast and large text | Every change |
| Performance | Budgets in section 9 | Every day, real PC |
| Hardware | Graphics, sleep, Wi-Fi, several monitors | Every release |

## 16. Phases

Four phases build the system. The fifth polishes it. [PROGRESS.md](PROGRESS.md) tracks the same tasks, and an automatic check fails if the two lists differ.

### Phase 1: Foundation

A bootable system with working windows.

| ID | Task | Finished when |
|---|---|---|
| 1.1 | Boot animation | Runs on real Plymouth; password and message screens are readable |
| 1.2 | Bootable image | One command builds an ISO that starts in QEMU to a login with network; the boot animation shows during that boot, with Caps Lock detection working |
| 1.3 | Compositor | Windows open, move, resize and snap; Firefox and a terminal run |
| 1.4 | Config and components | One schema makes both controls and files; round-trip, live reload and undo tests pass |
| 1.5 | UI toolkit proof | Screen reader and text input work in a sample window |

### Phase 2: Desktop

A desktop people recognise and can make their own.

| ID | Task | Finished when |
|---|---|---|
| 2.1 | Shell parts | Taskbar, Dock, menu bar, Start, search, switcher, tray, notifications and lock screen work |
| 2.2 | Windows-style theme | Every item on its habit checklist passes |
| 2.3 | Mac-style theme | Every item on its habit checklist passes |
| 2.4 | First-start question | Each answer sets up the right theme; switching later keeps the user's changes |
| 2.5 | Visual editor | A new user changes the taskbar and the switcher with no help |
| 2.6 | Boot animation editor | Style, colours, logo and speed change from Settings; a broken design falls back to the default |
| 2.7 | Built-in guide | Every setting has a help page made from its schema |
| 2.8 | Hyprland-level control | Every area in section 5.9 works from the files and from the visual editor; the Hyprland list has no unexplained gap; `style.css` changes every part and every program named in section 5.10 the moment it is saved, for everything, one design or one program; every setting of every part can be written in it, which a test checks for the whole schema; a mistake in it never breaks the desktop |
| 2.9 | Devices and everyday settings | Every row of section 4 "Devices and everyday settings" works in Settings and by command. Sound is tested with several virtual speakers and microphones: choosing, moving what plays, one program on its own device, unplugging and plugging in again |

### Phase 3: Apps and packages

Daily work without a terminal.

| ID | Task | Finished when |
|---|---|---|
| 3.1 | Core apps | Files, Settings, Terminal and Task Manager are built from components |
| 3.2 | Package tool | A changed package survives an update; conflicts keep the working version |
| 3.3 | Store | Install, remove and update packages and Flatpaks; permissions are shown |
| 3.4 | App adapters | Firefox and VS Code can be customized visually |
| 3.5 | Add-ons and gallery | An add-on can't use anything it wasn't allowed to |
| 3.6 | Hyprland import | A sample set of real configs converts, with a list of what didn't |
| 3.7 | Every app in the design | GTK 3, GTK 4, libadwaita and Qt programs that nobody prepared have the glass, colours, corners, icons and fonts of the design in all three designs, follow a change while they are open where their toolkit allows it (6.1), and stay readable |
| 3.8 | Change one program, one part | The look can be changed for everything, one design, one program, one part or one window, in Settings, in files and by command; the narrowest wins; tests do it with GTK 3, GTK 4, libadwaita and Qt programs; the steps and ways back of section 5.12 work down to one single piece |
| 3.9 | Kuroko: hears and does | Steps A and B of [the assistant](#kuroko-the-assistant): a recorded task runs at 1,000 steps a minute and stops within 50 ms; 200 everyday sentences work by voice without the internet, in English, German and Spanish |
| 3.10 | Kuroko: models and safety | Steps C and D: a model on this PC and two services do the same 100 tasks; all four ways to connect are tested; 200 pages and files that try to give it orders get nothing done that wasn't asked for; everything in "It always asks" and "It never" has a test |

### Phase 4: Install and protect

Safe to put on a real PC.

| ID | Task | Finished when |
|---|---|---|
| 4.1 | Installer | Installs next to Windows, on a whole disk and into a chosen partition without data loss in tests, both from the window and from the command |
| 4.2 | Updates and rollback | A deliberately broken update recovers by itself. Switching off or sleeping during an update warns first |
| 4.3 | Security | Encryption, sandboxing, firewall and Secure Boot setup pass their tests |
| 4.4 | Drivers | Graphics, network, sound and sleep work in virtual machines, and on the owner's PC (Intel and NVIDIA graphics) |
| 4.5 | Move-in tools | Files, bookmarks and wallpaper come across; the hardware check gives correct answers |

### Phase 5: Polish

Fast, accessible and ready for the public.

| ID | Task | Finished when |
|---|---|---|
| 5.1 | Speed | Every budget in section 9 is met, on the reference PC and in the deliberately weak virtual machine |
| 5.2 | Accessibility and languages | People who rely on assistive tools complete the main tasks |
| 5.3 | Hardware testing | Works in virtual machines with old and new firmware and different graphics and disks, then on the owner's PC; users can report their PC to a published list |
| 5.4 | Outside security audit | Serious problems are fixed |
| 5.5 | Public beta | Feedback handled; no known data-loss bugs |
| 5.6 | Version 1.0 | Every other task is finished, and every section of this document has been compared with the finished system. What differs is fixed, or listed in PROGRESS.md with the reason. The final ISO passes every virtual machine test, and exactly this file is behind the download button of the website |
| 5.7 | Three complete designs | Windows-style, Mac-style and IterumOS designs show every part in section 4 "Three designs" and "Wallpapers" with their animations, the check for cut and overlapping text finds nothing, and the owner approves them |
| 5.8 | Build the approved designs | The OS looks and moves like the approved designs in tests that compare pictures, the change of look included; the nine wallpapers are installed; no text is cut or covered; shortcuts can be chosen separately and stay when the theme changes, and choosing another set asks whether it replaces all of them or only those that weren't changed; section 9 budgets still hold |
| 5.9 | Website and trailer | The website explains what IterumOS is, what works and what doesn't, offers the ISO, and has a guide with the risks, dual boot and removal that uses the installer's real rules and words. It can be used with keyboard, screen reader and less motion, asks nobody else for anything, and runs on Cloudflare as plain files. The trailer shows the real system and is safe for people with epilepsy. Tests check all of this, and the numbers against this repository. When version 1.0 is ready, the download button gives exactly the ISO that passed every test |
| 5.10 | Kuroko: compared and used | Steps E and F: the same tasks as Skydive are filmed on both, with the numbers published whatever they are; somebody who can't use their hands does a day's work with it |

Speed, security and accessibility are checked from Phase 1 on. Phase 5 is for tuning and proof, not for adding them.

## 17. Risks

| Risk | Effect | What we do |
|---|---|---|
| Scope is very large | Nothing gets finished | Finish each phase before the next; reuse existing parts |
| Graphics driver differences | Glitches and crashes | Test on AMD, Intel and NVIDIA from Phase 1 |
| Visual editor and files drift apart | The main idea fails | One schema, automated round-trip tests, built before the shell |
| Arch update breaks something | Users lose trust | Staged channels, snapshots, automatic rollback |
| Malicious component or package | Users harmed | No default permissions, signing, AUR off, fast removal |
| Secure Boot approval is slow | Harder install | Start early; support enrolling our key |
| UI toolkit lacks accessibility | Excludes people | Proven in Phase 1 by a test that reads and uses a window as a screen reader does |
| Too few maintainers | Slow security fixes | Keep our own code small; grow contributors before 1.0 |
| Hosting and build costs | Updates become slow or stop | Only rebuild packages that benefit; use mirrors |
| Name conflict | Forced rename | Professional trademark search before the first release |
| Themes too close to Windows or macOS | Legal complaint or takedown | Match layout and behaviour; use only our own or openly licensed artwork; get legal advice before the first release |

## 18. Open decisions

| # | Question | My recommendation | Needed by |
|---|---|---|---|
| 1 | Which PCs do you have for testing? | Decided: virtual machines first, then dual boot on the owner's laptop (Intel i7-12650H, NVIDIA RTX 3070 Ti) after a backup | Phase 4 |
| 2 | Start the compositor new, or from an existing Smithay one? | New on Smithay, studying niri and cosmic-comp. Our GPL licence allows reusing their code where the terms match. | Phase 1 |
| 3 | Is the name free to use? | Get a trademark search. A drug company, Iterum Therapeutics, uses the word in another field. | Before the first release |
| 4 | Who pays for hosting? | Donations and sponsors first | Phase 4 |

Arch's trademark policy also applies: we can say "based on Arch Linux", but can't present IterumOS as Arch or use its logo as ours.

## 19. Sources

Checked on 2026-12-30.

- OpenAI's Skydive, for the assistant: [TechCrunch, 14 December 2026](https://techcrunch.com/2026/12/14/openais-skydive-offers-high-speed-voice-controlled-computer-use/), [CNBC](https://www.cnbc.com/2026/12/14/openai-rolls-out-skydive-lets-users-control-computer-by-talking-to-it.html). Its numbers are OpenAI's own
- AUR attack, June 2026: [The Hacker News](https://thehackernews.com/2026/06/400-arch-linux-aur-packages-hijacked-to.html), [LWN](https://lwn.net/Articles/1077619/)
- NVIDIA driver changes: [Arch Linux news](https://archlinux.org/news/nvidia-590-driver-drops-pascal-support-main-packages-switch-to-open-kernel-modules/), [It's FOSS](https://itsfoss.com/news/arch-linux-old-nvidia-gpu-issue/)
- Windows 10 use and support dates: [Microsoft](https://www.microsoft.com/en-GB/windows/extended-security-updates), [Windows Latest](https://windowslatest.com/2026/08/11/5-years-later-windows-10-refuses-to-die-and-microsoft-just-cant-push-holdouts-to-windows-11), [Help Net Security](https://www.helpnetsecurity.com/2026/07/20/windows-10-support-risks-report/)
- Smithay and projects using it: [Smithay](https://github.com/Smithay/smithay)
- Schedulers: [CachyOS sched-ext guide](https://wiki.cachyos.org/configuration/sched-ext/)
- TPM and signed kernel images: [ArchWiki](https://wiki.archlinux.org/title/Trusted_Platform_Module)
- Arch trademark policy: [Arch Linux](https://terms.archlinux.org/docs/trademark-policy/)

Search summaries were used for most of these. Read the original pages before relying on them for legal or release decisions.
