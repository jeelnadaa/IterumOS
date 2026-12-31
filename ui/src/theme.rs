// SPDX-License-Identifier: GPL-3.0-or-later
//! Makes GTK programs look like the chosen theme.

use std::cell::RefCell;

use gtk::{gdk, gdk_pixbuf, glib};
use iterum_components::palette::{self, Palette};
use iterum_components::{Material, Pointer, Scheme, Theme, Wallpaper};
use iterum_schema::parse_color;

use crate::Live;

/// Colours from DESIGN.md. `(name, light, dark)`
const COLORS: [(&str, &str, &str); 8] = [
    ("bg", "#F6FAFC", "#111619"),
    ("surface", "#FCFEFF", "#1A1F23"),
    ("raised", "#FFFFFF", "#242A2F"),
    ("text", "#111619", "#F6FAFC"),
    ("muted", "#555C61", "#9EA6AB"),
    ("line", "#D5DCE0", "#30373C"),
    ("bad", "#B3261E", "#FF8A80"),
    ("good", "#1B6E3C", "#7BD69A"),
];

fn luminance(c: [f32; 4]) -> f32 {
    let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}

fn contrast(a: [f32; 4], b: [f32; 4]) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn hex(c: [f32; 4]) -> String {
    format!("#{:02X}{:02X}{:02X}", (c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8)
}

/// The user's accent, made darker or lighter until it can be read as text on
/// the background. The colour itself is kept for buttons.
pub fn readable(accent: &str, background: &str, needed: f32) -> String {
    let (Some(mut c), Some(bg)) = (parse_color(accent), parse_color(background)) else { return accent.into() };
    let to = if luminance(bg) > 0.18 { 0.0 } else { 1.0 };
    for _ in 0..40 {
        // Measured on the rounded colour, which is the one people see.
        if parse_color(&hex(c)).is_some_and(|c| contrast(c, bg) >= needed) {
            break;
        }
        for v in &mut c[..3] {
            *v += (to - *v) * 0.06;
        }
    }
    hex(c)
}

/// Black or white, whichever can be read on the colour. One of them always
/// reaches 4.5:1; softer versions of them don't on some reds and greys.
pub fn text_on(color: &str) -> &'static str {
    let Some(c) = parse_color(color) else { return "#000000" };
    if contrast(c, [0.0, 0.0, 0.0, 1.0]) >= contrast(c, [1.0; 4]) { "#000000" } else { "#FFFFFF" }
}

pub fn is_dark(theme: &Theme) -> bool {
    match theme.scheme {
        Scheme::Dark => true,
        Scheme::Light => false,
        Scheme::Auto => glib::DateTime::now_local().is_ok_and(|t| !(7..19).contains(&t.hour())),
    }
}

/// The theme with all its colours known.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub theme: Theme,
    pub palette: Palette,
    pub dark: bool,
}

thread_local! {
    /// Looking at a photo takes a moment, so the answer is kept.
    static KNOWN: RefCell<Option<(Wallpaper, bool, Palette)>> = const { RefCell::new(None) };
}

fn pixels(file: &std::path::Path) -> Option<Vec<[u8; 3]>> {
    let p = gdk_pixbuf::Pixbuf::from_file_at_size(file, 96, 96).inspect_err(|e| eprintln!("The colours of the wallpaper aren't known: {e}")).ok()?;
    let (n, row, w) = (p.n_channels() as usize, p.rowstride() as usize, p.width() as usize);
    let bytes = p.read_pixel_bytes();
    Some(bytes.chunks(row).flat_map(|r| r[..(w * n).min(r.len())].chunks_exact(n).map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>()).collect())
}

