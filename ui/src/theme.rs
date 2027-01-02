// SPDX-License-Identifier: GPL-3.0-or-later
//! Makes GTK programs look like the chosen theme.

use std::cell::RefCell;

use gtk::{gdk, gdk_pixbuf, glib};
use iterum_components::palette::{self, Palette};
use iterum_components::{Material, Parts, Pointer, Scheme, Theme, TitleBar, Wallpaper};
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

/// Behind glass lies the wallpaper, whatever it shows. The compositor keeps it below (or for light
/// colours above) this brightness, and with this much tint text on it can always be read.
pub const LEAST_GLASS: f64 = 0.5;

/// The colour glass is tinted with. `(light, dark)`
const TINT: (&str, &str) = ("#FAFBFD", "#12161C");

fn luminance(c: [f32; 4]) -> f32 {
    let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}

fn contrast(a: [f32; 4], b: [f32; 4]) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Light and dark of two colours as a ratio, as WCAG counts it.
pub fn contrast_of(a: &str, b: &str) -> Option<f32> {
    Some(contrast(parse_color(a)?, parse_color(b)?))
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
    /// What was chosen for single parts.
    pub parts: Parts,
    /// Colours that the user's CSS changes, by the names of [`colors`].
    pub own: Vec<(String, String)>,
}

thread_local! {
    /// Looking at a photo takes a moment, so the answer is kept.
    static KNOWN: RefCell<Option<(Wallpaper, bool, Palette)>> = const { RefCell::new(None) };
}

fn pixels(file: &std::path::Path) -> Option<Vec<[u8; 3]>> {
    let p = gdk_pixbuf::Pixbuf::from_file_at_size(file, 96, 96)
        .inspect_err(|e| eprintln!("The colours of the wallpaper aren't known: {e}"))
        .ok()?;
    let (n, row, w) = (p.n_channels() as usize, p.rowstride() as usize, p.width() as usize);
    let bytes = p.read_pixel_bytes();
    Some(
        bytes.chunks(row).flat_map(|r| r[..(w * n).min(r.len())].chunks_exact(n).map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>()).collect(),
    )
}

/// How everything looks now. The accent is a real colour here, also when it comes from the wallpaper.
pub fn look(live: &Live) -> Look {
    look_as(live, is_dark(&live.get()))
}

/// The same, as if it were light or dark.
pub fn look_as(live: &Live, dark: bool) -> Look {
    live.with(|c| look_of(c, dark))
}

/// The look some settings describe, such as those of another program.
pub fn look_of(c: &iterum_config::Config, dark: bool) -> Look {
    let (theme, wallpaper) = (c.get::<Theme>(), c.get::<Wallpaper>());
    let known = KNOWN.with_borrow(|k| k.as_ref().filter(|(w, d, _)| *w == wallpaper && *d == dark).map(|(.., p)| p.clone()));
    let palette = known.unwrap_or_else(|| {
        let p = palette::palette(&wallpaper, dark, pixels);
        KNOWN.set(Some((wallpaper, dark, p.clone())));
        p
    });
    let mut look = Look { theme: theme.with(&palette), palette, dark, parts: c.get(), own: vec![] };
    look.own = crate::own_css::changed_colors(c, &look);
    look
}

fn blend(a: &str, b: &str, share: f32) -> String {
    let (Some(a), Some(b)) = (parse_color(a), parse_color(b)) else { return a.into() };
    hex(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * share))
}

/// Dark enough to read coloured text of a terminal on it.
pub fn darker(c: &str) -> String {
    let mut c = blend(c, "#000000", 0.38);
    while parse_color(&c).is_some_and(|c| luminance(c) > 0.018) {
        c = blend(&c, "#000000", 0.12);
    }
    c
}

