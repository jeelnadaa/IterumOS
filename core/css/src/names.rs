// SPDX-License-Identifier: GPL-3.0-or-later
//! The names that CSS can rely on. One that was published once keeps working, so what is behind it may change and the
//! name may not. The guide and the editor show this list.

/// A name, and what it is for the programs that draw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Name {
    /// With its dot, or without one for what HTML has as an element too.
    pub name: &'static str,
    /// The part it is in. Empty for parts themselves and for what is everywhere.
    pub inside: &'static str,
    /// What GTK calls it. Several are divided by a comma. Empty when GTK doesn't draw it.
    pub gtk: &'static str,
    /// Whose settings can be written in it.
    pub settings: &'static str,
    pub help: &'static str,
}

const fn part(name: &'static str, gtk: &'static str, settings: &'static str, help: &'static str) -> Name {
    Name { name, inside: "", gtk, settings, help }
}

const fn within(inside: &'static str, name: &'static str, gtk: &'static str, help: &'static str) -> Name {
    Name { name, inside, gtk, settings: "", help }
}

/// What the desktop is made of.
pub const PARTS: &[Name] = &[
    part(".taskbar", ".bar", "taskbar", "The taskbar."),
    part(".dock", ".dock", "dock", "The Dock."),
    part(".menu-bar", ".menubar", "menu-bar", "The menu bar at the top of the screen."),
    part(".desktop-strip", ".strip", "desktop-strip", "The strip with one piece for each desktop."),
    part(".desktop-clock", ".desktop-clock", "desktop-clock", "The clock on the desktop."),
    part(".start-menu", "window.layer-menu-start .sheet", "start-menu", "The Start menu."),
    part(".all-programs", "window.layer-menu-grid .grid", "", "All programs on the whole screen."),
    part(".search", "window.layer-menu-search .sheet", "search", "The search window."),
    part(".quick-settings", "window.layer-menu-quick .sheet", "quick-settings", "The quick settings or the control centre."),
    part(".notification-center", "window.layer-menu-center .sheet", "", "The list of notifications with the calendar."),
    part(".notification", ".note", "notifications", "One notification."),
    part(".switcher", "window.layer-switcher .sheet", "switcher", "The window switcher, Alt+Tab."),
    part(".overview", ".overview", "overview", "All windows and desktops at once."),
    part(".level", ".sheet.level", "", "What shows the volume or the brightness for a moment."),
    part(".shortcut-menu", "window.layer-menu-shortcuts .sheet", "", "The list of all shortcuts."),
    part(".screen-keyboard", ".sheet.keys", "", "The keyboard on the screen."),
    part(".screenshot-bar", ".shot-bar", "screenshots", "The buttons while taking a picture of the screen."),
    part(".permission", "window.layer-menu-permission .sheet", "", "The question for the password before the system changes."),
    part(".desktop-addon", ".addon-card", "", "An add-on on the desktop."),
    part(".panel", "window.bare .sheet, .note", "", "Every panel and menu of the desktop."),
    part(".lock-screen", "window.lock", "lock-screen", "The lock screen and the login."),
    part(".first-start", ".first", "", "The questions of the first start."),
    part(".desktop-frame", "", "desktop-frame", "The frame around the desktop."),
    part(".boot-animation", "", "boot-animation", "What is shown while the PC starts."),
    part(".wallpaper", "", "wallpaper", "The picture behind everything."),
    part(".pointer", "", "pointer", "The mouse pointer."),
    part(".keycap", ".keycap", "", "A key, where a shortcut is shown."),
];

const BARS: &[Name] = &[
    within(".taskbar", ".app", "button.task", "The button of a program. Only that of Firefox is .app.firefox."),
    within(".dock", ".app", "button.it-app", "The icon of a program. Only that of Firefox is .app.firefox."),
    within(".dock", ".trash", "button.it-trash", "The trash."),
    within(".taskbar .dock", ".icon", "image", "The picture in a button."),
    within(".taskbar .dock", ".indicator", ".mark", "The sign of a program that runs."),
    within(".taskbar", ".start", "button.start", "The Start button."),
    within(".taskbar .menu-bar", ".clock", ".it-clock", "Time and date."),
    within(".taskbar .menu-bar", ".desktops", ".desktops", "The numbers of the desktops."),
    within(".taskbar .menu-bar", ".badge", ".badge", "A number on a button."),
    within(".taskbar .menu-bar", ".search", ".it-search", "The button for searching."),
    within(".taskbar .menu-bar", ".overview", ".it-overview", "The button for all windows."),
    within(".taskbar .menu-bar", ".layout", ".it-layout", "The layout of the windows."),
    within(".taskbar .menu-bar", ".tray", ".it-tray", "The icons of programs that run in the background."),
    within(".taskbar .menu-bar", ".keyboard", ".it-keyboard", "The language of the keyboard."),
    within(".taskbar .menu-bar", ".status", ".it-status", "Network, sound and battery."),
    within(".taskbar .menu-bar", ".controls", ".it-controls", "The button of the control centre."),
    within(".taskbar .menu-bar", ".notifications", ".it-notifications", "The button of the notifications."),
    within(".taskbar .menu-bar", ".show-desktop", ".it-show-desktop", "The corner that shows the desktop."),
    within(".taskbar .menu-bar", ".title", ".it-title", "The title of the window in use."),
    within(".taskbar .menu-bar", ".monitor", ".it-monitor", "How busy the PC is."),
    within(".taskbar .menu-bar", ".weather", ".it-weather", "The weather."),
    within(".menu-bar", ".program", ".program", "The name of the program in use."),
    within(".desktop-strip", ".desktop", "button", "One desktop."),
    within(".desktop-clock", ".time", ".time", "The time."),
    within(".desktop-clock", ".date", ".date", "The date."),
    within(".desktop-clock", ".weather", ".sky", "The weather."),
];

