# Decisions made while building

The owner asked for work to continue without waiting for answers. This is every question that came up, what was chosen, and how to change it. Newest last.

| # | Question | Chosen | Why | How to change it |
|---|---|---|---|---|
| 1 | Which Arch packages do we build from? | One dated snapshot, in [image/snapshot](image/snapshot), for both the build tools and the ISO | The same input gives the same result, and programs never meet different libraries than they were built with | Change the date, rebuild, run all tests |
| 2 | What does "Hyprland level" mean exactly? | Every option in Hyprland's own documentation is listed and answered ([SPEC 5.9](SPEC.md#59-hyprland-level-control)) | A list can be tested, a feeling can't | Edit section 5.9 |
| 3 | Do we need a separate config service? | No, a shared library | One process less to start, wait for or crash | Add one later without changing the file format |
