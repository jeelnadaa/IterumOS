// SPDX-License-Identifier: GPL-3.0-or-later
//! Firefox and VS Code with the settings from `adapters.kdl` (SPEC section 6.3).

use std::cell::RefCell;

use gtk::glib;
use iterum_components::{CodeBar, CodeMenu, Firefox, FirefoxTabs, ShowBar, VsCode};
use iterum_system::adapters::{self as files, Pair, quoted};
use iterum_ui::theme::{self, Look};

use crate::shell;

/// Everything we may ever write, to take it all back.
const FOX: [&str; 14] = [
    "sidebar.revamp",
    "sidebar.verticalTabs",
    "browser.compactmode.show",
    "browser.uidensity",
    "browser.toolbars.bookmarks.visibility",
    "browser.startup.homepage",
    "browser.startup.page",
    "browser.newtabpage.activity-stream.showSponsored",
    "browser.newtabpage.activity-stream.showSponsoredTopSites",
    "browser.newtabpage.activity-stream.feeds.section.topstories",
    "browser.urlbar.suggest.quicksuggest.sponsored",
    "browser.urlbar.suggest.quicksuggest.nonsponsored",
    "toolkit.legacyUserProfileCustomizations.stylesheets",
    "browser.tabs.allow_transparent_browser",
];
const CODE: [&str; 10] = [
    "editor.fontSize",
    "editor.fontFamily",
    "editor.minimap.enabled",
    "terminal.integrated.fontFamily",
    "window.menuBarVisibility",
    "window.autoDetectColorScheme",
    "window.titleBarStyle",
    "workbench.activityBar.location",
    "workbench.colorCustomizations",
    "files.autoSave",
];

thread_local! {
    static LAST: RefCell<String> = const { RefCell::new(String::new()) };
}

pub fn start() {
    adapt();
    std::mem::forget(shell().live.on_change(|_| adapt()));
    // A program that was started for the first time has its folder only now.
    glib::timeout_add_seconds_local(300, || {
        LAST.take();
        adapt();
        glib::ControlFlow::Continue
    });
}

fn fox(set: &Firefox) -> Vec<Pair> {
    let left = set.tabs == FirefoxTabs::Left;
    let mut p: Vec<Pair> = vec![
        ("sidebar.revamp", left.to_string()),
        ("sidebar.verticalTabs", left.to_string()),
        ("browser.compactmode.show", set.compact.to_string()),
        ("browser.uidensity", if set.compact { "1" } else { "0" }.into()),
        (
            "browser.toolbars.bookmarks.visibility",
            quoted(match set.bookmarks {
                ShowBar::Always => "always",
                ShowBar::NewTab => "newtab",
                ShowBar::Never => "never",
            }),
        ),
        ("browser.startup.page", if set.restore { "3" } else { "1" }.into()),
        ("toolkit.legacyUserProfileCustomizations.stylesheets", set.design.to_string()),
    ];
    if !set.home.trim().is_empty() {
        p.push(("browser.startup.homepage", quoted(set.home.trim())));
    }
    if set.quiet {
        p.extend(FOX.iter().filter(|k| k.contains("ponsored") || k.contains("topstories")).map(|k| (*k, "false".to_string())));
    }
    p
}

