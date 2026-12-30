# Decisions made while building

The owner asked for work to continue without waiting for answers. This is every question that came up, what was chosen, and how to change it. Newest last.

| # | Question | Chosen | Why | How to change it |
|---|---|---|---|---|
| 1 | Which Arch packages do we build from? | One dated snapshot, in [image/snapshot](image/snapshot), for both the build tools and the ISO | The same input gives the same result, and programs never meet different libraries than they were built with | Change the date, rebuild, run all tests |
| 2 | What does "Hyprland level" mean exactly? | Every option in Hyprland's own documentation is listed and answered ([SPEC 5.9](SPEC.md#59-hyprland-level-control)) | A list can be tested, a feeling can't | Edit section 5.9 |
| 3 | Do we need a separate config service? | No, a shared library | One process less to start, wait for or crash | Add one later without changing the file format |
| 4 | How do we make sure windows and commands can do the same? | One library per job, used by both, and a test that compares the two lists | Otherwise one side slowly falls behind | [SPEC section 2](SPEC.md#2-principles) |
| 5 | Which UI toolkit? | GTK 4 from Rust, not iced | The spec said a prototype decides. The same window was built in both. iced 0.14 did not appear to screen readers at all. GTK 4 exposed every control with its name. | Repeat the test when iced supports AT-SPI |
| 6 | Interface font and icons? | Inter and Papirus | Atkinson Hyperlegible Next isn't packaged for Arch, and the older version has only two weights. Inter is readable at small sizes and close in shape to what people know. | `font` and `icons` in the theme settings |
| 7 | How do older X11 programs run? | Through xwayland-satellite, as a separate program | Built in, a mistake in it could crash the desktop. niri uses it too, so it is proven. | Smithay can also do it inside the compositor |
| 8 | What draws the blur behind panels? | One blurred copy of the wallpaper, made once | It costs nothing while things move. The real picture behind a panel isn't blurred, only the wallpaper. | A live blur can be added later as an option |
| 9 | Copy other compositors or write our own? | Our own, on Smithay, after studying its example (MIT licence) and how niri starts xwayland-satellite | Our desktops, snapping and tabs work differently | – |
