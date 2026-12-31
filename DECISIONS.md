# Decisions made while building

The owner asked for work to continue without waiting for answers. This is every question that came up, what was chosen, and how to change it. Newest last.

| # | Question | Chosen | Why | How to change it |
|---|---|---|---|---|
| 1 | Which Arch packages do we build from? | One dated snapshot, in [image/snapshot](image/snapshot), for both the build tools and the ISO | The same input gives the same result, and programs never meet different libraries than they were built with | Change the date, rebuild, run all tests |
| 2 | What does "Hyprland level" mean exactly? | Every option in Hyprland's own documentation is listed and answered ([SPEC 5.9](SPEC.md#59-hyprland-level-control)) | A list can be tested, a feeling can't | Edit section 5.9 |
| 3 | Do we need a separate config service? | No, a shared library | One process less to start, wait for or crash | Add one later without changing the file format |
| 4 | How do we make sure windows and commands can do the same? | One library per job, used by both, and a test that compares the two lists | Otherwise one side slowly falls behind | [SPEC section 2](SPEC.md#2-principles) |
| 5 | Which UI toolkit? | GTK 4 from Rust, not iced | The spec said a prototype decides. The same window was built in both. iced 0.14 did not appear to screen readers at all. GTK 4 exposed every control with its name. | Repeat the test when iced supports AT-SPI |
| 6 | Interface font and icons? | Inter and Papirus for the Windows-style and Mac-style designs, Atkinson Hyperlegible Next for the IterumOS design | Inter is readable at small sizes and close in shape to what people know. Atkinson is the typeface of the brand. Arch has only its older version, so ours comes from a fixed version of Google's font collection. | `font` and `icons` in the theme settings |
| 7 | How do older X11 programs run? | Through xwayland-satellite, as a separate program | Built in, a mistake in it could crash the desktop. niri uses it too, so it is proven. | Smithay can also do it inside the compositor |
| 8 | What draws the blur behind panels? | One blurred copy of the wallpaper, made once | It costs nothing while things move. The real picture behind a panel isn't blurred, only the wallpaper. | A live blur can be added later as an option |
| 9 | Copy other compositors or write our own? | Our own, on Smithay, after studying its example (MIT licence) and how niri starts xwayland-satellite | Our desktops, snapping and tabs work differently | – |
| 10 | Is the shell part of the compositor? | No, a separate program that is started again if it ends | A fault in a menu must never close the user's windows | – |
| 11 | What starts the desktop? | greetd, which logs the live user in directly. Installed systems will ask for the password. | Small, and written in Rust | `/etc/greetd/config.toml` |
| 12 | Where is the clipboard history kept? | Only in memory, 50 entries, without anything a password manager marks | A file could leak what was copied | – |
| 13 | When are the owner's three new designs made? | In the polish phase, as the owner asked, drawn and approved before anything is built | The parts must exist and work before they are redrawn | Tasks 5.7 and 5.8 |
| 14 | Which programs for pictures, PDF, video, music and text? | Loupe, Papers, Showtime, Decibels and GNOME Text Editor | They are small, GTK 4 like our own, and two are written in Rust. Our own would take months and be worse. | Any other program, with **Open with** |
| 15 | Why our own folder list and not GTK's? | GTK 4.20's stops noticing new files after a temporary file comes and goes | Every browser download does that | Remove `apps/files/src/folder.rs` once GTK is fixed |
| 16 | When are updates installed? | While the PC is used, with a snapshot before, and not only at restart | Applying them at restart makes people wait and doesn't make them safer: the snapshot and the automatic way back do that | SPEC section 12 |
| 17 | Where do updates come from? | A file in this repository names a tested date of the Arch archive and an IterumOS release with its checksum | No server to run, pay for or attack | `channels/` |
| 18 | How is IterumOS signed? | Not yet. The checksum comes from the GitHub repository over HTTPS. | A signing key must belong to the owner and stay off this PC. This is an open point for 1.0. | Make a key, then set `SigLevel` for the package |
| 19 | Boot loader? | systemd-boot on new PCs, Limine on old ones | systemd-boot counts failed starts and lists Windows by itself. It doesn't exist for BIOS. | – |
| 20 | Encrypt by default? | Yes, with a recovery key on screen that has to be confirmed | The spec asks for it, and a stolen laptop is the most common way to lose private files | One tick in the installer |
| 21 | What replaces the first IterumOS design? | A design built from the repeat sign in the logo, in flat colours | The owner found the first one looked generated. Glow, gradients and pills are what such pictures have in common; the logo is ours alone. | SPEC section 4 "Three designs" |
| 22 | Which wallpapers come with the system? | Nine drawn by our own code: three cool, three warm, three instruments | The owner asked for a few good ones, not many. Drawn by code they need no licence from anyone. As files they add 15 MB, which starts faster than drawing them on every PC. | `brand/build_wallpapers.mjs` |
| 23 | How do programs we didn't write get the design? | With a style for GTK and Qt and live glass behind whatever is see-through. Programs that paint their own solid background stay solid. | The owner wants it everywhere it can be. Fading a whole window would also fade its text and pictures, so nobody could read it. | A window rule with `opacity` for one program, SPEC section 6.1 |
