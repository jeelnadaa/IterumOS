// SPDX-License-Identifier: GPL-3.0-or-later
//! Gives programs that aren't ours the design (SPEC section 6.1). What it says is made in
//! `iterum_ui::others`. Here it is put where the programs look for it.
//!
//! What the user wrote stays: our parts are files of their own, and files we didn't make are left alone.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use gtk::{gio, glib, prelude::*};
use iterum_components::{Pointer, Theme, TitleBar, WindowButton, Windows};
use iterum_system::own_look;
use iterum_ui::others::{self, Shape};
use iterum_ui::{kvantum, theme};

use crate::shell;

const IMPORT: &str = "@import url(\"iterum.css\");";
/// Stands in the files for Qt that are ours. Without it they belong to the user.
const MINE: &str = "# Written by IterumOS. Remove this line to keep your own changes.";
const GTK3: &str = "/usr/share/themes/adw-gtk3";
const KVANTUM: &str = "/usr/share/Kvantum";

thread_local! {
    static LAST: RefCell<String> = const { RefCell::new(String::new()) };
    /// A theme is only read again when its name changes, so there are two that take turns.
    static TURN: Cell<bool> = const { Cell::new(false) };
}

pub fn start() {
    dress();
    proxy();
    // Also when only the file of one program changed, which is no part of the desktop. `dress` looks itself.
    std::mem::forget(shell().live.on_change(|_| {
        dress();
        proxy();
    }));
    // For colours that follow the time of day.
    glib::timeout_add_seconds_local(60, || {
        dress();
        glib::ControlFlow::Continue
    });
}

/// Writes only what is different, and never leaves half a file.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|t| t == text) {
        return Ok(());
    }
    // A file that is a link, such as into a folder of dotfiles, stays one.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".iterum-new");
    let new = path.with_file_name(name);
    std::fs::write(&new, text)?;
    std::fs::rename(&new, &path)
}

/// The user's style sheet with our line in it, or without it.
fn with_import(text: &str, on: bool) -> String {
    let rest: String = text.lines().filter(|l| l.trim() != IMPORT).map(|l| format!("{l}\n")).collect();
    // An import has to stand before everything else.
    if on { format!("{IMPORT}\n{rest}") } else { rest }
}

/// Writes one of the files for Qt, unless the user has their own.
pub fn write_mine(path: &Path, text: &str) -> std::io::Result<bool> {
    let now = std::fs::read_to_string(path).unwrap_or_default();
    if !now.is_empty() && !now.starts_with(MINE) {
        return Ok(false);
    }
    write(path, &format!("{MINE}\n{text}")).map(|()| true)
}

fn remove_mine(path: &Path) {
    if std::fs::read_to_string(path).is_ok_and(|t| t.starts_with(MINE)) {
        let _ = std::fs::remove_file(path);
    }
}

/// Where the buttons are, in the words of GNOME: `close,minimize:maximize`.
fn button_layout(bar: &TitleBar) -> String {
    let all: Vec<&str> = bar
        .buttons
        .iter()
        .map(|b| match b {
            WindowButton::Minimize => "minimize",
            WindowButton::Maximize => "maximize",
            WindowButton::Close => "close",
        })
        .collect();
    let all = all.join(",");
    if bar.buttons_side == iterum_components::Side::Left { format!("{all}:") } else { format!("appmenu:{all}") }
}

/// Changes a setting of GNOME. Programs and the portal read them on every desktop.
fn tell(schema: &str, changes: &[(&str, glib::Variant)]) {
    let Some(source) = gio::SettingsSchemaSource::default() else { return };
    let Some(known) = source.lookup(schema, true) else { return };
    let s = gio::Settings::new(schema);
    for (key, v) in changes.iter().filter(|(k, _)| known.has_key(k)) {
        if s.value(key) != *v
            && let Err(e) = s.set_value(key, v)
        {
            eprintln!("{schema} {key}: {e}");
        }
    }
}

/// Browsers and other programs with a window ask GNOME's settings for the way to the internet. Whether the middle button
/// pastes stands there, too.
fn proxy() {
    use iterum_components::{Proxy, ProxyHow};
    let paste = shell().live.get::<iterum_components::Mouse>().middle_click_paste;
    tell("org.gnome.desktop.interface", &[("gtk-enable-primary-paste", paste.to_variant())]);
    let p: Proxy = shell().live.get();
    let server = p.server();
    let mode = match p.how {
        ProxyHow::Script if !p.script.is_empty() => "auto",
        ProxyHow::Address if server.is_some() => "manual",
        _ => "none",
    };
    let (socks, http) = match server {
        Some(s) if s.socks => (Some(s), None),
        s => (None, s),
    };
    for (kind, s) in [("http", &http), ("https", &http), ("socks", &socks)] {
        let (host, port) = s.as_ref().map_or(("", 0), |s| (s.host.as_str(), s.port));
        tell(&format!("org.gnome.system.proxy.{kind}"), &[("host", host.to_variant()), ("port", i32::from(port).to_variant())]);
    }
    // Last, when everything it points to is there.
    let rest = [("autoconfig-url", p.script.to_variant()), ("ignore-hosts", p.except.to_variant()), ("mode", mode.to_variant())];
    tell("org.gnome.system.proxy", &rest);
}