const PANELS: &[Name] = &[
    within(".start-menu .all-programs", ".app", "button.app", "A program."),
    within(".start-menu .all-programs .search", ".field", "entry.find, entry", "The field to type in."),
    within(".start-menu", ".recent", "button.recent", "Something used lately."),
    within(".start-menu", ".user", ".face", "The picture of the user."),
    within(".start-menu .quick-settings", ".foot", ".foot", "The row at the bottom."),
    within(".start-menu .search", ".row", "row", "One line of the list."),
    within(".quick-settings", ".tile", ".tile, .switches button", "A switch such as Wi-Fi. It is .on when it is on."),
    within(".quick-settings", ".slider", ".slide, .fader", "Volume and brightness."),
    within(".quick-settings", ".player", ".now", "The music that plays."),
    within(".notification-center", ".notification", ".note", "One notification."),
    within(".notification-center", ".calendar", ".month", "The month."),
    within(".notification-center", ".day", ".month .day", "One day."),
    within(".notification-center", ".today", ".month .today", "The day of today."),
    within(".notification .notification-center", ".title", ".tile-name", "Its title."),
    within(".notification .notification-center", ".text", ".note-text", "Its text."),
    within(".notification .notification-center", ".close", ".away", "Its button for closing."),
    within(".switcher", ".window", ".item", "One window."),
    within(".switcher", ".chosen", ".here", "The window that is chosen."),
    within(".overview", ".window", "button.item", "One window."),
    within(".overview", ".desktop", ".desk", "One desktop. It is .current when it is in use."),
    within(".overview .desktop-strip .taskbar .menu-bar", ".current", ".here", "The one in use."),
    within(".overview", ".close", ".shut", "The button that closes a window."),
    within(".screen-keyboard", ".key", ".key", "One key."),
    within(".shortcut-menu", ".group", ".cheat-card", "Shortcuts that belong together."),
    within(".shortcut-menu", ".row", ".cheat-line", "One shortcut."),
    within(".lock-screen", ".clock", ".clock", "The time."),
    within(".lock-screen", ".date", ".date", "The date."),
    within(".lock-screen", ".user", ".face", "The picture of the user."),
    within(".lock-screen", ".name", ".name", "The name of the user."),
    within(".lock-screen", ".field", ".pass", "The field for the password."),
];

/// What is everywhere: in the desktop and in every program.
const COMMON: &[Name] = &[
    part("button", "button", "", "A button."),
    part(".primary", "button.suggested-action", "", "The button that does what the window is for."),
    part(".danger", "button.destructive-action", "", "A button that deletes something."),
    part("input", "entry, spinbutton", "", "A field to type in."),
    part("textarea", "textview", "", "A large field for text."),
    part("select", "dropdown > button", "", "A choice that opens a list."),
    part("switch", "switch", "", "A switch. It is :checked when it is on."),
    part("checkbox", "check", "", "A box for a tick."),
    part("radio", "radio", "", "A circle, of which one is chosen."),
    part("slider", "scale", "", "A slider."),
    part("progress", "progressbar", "", "How far something is."),
    part("ul", "list, listview", "", "A list."),
    part("li", "row, listview > row", "", "One line of a list. It is :selected when it is chosen."),
    part("table", "columnview", "", "A table."),
    part("label", "label", "", "Text."),
    part("img", "image, picture", "", "A picture or an icon."),
    part("h1", ".title", "", "The title of a page."),
    part("h2", ".heading", "", "A heading."),
    part("hr", "separator", "", "A line between things."),
    part("menu", "popover > contents, menu", "", "A menu that opens over a window."),
    part("tab", "notebook > header > tabs > tab, tabbar tab", "", "A tab. It is :checked when it is in front."),
    part("tooltip", "tooltip", "", "The small help text under the pointer."),
    part("scrollbar", "scrollbar", "", "A bar for scrolling."),
    part("sidebar", ".side", "", "The bar at the side of a program."),
    part("titlebar", "headerbar, .head", "title-bar", "The row at the top of a window."),
    part("header", "headerbar, .head", "", "The same row."),
    part(".search-field", "entry.search, .find", "", "A field for searching."),
    part(".card", ".card", "", "A box with things that belong together."),
    part(".muted", ".muted", "", "Text that is less important."),
];

