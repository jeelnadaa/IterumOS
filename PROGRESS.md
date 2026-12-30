# Progress

**4 of 30 tasks done** · Current phase: 1 · Updated: 2026-12-31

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
| 1.3 | Compositor | In progress | Windows open, move, resize, snap, tile and switch. 120 checks with keys and mouse pass, Firefox included. Not yet run on a real screen. |
| 1.4 | Config and components | Done | One schema makes the files, the controls, the command and the help. 3,200 random edits keep comments and undo exactly. A change in a file shows in an open window in about 20 ms. See [core/README.md](core/README.md). |
| 1.5 | UI toolkit proof | Done | GTK 4 chosen over iced after testing both. The test uses Settings as a screen reader does: every control has a name and help, and five scripts can be typed. **Not tested:** the Orca screen reader itself, moved to 5.2. See [ui/README.md](ui/README.md). |

### Phase 2: Desktop

| ID | Task | Status | Tests and notes |
|---|---|---|---|
| 2.1 | Shell parts | Not started | – |
| 2.2 | Windows-style theme | Not started | – |
| 2.3 | Mac-style theme | Not started | – |
| 2.4 | First-start question | Not started | – |
| 2.5 | Visual editor | Not started | – |
| 2.6 | Boot animation editor | Not started | – |
| 2.7 | Built-in guide | Not started | – |
| 2.8 | Hyprland-level control | Not started | – |

### Phase 3: Apps and packages

| ID | Task | Status | Tests and notes |
|---|---|---|---|
| 3.1 | Core apps | Not started | – |
| 3.2 | Package tool | Not started | – |
| 3.3 | Store | Not started | – |
| 3.4 | App adapters | Not started | – |
| 3.5 | Add-ons and gallery | Not started | – |
| 3.6 | Hyprland import | Not started | – |

### Phase 4: Install and protect

| ID | Task | Status | Tests and notes |
|---|---|---|---|
| 4.1 | Installer | Not started | – |
| 4.2 | Updates and rollback | Not started | – |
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

## Log

Newest first.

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