/// How everything looks now. The accent is a real colour here, also when it comes from the wallpaper.
pub fn look(live: &Live) -> Look {
    let (theme, wallpaper) = (live.get::<Theme>(), live.get::<Wallpaper>());
    let dark = is_dark(&theme);
    let known = KNOWN.with_borrow(|k| k.as_ref().filter(|(w, d, _)| *w == wallpaper && *d == dark).map(|(.., p)| p.clone()));
    let palette = known.unwrap_or_else(|| {
        let p = palette::palette(&wallpaper, dark, pixels);
        KNOWN.set(Some((wallpaper, dark, p.clone())));
        p
    });
    Look { theme: theme.with(&palette), palette, dark }
}

fn blend(a: &str, b: &str, share: f32) -> String {
    let (Some(a), Some(b)) = (parse_color(a), parse_color(b)) else { return a.into() };
    hex(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * share))
}

/// Dark enough to read coloured text of a terminal on it.
pub fn darker(c: &str) -> String {
    let mut c = c.to_string();
    while parse_color(&c).is_some_and(|c| luminance(c) > 0.018) {
        c = blend(&c, "#000000", 0.12);
    }
    c
}

/// The style sheet for a look. Separate from GTK so it can be tested.
pub fn css(look: &Look) -> String {
    let (theme, dark) = (&look.theme, look.dark);
    let mut colors: Vec<(&str, String)> = COLORS.iter().map(|(n, l, d)| (*n, (if dark { d } else { l }).to_string())).collect();
    let flat = theme.material == Material::Flat;
    if flat {
        // Everything is one colour of the picture, a little lighter or darker.
        let (base, ink) = (&look.palette.surface, if dark { "#F6F6F8" } else { "#10191C" });
        let lifted = blend(base, ink, if dark { 0.06 } else { 0.035 });
        for (n, c) in &mut colors {
            match *n {
                "bg" => c.clone_from(base),
                "surface" => c.clone_from(&lifted),
                "raised" => *c = blend(base, ink, if dark { 0.11 } else { 0.07 }),
                "text" => *c = ink.into(),
                "muted" => *c = readable(&blend(base, ink, 0.62), &blend(base, ink, if dark { 0.11 } else { 0.07 }), 4.6),
                "line" => *c = blend(base, ink, 0.16),
                "bad" | "good" => *c = readable(c, &lifted, 4.6),
                _ => {}
            }
        }
    }
    if theme.high_contrast {
        for (n, c) in &mut colors {
            match *n {
                "bg" | "surface" | "raised" => *c = if dark { "#000000" } else { "#FFFFFF" }.into(),
                "text" | "muted" | "line" => *c = if dark { "#FFFFFF" } else { "#000000" }.into(),
                "bad" | "good" => *c = COLORS.iter().find(|(k, ..)| k == n).map(|(_, l, d)| if dark { d } else { l }).unwrap_or(&"#808080").to_string(),
                _ => {}
            }
        }
    }
    let surface = colors[1].1.clone();
    let needed = if theme.high_contrast { 7.0 } else { 4.5 };
    colors.push(("accent", theme.accent.clone()));
    colors.push(("on_accent", text_on(&theme.accent).into()));
    colors.push(("accent_text", readable(&theme.accent, &surface, needed)));
    // Shapes such as sliders need less contrast than text.
    colors.push(("accent_shape", readable(&theme.accent, &surface, 3.0)));
    // The frame around the desktop, and panels that grow out of it.
    let (frame, frame_text) = if theme.high_contrast {
        (colors[0].1.clone(), colors[3].1.clone())
    } else if flat {
        (look.palette.frame.clone(), look.palette.frame_text.clone())
    } else {
        (surface.clone(), colors[3].1.clone())
    };
    colors.push(("frame_muted", readable(&blend(&frame, &frame_text, 0.66), &frame, needed)));
    colors.push(("frame_accent", readable(&theme.accent, &frame, 3.0)));
    colors.push(("frame", frame));
    colors.push(("frame_text", frame_text));
    for (n, c) in ["icon1", "icon2", "icon3", "icon4"].into_iter().zip(&look.palette.icons) {
        colors.push((n, c.clone()));
    }
    let mut out = String::new();
    for (name, color) in &colors {
        out.push_str(&format!("@define-color it_{name} {color};\n"));
    }
    let radius = theme.corners;
    let small = radius / 2;
    let opacity = if theme.high_contrast { 1.0 } else { theme.opacity };
    let hover = if dark { "alpha(white, 0.08)" } else { "alpha(black, 0.06)" };
    let press = if dark { "alpha(white, 0.14)" } else { "alpha(black, 0.12)" };
    out.push_str(&format!(
        r#"
@define-color theme_bg_color @it_bg;
@define-color theme_fg_color @it_text;
@define-color theme_base_color @it_surface;
@define-color theme_text_color @it_text;
@define-color theme_selected_bg_color @it_accent;
@define-color theme_selected_fg_color @it_on_accent;
@define-color accent_bg_color @it_accent;
@define-color accent_fg_color @it_on_accent;
@define-color accent_color @it_accent_text;
@define-color window_bg_color @it_bg;
@define-color window_fg_color @it_text;
@define-color view_bg_color @it_surface;
@define-color view_fg_color @it_text;

* {{ outline-color: @it_accent_shape; }}
window {{ background: @it_bg; color: @it_text; }}
window.bare {{ background: transparent; }}
.muted {{ color: @it_muted; }}
.title {{ font-size: 1.45em; font-weight: 600; }}
.heading {{ font-weight: 600; }}
.small {{ font-size: 0.88em; }}
.bad {{ color: @it_bad; }}
.good {{ color: @it_good; }}
.mono {{ font-family: "{code}"; }}
separator {{ background: @it_line; min-width: 1px; min-height: 1px; }}

button {{ background: @it_raised; color: @it_text; border: 1px solid @it_line; border-radius: {small}px; padding: 5px 12px; box-shadow: none; text-shadow: none; }}
button:hover {{ background: mix(@it_raised, @it_text, 0.07); }}
button:active, button:checked {{ background: mix(@it_raised, @it_text, 0.14); }}
button:disabled {{ color: @it_muted; opacity: 0.6; }}
button.suggested-action {{ background: @it_accent; color: @it_on_accent; border-color: transparent; font-weight: 600; }}
button.suggested-action:hover {{ background: mix(@it_accent, white, 0.12); }}
button.destructive-action {{ background: @it_bad; color: @it_bg; border-color: transparent; }}
button.flat, .flat > button {{ background: transparent; border-color: transparent; }}
button.flat:hover, .flat > button:hover {{ background: {hover}; }}
button.flat:active, button.flat:checked {{ background: {press}; }}
button:focus-visible, row:focus-visible, entry:focus-within, switch:focus-visible, scale:focus-visible > trough, check:focus-visible {{ outline: 2px solid @it_accent_shape; outline-offset: 1px; }}

entry, spinbutton, textview, dropdown > button {{ background: @it_surface; color: @it_text; border: 1px solid @it_line; border-radius: {small}px; box-shadow: none; }}
entry {{ padding: 4px 8px; min-height: 26px; }}
entry selection, textview selection, label selection {{ background: @it_accent; color: @it_on_accent; }}
placeholder {{ color: @it_muted; }}
switch {{ background: @it_line; border-radius: 99px; border: 1px solid @it_muted; min-width: 40px; min-height: 20px; }}
switch:checked {{ background: @it_accent_shape; border-color: transparent; }}
switch > slider {{ background: @it_text; border-radius: 99px; min-width: 14px; min-height: 14px; margin: 2px; box-shadow: none; border: none; }}
switch:checked > slider {{ background: @it_surface; }}
scale > trough {{ background: @it_line; border-radius: 99px; min-height: 4px; min-width: 4px; }}
scale > trough, scale > trough > highlight {{ border: none; box-shadow: none; }}
scale > trough > highlight {{ background: @it_accent_shape; border-radius: 99px; margin: 0; }}
scale > trough > slider {{ background: @it_accent_shape; border: 4px solid @it_raised; border-radius: 99px; min-width: 12px; min-height: 12px; margin: -8px; box-shadow: 0 0 0 1px @it_line; }}
check, radio {{ background: @it_surface; border: 1px solid @it_muted; color: transparent; min-width: 16px; min-height: 16px; }}
check {{ border-radius: 4px; }}
check:checked, radio:checked {{ background: @it_accent_shape; border-color: transparent; color: @it_surface; }}
progressbar > trough {{ background: @it_line; border-radius: 99px; }}
progressbar > trough > progress {{ background: @it_accent_shape; border-radius: 99px; }}

popover > contents, menu {{ background: @it_raised; color: @it_text; border: 1px solid @it_line; border-radius: {radius}px; box-shadow: 0 8px 24px alpha(black, 0.3); padding: 4px; }}
popover modelbutton, popover listview > row {{ border-radius: {small}px; padding: 5px 10px; }}
popover modelbutton:hover, popover listview > row:hover {{ background: {hover}; }}
tooltip {{ background: @it_raised; color: @it_text; border: 1px solid @it_line; border-radius: {small}px; }}
tooltip > box {{ padding: 2px 4px; }}
scrollbar {{ background: transparent; border: none; }}
scrollbar slider {{ background: alpha(@it_text, 0.3); border-radius: 99px; min-width: 6px; min-height: 6px; border: 3px solid transparent; }}
scrollbar slider:hover {{ background: alpha(@it_text, 0.5); }}

headerbar {{ background: @it_bg; color: @it_text; border: none; box-shadow: none; min-height: 40px; padding: 0 6px; }}
list, listview, gridview, columnview, iconview {{ background: transparent; color: @it_text; }}
row {{ border-radius: {small}px; }}
row:hover {{ background: {hover}; }}
row:selected {{ background: alpha(@it_accent, 0.22); color: @it_text; }}
.sidebar {{ background: @it_bg; padding: 6px; }}
.sidebar row {{ padding: 7px 10px; margin: 1px 0; }}
.sidebar row:selected {{ box-shadow: inset 3px 0 @it_accent_shape; }}
.card {{ background: @it_surface; border: 1px solid @it_line; border-radius: {radius}px; }}
.card > row {{ border-radius: 0; padding: 10px 14px; border-bottom: 1px solid @it_line; }}
.card > row:hover {{ background: transparent; }}
.card > row:first-child {{ border-radius: {radius}px {radius}px 0 0; }}
.card > row:last-child {{ border-radius: 0 0 {radius}px {radius}px; border-bottom: none; }}
.code {{ background: @it_bg; border: 1px solid @it_line; border-radius: {small}px; padding: 8px 10px; font-family: "{code}"; font-size: 0.92em; }}

.panel {{ background: alpha(@it_surface, {opacity}); color: @it_text; border: 1px solid alpha(@it_line, 0.8); border-radius: {radius}px; }}
"#,
        code = theme.code_font.replace('"', ""),
    ));
    out
}

