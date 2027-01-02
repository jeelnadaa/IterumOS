// SPDX-License-Identifier: GPL-3.0-or-later
//! Special treatment for some windows, panels and desktops, and automation.

use iterum_schema::{Choice, Component, Gradient};
use regex_lite::Regex;

/// `firefox`, `steam_app_*` or `/^(mpv|vlc)$/`. Capital letters don't matter.
pub fn matches(pattern: &str, text: &str) -> bool {
    if let Some(r) = pattern.strip_prefix('/').and_then(|p| p.strip_suffix('/')) {
        return Regex::new(&format!("(?i){r}")).is_ok_and(|r| r.is_match(text));
    }
    let (pattern, text) = (pattern.to_lowercase(), text.to_lowercase());
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = text.strip_prefix(first) else { return false };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else { return rest.is_empty() };
    for p in parts {
        match rest.find(p) {
            Some(i) => rest = &rest[i + p.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

use crate::{Action, LayoutKind};

/// Special treatment for some windows.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct WindowRule {
    /// The program. `*` stands for anything, and /…/ is a regular expression.
    #[setting(kind = "App")]
    pub app: Option<String>,
    /// The window title. `*` stands for anything.
    pub title: Option<String>,
    /// Only windows with this tag.
    pub tagged: Option<String>,
    /// Only older programs that use X11, or only the others.
    pub x11: Option<bool>,
    /// Only the current window, or only the others.
    pub focused: Option<bool>,
    /// Only floating windows, or only tiled ones.
    pub is_floating: Option<bool>,
    /// Only windows on this desktop.
    pub on_desktop: Option<String>,

    /// Opens floating, or tiled when off.
    #[setting(child)]
    pub floating: Option<bool>,
    /// Width when it opens.
    #[setting(child, range = 1..=20000, unit = "px")]
    pub width: Option<u32>,
    /// Height when it opens.
    #[setting(child, range = 1..=20000, unit = "px")]
    pub height: Option<u32>,
    /// Distance from the left when it opens.
    #[setting(child, unit = "px")]
    pub x: Option<i32>,
    /// Distance from the top when it opens.
    #[setting(child, unit = "px")]
    pub y: Option<i32>,
    /// Opens in the middle.
    #[setting(child)]
    pub center: Option<bool>,
    /// Smallest width.
    #[setting(child, range = 1..=20000, unit = "px")]
    pub min_width: Option<u32>,
    /// Smallest height.
    #[setting(child, range = 1..=20000, unit = "px")]
    pub min_height: Option<u32>,
    /// Largest width.
    #[setting(child, range = 1..=20000, unit = "px")]
    pub max_width: Option<u32>,
    /// Largest height.
    #[setting(child, range = 1..=20000, unit = "px")]
    pub max_height: Option<u32>,
    /// Opens on this desktop.
    #[setting(child)]
    pub desktop: Option<String>,
    /// Opens on this hidden desktop.
    #[setting(child)]
    pub hidden_desktop: Option<String>,
    /// Opens on this screen.
    #[setting(child)]
    pub screen: Option<String>,
    /// Opens filling the screen.
    #[setting(child)]
    pub maximized: Option<bool>,
    /// Opens fullscreen.
    #[setting(child)]
    pub fullscreen: Option<bool>,
    /// Gets the focus when it opens.
    #[setting(child)]
    pub focus_on_open: Option<bool>,
    /// Can get the focus at all.
    #[setting(child)]
    pub focusable: Option<bool>,
    /// May take the focus by itself later.
    #[setting(child)]
    pub allow_focus_stealing: Option<bool>,
    /// Stays above other windows.
    #[setting(child)]
    pub always_on_top: Option<bool>,
    /// Shows on every desktop.
    #[setting(child)]
    pub all_desktops: Option<bool>,
    /// How solid the window is.
    #[setting(child, range = 0.1..=1.0)]
    pub opacity: Option<f64>,
    /// How solid it is when not in use.
    #[setting(child, range = 0.1..=1.0)]
    pub opacity_inactive: Option<f64>,
    /// Border thickness.
    #[setting(child, range = 0..=20, unit = "px")]
    pub border_width: Option<u32>,
    /// Border colour when in use.
    #[setting(child)]
    pub border_active: Option<Gradient>,
    /// Border colour when not in use.
    #[setting(child)]
    pub border_inactive: Option<Gradient>,
    /// How round the corners are.
    #[setting(child, range = 0..=64, unit = "px")]
    pub corner_radius: Option<u32>,
    /// Shows a title bar.
    #[setting(child)]
    pub title_bar: Option<bool>,
    /// Has a shadow.
    #[setting(child)]
    pub shadow: Option<bool>,
    /// Blurs what is behind it.
    #[setting(child)]
    pub blur: Option<bool>,
    /// Can be darkened when not in use.
    #[setting(child)]
    pub dim: Option<bool>,
    /// Darkens everything around it.
    #[setting(child, range = 0.0..=1.0)]
    pub dim_around: Option<f64>,
    /// Moves when it opens and closes.
    #[setting(child)]
    pub animate: Option<bool>,
    /// Is left out when the screen is recorded or shared.
    #[setting(child)]
    pub hide_from_sharing: Option<bool>,
    /// Keeps the screen on while it is visible.
    #[setting(child)]
    pub keep_awake: Option<bool>,
    /// May show frames at once in fullscreen. Less delay, but the picture can tear.
    #[setting(child)]
    pub allow_tearing: Option<bool>,
    /// Keeps its shape when you resize it.
    #[setting(child)]
    pub keep_aspect: Option<bool>,
    /// May take all shortcuts, as virtual machines do.
    #[setting(child)]
    pub allow_grabbing_keys: Option<bool>,
    /// Scroll speed in this window.
    #[setting(child, range = 0.1..=10.0)]
    pub scroll_speed: Option<f64>,
    /// Gives the window a tag that other rules and commands can use.
    #[setting(child)]
    pub tag: Option<String>,
}

/// Special treatment for a panel, such as the taskbar or another program's bar.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct PanelRule {
    /// The panel's name. `iterumctl panels` lists them. `*` stands for anything.
    #[setting(positional, identity)]
    pub name: String,
    /// Blurs what is behind it.
    #[setting(child)]
    pub blur: Option<bool>,
    /// Leaves out the blur where the panel is less solid than this.
    #[setting(child, range = 0.0..=1.0)]
    pub blur_from_opacity: Option<f64>,
    /// Moves when it opens and closes.
    #[setting(child)]
    pub animate: Option<bool>,
    /// Darkens everything behind it.
    #[setting(child, range = 0.0..=1.0)]
    pub dim_behind: Option<f64>,
    /// Is left out when the screen is recorded or shared.
    #[setting(child)]
    pub hide_from_sharing: Option<bool>,
    /// Higher panels take their space first.
    #[setting(child, range = -100..=100)]
    pub order: Option<i32>,
}

/// Special settings for one desktop.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct DesktopRule {
    /// The desktop's number or name.
    #[setting(positional, identity)]
    pub desktop: String,
    /// How it arranges windows.
    #[setting(child)]
    pub layout: Option<LayoutKind>,
    /// Space between tiled windows.
    #[setting(child, range = 0..=100, unit = "px")]
    pub gap_inner: Option<u32>,
    /// Space around tiled windows.
    #[setting(child, range = 0..=200, unit = "px")]
    pub gap_outer: Option<u32>,
    /// Border thickness.
    #[setting(child, range = 0..=20, unit = "px")]
    pub border_width: Option<u32>,
    /// How round the corners are.
    #[setting(child, range = 0..=64, unit = "px")]
    pub corner_radius: Option<u32>,
    /// Windows have a shadow.
    #[setting(child)]
    pub shadow: Option<bool>,
    /// Windows have title bars.
    #[setting(child)]
    pub title_bar: Option<bool>,
    /// The screen it is on.
    #[setting(child)]
    pub screen: Option<String>,
    /// A command that runs the first time you go there while it is empty.
    #[setting(child, kind = "Command")]
    pub when_empty: Option<String>,
}

/// Special treatment for some windows, panels and desktops.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Windows", bare)]
pub struct Rules {
    /// A rule for windows. When several fit, later ones win.
    #[setting(node = "window-rule", records)]
    pub windows: Vec<WindowRule>,
    /// A rule for panels.
    #[setting(node = "panel-rule", records, merge)]
    pub panels: Vec<PanelRule>,
    /// A rule for one desktop.
    #[setting(node = "desktop-rule", records, merge)]
    pub desktops: Vec<DesktopRule>,
}

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    /// You logged in and the desktop is ready.
    Login,
    /// A window opened.
    WindowOpen,
    /// A window closed.
    WindowClose,
    /// Another window got the focus.
    WindowFocus,
    /// A window became fullscreen.
    FullscreenStart,
    /// A window left fullscreen.
    FullscreenEnd,
    /// You went to another desktop.
    DesktopChange,
    /// A screen was connected.
    ScreenConnect,
    /// A screen was disconnected.
    ScreenDisconnect,
    /// The PC was locked.
    Lock,
    /// The PC was unlocked.
    Unlock,
    /// The lid was closed.
    LidClose,
    /// The lid was opened.
    LidOpen,
    /// The config changed.
    ConfigChange,
}