/// Every colour of a look by its name. `it_` stands before them in the style sheet.
pub fn colors(look: &Look) -> Vec<(&'static str, String)> {
    let (theme, dark) = (&look.theme, look.dark);
    let mut colors: Vec<(&'static str, String)> = COLORS.iter().map(|(n, l, d)| (*n, (if dark { d } else { l }).to_string())).collect();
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
    let own = |colors: &mut Vec<(&'static str, String)>| {
        for (n, c) in colors {
            if let Some((_, o)) = look.own.iter().find(|(k, _)| k == n) {
                c.clone_from(o);
            }
        }
    };
    // Before the colours that are made from these, and once more for those.
    own(&mut colors);
    if theme.high_contrast {
        for (n, c) in &mut colors {
            match *n {
                "bg" | "surface" | "raised" => *c = if dark { "#000000" } else { "#FFFFFF" }.into(),
                "text" | "muted" | "line" => *c = if dark { "#FFFFFF" } else { "#000000" }.into(),
                "bad" | "good" => {
                    *c = COLORS.iter().find(|(k, ..)| k == n).map(|(_, l, d)| if dark { d } else { l }).unwrap_or(&"#808080").to_string()
                }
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
    let frame_accent = readable(&theme.accent, &frame, 3.0);
    colors.push(("on_frame_accent", text_on(&frame_accent).into()));
    colors.push(("frame_accent", frame_accent));
    colors.push(("frame", frame));
    colors.push(("frame_text", frame_text));
    let glass = theme.material == Material::Glass && !theme.high_contrast;
    let tint = if glass { if dark { TINT.1 } else { TINT.0 } } else { surface.as_str() }.to_string();
    colors.push(("glass_muted", blend(&colors[3].1, &tint, 0.1)));
    colors.push(("tint", tint));
    // Letters right on the wallpaper. Ours are quiet and dark, or light, where they are.
    colors.push(("on_picture", if dark { "#F6F6F8" } else { "#10191C" }.into()));
    // What lies on a window: lighter areas, hollows and thin lines.
    let clear: [&str; 4] = match (dark, flat) {
        (true, _) => ["alpha(white, 0.08)", "alpha(white, 0.15)", "alpha(black, 0.23)", "alpha(white, 0.12)"],
        (false, true) => ["alpha(#0B1A1E, 0.07)", "alpha(#0B1A1E, 0.13)", "alpha(#0B1A1E, 0.08)", "alpha(#0B1A1E, 0.11)"],
        (false, false) => ["alpha(white, 0.55)", "alpha(white, 0.82)", "alpha(white, 0.44)", "alpha(black, 0.1)"],
    };
    for (n, c) in ["lift", "lift2", "well", "hair"].into_iter().zip(clear) {
        colors.push((n, c.into()));
    }
    for (n, c) in ["icon1", "icon2", "icon3", "icon4"].into_iter().zip(&look.palette.icons) {
        colors.push((n, c.clone()));
    }
    own(&mut colors);
    colors
}

/// The style sheet for a look. Separate from GTK so it can be tested.
/// How a key of the keyboard is drawn: of glass, as on a poster, or as a plain key.
fn key_look(theme: &Theme, glass: bool) -> String {
    let all = ".keycap, .board-key { min-height: 26px; min-width: 12px; padding: 0 7px; font-size: 0.86em; font-weight: 600; border: none; \
               box-shadow: none; }\n\
               .board-key { min-width: 0; min-height: 32px; padding: 0; font-weight: normal; color: @it_muted; background: alpha(@it_text, 0.03); }\n\
               .board-key.used { font-weight: 600; color: @it_text; }\n\
               .board-key.used:hover, .board-key:hover { background: alpha(@it_text, 0.24); color: @it_text; }\n";
    let own = ".board-key.own, .board-key.own:hover { background: @it_accent; color: @it_on_accent; }\n";
    let used = ".keycap, .board-key.used";
    let look = if glass {
        // Light falls on its upper edge. A Mac's are rounder.
        let round = if theme.base == "mac" { 9 } else { 6 };
        format!(
            "{used} {{ background: linear-gradient(to bottom, alpha(@it_text, 0.2), alpha(@it_text, 0.1)); color: @it_text; \
             box-shadow: inset 0 1px alpha(white, 0.28), inset 0 0 0 1px alpha(white, 0.07), 0 1px 2px alpha(black, 0.28); }}\n\
             .keycap, .board-key {{ border-radius: {round}px; }}\n"
        )
    } else if theme.material == Material::Flat && !theme.high_contrast {
        // What is held is quiet, and the key itself is what one sees.
        ".keycap, .board-key { border-radius: 5px; }\n\
         .keycap { background: alpha(@it_text, 0.13); color: @it_text; }\n\
         .keycap.last { background: @it_text; color: @it_bg; }\n\
         .board-key.used { background: alpha(@it_text, 0.17); }\n"
            .to_string()
    } else {
        format!(
            ".keycap, .board-key {{ border-radius: 4px; }}\n\
             {used} {{ background: @it_raised; color: @it_text; box-shadow: inset 0 0 0 1px @it_line, inset 0 -2px @it_line; }}\n"
        )
    };
    format!("{all}{look}{own}")
}

pub fn css(look: &Look) -> String {
    let (theme, dark) = (&look.theme, look.dark);
    let flat = theme.material == Material::Flat;
    let glass = theme.material == Material::Glass && !theme.high_contrast;
    let colors = colors(look);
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
levelbar trough {{ background: none; border: none; box-shadow: none; padding: 0; }}
levelbar block {{ min-height: 6px; border-radius: 99px; border: none; background: @it_line; }}
levelbar block.filled {{ background: @it_accent_shape; }}
.used-now .what {{ color: @it_accent; }}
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
spinbutton button {{ padding: 4px 7px; }}
button.image-button, menubutton > button.image-button {{ padding: 5px 8px; }}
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
columnview > header > button {{ background: transparent; border: none; border-radius: 0; border-bottom: 1px solid alpha(@it_text, 0.1); font-weight: 500; color: @it_muted; }}
columnview > header > button:hover {{ background: {hover}; }}
list, listview, gridview, columnview, iconview {{ background: transparent; color: @it_text; }}
row {{ border-radius: {small}px; }}
row:hover {{ background: {hover}; }}
row:selected {{ background: alpha(@it_accent, 0.22); color: @it_text; }}
.paper {{ border-radius: {small}px; }}
.paper-choice {{ padding: 6px; }}
.paper-choice:checked {{ background: transparent; box-shadow: inset 0 0 0 2px @it_accent_shape; }}
.paper-choice:checked label {{ font-weight: 700; }}
.head {{ padding: 6px 12px; }}
notebook.top-row > header {{ padding-left: 6px; padding-right: 6px; }}
.head .title {{ font-size: 1.4em; font-weight: 600; letter-spacing: -0.01em; }}
.side {{ border-right: 1px solid alpha(@it_line, 0.7); }}
.narrow .side label {{ font-size: 0; }}
.narrow .side .sidebar {{ padding: 6px 4px; }}
.narrow .side .sidebar row {{ padding: 9px; }}
.head button.flat {{ padding: 5px 9px; }}
.tiny .card > row {{ padding: 10px; }}
.narrow .head {{ padding-left: 8px; }}
.tiny .head .title {{ font-size: 1.1em; }}
window.dialog.message .titlebar {{ min-height: 10px; background: transparent; border: none; box-shadow: none; }}
window.dialog.message .dialog-vbox {{ min-width: 340px; }}
window.dialog.message .message-dialog-area, window.dialog.message .message-area {{ padding: 6px 22px 4px; }}
window.dialog.message .dialog-action-area {{ padding: 16px 16px 16px; border: none; background: transparent; }}
window.dialog.message .dialog-action-area > button {{ margin: 0 4px; padding: 8px 14px; border-radius: {small}px; border: none; }}
window.dialog.message .dialog-action-area > button.default {{ background: @it_accent; color: @it_on_accent; }}
.seg flowboxchild {{ padding: 0; background: none; outline: none; }}
.offer {{ background: alpha(@it_accent, 0.14); border-radius: {radius}px; padding: 10px 14px; }}
.keyboard {{ padding: 14px; }}
.sidebar {{ background: transparent; padding: 6px 8px; }}
.sidebar row {{ padding: 8px 10px; margin: 1px 0; border-radius: {small}px; transition: background 140ms; }}
.sidebar row:selected {{ background: {press}; font-weight: 600; box-shadow: inset 3px 0 @it_accent_shape; }}
.card {{ background: @it_surface; border: 1px solid @it_line; border-radius: {radius}px; }}
.card > row {{ border-radius: 0; padding: 10px 14px; border-bottom: 1px solid @it_line; }}
.card > row:hover {{ background: transparent; }}
/* "What is this?" is there for whoever looks at the row, and doesn't fill the page for everyone else. */
menubutton.about > button {{ min-width: 18px; min-height: 18px; padding: 0; margin: -2px 0; border-radius: 999px; font-size: 0.82em; opacity: 0; }}
row:hover menubutton.about > button, row:focus-within menubutton.about > button, menubutton.about > button:checked {{ opacity: 0.75; }}
menubutton.about > button:hover, menubutton.about > button:focus-visible {{ opacity: 1; }}
.card > row:first-child {{ border-radius: {radius}px {radius}px 0 0; }}
.card > row:last-child {{ border-radius: 0 0 {radius}px {radius}px; border-bottom: none; }}
.code {{ background: @it_bg; border: 1px solid @it_line; border-radius: {small}px; padding: 8px 10px; font-family: "{code}"; font-size: 0.92em; }}

{material}
{keys}
.panel {{ background: alpha(@it_surface, {opacity}); color: @it_text; border: 1px solid alpha(@it_line, 0.8); border-radius: {radius}px; }}
"#,
        code = theme.code_font.replace('"', ""),
        keys = key_look(theme, glass),
        material = if glass {
            // Our own windows let the wallpaper through. What is read or typed lies on a calmer ground.
            "columnview > header > button { background: transparent; border: none; border-bottom: 1px solid alpha(@it_text, 0.1); }\n\
             window.background:not(.bare):not(.lock) { background: alpha(@it_tint, 0.72); }\n\
             .card, .code { background: alpha(@it_text, 0.055); border-color: alpha(@it_text, 0.08); }\n\
             .card > row { border-bottom-color: alpha(@it_text, 0.09); }\n\
             .muted { color: @it_glass_muted; }\n\
             button, entry, spinbutton, dropdown > button { background: alpha(@it_text, 0.08); border-color: alpha(@it_text, 0.09); }\n\
             button:hover { background: alpha(@it_text, 0.14); }\n\
             button:active, button:checked { background: alpha(@it_text, 0.2); }\n"
        } else if flat {
            ".side { background: alpha(black, 0.12); border-right: none; }\n\
             .sidebar row:selected { background: @it_accent; color: @it_on_accent; box-shadow: none; }\n\
             .sidebar row:selected .muted { color: @it_on_accent; }\n\
             button, entry, spinbutton, dropdown > button { border-color: transparent; }\n\
             .card { border-color: transparent; }\n\
             switch, switch > slider { border-radius: 6px; }\n\
             scale > trough > slider { border-radius: 3px; min-width: 6px; min-height: 18px; }\n\
             .head .title { font-size: 1.55em; font-weight: 700; }\n"
        } else {
            ""
        },
    ));
    if !theme.heading_font.trim().is_empty() {
        out.push_str(&format!(
            ".title, .heading, .large-title, .title-1, .title-2, .title-3, .title-4, .clock, .time, .question {{ font-family: \"{}\"; }}\n",
            theme.heading_font.replace(['"', '\\', '\n'], "")
        ));
    }
    out
}

/// Applies the theme now and whenever it changes.
pub fn install(live: &Live) {
    use gtk::prelude::{Cast, ListModelExt, WidgetExt};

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
    let shown: RefCell<Option<(Look, Pointer, TitleBar)>> = RefCell::new(None);
    let update = {
        let live = live.clone();
        move || {
            let now = (look(&live), live.get::<Pointer>(), live.get::<TitleBar>());
            if shown.borrow().as_ref() == Some(&now) {
                return;
            }
            let (Look { theme, dark, .. }, pointer) = (&now.0, &now.1);
            provider.load_from_string(
                &(css(&now.0) + &crate::head::css(&now.2) + &crate::program::css(&now.0, &now.2) + &crate::parts::css(&now.0.parts)),
            );
            if let Some(s) = gtk::Settings::default() {
                s.set_gtk_interface_color_scheme(if *dark { gtk::InterfaceColorScheme::Dark } else { gtk::InterfaceColorScheme::Light });
                s.set_gtk_font_name(Some(&format!("{} {}", theme.font, theme.font_size)));
                let icons = match theme.icons.as_str() {
                    "Papirus" if *dark => "Papirus-Dark".to_string(),
                    "Iterum" if theme.material == Material::Flat => palette::icon_theme(&now.0.palette).to_string(),
                    own => own.to_string(),
                };
                s.set_gtk_icon_theme_name(Some(&icons));
                s.set_gtk_cursor_theme_name(Some(&pointer.theme));
                s.set_gtk_cursor_theme_size(pointer.size as i32);
                s.set_gtk_enable_animations(!theme.reduce_motion);
            }
            *shown.borrow_mut() = Some(now);
        }
    };
    // Other programs read a style sheet of ours from the user's folder. GTK gives it to our programs
    // too, so they carry a sign that it isn't meant for them. See `others.rs`.
    let windows = gtk::Window::toplevels();
    let sign = |all: &gtk::gio::ListModel| {
        for w in (0..all.n_items()).filter_map(|i| all.item(i)).filter_map(|o| o.downcast::<gtk::Widget>().ok()) {
            w.add_css_class("iterum");
        }
    };
    sign(&windows);
    windows.connect_items_changed(move |l, _, _, _| sign(l));
    update();
    crate::own_css::install(live);
    crate::inside::install();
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
                        all.push((what(a), Look { theme: theme(a), palette: silk.clone(), dark, parts: Parts::default(), own: vec![] }));
                    }
                    for name in palette::names() {
                        let palette = palette::palette(&wall(name), dark, |_| None);
                        all.push((
                            what(name),
                            Look { theme: theme("wallpaper").with(&palette), palette, dark, parts: Parts::default(), own: vec![] },
                        ));
                    }
                    // Any photo, from any direction of the colour circle.
                    for c in [[255, 0, 0], [255, 255, 0], [0, 255, 0], [0, 255, 255], [0, 0, 255], [255, 0, 255], [90, 90, 90]] {
                        let palette = palette::from_pixels(std::iter::repeat_n(c, 20), dark);
                        all.push((
                            what(&format!("{c:?}")),
                            Look { theme: theme("wallpaper").with(&palette), palette, dark, parts: Parts::default(), own: vec![] },
                        ));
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
                ("on_frame_accent", "frame_accent", 4.5),
            ] {
                let c = contrast(color(&css, text), color(&css, back));
                assert!(c >= need, "{text} on {back} with {what}: {c}");
            }
            if look.theme.material == Material::Glass && !look.theme.high_contrast {
                // The most difficult picture that can lie behind glass.
                let behind = if look.dark { "#9E9E9E" } else { "#616161" };
                let glass = parse_color(&blend(behind, &hex(color(&css, "tint")), LEAST_GLASS as f32)).unwrap();
                for text in ["text", "glass_muted"] {
                    let c = contrast(color(&css, text), glass);
                    assert!(c >= 4.5, "{text} on glass with {what}: {c}");
                }
            }
        }
    }
}