/// Classes of `window` and `titlebar` that say how a window is. Any other class of `window` is the name of a program.
pub const STATES: &[(&str, &str)] = &[
    ("focused", "The window in use."),
    ("unfocused", "A window that isn't in use."),
    ("fullscreen", "A window that fills the whole screen."),
    ("opening", "A window that opens. For its movement."),
    ("closing", "A window that closes. For its movement."),
    ("moving", "A window that changes place or size. For its movement."),
    ("minimizing", "A window that is minimized or comes back. For its movement."),
    ("fading", "Windows when another one gets the focus. For their movement."),
    ("border", "The border when it changes its colour. For its movement."),
];

/// What a style can take from the theme: `var(--surface)`. They follow the wallpaper, and light and dark.
pub const VARIABLES: &[(&str, &str)] = &[
    ("accent", "The colour for what is chosen."),
    ("on-accent", "Text on that colour."),
    ("accent-text", "The same colour, easy to read as text."),
    ("accent-shape", "The same colour for lines and small shapes."),
    ("background", "Behind everything in a window."),
    ("surface", "Fields, lists and cards."),
    ("raised", "Buttons and menus."),
    ("text", "Text."),
    ("muted", "Text that is less important."),
    ("line", "Lines between things."),
    ("hover", "What the pointer is on."),
    ("pressed", "What is pressed or chosen."),
    ("well", "A hollow to type or slide in."),
    ("hairline", "A very thin line."),
    ("good", "All is well."),
    ("bad", "Something is wrong."),
    ("tint", "The colour in the glass."),
    ("frame", "The frame around the desktop, and the bar in it."),
    ("frame-text", "Text on the frame."),
    ("frame-muted", "Less important text on the frame."),
    ("frame-accent", "The colour for what is chosen on the frame."),
    ("radius", "How round panels are."),
    ("radius-small", "How round buttons are."),
    ("opacity", "How solid panels are."),
    ("font", "The font for text."),
    ("heading-font", "The font for headings."),
    ("code-font", "The font for code."),
    ("font-size", "The size of text."),
];

/// Every name, for the guide and for completion.
pub fn all() -> impl Iterator<Item = &'static Name> {
    PARTS.iter().chain(BARS).chain(PANELS).chain(COMMON)
}

/// What a name is inside of a part, or everywhere.
pub fn find(name: &str, inside: Option<&str>) -> Option<&'static Name> {
    let here = |n: &&Name| inside.is_some_and(|i| n.inside.split(' ').any(|p| p == i)) && n.name == name;
    BARS.iter()
        .chain(PANELS)
        .find(here)
        .or_else(|| PARTS.iter().chain(COMMON).find(|n| n.name == name && (inside.is_none() || !is_part(n))))
}

/// Whether it is a part of the desktop, and not something that is everywhere.
pub fn is_part(n: &Name) -> bool {
    n.inside.is_empty() && PARTS.iter().any(|p| p.name == n.name)
}

/// The name of a panel for the compositor, which softens what is behind it.
pub fn panel(selector: &str) -> Option<String> {
    let name = match selector {
        ".taskbar" => "taskbar",
        ".dock" => "dock",
        ".menu-bar" => "menubar",
        ".notification" => "notifications",
        ".overview" => "menu-overview",
        ".level" => "level",
        ".screen-keyboard" => "keyboard",
        ".panel" => "*",
        _ => PARTS.iter().find(|n| n.name == selector)?.gtk.strip_prefix("window.layer-")?.split(' ').next()?,
    };
    Some(format!("iterum-{name}"))
}

/// The part with these settings.
pub fn of_settings(component: &str) -> Option<&'static Name> {
    PARTS.iter().chain(COMMON).find(|n| n.settings == component)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::select::{join, parts};

    #[test]
    fn the_list_is_sound() {
        let mut seen = std::collections::BTreeSet::new();
        for n in all() {
            assert!(!n.help.is_empty() && n.help.ends_with('.'), "{}", n.name);
            for i in n.inside.split(' ') {
                assert!(seen.insert((i, n.name)), "{} is there twice in {i}", n.name);
                assert!(i.is_empty() || PARTS.iter().any(|p| p.name == i), "{i}");
            }
            for g in n.gtk.split(", ").filter(|g| !g.is_empty()) {
                assert_eq!(join(&parts(g)), g);
            }
        }
        assert_eq!(find(".app", Some(".dock")).unwrap().gtk, "button.it-app");
        assert_eq!(find(".clock", Some(".taskbar")).unwrap().gtk, ".it-clock");
        assert_eq!(find("button", Some(".dock")).unwrap().gtk, "button");
        assert!(find(".app", None).is_none() && find(".taskbar", Some(".dock")).is_none());
        // The search window and the button for it have the same name, in different places.
        assert_ne!(find(".search", None).unwrap().gtk, find(".search", Some(".taskbar")).unwrap().gtk);
    }
}