/// When something happens, do something.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct When {
    /// What must happen.
    #[setting(positional, default = Event::Login)]
    pub event: Event,
    /// Only for this program. `*` stands for anything.
    #[setting(kind = "App")]
    pub app: Option<String>,
    /// Only for this window title.
    pub title: Option<String>,
    /// Only for this desktop.
    pub desktop: Option<String>,
    /// Only for this screen.
    pub screen: Option<String>,
    /// What to do.
    #[setting(default = Action::None)]
    pub action: Action,
    /// Direction, desktop or name the action uses.
    #[setting(default = "")]
    pub to: String,
    /// The program to open.
    #[setting(default = "", kind = "App")]
    pub open: String,
    /// The command to run.
    #[setting(default = "", kind = "Command")]
    pub run: String,
    /// How much, for actions that need a number.
    #[setting(default = 0.0)]
    pub amount: f64,
}

/// A value programs can read, such as EDITOR.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Variable {
    /// Its name.
    #[setting(positional, identity)]
    pub name: String,
    /// Its value.
    #[setting(positional)]
    pub value: String,
}

/// Things that happen by themselves.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "System", bare)]
pub struct Automation {
    /// When something happens, do something.
    #[setting(node = "on", records)]
    pub events: Vec<When>,
    /// A command that runs once after login.
    #[setting(node = "startup", kind = "Command")]
    pub startup: Vec<String>,
    /// A value for programs you start.
    #[setting(node = "environment", records, merge)]
    pub environment: Vec<Variable>,
}
