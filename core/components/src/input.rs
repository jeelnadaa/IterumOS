// SPDX-License-Identifier: GPL-3.0-or-later
//! Keys, mouse, touchpad, screens.

use iterum_schema::{Choice, Component};

use crate::Action;

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trigger {
    /// When the keys go down.
    Press,
    /// When the keys go up again.
    Release,
    /// When the keys are held for half a second.
    LongPress,
}

/// One shortcut.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Bind {
    /// The keys, such as Super+E. Super is the Windows key.
    #[setting(positional, identity, kind = "Keys")]
    pub keys: String,
    /// When it happens.
    #[setting(identity, default = Trigger::Press)]
    pub on: Trigger,
    /// Only works in this mode. Empty for the normal one.
    #[setting(identity, default = "")]
    pub mode: String,
    /// What it does.
    #[setting(default = Action::None)]
    pub action: Action,
    /// Direction, desktop or name the action uses.
    #[setting(default = "")]
    pub to: String,
    /// The program to open.
    #[setting(default = "", kind = "App")]
    pub app: String,
    /// The command to run.
    #[setting(default = "", kind = "Command")]
    pub run: String,
    /// How much, for actions that need a number.
    #[setting(default = 0.0)]
    pub amount: f64,
    /// Repeats while the keys are held.
    #[setting(default = false)]
    pub repeat: bool,
    /// Also works on the lock screen.
    #[setting(default = false)]
    pub locked: bool,
    /// The program gets the keys too.
    #[setting(default = false)]
    pub pass: bool,
    /// Works even when a program, such as a virtual machine, takes all keys.
    #[setting(default = false)]
    pub always: bool,
    /// Your own words for it, shown in the list of shortcuts.
    #[setting(default = "")]
    pub name: String,
    /// What happens after it, one by one: an action and what it needs, such as "desktop 2", "open firefox", "run make" or "wait 1".
    #[setting(default = vec![])]
    pub then: Vec<String>,
}

/// Keys and mouse buttons that do something everywhere.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Input", bare)]
pub struct Shortcuts {
    /// One shortcut.
    #[setting(node = "bind", records, merge, title = "Shortcut")]
    pub binds: Vec<Bind>,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Motion {
    /// Fingers move left.
    SwipeLeft,
    /// Fingers move right.
    SwipeRight,
    /// Fingers move up.
    SwipeUp,
    /// Fingers move down.
    SwipeDown,
    /// Fingers come together.
    PinchIn,
    /// Fingers move apart.
    PinchOut,
}

/// One touchpad gesture.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Gesture {
    /// The movement.
    #[setting(positional, identity, default = Motion::SwipeUp)]
    pub motion: Motion,
    /// Number of fingers.
    #[setting(identity, default = 3u32, range = 2..=5)]
    pub fingers: u32,
    /// Keys that must be held, such as Super. Empty for none.
    #[setting(identity, default = "")]
    pub keys: String,
    /// What it does.
    #[setting(default = Action::None)]
    pub action: Action,
    /// Direction, desktop or name the action uses.
    #[setting(default = "")]
    pub to: String,
    /// The program to open.
    #[setting(default = "", kind = "App")]
    pub app: String,
    /// The command to run.
    #[setting(default = "", kind = "Command")]
    pub run: String,
    /// How much, for actions that need a number.
    #[setting(default = 0.0)]
    pub amount: f64,
}

/// Touchpad gestures.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Input", bare)]
pub struct Gestures {
    /// One gesture.
    #[setting(node = "gesture", records, merge)]
    pub gestures: Vec<Gesture>,
}

