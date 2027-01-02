// SPDX-License-Identifier: GPL-3.0-or-later
//! Every customizable part of IterumOS, declared once.
//!
//! Adding a setting here gives it a place in the files, a control in Settings,
//! a command and a help page. The program that uses it reads it with
//! `config.get::<Taskbar>()`.

mod access;
pub mod action;
pub mod adapters;
pub mod addons;
mod apps;
mod clocks;
pub mod codes;
pub mod input;
pub mod keys;
pub mod look;
mod net;
pub mod palette;
pub mod parts;
pub mod rules;
pub mod screens;
pub mod shell;
pub mod tone;
mod typing;
mod windows;

pub use access::*;
pub use action::Action;
pub use adapters::*;
pub use addons::*;
pub use apps::*;
pub use clocks::*;
pub use input::*;
use iterum_schema::{Component, ComponentInfo};
pub use look::*;
pub use net::*;
pub use parts::*;
pub use rules::*;
pub use shell::*;
pub use tone::*;
pub use typing::*;
pub use windows::*;

/// In the order Settings shows them.
pub fn all() -> Vec<&'static ComponentInfo> {
    vec![
        Theme::info(),
        Wallpaper::info(),
        DesktopFrame::info(),
        ScreenColors::info(),
        Taskbar::info(),
        DesktopStrip::info(),
        DesktopClock::info(),
        Clocks::info(),
        Weather::info(),
        Dock::info(),
        MenuBar::info(),
        StartMenu::info(),
        Search::info(),
        Switcher::info(),
        Overview::info(),
        Notifications::info(),
        QuickSettings::info(),
        LockScreen::info(),
        BootAnimation::info(),
        Windows::info(),
        Glass::info(),
        TitleBar::info(),
        Snapping::info(),
        Desktops::info(),
        Tiling::info(),
        Dwindle::info(),
        Master::info(),
        Scrolling::info(),
        Tabs::info(),
        Animations::info(),
        Parts::info(),
        Rules::info(),
        Shortcuts::info(),
        Gestures::info(),
        HotCorners::info(),
        Sound::info(),
        Drives::info(),
        Bluetooth::info(),
        Proxy::info(),
        Remote::info(),
        Backup::info(),
        Addons::info(),
        ScreenReader::info(),
        Keyboard::info(),
        Typing::info(),
        Mouse::info(),
        Touchpad::info(),
        Devices::info(),
        Pointer::info(),
        Screens::info(),
        Power::info(),
        Automation::info(),
        FileManager::info(),
        Terminal::info(),
        TaskManager::info(),
        Screenshots::info(),
        Firefox::info(),
        VsCode::info(),
    ]
}

/// Reads the user's config from the normal places.
/// The settings as one program sees them: what was chosen only for it counts too.
pub fn load_for(app: &str) -> iterum_config::Config {
    iterum_config::Config::load_for(iterum_config::Paths::standard(), all(), Some(app))
}

/// For a program that stays open and follows changes.
#[cfg(target_os = "linux")]
pub fn load_watched(app: Option<&str>) -> (iterum_config::Config, std::io::Result<iterum_config::Watcher>) {
    iterum_config::Config::load_watched(iterum_config::Paths::standard(), all(), app)
}

pub fn load() -> iterum_config::Config {
    iterum_config::Config::load(iterum_config::Paths::standard(), all())
}
