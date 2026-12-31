// SPDX-License-Identifier: GPL-3.0-or-later
//! Taskbar, Dock, menus, notifications and the lock screen.

use iterum_schema::{Choice, Component};

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// Bottom edge.
    Bottom,
    /// Top edge.
    Top,
    /// Left edge.
    Left,
    /// Right edge.
    Right,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// At the start: left, or top on an upright bar.
    Start,
    /// In the middle.
    Center,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grouping {
    /// One button per program.
    Always,
    /// One button per window.
    Never,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hiding {
    /// Always visible.
    Never,
    /// Slides away until the pointer touches the edge.
    Always,
    /// Slides away only when a window needs the space.
    WhenCovered,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenChoice {
    /// On every screen.
    All,
    /// Only on the main screen.
    Main,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BarItem {
    /// The Start button.
    Start,
    /// A search button.
    Search,
    /// Shows all desktops.
    Overview,
    /// Arranges the windows of this desktop by themselves, or lets them lie free.
    Layout,
    /// Pinned programs and open windows.
    Apps,
    /// Buttons for each desktop.
    Desktops,
    /// The title of the current window.
    Title,
    /// Empty space that pushes the rest apart.
    Space,
    /// Small icons of programs running in the background.
    Tray,
    /// Network, sound and battery.
    Status,
    /// Opens the control centre.
    Controls,
    /// The keyboard layout, when you use more than one.
    Keyboard,
    /// Processor and memory use.
    Monitor,
    /// Time and date.
    Clock,
    /// The weather, once you have named a place.
    Weather,
    /// The bell for notifications.
    Notifications,
    /// A thin area at the end that shows the desktop.
    ShowDesktop,
}

/// The bar with the Start button, your programs and the clock.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Desktop")]
pub struct Taskbar {
    /// Shows the taskbar.
    #[setting(default = true)]
    pub enabled: bool,
    /// Which edge of the screen it sits on.
    #[setting(default = Edge::Bottom)]
    pub position: Edge,
    /// How thick the bar is.
    #[setting(default = 48u32, range = 24..=96, unit = "px")]
    pub height: u32,
    /// Where the programs are.
    #[setting(default = Align::Center)]
    pub align: Align,
    /// Size of program icons.
    #[setting(default = 24u32, range = 12..=64, unit = "px")]
    pub icon_size: u32,
    /// Slides away when not used.
    #[setting(default = Hiding::Never, title = "Hide")]
    pub autohide: Hiding,
    /// One button per program or per window.
    #[setting(default = Grouping::Always, title = "Combine windows")]
    pub group: Grouping,
    /// Shows window titles beside the icons.
    #[setting(default = false)]
    pub labels: bool,
    /// Which screens show it.
    #[setting(default = ScreenChoice::All)]
    pub screens: ScreenChoice,
    /// Space between the bar and the edge of the screen. More than 0 makes it float.
    #[setting(default = 0u32, range = 0..=40, unit = "px", advanced)]
    pub margin: u32,
    /// Shows a preview when pointing at a program.
    #[setting(default = true, advanced)]
    pub previews: bool,
    /// The time. %H:%M is 24-hour, %I:%M %p is 12-hour.
    #[setting(default = "%H:%M", suggest = "%H:%M|%I:%M %p|%H:%M:%S", title = "Time format")]
    pub clock: String,
    /// The date under the time. Empty hides it.
    #[setting(default = "%d/%m/%Y", suggest = "%d/%m/%Y|%m/%d/%Y|%Y-%m-%d|%a %d %b", title = "Date format")]
    pub date: String,
    /// What is on the bar, in order.
    #[setting(node = "item", default = vec![BarItem::Start, BarItem::Search, BarItem::Overview, BarItem::Apps, BarItem::Space, BarItem::Tray, BarItem::Keyboard, BarItem::Status, BarItem::Clock, BarItem::Notifications, BarItem::ShowDesktop])]
    pub items: Vec<BarItem>,
    /// Programs that always have a button.
    #[setting(node = "pin", kind = "App", default = pins(), title = "Pinned programs")]
    pub pins: Vec<String>,
}

/// As in the approved designs. One that isn't installed is left out.
fn pins() -> Vec<String> {
    [
        "org.iterum.Files",
        "firefox",
        "org.iterum.Terminal",
        "org.gnome.Decibels",
        "org.gnome.Loupe",
        "org.gnome.TextEditor",
        "org.iterum.Store",
        "org.iterum.Settings",
    ]
    .map(String::from)
    .to_vec()
}

/// A row of programs that grows under the pointer, as on a Mac.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Desktop")]
pub struct Dock {
    /// Shows the Dock.
    #[setting(default = false)]
    pub enabled: bool,
    /// Which edge of the screen it sits on.
    #[setting(default = Edge::Bottom)]
    pub position: Edge,
    /// Size of icons.
    #[setting(default = 48u32, range = 16..=128, unit = "px")]
    pub icon_size: u32,
    /// Makes icons grow under the pointer.
    #[setting(default = true)]
    pub magnify: bool,
    /// Size of the icon under the pointer.
    #[setting(default = 72u32, range = 16..=192, unit = "px")]
    pub magnified_size: u32,
    /// Slides away when not used.
    #[setting(default = Hiding::Never, title = "Hide")]
    pub autohide: Hiding,
    /// Shows a dot under running programs.
    #[setting(default = true)]
    pub indicators: bool,
    /// Shows the trash at the end.
    #[setting(default = true)]
    pub trash: bool,
    /// Programs that are always in the Dock.
    #[setting(node = "pin", kind = "App", default = pins(), title = "Pinned programs")]
    pub pins: Vec<String>,
}

/// The bar at the top with the menus of the current program, as on a Mac.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Desktop")]
pub struct MenuBar {
    /// Shows the menu bar.
    #[setting(default = false)]
    pub enabled: bool,
    /// How thick the bar is.
    #[setting(default = 28u32, range = 20..=60, unit = "px")]
    pub height: u32,
    /// Slides away when not used.
    #[setting(default = Hiding::Never, title = "Hide")]
    pub autohide: Hiding,
    /// Time and date.
    #[setting(default = "%a %d %b  %H:%M", suggest = "%a %d %b  %H:%M|%a %b %d  %I:%M %p|%H:%M", title = "Clock format")]
    pub clock: String,
    /// What is on the right side, in order.
    #[setting(node = "item", default = vec![BarItem::Tray, BarItem::Keyboard, BarItem::Status, BarItem::Search, BarItem::Clock])]
    pub items: Vec<BarItem>,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartStyle {
    /// Pinned programs, all programs and recent files.
    Panel,
    /// A simple list.
    List,
    /// Every program on the whole screen.
    Grid,
    /// Every program as a large icon on one sheet in the middle.
    Board,
    /// Programs by name in large letters, with what you used lately beside them. As high as the screen.
    Index,
}

/// The menu behind the Start button.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Desktop")]
pub struct StartMenu {
    /// How it is laid out.
    #[setting(default = StartStyle::Panel)]
    pub style: StartStyle,
    /// Width of the panel.
    #[setting(default = 640u32, range = 320..=1600, unit = "px")]
    pub width: u32,
    /// Height of the panel.
    #[setting(default = 700u32, range = 320..=1400, unit = "px")]
    pub height: u32,
    /// Programs in one row.
    #[setting(default = 6u32, range = 2..=12)]
    pub columns: u32,
    /// Shows programs you used last.
    #[setting(default = true, title = "Show recent")]
    pub recent: bool,
    /// Programs at the top. Empty uses the pins of the taskbar.
    #[setting(node = "pin", kind = "App", title = "Pinned programs")]
    pub pins: Vec<String>,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SearchSource {
    /// Installed programs.
    Apps,
    /// Settings pages and single settings.
    Settings,
    /// Your files.
    Files,
    /// Sums such as 12*3.
    Calculator,
    /// Open windows.
    Windows,
    /// Commands you can run.
    Commands,
}

/// Finding programs, settings and files by typing.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Desktop")]
pub struct Search {
    /// Opens at the upper edge of the screen instead of a little below it.
    #[setting(default = false)]
    pub at_edge: bool,
    /// Width of the search box.
    #[setting(default = 640u32, range = 320..=1600, unit = "px")]
    pub width: u32,
    /// The most results to show.
    #[setting(default = 8u32, range = 3..=20)]
    pub results: u32,
    /// Where to look, in order of importance.
    #[setting(node = "source", default = vec![SearchSource::Apps, SearchSource::Settings, SearchSource::Calculator, SearchSource::Windows, SearchSource::Files])]
    pub sources: Vec<SearchSource>,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitcherStyle {
    /// Pictures of the windows.
    Thumbnails,
    /// Only icons.
    Icons,
    /// Icons and titles, one per line.
    List,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Windows on this desktop.
    Desktop,
    /// Windows on every desktop.
    AllDesktops,
}

/// What appears when you hold Alt and press Tab.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Desktop", title = "Window switcher")]
pub struct Switcher {
    /// How windows are shown.
    #[setting(default = SwitcherStyle::Thumbnails)]
    pub style: SwitcherStyle,
    /// Which windows are shown.
    #[setting(default = Scope::Desktop)]
    pub scope: Scope,
    /// Height of the pictures or icons.
    #[setting(default = 150u32, range = 32..=400, unit = "px")]
    pub size: u32,
    /// Waits this long before showing, so a quick press switches without a flash.
    #[setting(default = 80u32, range = 0..=1000, unit = "ms", advanced)]
    pub delay: u32,
    /// Includes minimized windows.
    #[setting(default = true)]
    pub minimized: bool,
    /// Opens at the lower edge of the screen instead of in the middle.
    #[setting(default = false)]
    pub at_edge: bool,
}

/// All windows and desktops at a glance.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Desktop")]
pub struct Overview {
    /// Shows your desktops in a row.
    #[setting(default = true)]
    pub desktops: bool,
    /// Where the row of desktops is.
    #[setting(default = Edge::Top)]
    pub desktops_position: Edge,
    /// Space between windows.
    #[setting(default = 40u32, range = 0..=200, unit = "px")]
    pub gap: u32,
    /// How much darker the wallpaper gets.
    #[setting(default = 30u32, range = 0..=100, unit = "%")]
    pub dim: u32,
    /// Makes the wallpaper soft behind the windows.
    #[setting(default = true)]
    pub blur: bool,
    /// Lets you type to search.
    #[setting(default = true)]
    pub search: bool,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    /// Bottom right.
    BottomRight,
    /// Top right.
    TopRight,
    /// Bottom left.
    BottomLeft,
    /// Top left.
    TopLeft,
    /// Top, in the middle.
    Top,
}

/// Messages from programs.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Desktop")]
pub struct Notifications {
    /// Where they appear.
    #[setting(default = Corner::BottomRight)]
    pub position: Corner,
    /// How long they stay.
    #[setting(default = 5u32, range = 1..=60, unit = "s", title = "Show for")]
    pub seconds: u32,
    /// The most that are shown at once.
    #[setting(default = 3u32, range = 1..=10)]
    pub at_once: u32,
    /// Width of a notification.
    #[setting(default = 360u32, range = 200..=800, unit = "px", advanced)]
    pub width: u32,
    /// Width of the list with all of them and the calendar.
    #[setting(default = 372u32, range = 280..=800, unit = "px", advanced)]
    pub list_width: u32,
    /// Keeps them quiet. They still collect in the notification centre.
    #[setting(default = false)]
    pub do_not_disturb: bool,
    /// Quiet from this time, such as 22:00. Empty for never.
    #[setting(default = "", title = "Quiet from")]
    pub quiet_from: String,
    /// Quiet until this time, such as 07:00.
    #[setting(default = "", title = "Quiet until")]
    pub quiet_until: String,
    /// Programs that may interrupt quiet times too, such as the one your family uses.
    #[setting(node = "always", kind = "App", default = Vec::new(), title = "Always shown")]
    pub always: Vec<String>,
    /// Programs that never show anything. It still collects in the notification centre.
    #[setting(node = "never", kind = "App", default = Vec::new(), title = "Never shown")]
    pub never: Vec<String>,
    /// Shows the text on the lock screen.
    #[setting(default = false)]
    pub on_lock_screen: bool,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tile {
    /// Wi-Fi.
    Wifi,
    /// Bluetooth.
    Bluetooth,
    /// Turns off all radios.
    AirplaneMode,
    /// Quiet notifications.
    DoNotDisturb,
    /// Light or dark.
    DarkMode,
    /// Warmer colours in the evening.
    NightLight,
    /// Saves battery.
    PowerSaver,
    /// Tiled windows on this desktop.
    Tiling,
    /// Keeps the screen on.
    StayAwake,
    /// Takes a picture of the screen.
    Screenshot,
}

/// The panel with network, sound and brightness.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Desktop")]
pub struct QuickSettings {
    /// Width of the panel.
    #[setting(default = 360u32, range = 240..=800, unit = "px")]
    pub width: u32,
    /// Buttons in one row.
    #[setting(default = 3u32, range = 1..=6)]
    pub columns: u32,
    /// Puts the sign of each button in a circle with the name beside it.
    #[setting(default = false, title = "Round signs")]
    pub round: bool,
    /// Shows volume and brightness as upright sliders, like a mixing desk, with the switches beside them.
    #[setting(default = false)]
    pub mixer: bool,
    /// Buttons, in order.
    #[setting(node = "tile", default = vec![Tile::Wifi, Tile::Bluetooth, Tile::DarkMode, Tile::Tiling, Tile::DoNotDisturb, Tile::Screenshot])]
    pub tiles: Vec<Tile>,
}

/// A thin bar beside the taskbar with one piece for each desktop. It widens under the pointer and shows what is on them.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Desktop", title = "Desktop strip")]
pub struct DesktopStrip {
    /// Shows the strip.
    #[setting(default = false)]
    pub enabled: bool,
    /// How wide it is.
    #[setting(default = 8u32, range = 4..=32, unit = "px")]
    pub width: u32,
    /// How wide it gets under the pointer.
    #[setting(default = 44u32, range = 24..=120, unit = "px", title = "Width under the pointer")]
    pub wide: u32,
}

/// A large clock on the wallpaper. Windows hide it.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Desktop", title = "Desktop clock")]
pub struct DesktopClock {
    /// Shows the clock.
    #[setting(default = false)]
    pub enabled: bool,
    /// The time. %H:%M is 24-hour, %I:%M %p is 12-hour.
    #[setting(default = "%H:%M", suggest = "%H:%M|%I:%M %p", title = "Time format")]
    pub time: String,
    /// The line under it. Empty hides it.
    #[setting(default = "%A %-d %B", suggest = "%A %-d %B|%Y-%m-%d", title = "Date format")]
    pub date: String,
    /// Height of the letters.
    #[setting(default = 196u32, range = 24..=400, unit = "px")]
    pub size: u32,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Degrees Celsius.
    Celsius,
    /// Degrees Fahrenheit.
    Fahrenheit,
}

/// The weather on the bar and under the clock on the desktop.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Desktop")]
pub struct Weather {
    /// Where. Empty shows no weather and asks nobody. With a place, Open-Meteo is asked every half hour; it learns the place and your internet address, nothing else.
    #[setting(default = "")]
    pub place: String,
    /// How warmth is written.
    #[setting(default = Unit::Celsius)]
    pub unit: Unit,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockStyle {
    /// The clock large in the middle, the password below.
    Middle,
    /// The clock at the lower left, the password at the lower right.
    Corners,
    /// The clock at the top, the password at the bottom.
    TopAndBottom,
    /// A bar over a third of the screen with everything on it.
    Bar,
}

/// What you see when the PC is locked.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Look")]
pub struct LockScreen {
    /// Where the parts are.
    #[setting(default = LockStyle::Middle)]
    pub style: LockStyle,
    /// Picture file. Empty uses your wallpaper.
    #[setting(default = "", kind = "Path")]
    pub picture: String,
    /// The big clock.
    #[setting(default = "%H:%M", suggest = "%H:%M|%I:%M %p")]
    pub clock: String,
    /// The date under the clock.
    #[setting(default = "%A %-d %B", suggest = "%A %-d %B|%Y-%m-%d")]
    pub date: String,
    /// Darkens the picture so text is easy to read.
    #[setting(default = 0.0, range = 0.0..=1.0)]
    pub dim: f64,
    /// Shows your name.
    #[setting(default = true)]
    pub show_name: bool,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    /// Nothing.
    None,
    /// Locks the PC.
    Lock,
    /// Turns the screen off.
    ScreenOff,
    /// Puts the PC to sleep.
    Sleep,
    /// Shuts the PC down.
    ShutDown,
    /// Shows a menu.
    Menu,
}

/// When the screen turns off and the PC sleeps.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "System")]
pub struct Power {
    /// Locks after this many minutes without use. 0 for never.
    #[setting(default = 10u32, range = 0..=600, unit = "min")]
    pub lock_after: u32,
    /// Turns the screen off after this many minutes. 0 for never.
    #[setting(default = 10u32, range = 0..=600, unit = "min")]
    pub screen_off_after: u32,
    /// Sleeps after this many minutes when plugged in. 0 for never.
    #[setting(default = 0u32, range = 0..=600, unit = "min", title = "Sleep after, plugged in")]
    pub sleep_after: u32,
    /// Sleeps after this many minutes on battery. 0 for never.
    #[setting(default = 15u32, range = 0..=600, unit = "min", title = "Sleep after, on battery")]
    pub sleep_after_battery: u32,
    /// What closing the lid does.
    #[setting(default = PowerAction::Sleep)]
    pub lid: PowerAction,
    /// What the power button does.
    #[setting(default = PowerAction::Menu)]
    pub button: PowerAction,
}

/// Starts something when the pointer touches a corner of the screen.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Input")]
pub struct HotCorners {
    /// Top left corner.
    #[setting(default = crate::Action::None)]
    pub top_left: crate::Action,
    /// Top right corner.
    #[setting(default = crate::Action::None)]
    pub top_right: crate::Action,
    /// Bottom left corner.
    #[setting(default = crate::Action::None)]
    pub bottom_left: crate::Action,
    /// Bottom right corner.
    #[setting(default = crate::Action::None)]
    pub bottom_right: crate::Action,
    /// How long the pointer must stay there.
    #[setting(default = 100u32, range = 0..=2000, unit = "ms", advanced)]
    pub delay: u32,
}
