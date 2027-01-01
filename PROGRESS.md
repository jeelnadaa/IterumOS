# Progress

**8 of 35 tasks done** · Current phase: 2 · Updated: 2027-01-01

The tasks come from [SPEC.md, section 16](SPEC.md#16-phases). "Done" means finished, tested and documented, as [AGENTS.md](AGENTS.md) requires.

## Now

- **Working on:** all virtual machine tests on a new ISO
- **Next:** what they find, then 5.1 Speed
- **Choices made without the owner:** see [DECISIONS.md](DECISIONS.md)

## Tasks

### Phase 1: Foundation

| ID | Task | Status | Tests and notes |
|---|---|---|---|
| 1.1 | Boot animation | Done | Runs on real Plymouth in a virtual display on every push. A real start and Caps Lock are covered by 1.2. See [boot/README.md](boot/README.md). |
| 1.2 | Bootable image | Done | Starts with new and old firmware in QEMU, 30 checks. Caps Lock detection works on a real start. **Not tested:** a physical PC. See [image/README.md](image/README.md). |
| 1.3 | Compositor | In progress | Windows open, move, resize, snap, tile and switch. 120 checks with keys and mouse pass, Firefox included. Starts by itself in a virtual machine on virtual display hardware; the window tests there are being repeated. |
| 1.4 | Config and components | Done | One schema makes the files, the controls, the command and the help. 3,200 random edits keep comments and undo exactly. A change in a file shows in an open window in about 20 ms. See [core/README.md](core/README.md). |
| 1.5 | UI toolkit proof | Done | GTK 4 chosen over iced after testing both. The test uses Settings as a screen reader does: every control has a name and help, and five scripts can be typed. **Not tested:** the Orca screen reader itself, moved to 5.2. See [ui/README.md](ui/README.md). |

### Phase 2: Desktop

| ID | Task | Status | Tests and notes |
|---|---|---|---|
| 2.1 | Shell parts | In progress | Taskbar, Dock, menu bar, menus, notifications, tray, clipboard history and screenshots and the lock screen pass 133 checks with keys, mouse and a screen reader. The right password is checked in a virtual machine. |
| 2.2 | Windows-style theme | Done | Every shortcut on its habit checklist, a double click on the title and dragging to the edge are done with real keys and mouse on every push: `tests/desktop/test_habits.py`, 32 checks. How it looks is part of 5.8. |
| 2.3 | Mac-style theme | Done | Every shortcut on its habit checklist works with the key beside the space bar as `Cmd`, and the first button on the left closes: `tests/desktop/test_habits.py`, 20 checks. `Space` in Files is in `test_apps.py`. How it looks is part of 5.8. |
| 2.4 | First-start question | In progress | Asks Windows or Mac and applies it; tested |
| 2.5 | Visual editor | In progress | A right click on the desktop, then **Change the desktop**: every part gets a frame, a click shows its settings beside it, and everything can be taken back at once. What isn't on the screen stands in a row at the top. Tested with mouse and keys. **Open:** dragging parts from a gallery, and a new user trying it. |
| 2.6 | Boot animation editor | In progress | Settings plays it with every change, also with the question for the disk password, and Use it or `iter boot-animation apply` puts it in place; when that fails the usual one comes back. The own logo works. **Not tested** yet: on a real start in the virtual machine. |
| 2.7 | Built-in guide | In progress | `iterum-guide`: pages for people from Windows, a Mac and Linux, everyday things, all shortcuts of this PC, and a page for every part with each setting, made from its schema. Tests follow every link and read every example. Every setting has "What is this?" with its lines for a file and a button that shows another value for three seconds. After the first start a short tour waits until each thing was really done and ends with a real change; `iterumctl do tour` starts it again. |
| 2.8 | Hyprland-level control | In progress | [docs/hyprland.md](docs/hyprland.md) lists all 410 options of Hyprland 0.54.3 and 0.57.2 and what each is here; tests check that every setting named there exists. Not all areas of SPEC 5.9 are checked in the visual editor yet. |
| 2.9 | Devices and everyday settings | In progress | Settings has pages for people (`iter people`), printers (`iterumctl printers`, tested with the real CUPS and a printer in software, not with a real one), Bluetooth (`iterumctl bluetooth`), time zone and language (`iter language`), and standard programs (`iterumctl standard`). Bluetooth is tested with a stand-in for BlueZ, **not** with real devices. Sound works in quick settings and as `iterumctl sound`: choosing speakers and microphones, one program on its own device, several at once, and pausing when a headset is unplugged. Tested with software devices. Not tested: real sound cards, Bluetooth. The page in Settings, what stays after a new login, hidden devices and noise removal are tested too. Sticks connect by themselves, and Settings has a page Storage (`iterumctl drives`, `iter clean`); that is **not tested** yet in a virtual machine. Several screens can be arranged by dragging, with the arrow keys or `iterumctl screens`, and each can be switched off; tested with a second screen that exists only in software, **not** with a real one. The screenshot tools make videos too, with sound (`iterumctl record`); the test records and looks at the video. Scanners have a program of their own (`simple-scan`), untested. A sign on the bar shows when the microphone or a camera is used. Cameras, the hotspot, other name servers, metered networks and a code to share the Wi-Fi are in Settings and commands, tested with stand-ins; Wi-Fi with made-up radios in a virtual machine is written. **Open:** devices one by one, sharing, and what a child may use. The backup (`iterumctl backup`, Settings) is encrypted, runs by itself when its drive is connected, and gets files back; tested with the real restic. |

### Phase 3: Apps and packages

| ID | Task | Status | Tests and notes |
|---|---|---|---|
| 3.1 | Core apps | In progress | Files, Terminal and Task Manager work; 55 checks with keys and mouse pass, and 12 tests for copying and moving without losing data. |
| 3.2 | Package tool | In progress | `iter` installs, removes, searches, updates and builds changed packages. Its rules are tested; building in the sandbox isn't yet. |
| 3.3 | Store | In progress | Finds, installs, updates and removes programs of Arch and Flathub, with names and pictures in the user's language, and shows their rights. Tested with stand-ins for the package tools. **Not tested** yet: really installing, and Flathub. |
| 3.4 | App adapters | In progress | Firefox and VS Code have pages in Settings under Programs, and `adapters.kdl`: where the tabs are, compact, the colours of the design, menus, first page and more. The files as the user had them come back when it is switched off. The test starts the real Firefox 162. VS Code is tested by its file only, **not** with the program. |
| 3.5 | Add-ons and gallery | In progress | Add-ons for the bar run in a sandbox and can do only what the user allowed: `iterumctl addons`, Settings, and a [kit](kit/README.md) with three examples. Tests try to break out by other folders, links, other servers, endless loops and all the memory. The one place with `unsafe` in the kit still needs a second reviewer, as AGENTS.md asks. **Open:** a gallery that gets add-ons from the internet, and add-ons on the desktop itself. |
| 3.6 | Hyprland import | Done | `iterumctl import-hyprland` converts both formats, `hyprland.conf` and `hyprland.lua` (which it never runs), and lists what didn't. Also at the first start. The two samples Hyprland ships give 91 and 93 entries. 40 real configs from the internet (9,188 lines) all became valid ones, with 689 notes about what has no equivalent. |
| 3.7 | Every app in the design | In progress | GTK 3, GTK 4, libadwaita and Qt 6 programs have the glass, accent, icons, fonts, corners and window buttons of all three designs, in front and behind other windows. Open GTK programs follow every change. **Open:** an open libadwaita program takes a new accent only after it starts again, and an open Qt program keeps its whole old look until then: Kvantum reads its pictures only at the start, and new colours on old pictures could be unreadable. |
| 3.8 | Change one program, one part | In progress | Works for everything, one design and one program (`iterumctl set --app NAME`, `--design NAME`, "Applies to" in Settings, files in `apps/` and `designs/`), for single parts (`parts.kdl`) and for one window (window rules). Settings offers to start an open program again. Tested on screen with GTK 3, GTK 4, libadwaita and Qt 6. **Open:** movement of single parts, and Settings doesn't hide what a program can't take. |

### Phase 4: Install and protect

| ID | Task | Status | Tests and notes |
|---|---|---|---|
| 4.1 | Installer | In progress | Command and window are written. Disk planning is tested with 20,000 random disks. In virtual machines, whole disk (27 checks), chosen partition (22), next to Windows (23) and an old PC (17) pass. The window test found a fault in the first field, which is fixed but not tested in a virtual machine again. |
| 4.2 | Updates and rollback | In progress | A broken update goes back by itself after two failed starts, tested in a virtual machine (17 of 19 checks; the other two looked before the disk was there, which is corrected and has to run again) From the USB stick, `iterum-install repair` makes a system start again, goes back to an earlier state or opens a console inside, also with a button in the installer; the test for it is written. **Open:** resetting the system while keeping the files. |
| 4.3 | Security | In progress | A firewall that lets nothing in, with doors in Settings and by `iter firewall`; a test tries to get in from a second network on a virtual cable. The window that asks for the administrator's password, for every program that uses polkit. Tested with a stand-in for polkit; **not tested** yet with the real one. `iter secure-boot on` signs the system with a key of the PC's own; written, and **not tested** yet in a virtual machine with a firmware that checks. |
| 4.4 | Drivers | In progress | `iter drivers` and a page in Settings say what is in the PC and which driver it uses, and install NVIDIA's own one. The image has the Vulkan and video drivers for Intel and AMD. `iter firmware` renews the firmware through fwupd, tested only with a sample of its answers. Tested with a made-up PC. **Not tested:** a real NVIDIA card. **Open:** the older 580 driver for the GTX 900 and 10 series. |
| 4.5 | Move-in tools | In progress | Settings and `iterumctl move-in` bring files, bookmarks and the wallpaper from Windows, a Mac or Linux on a connected drive. They only read there and never replace anything here. Wi-Fi passwords of Windows can't be read. Before it installs, the installer says what in the PC won't work at once. |

### Phase 5: Polish

| ID | Task | Status | Tests and notes |
|---|---|---|---|
| 5.1 | Speed | Not started | – |
| 5.2 | Accessibility and languages | In progress | Every control has a name for screen readers, all of it works with the keyboard, and there are a magnifier, high contrast, less movement, text size, sticky keys, a keyboard on the screen, and filters for people who see colours differently. Tests use the desktop the way a screen reader does. Orca is on the image, with a switch and a shortcut (`Win+Ctrl+Enter`), and hears its keys the agreed way; tested with a stand-in that uses the same library. German is complete, and Spanish has all programs and menus; both were written by an AI and not yet read by somebody who grew up with them. **Open:** Orca itself with sound, a keyboard on the screen at the login, titles and help of the settings in Spanish, and more languages. |
| 5.3 | Hardware testing | Not started | – |
| 5.4 | Outside security audit | Not started | – |
| 5.5 | Public beta | Not started | – |
| 5.6 | Version 1.0 | Not started | – |
| 5.7 | Three complete designs | Done | In `design/prototype/`, checked by `design/check/`. Approved by the owner on 2026-12-31. |
| 5.8 | Build the approved designs | In progress | Every screen stands beside its twin in the prototype in all three designs, and `tests/desktop/test_pictures.py` compares 27 scenes by itself: 0.5 to 10.5 % of the screen differ, against 68 to 92 % for the wrong design. What stays different, and why, is in [design/DIFFERENCES.md](design/DIFFERENCES.md). **Open:** the change of look isn't compared with the prototype, and the budgets of section 9 have to be measured again. |

## Log

Newest first.

- **2026-12-31:** Rebuilt the panels and the four programs after the prototype. Found on the way: every change of the look waited 0.65 s too long, for a picture in a size that no screen had any more.
- **2027-01-01:** Sixth run of all virtual machine tests, on `194f7e0`. Complete: the window (11), a whole disk (45), beside Windows (32), an old PC (27), the desktop for the first time (157), updates (26, now also installing a program before the first update), two graphics cards (16), Wi-Fi (13). No black picture between the start animation and the desktop any more. Not complete: one partition 31 of 32 (AppArmor noted that `fusermount3` was refused two rights, which its authors intend), Secure Boot 9 of 10 (a program was installed before the network was there; `iter` waits for it now), ISO 27 of 28. That last one had been hidden: one part of the ISO test broke off without a line of its own, in earlier runs too, because it still waited for the text login that the desktop has replaced.
- **2027-01-01:** Fifth run of all virtual machine tests, on `70bcaa7`, for the first time with the fully compressed ISO (2,075,000,832 bytes; GitHub takes up to 2 GiB). Complete: the window (11), a whole disk with repair from the stick (45), beside Windows (32), one partition (32), an old PC (27), updates (24), two graphics cards (16), Wi-Fi (13), and speed on the usual PC (5), the weak PC (5, 447 MB of 450) and installed (5.5 s; the very first start after installing takes 8.5 s). Not complete: desktop 153 of 155, ISO 25 of 27, Secure Boot 9 of 10. Found: a fresh system had no package server until its first look for updates, so nothing could be installed; that look also moved the system to a newer date without updating it, and a program installed then would not have fitted the rest. A screen that is set up showed one black picture, made by Smithay when it isn't given one. The login screen could show a dark picture before it had drawn itself. All corrected; the next run has to confirm it. The test for minimizing was wrong: it left it to the load of the PC whether there is movement at all.
- **2027-01-01:** Fourth run of all virtual machine tests, on `0de9154`. Complete: the window (11), beside Windows (32), updates (24), two graphics cards (16), the usual PC's speed (5) and an installed system's start: **5.6 s** (limit 8). Secure Boot starts for the first time with a key of the PC's own. Wi-Fi 11 of 12. Found: on a fresh system nothing could be installed by name, not even the NVIDIA driver, because it had no list of packages; the answer of a console could end up in front of the disk password; a crashed lock screen left its picture standing; a wrong Wi-Fi password was answered with "Timeout". All corrected. The weak PC takes 454 MB (450, **missed**).
- **2027-01-01:** Third run of all virtual machine tests, on `5116eb8`. Installing with the window passes completely (11). Updates 24, two graphics cards 16, desktop 154 of 155, beside Windows 30 of 31, one partition 30 of 31, old PC 25 of 26. Found: AppArmor, on for the first time, kept the service that finds printers from its settings; the screen was black between the start animation and the desktop; Secure Boot asked a program for its version in a way it doesn't know; joining a Wi-Fi closed the hotspot on a PC with two cards. All corrected, to be shown by the next run.
- **2027-01-01:** Second run of all virtual machine tests, on an ISO of `661a1aa`. Updates 24 of 24, two graphics cards 16 of 16. Installing with the window, on a whole encrypted disk, beside Windows, into one partition and on an old PC all worked; what failed there was that an **installed system had no firewall, no printing and no watch over the memory**, because the stick switches services on while it starts. Fixed, and every such test now looks at each service. Also found: the hotspot lacked a program, Secure Boot two, the chosen style didn't come along. All of it has to pass on the next ISO.
- **2027-01-01:** First speed measurement in virtual machines without a graphics chip. Usual PC: 569 MB (limit 800), 0.17 % at rest (0.5), Start menu 25 ms (50), one picture 2.6 ms (16), start 10.7 s from the stick (8, **missed**). Weak PC: start 15.8 s (25), 0.05 % (1), menu 35 ms (150), one picture 3.1 ms (33), memory 476 MB (450, **missed**).
- **2027-01-01:** First run of all virtual machine tests on an ISO with everything new. Updates (24 checks), one partition (22), USB sticks (12) and two graphics cards (16) pass. Found and fixed: on the second graphics card pictures were shown before they were finished, with black holes; the first question could be there without having the keyboard; locking let everything be used until the lock program was up; "restore" in Files gave up when the trash was slow. Several tests looked before things were there, which is corrected. Those of the installer window, the whole disk, the desktop and an old PC have to run again.
- **2027-01-01:** Faults found by the tests on GitHub's slow machines and fixed: a change of a settings file while a program was starting got lost for good; "Start again" waited half a minute when the old program was still ending; the first screen could never be switched off, and one that was off kept its place, so that windows could get lost on it; changing the volume put the balance back in the middle.
- **2027-01-01:** Printing without drivers. Wallpapers are scaled twenty times faster, so a slow PC changes its look in one go. All of it is new on the ISO.
- **2026-12-31:** There was no firewall, although the spec promises one. There is now: closed, with doors to open in Settings.
- **2026-12-31:** Hyprland: every option compared, and a converter for both formats of its config.
- **2026-12-31:** The guide, and the boot animation in the user's own colours with a preview in Settings.
- **2026-12-31:** Fixed: after a menu was closed with a key, the first movement of the pointer was lost, and the next click could land in the old place.
- **2026-12-31:** Bluetooth: finding, pairing with a number to compare or to type, connecting, battery, renaming and forgetting. Time zone and language in Settings.
- **2026-12-31:** The Store, the window for the administrator's password, and the choice of standard programs. A PC that forbids `bwrap` still starts programs with a look of their own, only without it.
- **2026-12-31:** Finished wallpapers are kept in `~/.cache/iterum/wallpapers`, and the light or dark counterpart is made in advance. Before, a slow PC showed the new bar up to two seconds before the new wallpaper. The emoji picker is a glass panel in the middle.
- **2026-12-31:** A test compares the OS with photographs of the approved designs. It found Start and Search of the Mac design standing too low; corrected. Windows can be put at an exact place: `iterumctl do move 240,120`.
- **2026-12-31:** Fixed: letters typed right after opening the Start menu could get lost on a slow PC, and Enter pressed very quickly opened nothing. New test `quick_typing` on one processor core.
- **2026-12-31:** Weather on the bar and the desktop, from Open-Meteo, off until a place is chosen.
- **2026-12-31:** Plan change: every change of the look says where it applies: everywhere, one design, one program, one part or one window. Fonts are a part of the theme. New task 3.8 and SPEC section 6.2.
- **2026-12-31:** Plan change: every program, also one installed later, gets the current design by itself wherever it can: glass, colours, corners, icons and fonts. New task 3.7 and SPEC section 6.1.
- **2026-12-31:** The owner found that the OS doesn't look like the approved designs. Side by side, 22 parts differ. They are now listed, and the rule is 1:1.
- **2026-12-31:** Built the base of the approved designs into the OS (5.8). An install next to Windows that seemed to hang now and then was the test's own helper giving up; the system itself had started each time.
- **2026-12-31:** Plan change: low-end PCs get speed budgets of their own (SPEC section 9), tested in a deliberately weak virtual machine. Effects adapt to the PC.
- **2026-12-31:** Plan change: three complete designs (Windows-style, Mac-style, and one of our own) are drawn and approved by the owner before they are built, tasks 5.7 and 5.8. Shortcuts become a separate choice.
- **2026-12-31:** Plan change: the IterumOS design is built from the logo, with flat colours from the wallpaper instead of glow and glass. Changing the look is animated, differently in each design. Nine own wallpapers, cool, warm and instruments. Text must fit at every window size, and a check measures it.
- **2026-12-31:** The owner approved the designs, so 5.8 can start. Plan change: new task 2.9 for devices and everyday settings, first of all choosing any speaker and microphone.
- **2026-12-31:** The compositor runs (1.3). Windows overlap and keep their size in the Windows-style and Mac-style themes, and each theme has its own animations, as the owner asked.
- **2026-12-31:** Finished config and components (1.4) and the toolkit proof (1.5). Settings and `iterumctl` can change everything that is declared. Plan change: GTK 4 instead of iced, because iced windows were invisible to screen readers.
- **2026-12-31:** Finished the bootable image (1.2). One command builds it, and it starts to a login with network in virtual machines. Testing found two open network ports, now closed.
- **2026-12-31:** Plan change: everything possible in a window must also be possible by command, including the installer. The installer offers dual boot, a whole disk or one partition. Hardware testing now means virtual machines first, then the owner's PC, instead of 10 PCs.
- **2026-12-31:** Plan change: full Hyprland-level control, visually and in files, is now task 2.8 with its own section in the spec (5.9). Removed the separate config service from the design.
- **2026-12-30:** Fixed a timing fault in the boot animation test. It recorded for a fixed time that could run out before the animation finished, so it failed on a slow machine. The animation itself was fine.
- **2026-12-30:** Chose the licences: GPL-3.0-or-later for the OS, MIT or Apache-2.0 for the add-on kit.
- **2026-12-30:** Finished the boot animation (1.1). Found that Plymouth's `hide-message` does nothing, even in its own themes, so IterumOS sends an empty message instead.
- **2026-12-30:** Changed the plan to five phases. Added the Windows-style and Mac-style themes, the first-start question, the boot animation, the project rules and the document check.
- **2026-12-30:** Wrote the first spec and designed the logo.