/// The bars of Firefox in the colours of the design. The page itself is left alone.
fn css(look: &Look) -> String {
    let colors = theme::colors(look);
    let of = |n: &str| colors.iter().find(|(k, _)| *k == n).map_or("#808080", |(_, c)| c.as_str());
    let (back, ink) = (of("surface"), of("text"));
    let share = if look.theme.material == iterum_components::Material::Flat { 100 } else { 72 };
    format!(
        "/* Written by IterumOS. Your own rules belong in userChrome.css. */\n\
         :root {{\n  --it-back: color-mix(in srgb, {back} {share}%, transparent);\n  --it-ink: {ink};\n  --it-accent: {accent};\n}}\n\
         #main-window, #navigator-toolbox {{ background: transparent !important; }}\n\
         #navigator-toolbox, #sidebar-main {{\n  background-color: var(--it-back) !important;\n  color: var(--it-ink) !important;\n  border-color: color-mix(in srgb, var(--it-ink) 12%, transparent) !important;\n}}\n\
         #nav-bar, #PersonalToolbar {{ background: transparent !important; }}\n\
         .tab-background {{ border-radius: {r}px !important; }}\n\
         .tab-background[selected] {{ background: color-mix(in srgb, var(--it-ink) 14%, transparent) !important; box-shadow: none !important; }}\n\
         #urlbar-background, #searchbar {{ border-radius: {r}px !important; background-color: color-mix(in srgb, var(--it-ink) 8%, transparent) !important; }}\n\
         #urlbar[focused] > #urlbar-background, #urlbar[open] > #urlbar-background {{ background-color: {back} !important; outline-color: var(--it-accent) !important; }}\n",
        accent = look.theme.accent,
        r = 8,
    )
}

fn code(set: &VsCode, look: &Look) -> Vec<Pair> {
    let mut p: Vec<Pair> = vec![
        ("editor.fontSize", set.font_size.to_string()),
        ("editor.minimap.enabled", set.minimap.to_string()),
        (
            "window.menuBarVisibility",
            quoted(match set.menu {
                CodeMenu::Shown => "classic",
                CodeMenu::Button => "compact",
                CodeMenu::Hidden => "hidden",
            }),
        ),
        (
            "workbench.activityBar.location",
            quoted(match set.icons {
                CodeBar::Side => "default",
                CodeBar::Top => "top",
                CodeBar::Hidden => "hidden",
            }),
        ),
        ("files.autoSave", quoted(if set.auto_save { "afterDelay" } else { "off" })),
    ];
    if set.design {
        let font = quoted(&format!("'{}', monospace", look.theme.code_font.replace('\'', "")));
        let accent = &look.theme.accent;
        let on = theme::text_on(accent);
        // Only what carries the accent. The colours of the code belong to the theme the user chose there.
        let colors: Vec<String> = [
            ("focusBorder", accent.as_str()),
            ("button.background", accent.as_str()),
            ("button.foreground", on),
            ("badge.background", accent.as_str()),
            ("badge.foreground", on),
            ("activityBarBadge.background", accent.as_str()),
            ("activityBarBadge.foreground", on),
            ("progressBar.background", accent.as_str()),
            ("tab.activeBorderTop", accent.as_str()),
            ("statusBarItem.remoteBackground", accent.as_str()),
            ("statusBarItem.remoteForeground", on),
        ]
        .into_iter()
        .map(|(k, v)| format!("        {}: {}", quoted(k), quoted(v)))
        .collect();
        p.extend([
            ("editor.fontFamily", font.clone()),
            ("terminal.integrated.fontFamily", font),
            ("window.autoDetectColorScheme", "true".into()),
            ("window.titleBarStyle", quoted("custom")),
            ("workbench.colorCustomizations", format!("{{\n{}\n    }}", colors.join(",\n"))),
        ]);
    }
    p
}

fn adapt() {
    let live = &shell().live;
    let (f, c, look) = (live.get::<Firefox>(), live.get::<VsCode>(), theme::look(live));
    let key = format!("{f:?} {c:?} {} {} {:?} {}", look.theme.accent, look.palette.surface, look.theme.material, look.dark);
    if LAST.with(|l| l.replace(key.clone()) == key) {
        return;
    }
    let (home, config) = (glib::home_dir(), glib::user_config_dir());
    for p in files::firefox_profiles(&home, &config) {
        let r =
            if f.enabled { files::firefox_on(&p, &fox(&f), f.design.then(|| css(&look)).as_deref()) } else { files::firefox_off(&p, &FOX) };
        if let Err(e) = r {
            eprintln!("Firefox wasn't set up: {e}");
        }
    }
    for p in files::code_folders(&config) {
        let r = if c.enabled { files::code_on(&p, &code(&c, &look)) } else { files::code_off(&p, &CODE) };
        if let Err(e) = r {
            eprintln!("VS Code wasn't set up: {e}");
        }
    }
}
