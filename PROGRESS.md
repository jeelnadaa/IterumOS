# Progress

**5 of 33 tasks done** · Current phase: 1 · Updated: 2026-12-31

The tasks come from [SPEC.md, section 16](SPEC.md#16-phases). "Done" means finished, tested and documented, as [AGENTS.md](AGENTS.md) requires.

## Now

- **Working on:** 1.3 Compositor
- **Next:** 2.1 Shell parts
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
| 2.2 | Windows-style theme | Not started | – |
| 2.3 | Mac-style theme | Not started | – |
| 2.4 | First-start question | In progress | Asks Windows or Mac and applies it; tested |
| 2.5 | Visual editor | Not started | – |
| 2.6 | Boot animation editor | Not started | – |
| 2.7 | Built-in guide | Not started | – |
| 2.8 | Hyprland-level control | Not started | – |
| 2.9 | Devices and everyday settings | In progress | Sound works in quick settings and as `iterumctl sound`: choosing speakers and microphones, one program on its own device, several at once, and pausing when a headset is unplugged. Tested with software devices. Not tested: real sound cards, Bluetooth. Open: the page in Settings, remembering several at once, hiding devices, noise removal, and every other row of the list. |

### Phase 3: Apps and packages

| ID | Task | Status | Tests and notes |
|---|---|---|---|
| 3.1 | Core apps | In progress | Files, Terminal and Task Manager work; 55 checks with keys and mouse pass, and 12 tests for copying and moving without losing data. |
| 3.2 | Package tool | In progress | `iter` installs, removes, searches, updates and builds changed packages. Its rules are tested; building in the sandbox isn't yet. |
| 3.3 | Store | Not started | – |
| 3.4 | App adapters | Not started | – |
| 3.5 | Add-ons and gallery | Not started | – |
| 3.6 | Hyprland import | Not started | – |

### Phase 4: Install and protect

| ID | Task | Status | Tests and notes |
|---|---|---|---|
| 4.1 | Installer | In progress | The command `iterum-install` is written; its disk planning is tested with 20,000 random disks. Installing in virtual machines is being tested. The window is missing. |
| 4.2 | Updates and rollback | In progress | Snapshots before every change and going back by itself are written; the test in a virtual machine is written |
| 4.3 | Security | Not started | – |
| 4.4 | Drivers | Not started | – |
| 4.5 | Move-in tools | Not started | – |

### Phase 5: Polish

| ID | Task | Status | Tests and notes |
|---|---|---|---|
| 5.1 | Speed | Not started | – |
| 5.2 | Accessibility and languages | Not started | – |
| 5.3 | Hardware testing | Not started | – |
| 5.4 | Outside security audit | Not started | – |
| 5.5 | Public beta | Not started | – |
| 5.6 | Version 1.0 | Not started | – |
| 5.7 | Three complete designs | Done | In `design/prototype/`, checked by `design/check/`. Approved by the owner on 2026-12-31. |
| 5.8 | Build the approved designs | In progress | Unfinished, on the branch `wip-designs`: the nine wallpapers as files, colours taken from the wallpaper, and the glass, flat and plain look for every program. Unit tests pass; the tests with windows were not run on it. Open: everything else in SPEC "Three designs". |

## Log

Newest first.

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