/// Applies the theme now and whenever it changes.
pub fn install(live: &Live) {
    let Some(display) = gdk::Display::default() else { return };
    // Our own icons, built into the program.
    let icons = glib::Bytes::from_static(include_bytes!(concat!(env!("OUT_DIR"), "/icons.gresource")));
    match gtk::gio::Resource::from_data(&icons) {
        Ok(r) => gtk::gio::resources_register(&r),
        Err(e) => eprintln!("The built-in icons can't be used: {e}"),
    }
    gtk::IconTheme::for_display(&display).add_resource_path("/org/iterum/icons");
    let provider = gtk::CssProvider::new();
    // Above the built-in theme, below a style sheet the user writes in ~/.config/gtk-4.0.
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    let shown: RefCell<Option<(Look, Pointer)>> = RefCell::new(None);
    let update = {
        let live = live.clone();
        move || {
            let now = (look(&live), live.get::<Pointer>());
            if shown.borrow().as_ref() == Some(&now) {
                return;
            }
            let (Look { theme, dark, .. }, pointer) = (&now.0, &now.1);
            provider.load_from_string(&css(&now.0));
            if let Some(s) = gtk::Settings::default() {
                s.set_gtk_interface_color_scheme(if *dark { gtk::InterfaceColorScheme::Dark } else { gtk::InterfaceColorScheme::Light });
                s.set_gtk_font_name(Some(&format!("{} {}", theme.font, theme.font_size)));
                let icons = if *dark && theme.icons == "Papirus" { "Papirus-Dark".to_string() } else { theme.icons.clone() };
                s.set_gtk_icon_theme_name(Some(&icons));
                s.set_gtk_cursor_theme_name(Some(&pointer.theme));
                s.set_gtk_cursor_theme_size(pointer.size as i32);
                s.set_gtk_enable_animations(!theme.reduce_motion);
            }
            *shown.borrow_mut() = Some(now);
        }
    };
    update();
    let update = std::rc::Rc::new(update);
    let again = update.clone();
    std::mem::forget(live.on_change(move |_| again()));
    // For colours that follow the time of day.
    glib::timeout_add_seconds_local(60, move || {
        update();
        glib::ControlFlow::Continue
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(css: &str, name: &str) -> [f32; 4] {
        let start = css.find(&format!("it_{name} ")).unwrap() + name.len() + 4;
        parse_color(css[start..].split(';').next().unwrap()).unwrap()
    }

    fn looks() -> Vec<(String, Look)> {
        let mut all = vec![];
        let wall = |p: &str| Wallpaper { picture: p.into(), ..Wallpaper::default() };
        for scheme in [Scheme::Light, Scheme::Dark] {
            for high_contrast in [false, true] {
                for material in [Material::Glass, Material::Flat, Material::Plain] {
                    let theme = |accent: &str| Theme { scheme, accent: accent.into(), high_contrast, material, ..Theme::default() };
                    let dark = scheme == Scheme::Dark;
                    let what = |x: &str| format!("{x} {scheme:?} {material:?} contrast {high_contrast}");
                    let silk = palette::palette(&wall("silk"), dark, |_| None);
                    for a in ["#F2B01E", "#000000", "#FFFFFF", "#0000FF", "#FFFF00", "#808080", "#FF0000", "#00FF00", "#946B0E"] {
                        all.push((what(a), Look { theme: theme(a), palette: silk.clone(), dark }));
                    }
                    for name in palette::names() {
                        let palette = palette::palette(&wall(name), dark, |_| None);
                        all.push((what(name), Look { theme: theme("wallpaper").with(&palette), palette, dark }));
                    }
                    // Any photo, from any direction of the colour circle.
                    for c in [[255, 0, 0], [255, 255, 0], [0, 255, 0], [0, 255, 255], [0, 0, 255], [255, 0, 255], [90, 90, 90]] {
                        let palette = palette::from_pixels(std::iter::repeat_n(c, 20), dark);
                        all.push((what(&format!("{c:?}")), Look { theme: theme("wallpaper").with(&palette), palette, dark }));
                    }
                }
            }
        }
        all
    }

    /// Whatever accent or picture someone picks, text must stay readable.
    #[test]
    fn text_is_readable_with_any_accent_and_picture() {
        for (what, look) in looks() {
            let css = css(&look);
            let need = if look.theme.high_contrast { 7.0 } else { 4.5 };
            for (text, back, need) in [
                ("text", "bg", need),
                ("text", "surface", need),
                ("text", "raised", need),
                ("muted", "bg", need),
                ("muted", "surface", need),
                ("accent_text", "surface", need),
                ("frame_text", "frame", need),
                ("frame_muted", "frame", need),
                ("on_accent", "accent", 4.5),
                ("bad", "surface", 4.5),
                ("good", "surface", 4.5),
                ("accent_shape", "surface", 3.0),
                ("frame_accent", "frame", 3.0),
            ] {
                let c = contrast(color(&css, text), color(&css, back));
                assert!(c >= need, "{text} on {back} with {what}: {c}");
            }
        }
    }
}
