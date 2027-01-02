// SPDX-License-Identifier: GPL-3.0-or-later
//! Which parts are on which page. The most used settings stand at the top of a page, and
//! everything else follows in sections that open with a click. Nothing is left out: a part that no
//! page names is put on the last one.

use iterum_schema::ComponentInfo;

pub struct Page {
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub group: &'static str,
    /// Cards at the top, with settings as `part.setting`.
    pub top: &'static [&'static [&'static str]],
    pub parts: &'static [&'static str],
    /// Whether it can be different for one program.
    pub per_app: bool,
}

const fn page(
    group: &'static str,
    id: &'static str,
    title: &'static str,
    icon: &'static str,
    top: &'static [&'static [&'static str]],
    parts: &'static [&'static str],
) -> Page {
    Page { id, title, icon, group, top, parts, per_app: matches!(id.as_bytes(), b"look" | b"windows" | b"css") }
}

pub const PAGES: [Page; 33] = [
    page("", "look", "Look", "applications-graphics-symbolic", &[], &["theme", "parts", "pointer", "animations"]),
    page(
        "",
        "wallpaper",
        "Wallpaper",
        "preferences-desktop-wallpaper-symbolic",
        &[&["wallpaper.picture"]],
        &["wallpaper", "desktop-frame", "desktop-clock", "lock-screen"],
    ),
    page(
        "",
        "windows",
        "Windows",
        "window-symbolic",
        &[
            &["title-bar.buttons-side", "snapping.enabled", "snapping.gap", "windows.border-width"],
            &["windows.focus", "windows.dim-inactive"],
        ],
        &["windows", "glass", "title-bar", "snapping", "switcher", "overview", "rules"],
    ),
    page(
        "",
        "layouts",
        "Layouts",
        "view-dual-symbolic",
        &[&["tiling.layout", "desktops.count", "desktops.automatic"]],
        &["tiling", "desktops", "dwindle", "master", "scrolling", "tabs"],
    ),
    page("", "css", "Your own CSS", "iterum-code-symbolic", &[], &[]),
    page("", "shortcuts", "Shortcuts", "input-keyboard-symbolic", &[], &["shortcuts", "gestures", "hot-corners", "automation"]),
    page(
        "",
        "notifications",
        "Notifications",
        "preferences-system-notifications-symbolic",
        &[&["notifications.do-not-disturb", "notifications.position", "notifications.on-lock-screen"]],
        &["notifications"],
    ),
    page("PC", "screens", "Screens", "video-display-symbolic", &[], &["screens", "screen-colors"]),
    page("PC", "sound", "Sound", "audio-volume-high-symbolic", &[], &["sound"]),
    page("PC", "camera", "Camera", "camera-web-symbolic", &[], &[]),
    page("PC", "network", "Network", "network-wireless-symbolic", &[], &["proxy"]),
    page("PC", "bluetooth", "Bluetooth", "bluetooth-active-symbolic", &[], &["bluetooth"]),
    page("PC", "printers", "Printers", "printer-symbolic", &[], &[]),
    page("PC", "sharing", "Sharing", "network-workgroup-symbolic", &[], &["remote"]),
    page("PC", "kuroko", "Kuroko", "iterum-kuroko-symbolic", &[], &["kuroko"]),
    page("PC", "storage", "Storage", "drive-harddisk-symbolic", &[], &["drives"]),
    page("PC", "backup", "Backup", "folder-download-symbolic", &[], &["backup"]),
    page("PC", "power", "Power", "battery-symbolic", &[&["power.screen-off-after", "power.lid", "power.sleep-after"]], &["power"]),
    page("PC", "security", "Security", "security-high-symbolic", &[], &[]),
    page("PC", "privacy", "Privacy", "changes-prevent-symbolic", &[], &[]),
    page("PC", "people", "People", "avatar-default-symbolic", &[], &[]),
    page("PC", "time", "Time", "preferences-system-time-symbolic", &[], &["clocks"]),
    page(
        "PC",
        "access",
        "Easier to use",
        "avatar-default-symbolic",
        &[&[
            "theme.high-contrast",
            "theme.reduce-motion",
            "theme.font-size",
            "keyboard.sticky-keys",
            "screen-colors.filter",
            "pointer.size",
        ]],
        &["screen-reader"],
    ),
    page("PC", "language", "Language", "preferences-desktop-locale-symbolic", &[], &["typing"]),
    page("PC", "drivers", "Drivers", "applications-system-symbolic", &[], &[]),
    page("PC", "about", "About", "utilities-system-monitor-symbolic", &[], &[]),
    page(
        "More",
        "bars",
        "Bars and menus",
        "view-app-grid-symbolic",
        &[],
        &["taskbar", "dock", "menu-bar", "start-menu", "search", "quick-settings", "desktop-strip", "weather"],
    ),
    page("More", "gallery", "Gallery", "emblem-photos-symbolic", &[], &[]),
    page("More", "addons", "Add-ons", "list-add-symbolic", &[], &["addons"]),
    page("More", "boot", "Boot animation", "system-shutdown-symbolic", &[], &["boot-animation"]),
    page("More", "input", "Devices", "input-mouse-symbolic", &[], &["keyboard", "mouse", "touchpad", "devices"]),
    page("More", "move-in", "Move in", "folder-download-symbolic", &[], &[]),
    page(
        "More",
        "programs",
        "Programs",
        "view-grid-symbolic",
        &[],
        &["file-manager", "terminal", "task-manager", "settings-window", "screenshots", "firefox", "vscode"],
    ),
];

/// The number of the page with this name, or with the part of this name.
pub fn find(name: &str) -> Option<usize> {
    PAGES.iter().position(|p| p.parts.contains(&name)).or_else(|| PAGES.iter().position(|p| p.id == name))
}

/// The parts of a page. Parts nobody sorted yet, such as those of add-ons, are on the last page.
pub fn parts(n: usize, all: &[&'static ComponentInfo]) -> Vec<&'static ComponentInfo> {
    let mut out: Vec<_> = PAGES[n].parts.iter().filter_map(|p| all.iter().find(|i| i.name == *p).copied()).collect();
    if n + 1 == PAGES.len() {
        out.extend(all.iter().filter(|i| !PAGES.iter().any(|p| p.parts.contains(&i.name))));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_is_on_one_page_and_every_name_exists() {
        let all = iterum_components::all();
        for i in &all {
            assert_eq!(PAGES.iter().filter(|p| p.parts.contains(&i.name)).count(), 1, "{} needs a page", i.name);
            assert!(find(i.name).is_some());
        }
        for p in &PAGES {
            for n in p.parts {
                assert!(all.iter().any(|i| i.name == *n), "there is no part {n}");
            }
            for s in p.top.iter().copied().flatten() {
                let (part, key) = s.split_once('.').unwrap();
                let i = all.iter().find(|i| i.name == part).unwrap_or_else(|| panic!("there is no part {part}"));
                assert!(i.settings.iter().any(|s| s.key == key), "there is no setting {s}");
            }
        }
        let shown: usize = (0..PAGES.len()).map(|n| parts(n, &all).len()).sum();
        assert_eq!(shown, all.len());
    }

    #[test]
    fn a_part_and_a_page_with_the_same_name_are_the_same_place() {
        for p in PAGES.iter().filter(|p| iterum_components::all().iter().any(|i| i.name == p.id)) {
            assert!(p.parts.contains(&p.id), "{}", p.id);
        }
    }
}
