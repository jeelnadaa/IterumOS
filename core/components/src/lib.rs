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
mod kuroko;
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
pub use kuroko::*;
pub use look::*;
pub use net::*;
pub use parts::*;
pub use rules::*;
pub use shell::*;
pub use tone::*;
pub use typing::*;
pub use windows::*;

/// Marks a text that is translated where it is shown, such as one in a list of constants.
pub const fn tr_later(text: &'static str) -> &'static str {
    text
}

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
        Kuroko::info(),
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
        SettingsWindow::info(),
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

#[cfg(test)]
mod tests {
    use iterum_css::settings::{is_open, read, text};

    /// What `iterumctl css of` and "Copy as CSS" write must be read as the same value.
    #[test]
    fn every_setting_can_be_written_in_css_and_read_again() {
        let mut n = 0;
        for info in super::all() {
            for s in info.settings.iter().filter(|s| is_open(info, s)) {
                let Some(t) = text(s, &s.default) else { continue };
                assert_eq!(read(s, &t).as_ref(), Ok(&s.default), "{}.{}: {t}", info.name, s.key);
                n += 1;
            }
        }
        // Enough to know that the loop above looked at something.
        assert!(n > 200, "{n}");
    }

    #[test]
    fn css_moves_windows_makes_rules_and_takes_glass_away() {
        use crate::{AnimationStyle, Animations, Moment, WindowRule};
        use iterum_schema::Component;
        let t = std::env::temp_dir().join(format!("iterum-css-parts-{}", std::process::id()));
        std::fs::create_dir_all(t.join("user")).unwrap();
        std::fs::write(t.join("user/animations.kdl"), "animations {\n    animation \"window-open\" style=\"slide\" duration=90\n}\n")
            .unwrap();
        std::fs::write(
            t.join("user/style.css"),
            "window { animation: 500ms cubic-bezier(0, 1, 1, 1) }\nwindow.closing { animation: none }\nwindow[title=\"A\"] { opacity: 50%; border-radius: 3px }\n.dock { backdrop-filter: none }",
        )
        .unwrap();
        let paths = iterum_config::Paths { themes: vec![], user: t.join("user"), state: t.join("state") };
        let c = iterum_config::Config::load(paths, super::all());
        std::fs::remove_dir_all(&t).unwrap();
        assert!(c.problems().is_empty(), "{:?}", c.problems());
        let a: Animations = c.get();
        let of = |m| a.animations.iter().find(|a| a.moment == m).cloned().unwrap();
        assert_eq!((of(Moment::WindowOpen).duration, of(Moment::WindowOpen).curve.as_str()), (500, "css-window-open"));
        assert_eq!(of(Moment::WindowOpen).style, AnimationStyle::Slide, "what the CSS says nothing about stays");
        assert_eq!(of(Moment::WindowClose).style, AnimationStyle::None);
        assert_eq!((a.curves.len(), a.curves[0].x2), (1, 1.0));
        let r = WindowRule::from_values(&c.css_window_rules()[0].values);
        assert_eq!((r.title.as_deref(), r.opacity, r.opacity_inactive, r.corner_radius), (Some("A"), Some(0.5), Some(0.5), Some(3)));
        assert_eq!(c.css_panels(), [("iterum-dock".to_string(), false)]);
    }

    /// Whoever adds a part decides whether a style that somebody shares may change it.
    #[test]
    fn what_is_open_to_css_is_known() {
        let open: Vec<&str> = super::all().iter().filter(|i| i.settings.iter().any(|s| is_open(i, s))).map(|i| i.name).collect();
        assert_eq!(
            open.join(" "),
            "theme wallpaper desktop-frame screen-colors taskbar desktop-strip desktop-clock clocks weather dock menu-bar start-menu search switcher overview notifications quick-settings lock-screen boot-animation windows glass title-bar snapping desktops tiling dwindle master scrolling tabs animations pointer file-manager terminal task-manager screenshots firefox vscode"
        );
    }
}