fn dress() {
    let live = &shell().live;
    let (set, windows, bar, pointer) = (live.get::<Theme>(), live.get::<Windows>(), live.get::<TitleBar>(), live.get::<Pointer>());
    let look = theme::look(live);
    let own = live.with(|c| c.apps().iter().map(|a| own_text(c.paths(), a)).collect::<String>());
    let css = live.with(|c| own_css(c, &look, None));
    // What is only for one program is in none of the above.
    let sheets = live.with(|c| format!("{:?}", c.sheets()));
    let key = format!("{look:?} {} {bar:?} {pointer:?} {} {own} {sheets}", windows.corner_radius, set.other_programs);
    if LAST.with(|l| l.replace(key.clone()) == key) {
        return;
    }
    if let Err(e) = if set.other_programs { put_on(&look, &windows, bar, &pointer, css) } else { take_off() } {
        eprintln!("Other programs didn't get the design: {e}");
    }
    // In CSS a program is called `firefox`, and its window `org.mozilla.firefox`.
    let ids = |a: String| {
        let all = iterum_ui::controls::programs();
        let fits = all.iter().filter_map(|p| Some(p.id()?.trim_end_matches(".desktop").to_string()));
        let found: Vec<String> = fits.filter(|id| iterum_css::settings::is_program(&a, id)).collect();
        if found.is_empty() { vec![a] } else { found }
    };
    let apps: Vec<String> =
        if set.other_programs { live.with(iterum_config::Config::apps).into_iter().flat_map(ids).collect() } else { vec![] };
    forget_others(&apps);
    for a in apps.iter().filter(|a| !a.starts_with("org.iterum.")) {
        if let Err(e) = put_on_one(a) {
            eprintln!("{a} didn't get its own look: {e}");
        }
    }
}

// -- one program with a look of its own (SPEC section 6.2)

/// The user's CSS for light and dark, for GTK 4 and GTK 3.
fn own_css(c: &iterum_config::Config, look: &theme::Look, app: Option<&str>) -> [String; 4] {
    // Most people have none, and a program that is started right after a change shouldn't find the old look.
    if c.sheets().is_empty() {
        return Default::default();
    }
    let as_if = |dark| if look.dark == dark { look.clone() } else { theme::look_of(c, dark) };
    let (light, dark) = (as_if(false), as_if(true));
    [(&light, false), (&dark, false), (&light, true), (&dark, true)].map(|(l, old)| iterum_ui::own_css::for_others(c, l, app, old))
}

fn own_text(paths: &iterum_config::Paths, app: &str) -> String {
    std::fs::read_to_string(paths.user.join("apps").join(format!("{app}.kdl"))).unwrap_or_default()
}

/// Where the styles for one program are.
fn own_folder(app: &str) -> PathBuf {
    own_look::folder().join(app)
}

/// Writes the styles for one program into a folder of their own.
fn put_on_one(app: &str) -> std::io::Result<()> {
    let c = iterum_components::load_for(app);
    let set: Theme = c.get();
    let look = theme::look_of(&c, theme::is_dark(&set));
    let windows: Windows = c.get();
    let shape = Shape { bar: c.get(), corners: windows.corner_radius, css: own_css(&c, &look, Some(app)) };
    let folder = own_folder(app);
    let config = glib::user_config_dir();
    // Whatever the user has there stays, such as other files of qt6ct.
    for p in own_look::PLACES {
        std::fs::create_dir_all(folder.join(p))?;
        for e in std::fs::read_dir(config.join(p)).into_iter().flatten().flatten() {
            let to = folder.join(p).join(e.file_name());
            if !to.exists() && e.path().is_file() {
                std::fs::copy(e.path(), to)?;
            }
        }
    }
    // Both schemes are the same here: this program is light or dark whatever the others are.
    let css = others::libadwaita(&look, &look, &shape) + &others::fonts(&look);
    write(&folder.join("gtk-4.0/iterum.css"), &css)?;
    let own = std::fs::read_to_string(config.join("gtk-4.0/gtk.css")).unwrap_or_default();
    write(&folder.join("gtk-4.0/gtk.css"), &with_import(&own, true))?;
    let name = own_theme(app);
    let to = themes().join(&name);
    write(
        &to.join("index.theme"),
        &format!("[Desktop Entry]\nType=X-GNOME-Metatheme\nName={name}\nComment=The look you chose for {app}\n"),
    )?;
    let (four, three) = (others::gtk4(&look, &shape) + &others::fonts(&look), base_of_three(&look));
    let three = others::gtk3(&look, &shape, &three) + &others::fonts(&look);
    for f in ["gtk.css", "gtk-dark.css"] {
        write(&to.join("gtk-4.0").join(f), &four)?;
        write(&to.join("gtk-3.0").join(f), &three)?;
    }
    let in_qt = theme::Look { parts: iterum_ui::own_css::for_qt(&c, &look, Some(app)), ..look.clone() };
    qt(&in_qt, &shape, &icons_of(&look), &folder)?;
    // Last, because with this file the look counts.
    let scheme = if look.dark { "prefer-dark" } else { "prefer-light" };
    write(&folder.join(own_look::EXTRA), &format!("GTK_THEME={}\nADW_DEBUG_COLOR_SCHEME={scheme}\n", own_theme(app)))
}