/// Layout and repeat of the keyboard.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Input", file = "input")]
pub struct Keyboard {
    /// Layouts, separated by commas, such as us,de.
    #[setting(default = "us", suggest = "us|gb|de|fr|es|in|ru|jp")]
    pub layout: String,
    /// Variant of each layout, such as dvorak. Usually empty.
    #[setting(default = "", advanced)]
    pub variant: String,
    /// Extra options, such as ctrl:nocaps to use Caps Lock as Ctrl.
    #[setting(default = "", suggest = "ctrl:nocaps|caps:escape|compose:ralt|grp:alt_shift_toggle", advanced)]
    pub options: String,
    /// How long to hold a key before it repeats.
    #[setting(default = 500u32, range = 100..=2000, unit = "ms")]
    pub repeat_delay: u32,
    /// How often a held key repeats each second. 0 turns it off.
    #[setting(default = 30u32, range = 0..=200)]
    pub repeat_rate: u32,
    /// Turns Num Lock on at the start.
    #[setting(default = true)]
    pub num_lock: bool,
    /// Makes one key next to the space bar work like Cmd on a Mac: Cmd+C copies, Cmd+V pastes.
    #[setting(default = CmdKey::None, title = "Mac Cmd key")]
    pub cmd_key: CmdKey,
    /// Ctrl, Alt and Shift stay pressed after a tap until the next key, so that nobody has to hold two at once.
    #[setting(default = false)]
    pub sticky_keys: bool,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmdKey {
    /// Off.
    None,
    /// The Alt key, which is where Cmd is on a Mac.
    Alt,
    /// The Windows key.
    Super,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acceleration {
    /// Faster movement goes further.
    Adaptive,
    /// Always the same distance. Preferred for games.
    Flat,
}

/// Pointer speed, buttons and wheel.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Input", file = "input")]
pub struct Mouse {
    /// Pointer speed. 0 is normal.
    #[setting(default = 0.0, range = -1.0..=1.0)]
    pub speed: f64,
    /// Whether faster movement goes further.
    #[setting(default = Acceleration::Adaptive)]
    pub acceleration: Acceleration,
    /// Scrolling moves the page like paper, as on a Mac.
    #[setting(default = false)]
    pub natural_scroll: bool,
    /// How far one wheel step scrolls. 1 is normal.
    #[setting(default = 1.0, range = 0.1..=10.0, step = 0.1)]
    pub scroll_speed: f64,
    /// Swaps the left and right button.
    #[setting(default = false)]
    pub left_handed: bool,
    /// The middle button pastes selected text. Programs that are open already follow after they start again.
    #[setting(default = false, advanced)]
    pub middle_click_paste: bool,
    /// While this button is held, moving the mouse scrolls.
    #[setting(default = ScrollButton::None, advanced)]
    pub scroll_button: ScrollButton,
    /// One click on that button starts scrolling, and the next one ends it, so nobody has to hold it.
    #[setting(default = false, advanced)]
    pub scroll_button_lock: bool,
    /// For a mouse that is held turned, such as a ball beside the keyboard. In degrees to the right.
    #[setting(default = 0u32, range = 0..=359, unit = "°", advanced)]
    pub rotation: u32,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollButton {
    /// No button. The wheel scrolls.
    None,
    /// The middle button, as on notebooks with a stick between the keys.
    Middle,
    /// The right button.
    Right,
    /// The first button at the side.
    Back,
    /// The second button at the side.
    Forward,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapButtons {
    /// Two fingers for the right button, three for the middle one.
    RightThenMiddle,
    /// Two fingers for the middle button, three for the right one.
    MiddleThenRight,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickMethod {
    /// Two fingers for a right click, three for the middle.
    Fingers,
    /// The lower right corner is the right button.
    Corners,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollMethod {
    /// Two fingers.
    TwoFingers,
    /// One finger at the right edge.
    Edge,
    /// No scrolling.
    None,
}

/// Tapping, scrolling and speed of the touchpad.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Input", file = "input")]
pub struct Touchpad {
    /// Turns the touchpad on.
    #[setting(default = true)]
    pub enabled: bool,
    /// Turns the touchpad off while a mouse is connected.
    #[setting(default = false)]
    pub off_with_mouse: bool,
    /// A light tap is a click.
    #[setting(default = true)]
    pub tap_to_click: bool,
    /// Tap, then move to drag.
    #[setting(default = true)]
    pub tap_and_drag: bool,
    /// A finger may leave the touchpad for a moment while it drags something.
    #[setting(default = false, advanced)]
    pub drag_lock: bool,
    /// What a tap with two or three fingers is.
    #[setting(default = TapButtons::RightThenMiddle, advanced)]
    pub tap_buttons: TapButtons,
    /// Left and right change places, for a touchpad that is built in turned.
    #[setting(default = false, advanced, title = "Mirror left and right")]
    pub flip_x: bool,
    /// Up and down change places.
    #[setting(default = false, advanced, title = "Mirror up and down")]
    pub flip_y: bool,
    /// Scrolling moves the page like paper.
    #[setting(default = true)]
    pub natural_scroll: bool,
    /// How far scrolling goes. 1 is normal.
    #[setting(default = 1.0, range = 0.1..=10.0, step = 0.1)]
    pub scroll_speed: f64,
    /// How to scroll.
    #[setting(default = ScrollMethod::TwoFingers)]
    pub scroll: ScrollMethod,
    /// How to right click.
    #[setting(default = ClickMethod::Fingers)]
    pub click: ClickMethod,
    /// Pointer speed. 0 is normal.
    #[setting(default = 0.0, range = -1.0..=1.0)]
    pub speed: f64,
    /// Whether faster movement goes further.
    #[setting(default = Acceleration::Adaptive, advanced)]
    pub acceleration: Acceleration,
    /// Ignores the touchpad while you type.
    #[setting(default = true)]
    pub off_while_typing: bool,
    /// How far fingers must swipe for a gesture.
    #[setting(default = 120u32, range = 20..=1000, unit = "px", advanced)]
    pub swipe_distance: u32,
    /// The desktop moves along with the fingers, and goes back if you let go too early. Otherwise it changes once you swiped.
    #[setting(default = true)]
    pub follow_fingers: bool,
    /// How much of the other desktop has to be seen so that it stays.
    #[setting(default = 0.4, range = 0.1..=0.9, advanced)]
    pub swipe_share: f64,
    /// A short flick with this speed is enough, too. 0 turns that off.
    #[setting(default = 20u32, range = 0..=200, unit = "px", advanced)]
    pub swipe_speed: u32,
    /// How far fingers go before it is clear where a swipe leads.
    #[setting(default = 10u32, range = 1..=100, unit = "px", advanced)]
    pub swipe_begins: u32,
}

/// Settings for one keyboard, mouse, touchpad, pen or controller only.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Device {
    /// The name of the device. `iterumctl devices` lists them.
    #[setting(positional, identity)]
    pub name: String,
    /// Turns the device on or off.
    #[setting(child)]
    pub enabled: Option<bool>,
    /// Keyboard layout.
    #[setting(child)]
    pub layout: Option<String>,
    /// Keyboard layout variant.
    #[setting(child)]
    pub variant: Option<String>,
    /// Keyboard options.
    #[setting(child)]
    pub options: Option<String>,
    /// Pointer speed.
    #[setting(child, range = -1.0..=1.0)]
    pub speed: Option<f64>,
    /// Whether faster movement goes further.
    #[setting(child)]
    pub acceleration: Option<Acceleration>,
    /// Scrolling moves the page like paper.
    #[setting(child)]
    pub natural_scroll: Option<bool>,
    /// How far scrolling goes.
    #[setting(child, range = 0.1..=10.0)]
    pub scroll_speed: Option<f64>,
    /// Swaps the buttons.
    #[setting(child)]
    pub left_handed: Option<bool>,
    /// A light tap is a click.
    #[setting(child)]
    pub tap_to_click: Option<bool>,
    /// What a key or button does instead, such as `CapsLock=Ctrl`. `Nothing` turns it off. Settings shows their names when you press them.
    #[setting(child, suggest = "CapsLock=Ctrl|CapsLock=Esc|CapsLock=Nothing|MouseBack=MouseMiddle|South=East|East=South")]
    pub change: Vec<String>,
    /// The screen that a pen or a finger points at, such as DP-1. Without it, the one built into the PC.
    #[setting(child)]
    pub screen: Option<String>,
    /// How easily a pen presses. 0 is normal, above it is softer.
    #[setting(child, range = -1.0..=1.0)]
    pub softness: Option<f64>,
    /// Touches of a pen that are lighter than this don't count. From 0 to 1.
    #[setting(child, range = 0.0..=0.9)]
    pub lightest: Option<f64>,
    /// From this force on, a pen presses fully. From 0.1 to 1.
    #[setting(child, range = 0.1..=1.0)]
    pub heaviest: Option<f64>,
    /// The part of the tablet that counts, in percent: left, top, width and height, such as `10 10 80 80`.
    #[setting(child)]
    pub tablet_area: Option<String>,
    /// The part of the screen a pen or finger reaches, in percent: left, top, width and height.
    #[setting(child)]
    pub screen_area: Option<String>,
    /// A tablet that lies turned on the table.
    #[setting(child)]
    pub turn: Option<Rotation>,
    /// A pen moves the pointer as a mouse does, from where it is, instead of pointing at a place.
    #[setting(child)]
    pub like_mouse: Option<bool>,
}

/// A part of something, as shares of it. Nothing when it isn't four numbers that make a part.
pub fn area(text: &str) -> Option<[f64; 4]> {
    let n: Vec<f64> = text.split_whitespace().map(|w| w.trim_end_matches('%').parse().ok()).collect::<Option<_>>()?;
    let [x, y, w, h] = n.as_slice() else { return None };
    let fits = |at: f64, size: f64| at >= 0.0 && size >= 1.0 && at + size <= 100.0;
    (fits(*x, *w) && fits(*y, *h)).then(|| [x / 100.0, y / 100.0, w / 100.0, h / 100.0])
}

impl Device {
    /// What is pressed and what it becomes. `None` for nothing.
    pub fn changes(&self) -> Vec<(u32, Option<u32>)> {
        self.change.iter().filter_map(|t| crate::codes::change(t)).collect()
    }
}

/// Different settings for one device.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Input", file = "input", bare)]
pub struct Devices {
    /// One device.
    #[setting(node = "device", records, merge)]
    pub devices: Vec<Device>,
}

/// How the pointer looks and behaves.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Input")]
pub struct Pointer {
    /// Pointer set.
    #[setting(default = "Adwaita")]
    pub theme: String,
    /// Size of the pointer.
    #[setting(default = 24u32, range = 12..=128, unit = "px")]
    pub size: u32,
    /// Hides the pointer after this many seconds without moving. 0 for never.
    #[setting(default = 0u32, range = 0..=600, unit = "s")]
    pub hide_after: u32,
    /// Hides the pointer while you type.
    #[setting(default = false)]
    pub hide_while_typing: bool,
    /// Moves the pointer to a window when the keyboard changes the focus.
    #[setting(default = false, advanced)]
    pub follow_focus: bool,
    /// How much larger one zoom step makes the screen.
    #[setting(default = 0.5, range = 0.1..=4.0, step = 0.1, advanced)]
    pub zoom_step: f64,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rotation {
    /// Not turned.
    #[choice(name = "normal")]
    Normal,
    /// A quarter to the left.
    #[choice(name = "90")]
    Left,
    /// Upside down.
    #[choice(name = "180")]
    Half,
    /// A quarter to the right.
    #[choice(name = "270")]
    Right,
    /// Mirrored.
    Flipped,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum VariableRefresh {
    /// Never.
    Off,
    /// Always.
    On,
    /// Only for fullscreen programs.
    Fullscreen,
}

/// Settings for one screen.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Screen {
    /// The connection, such as DP-1, or the maker and model. `*` is every other screen.
    #[setting(positional, identity)]
    pub name: String,
    /// Turns the screen on.
    #[setting(child, default = true)]
    pub enabled: bool,
    /// Resolution and refresh rate, such as 1920x1080@144. "best" chooses for you.
    #[setting(child, default = "best", suggest = "best|1920x1080@60|1920x1080@144|2560x1440@144|3840x2160@60")]
    pub mode: String,
    /// Size of everything. 0 chooses for you.
    #[setting(child, default = 0.0, range = 0.0..=4.0, step = 0.25)]
    pub scale: f64,
    /// Place, such as 1920,0. "auto" puts it to the right of the others.
    #[setting(child, default = "auto")]
    pub position: String,
    /// Turns the picture.
    #[setting(child, default = Rotation::Normal)]
    pub rotation: Rotation,
    /// Shows the same as this screen.
    #[setting(child, default = "")]
    pub mirror: String,
    /// Lets the screen follow the speed of games and video.
    #[setting(child, default = VariableRefresh::Off)]
    pub variable_refresh: VariableRefresh,
    /// Uses this screen as the main one.
    #[setting(child, default = false)]
    pub main: bool,
    /// Keeps this many pixels free at the top.
    #[setting(child, default = 0u32, range = 0..=2000, unit = "px")]
    pub reserve_top: u32,
    /// Keeps this many pixels free at the bottom.
    #[setting(child, default = 0u32, range = 0..=2000, unit = "px")]
    pub reserve_bottom: u32,
    /// Keeps this many pixels free on the left.
    #[setting(child, default = 0u32, range = 0..=2000, unit = "px")]
    pub reserve_left: u32,
    /// Keeps this many pixels free on the right.
    #[setting(child, default = 0u32, range = 0..=2000, unit = "px")]
    pub reserve_right: u32,
}

/// Resolution, size and place of your screens.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "System", bare)]
pub struct Screens {
    /// One screen.
    #[setting(node = "screen", records, merge)]
    pub screens: Vec<Screen>,
}

/// Speakers and microphones: what the system remembers about them. The devices themselves are above.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Input", title = "Sound")]
pub struct Sound {
    /// Pauses music when the headphones in use are unplugged, so that it doesn't go on through the speakers.
    #[setting(default = true, title = "Pause when unplugged")]
    pub pause_when_unplugged: bool,
    /// Takes steady noise out of the microphone, each time you log in.
    #[setting(default = false)]
    pub noise_removal: bool,
    /// Outputs that play the same sound together, each time you log in. The names are in `iterumctl sound --json`.
    #[setting(node = "together", advanced)]
    pub together: Vec<String>,
    /// Devices that aren't shown.
    #[setting(node = "hide", advanced, title = "Hidden devices")]
    pub hide: Vec<String>,
}

/// Phones, headphones and other devices without a cable.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "System", title = "Bluetooth")]
pub struct Bluetooth {
    /// Other devices may send files to this PC. You are asked about each one, and they land in Downloads.
    #[setting(default = true)]
    pub take_files: bool,
}

/// USB sticks, cards and disks on a cable.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "System", title = "Drives")]
pub struct Drives {
    /// What happens when one is plugged in.
    #[setting(default = PluggedIn::Tell, title = "When plugged in")]
    pub when_plugged_in: PluggedIn,
    /// Says so in time, before a drive is full.
    #[setting(default = true, title = "Warn when nearly full")]
    pub warn_when_full: bool,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluggedIn {
    /// Connects it and says so, with a button that opens it.
    Tell,
    /// Connects it and opens it in Files.
    Open,
    /// Connects it silently.
    Connect,
    /// Leaves it alone until it is opened in Files.
    Nothing,
}
