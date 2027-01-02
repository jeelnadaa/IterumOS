// SPDX-License-Identifier: GPL-3.0-or-later
//! Everything a key, a gesture, a button, an event or `iterumctl` can do.

use iterum_schema::Choice;

macro_rules! actions {
    ($($(#[doc = $help:literal])+ $(#[choice($($meta:tt)*)])? $name:ident $group:ident $to:literal,)*) => {
        #[derive(Choice, Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Action {
            $($(#[doc = $help])+ $(#[choice($($meta)*)])? $name,)*
        }
        impl Action {
            /// Who carries it out.
            pub fn target(self) -> Target {
                match self { $(Self::$name => Target::$group,)* }
            }
            /// What `to` can be, for help and completion. Empty when it isn't used.
            pub fn to(self) -> &'static str {
                match self { $(Self::$name => $to,)* }
            }
        }
    };
}

/// Who carries an action out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The compositor: windows, desktops, screens.
    Windows,
    /// The shell: menus, panels, volume.
    Shell,
    /// Starting programs.
    Start,
}

actions! {
    /// Does nothing. Turns off a shortcut from the theme.
    None Windows "",

    /// Opens a program, or a new window of it. Uses `app`.
    Open Start "",
    /// Opens, focuses or minimizes a program pinned to the taskbar or Dock.
    OpenPinned Shell "1 to 10",
    /// Runs a command. Uses `run`.
    Run Start "",

    /// Closes the window.
    Close Windows "",
    /// Closes every window of the program.
    QuitApp Windows "",
    /// Ends a program that doesn't answer. Unsaved work is lost.
    ForceQuit Windows "",
    /// Hides the window. It stays in the taskbar.
    Minimize Windows "",
    /// Hides every window of the program.
    HideApp Windows "",
    /// Hides all other windows.
    HideOthers Windows "",
    /// Makes the window fill the screen, or puts it back.
    Maximize Windows "",
    /// Puts a snapped or maximized window back to its earlier size.
    Restore Windows "",
    /// Fills the screen without borders, title or taskbar.
    Fullscreen Windows "",
    /// Puts the window on the left or right half of the screen, or in a corner. The same key again and again goes through halves and quarters.
    Snap Windows "left, right, up, down, left-half, right-half, top-left, top-right, bottom-left, bottom-right",
    /// Shows the layouts a window can snap into.
    SnapLayouts Shell "",
    /// Puts the window in the middle of the screen.
    Center Windows "",
    /// Switches the window between floating and tiled.
    ToggleFloating Windows "",
    /// Keeps the window above others.
    AlwaysOnTop Windows "",
    /// Shows the window on every desktop.
    AllDesktops Windows "",
    /// Moves the focus to another window.
    Focus Windows "left, right, up, down, next, previous, last, urgent",
    /// Moves the window. Tiled windows change places. Uses `amount` in pixels when floating. A place such as 240,120, counted from the upper left corner of the screen, works for floating windows.
    Move Windows "left, right, up, down, or a place such as 240,120",
    /// Makes the window larger or smaller on one side. Uses `amount` in pixels. A size such as 800x600 works for floating windows.
    Resize Windows "left, right, up, down, 800x600",
    /// Swaps the window with another one.
    Swap Windows "left, right, up, down, next, previous",
    /// Moves the window with the mouse while the button is held. For mouse shortcuts.
    DragMove Windows "",
    /// Resizes the window with the mouse while the button is held. For mouse shortcuts.
    DragResize Windows "",

    /// Goes to a desktop.
    Desktop Windows "1, 2, 3, next, previous, last, or a name",
    /// Makes a new desktop and goes there.
    NewDesktop Windows "",
    /// Closes the desktop. Its windows move to the one before it.
    CloseDesktop Windows "",
    /// Moves the window to a desktop and follows it.
    MoveToDesktop Windows "1, 2, 3, next, previous, or a name",
    /// Moves the window to a desktop and stays here.
    SendToDesktop Windows "1, 2, 3, next, previous, or a name",
    /// Shows or hides a named desktop that slides over the current one.
    HiddenDesktop Windows "a name",
    /// Moves the window to a hidden desktop.
    MoveToHiddenDesktop Windows "a name",
    /// Moves the focus to another screen.
    FocusScreen Windows "left, right, up, down, next, or a screen name",
    /// Moves the window to another screen.
    MoveToScreen Windows "left, right, up, down, next, or a screen name",
    /// Moves the whole desktop to another screen.
    MoveDesktopToScreen Windows "left, right, up, down, next, or a screen name",
    /// Minimizes everything, or brings it back.
    ShowDesktop Windows "",

    /// Changes how windows are arranged on this desktop.
    Layout Windows "floating, dwindle, master, scrolling, single, next",
    /// Turns the split next to the window from side by side to stacked, or back.
    ToggleSplit Windows "",
    /// Chooses where the next window opens.
    NextSplit Windows "left, right, up, down",
    /// Changes the share of the main area. Uses `amount`, such as 0.05 or -0.05.
    MainSize Windows "",
    /// Puts one more, or one fewer, window in the main area. Uses `amount`.
    MainCount Windows "",
    /// Makes this the main window.
    MakeMain Windows "",
    /// Makes a column wider or narrower in the scrolling layout. Uses `amount`.
    ColumnWidth Windows "next, previous, or nothing and an amount",
    /// Joins windows into tabs, or takes them apart.
    ToggleTabs Windows "",
    /// Goes to the next tab.
    NextTab Windows "",
    /// Goes to the previous tab.
    PreviousTab Windows "",
    /// Moves the window into the tabs beside it.
    MoveIntoTabs Windows "left, right, up, down",
    /// Takes the window out of its tabs.
    MoveOutOfTabs Windows "",
    /// Keeps other windows from joining these tabs.
    LockTabs Windows "",

    /// Switches to the next window, with previews while the key is held.
    SwitchWindows Shell "next, previous",
    /// Switches between programs instead of windows.
    SwitchApps Shell "next, previous",
    /// Switches between windows of the current program.
    SwitchAppWindows Shell "next, previous",
    /// Shows all windows and desktops.
    Overview Shell "",
    /// Shows all windows of the current program.
    AppOverview Shell "",

    /// Opens or closes the Start menu.
    StartMenu Shell "",
    /// Shows all programs on the whole screen.
    AppGrid Shell "",
    /// Shows or hides the Dock or taskbar.
    ToggleDock Shell "",
    /// Opens search.
    Search Shell "",
    /// Opens the box for running a command.
    RunDialog Shell "",
    /// Opens the panel with network, sound and brightness.
    QuickSettings Shell "",
    /// Opens notifications and the calendar.
    NotificationCenter Shell "",
    /// Opens the list of copied things.
    ClipboardHistory Shell "",
    /// Opens the emoji picker.
    EmojiPicker Shell "",
    /// Takes a picture of the screen.
    Screenshot Shell "screen, area, window, tools",
    /// Opens the menu with system tools.
    SystemMenu Shell "",
    /// Writes or talks to Kuroko, the assistant, or stops it.
    Kuroko Shell "",
    /// Talks to Kuroko: it listens until you make a pause. Once more stops it.
    #[choice(title = "Talk to Kuroko")]
    KurokoListen Shell "pressed, released",
    /// Goes to the next one of the looks you kept.
    NextLook Shell "",
    /// Lets you point at anything to see what it is called, why it looks like that, and to change it.
    LookInside Shell "",
    /// Switches off your own CSS at once. For when it made the desktop unusable.
    PlainLook Shell "",
    /// Opens Settings.
    Settings Shell "a page name",
    /// Lets you select a part of the desktop and change it.
    Customize Shell "nothing, or a part such as taskbar",
    /// Opens the menu of the empty desktop.
    DesktopMenu Shell "nothing, or a place such as 240,120",
    /// Shows every shortcut and what it does.
    Shortcuts Shell "",
    /// Starts the short tour of the desktop again.
    Tour Shell "",
    /// Shows or hides a keyboard on the screen, for touch or a mouse.
    ScreenKeyboard Shell "",
    /// Reads aloud what is on the screen, or stops doing it.
    ScreenReader Shell "",
    /// Chooses what several screens show.
    DisplayMode Shell "",
    /// Opens the menu for a window.
    WindowMenu Shell "nothing, or a place such as 240,120",
    /// Locks the PC.
    Lock Shell "",
    /// Shows sleep, restart and shut down.
    PowerMenu Shell "",
    /// Puts the PC to sleep.
    Sleep Shell "",
    /// Closes everything and goes back to the login screen.
    LogOut Shell "",

    /// Makes sound louder.
    VolumeUp Shell "",
    /// Makes sound quieter.
    VolumeDown Shell "",
    /// Turns sound off or on.
    VolumeMute Shell "",
    /// Turns the microphone off or on.
    MicrophoneMute Shell "",
    /// Makes the screen brighter.
    BrightnessUp Shell "",
    /// Makes the screen darker.
    BrightnessDown Shell "",
    /// Plays or pauses music and video.
    MediaPlay Shell "",
    /// Goes to the next track.
    MediaNext Shell "",
    /// Goes to the previous track.
    MediaPrevious Shell "",

    /// Switches to the next keyboard layout.
    KeyboardLayout Windows "next, previous, or a number",
    /// Makes everything on the screen larger, around the pointer. Uses `amount`.
    Zoom Windows "in, out, reset",
    /// Turns screens off until a key is pressed.
    ScreensOff Windows "",
    /// Switches to another set of shortcuts. No name goes back to the normal set.
    Mode Windows "a mode name",
    /// Presses other keys in the current program.
    SendKeys Windows "keys, such as Ctrl+C",
    /// Types a text into the current program.
    TypeText Shell "the text",
    /// Reads the config files again. Normally this happens by itself.
    ReloadConfig Windows "",
}