/// Programs that have no look of their own any more are started like all others.
fn forget_others(apps: &[String]) {
    for e in std::fs::read_dir(own_look::folder()).into_iter().flatten().flatten() {
        if !apps.iter().any(|a| *a == e.file_name().to_string_lossy()) {
            let _ = std::fs::remove_file(e.path().join(own_look::EXTRA));
        }
    }
}

/// The name of a theme only for this program.
fn own_theme(app: &str) -> String {
    format!("Iterum-for-{}", app.replace(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-', "_"))
}

fn base_of_three(look: &theme::Look) -> String {
    if look.dark { format!("{GTK3}-dark") } else { GTK3.to_string() }
}

fn icons_of(look: &theme::Look) -> String {
    match look.theme.icons.as_str() {
        "Iterum" if look.theme.material == iterum_components::Material::Flat => {
            iterum_components::palette::icon_theme(&look.palette).to_string()
        }
        "Papirus" if look.dark => "Papirus-Dark".into(),
        own => own.to_string(),
    }
}

fn themes() -> PathBuf {
    glib::user_data_dir().join("themes")
}

fn put_on(look: &theme::Look, windows: &Windows, bar: TitleBar, pointer: &Pointer, css: [String; 4]) -> std::io::Result<()> {
    let live = &shell().live;
    let (dark, light) = (theme::look_as(live, true), theme::look_as(live, false));
    let buttons = button_layout(&bar);
    let shape = Shape { bar, corners: windows.corner_radius, css };
    let config = glib::user_config_dir();

    // libadwaita
    write(&config.join("gtk-4.0/iterum.css"), &others::libadwaita(&dark, &light, &shape))?;
    let own = config.join("gtk-4.0/gtk.css");
    write(&own, &with_import(&std::fs::read_to_string(&own).unwrap_or_default(), true))?;

    // GTK 3 and GTK 4
    let base = base_of_three(look);
    let turn = !TURN.get();
    TURN.set(turn);
    let name = if turn { "Iterum-1" } else { "Iterum-2" };
    let folder = themes().join(name);
    write(
        &folder.join("index.theme"),
        &format!("[Desktop Entry]\nType=X-GNOME-Metatheme\nName={name}\nComment=The IterumOS design for other programs\n"),
    )?;
    write(&folder.join("gtk-4.0/gtk.css"), &others::gtk4(look, &shape))?;
    write(&folder.join("gtk-4.0/gtk-dark.css"), &others::gtk4(&dark, &shape))?;
    let three = Path::new(&base).join("gtk-3.0/gtk.css").is_file();
    if three {
        write(&folder.join("gtk-3.0/gtk.css"), &others::gtk3(look, &shape, &base))?;
        // Asked for by programs that want to be dark themselves.
        write(&folder.join("gtk-3.0/gtk-dark.css"), &others::gtk3(&dark, &shape, &format!("{GTK3}-dark")))?;
    }

    // What the portal passes on to browsers, Electron and Flatpaks
    let t = &look.theme;
    let icons = icons_of(look);
    tell(
        "org.gnome.desktop.interface",
        &[
            ("color-scheme", if look.dark { "prefer-dark" } else { "prefer-light" }.to_variant()),
            ("accent-color", others::gnome_accent(&t.accent).to_variant()),
            ("icon-theme", icons.to_variant()),
            ("font-name", format!("{} {}", t.font, t.font_size).to_variant()),
            ("document-font-name", format!("{} {}", t.font, t.font_size).to_variant()),
            ("monospace-font-name", format!("{} {}", t.code_font, t.font_size).to_variant()),
            ("cursor-theme", pointer.theme.to_variant()),
            ("cursor-size", (pointer.size as i32).to_variant()),
            ("enable-animations", (!t.reduce_motion).to_variant()),
            // Last, because it makes open programs look again.
            ("gtk-theme", name.to_variant()),
        ],
    );
    tell("org.gnome.desktop.a11y.interface", &[("high-contrast", t.high_contrast.to_variant())]);
    tell("org.gnome.desktop.wm.preferences", &[("button-layout", buttons.to_variant())]);

    let in_qt = theme::Look { parts: live.with(|c| iterum_ui::own_css::for_qt(c, look, None)), ..look.clone() };
    qt(&in_qt, &shape, &icons, &config)
}

/// Qt 5 and Qt 6 use qt6ct for colours, icons and fonts, and Kvantum for the glass.
fn qt(look: &theme::Look, shape: &Shape, icons: &str, config: &Path) -> std::io::Result<()> {
    let mut style = "Fusion";
    if Path::new(KVANTUM).is_dir() {
        let to = config.join("Kvantum/Iterum");
        write(&to.join("Iterum.kvconfig"), &kvantum::config(look, shape))?;
        write(&to.join("Iterum.svg"), &kvantum::svg(look, shape))?;
        if write_mine(&config.join("Kvantum/kvantum.kvconfig"), "[General]\ntheme=Iterum\n")? {
            style = "kvantum";
        }
    }
    let font = |name: &str, size: u32| format!("\"{name},{size},-1,5,400,0,0,0,0,0,0,0,0,0,0,1\"");
    let t = &look.theme;
    for v in ["qt6ct", "qt5ct"] {
        let folder = config.join(v);
        let colors = folder.join("colors/iterum.conf");
        write(&colors, &others::qt_colors(look))?;
        write_mine(
            &folder.join(format!("{v}.conf")),
            &format!(
                "[Appearance]\ncolor_scheme_path={}\ncustom_palette=true\nicon_theme={icons}\nstandard_dialogs=xdgdesktopportal\nstyle={style}\n\n\
                 [Fonts]\nfixed={}\ngeneral={}\n",
                colors.display(),
                font(&t.code_font, t.font_size),
                font(&t.font, t.font_size)
            ),
        )?;
    }
    Ok(())
}

fn take_off() -> std::io::Result<()> {
    let config = glib::user_config_dir();
    let own = config.join("gtk-4.0/gtk.css");
    if let Ok(t) = std::fs::read_to_string(&own) {
        let rest = with_import(&t, false);
        if rest.trim().is_empty() { std::fs::remove_file(&own)? } else { write(&own, &rest)? }
    }
    for f in ["gtk-4.0/iterum.css", "qt6ct/colors/iterum.conf", "qt5ct/colors/iterum.conf"] {
        let _ = std::fs::remove_file(config.join(f));
    }
    for f in ["qt6ct/qt6ct.conf", "qt5ct/qt5ct.conf", "Kvantum/kvantum.kvconfig"] {
        remove_mine(&config.join(f));
    }
    tell("org.gnome.desktop.interface", &[("gtk-theme", "Adwaita".to_variant())]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_users_own_style_stays() {
        let own = "/* mine */\nbutton { color: red; }\n";
        let on = with_import(own, true);
        assert!(on.starts_with(IMPORT) && on.ends_with(own));
        assert_eq!(with_import(&on, true), on, "only once");
        assert_eq!(with_import(&on, false), own);
        assert_eq!(with_import(&with_import("", true), false), "");
    }

    #[test]
    fn files_of_the_user_are_not_touched() {
        let folder = std::env::temp_dir().join(format!("iterum-dress-{}", std::process::id()));
        let f = folder.join("qt6ct/qt6ct.conf");
        assert!(write_mine(&f, "a=1\n").unwrap());
        assert!(write_mine(&f, "a=2\n").unwrap(), "ours is written again");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), format!("{MINE}\na=2\n"));
        std::fs::write(&f, "[Appearance]\nstyle=Breeze\n").unwrap();
        assert!(!write_mine(&f, "a=3\n").unwrap());
        remove_mine(&f);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "[Appearance]\nstyle=Breeze\n");
        // A link stays a link.
        let (real, link) = (folder.join("dotfiles.css"), folder.join("gtk.css"));
        std::fs::write(&real, "x").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write(&link, "y").unwrap();
        assert!(link.is_symlink() && std::fs::read_to_string(&real).unwrap() == "y");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn buttons_in_the_words_of_gnome() {
        use WindowButton::{Close, Maximize, Minimize};
        let bar = |buttons_side, buttons| TitleBar { buttons_side, buttons, ..TitleBar::default() };
        assert_eq!(button_layout(&bar(iterum_components::Side::Left, vec![Close, Minimize, Maximize])), "close,minimize,maximize:");
        assert_eq!(button_layout(&bar(iterum_components::Side::Right, vec![Minimize, Close])), "appmenu:minimize,close");
    }
}
