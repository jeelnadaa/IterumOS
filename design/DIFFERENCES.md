# What still differs from the approved designs

The prototype is the measure (SPEC section 4, "Three designs"). This list comes from photographing each screen of the prototype and of the OS side by side at 1440 × 900. A line goes away when both pictures match. Only the made-up content may differ.

Nothing is open at the moment. `tests/desktop/test_pictures.py` compares 27 scenes with photographs of the prototype and fails when they drift apart.

## Differences that stay, and why

| Part | In the prototype | In the OS | Reason |
|---|---|---|---|
| Weather | Always there | Only after a place was named | Nobody is asked for the weather without the user's wish |
| Programs on the bars | Task Manager too | Files, browser, Terminal, music, pictures, notes, Store, Settings | Task Manager opens with a right click on the bar |
| Store | A drawing in the banner, "People like these" | The icons of what the banner is about, "Good to begin with", and a section for tools | We don't count what people install, so we don't claim to know what they like |
| Overview | Only the windows | A row of desktops above them, name and close button under the pointer | Without them a window couldn't be moved to another desktop or closed here |
| Messages | No way to remove them all | "Clear all" while there are some | People need it |
| Controls | A slider has only its sign | An arrow at its end | It opens the choice of speakers and microphones the owner asked for |
| Files | No menu | "…" at the lower right, and the folder's name as the title | New folder, hidden files and more are there; two windows can be told apart |
| Settings | 12 pages | The same 12, and "More" below them with three | Every setting must have a place |
| Settings, accent | Six colours | A seventh button for any other colour | "Everything can be changed" |
| Terminal | Round ends on the coloured prompt | Straight ends | A terminal is made of cells, and our fonts have no letter for the round end |
| Mac menu bar | Menus of the program | The program's own menus when it shares them, otherwise the usual ones, which press the usual shortcuts | Most programs share no menus |
| Pressing | A drop inside the button that was pressed | A smaller drop where the pointer pressed | It works in every program. The desktop doesn't know where the buttons of other programs are |
| First start | Only the three cards | "I already use Linux" and "Skip" at the lower edge | Nobody should have to answer |
