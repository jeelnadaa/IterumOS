// SPDX-License-Identifier: GPL-3.0-or-later
//! The design for programs that aren't ours (SPEC section 6.1): style sheets for GTK 3, GTK 4 and
//! libadwaita, and colours for Qt. Only text is made here. The shell writes it where programs look.

use iterum_components::{Material, Side, TitleBar};
use iterum_schema::parse_color;

use crate::theme::{Look, colors, text_on};

/// What the design says about windows, beside its colours.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub bar: TitleBar,
    /// Of whole windows.
    pub corners: u32,
    /// The user's own CSS in the words of GTK: for light, for dark, and the same two for GTK 3.
    pub css: [String; 4],
}

impl Shape {
    fn own(&self, dark: bool, gtk3: bool) -> &str {
        &self.css[usize::from(gtk3) * 2 + usize::from(dark)]
    }

    pub(crate) fn mac(&self) -> bool {
        self.bar.buttons_side == Side::Left
    }

    /// Of rows, cards and fields, as in our own programs. See `program.rs`.
    pub(crate) fn round(&self, look: &Look) -> [u32; 3] {
        let k = if look.theme.material == Material::Flat {
            [0.35, 0.5, 0.4]
        } else if self.mac() {
            [0.34, 0.6, 0.63]
        } else {
            [0.4, 0.65, 0.5]
        };
        k.map(|k| (f64::from(look.theme.corners) * k).round() as u32)
    }
}

/// The colours libadwaita and its GTK 3 twin have names for.
fn named(look: &Look, shape: &Shape) -> Vec<(&'static str, String)> {
    let all = colors(look);
    let get = |n: &str| all.iter().find(|(k, _)| *k == n).map_or_else(String::new, |(_, v)| v.clone());
    let glass = look.theme.material == Material::Glass && !look.theme.high_contrast;
    let (tint, text, hair) = (get("tint"), get("text"), get("hair"));
    let clear = |share: f64| format!("alpha({tint}, {share})");
    let nothing = "transparent".to_string();
    // The same strengths as in our own programs.
    let (window, view, side, dialog) = if glass {
        (
            clear(if shape.mac() { 0.69 } else { 0.6 }),
            clear(0.34),
            if shape.mac() { get("lift") } else { nothing.clone() },
            // It lies on the window it belongs to, so nothing may shine through.
            clear(0.97),
        )
    } else {
        (get("bg"), if look.theme.high_contrast { get("surface") } else { nothing.clone() }, nothing.clone(), get("surface"))
    };
    let hard = look.theme.high_contrast;
    let line = if hard { text.clone() } else { hair };
    let card = if hard { get("surface") } else { get("lift") };
    let bad = get("bad");
    vec![
        ("accent_bg_color", get("accent")),
        ("accent_fg_color", get("on_accent")),
        ("accent_color", get("accent_text")),
        ("destructive_bg_color", bad.clone()),
        ("destructive_fg_color", text_on(&bad).into()),
        ("destructive_color", bad.clone()),
        ("error_bg_color", bad.clone()),
        ("error_fg_color", text_on(&bad).into()),
        ("error_color", bad),
        ("success_color", get("good")),
        ("window_bg_color", window),
        ("window_fg_color", text.clone()),
        ("view_bg_color", view),
        ("view_fg_color", text.clone()),
        ("headerbar_bg_color", nothing.clone()),
        ("headerbar_fg_color", text.clone()),
        ("headerbar_border_color", text.clone()),
        ("headerbar_backdrop_color", nothing.clone()),
        ("headerbar_shade_color", line.clone()),
        ("headerbar_darker_shade_color", line.clone()),
        ("sidebar_bg_color", side.clone()),
        ("sidebar_fg_color", text.clone()),
        ("sidebar_backdrop_color", side.clone()),
        ("sidebar_border_color", line.clone()),
        ("sidebar_shade_color", line.clone()),
        ("secondary_sidebar_bg_color", side.clone()),
        ("secondary_sidebar_fg_color", text.clone()),
        ("secondary_sidebar_backdrop_color", side),
        ("secondary_sidebar_border_color", line.clone()),
        ("secondary_sidebar_shade_color", line.clone()),
        ("card_bg_color", card),
        ("card_fg_color", text.clone()),
        ("card_shade_color", line),
        ("dialog_bg_color", dialog),
        ("dialog_fg_color", text.clone()),
        ("popover_bg_color", get("raised")),
        ("popover_fg_color", text.clone()),
        ("popover_shade_color", get("line")),
        ("thumbnail_bg_color", get("raised")),
        ("thumbnail_fg_color", text),
    ]
}

/// The rules for every part, the same that our own programs have, with the colours written out.
/// GTK 3 has some parts one level deeper, so there a part is found wherever it is.
fn parts(look: &Look, shape: &Shape, gtk3: bool) -> String {
    let own = crate::theme::css(look) + &crate::program::css(look, &shape.bar) + &crate::parts::css(&look.parts);
    let mut all = colors(look);
    // `it_accent` must not take the front of `it_accent_text`.
    all.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
    let mut out = String::new();
    for l in own.lines().filter(|l| !l.starts_with('@') && !l.trim().is_empty()) {
        // What belongs to a whole window is said elsewhere.
        if ["window", "headerbar", "* {", ".lock", "columnview"].iter().any(|w| l.starts_with(w)) {
            continue;
        }
        let mut l = l.to_string();
        for (n, c) in &all {
            l = l.replace(&format!("@it_{n}"), c);
        }
        if gtk3 {
            if l.contains("transform:") || l.contains("line-height:") {
                continue;
            }
            if let Some((names, rest)) = l.split_once(" {") {
                l = format!("{} {{{rest}", names.replace(" > ", " "));
            }
        }
        out.push_str(&l);
        out.push('\n');
        // The side bars of other programs have another name for the same.
        if l.starts_with(".sidebar") {
            out.push_str(&l.replace(".sidebar", ".navigation-sidebar"));
            out.push('\n');
        }
    }
    out
}

/// Corners, spacing and the buttons of the window. GTK 3 and GTK 4 both understand it.
fn rules(look: &Look, shape: &Shape, gtk3: bool) -> String {
    let [s, l, f] = shape.round(look);
    let all = colors(look);
    let get = |n: &str| all.iter().find(|(k, _)| *k == n).map_or("", |(_, v)| v.as_str());
    let mut out = format!(
        "button:not(.circular):not(.osd), entry, spinbutton, combobox button.combo {{ border-radius: {f}px; }}\n\
         .linked:not(.vertical) > button:not(:first-child):not(:last-child) {{ border-radius: 0; }}\n\
         .linked:not(.vertical) > button:first-child:not(:only-child) {{ border-radius: {f}px 0 0 {f}px; }}\n\
         .linked:not(.vertical) > button:last-child:not(:only-child) {{ border-radius: 0 {f}px {f}px 0; }}\n\
         .navigation-sidebar > row, .sidebar row {{ border-radius: {s}px; }}\n"
    );
    if !gtk3 {
        out.push_str(&format!("list.boxed-list, .card {{ border-radius: {l}px; }}\n"));
    }
    // The buttons of a window that draws its own title bar look like those we draw.
    let (all_buttons, part) =
        if gtk3 { ("headerbar button.titlebutton:not(.appmenu)", "") } else { ("windowcontrols > button", " > image") };
    if gtk3 {
        out.push_str(&format!(
            "{all_buttons} image {{ background: none; box-shadow: none; padding: 0; margin: 0; min-width: 0; min-height: 0; }}\n"
        ));
    }
    if shape.mac() {
        out.push_str(&format!(
            "{all_buttons} {{ min-width: 14px; min-height: 14px; padding: 0; margin: 0 4.5px; background: none; box-shadow: none; }}\n"
        ));
        for (name, color) in [("close", "#FF5F57"), ("minimize", "#FEBC2E"), ("maximize", "#28C840")] {
            out.push_str(&format!(
                "{all_buttons}.{name}{part} {{ min-width: 14px; min-height: 14px; padding: 0; border-radius: 99px; background: {color}; color: transparent; -gtk-icon-shadow: none; }}\n\
                 {all_buttons}.{name}:hover{part} {{ color: alpha(black, 0.6); }}\n"
            ));
        }
    } else if look.theme.material == Material::Flat {
        // A thin bar, a square and a circle, as in the logo.
        if gtk3 {
            // The button itself is the shape.
            for (name, height, round, color) in [("minimize", 4, 1, "muted"), ("maximize", 15, 3, "muted"), ("close", 15, 99, "accent")] {
                out.push_str(&format!(
                    "{all_buttons}.{name} {{ min-width: 15px; min-height: {height}px; padding: 0; margin: {}px 8px; border: none; border-radius: {round}px; background: {}; color: transparent; -gtk-icon-shadow: none; box-shadow: none; }}\n",
                    (32 - height) / 2,
                    get(color)
                ));
            }
        } else {
            out.push_str(&format!(
                "{all_buttons} {{ min-width: 30px; min-height: 32px; padding: 0; margin: 0; background: none; box-shadow: none; }}\n\
                 {all_buttons}{part} {{ background: {}; color: transparent; border-radius: 3px; }}\n",
                get("muted")
            ));
            out.push_str(&format!(
                "{all_buttons}.minimize{part} {{ min-width: 15px; min-height: 4px; margin: 14px 7px; -gtk-icon-size: 1px; padding: 0; border-radius: 1px; }}\n\
                 {all_buttons}.maximize{part} {{ min-width: 15px; min-height: 15px; margin: 8px 7px; -gtk-icon-size: 1px; padding: 0; }}\n\
                 {all_buttons}.close{part} {{ min-width: 15px; min-height: 15px; margin: 8px 7px; -gtk-icon-size: 1px; padding: 0; border-radius: 99px; background: {}; }}\n",
                get("accent")
            ));
        }
    }
    out
}

fn defined(look: &Look, shape: &Shape) -> String {
    named(look, shape).iter().map(|(n, c)| format!("@define-color {n} {c};\n")).collect()
}

/// Every GTK 4 program reads the user's style sheet once, and it counts more than any theme. In a
/// program without libadwaita it would hold on to the old look when the theme changes. So the rules
/// name two parts that only libadwaita has: around all it shows, and around a page with a title row.
fn in_libadwaita(rules: &str) -> String {
    rules
        .lines()
        .map(|l| match l.split_once(" {") {
            Some((names, _)) if names.starts_with('@') => format!("{l}\n"),
            Some((names, rest)) => {
                let window = "window.background:not(.bare):not(.lock)";
                let names: Vec<String> = names
                    .split(", ")
                    .flat_map(|n| match n.strip_prefix(window) {
                        // The window itself is filled by this part. What comes after the name is its state, or what is in it.
                        Some(rest) => vec![format!("dialog-host{rest}")],
                        None => vec![format!("dialog-host {n}"), format!("toolbarview {n}")],
                    })
                    .collect();
                format!("{} {{{rest}\n", names.join(", "))
            }
            None => format!("{l}\n"),
        })
        .collect()
}

/// GTK's own theme says more precisely than we do how some parts look, such as in windows that aren't in
/// front. Ours count more with this: no part has such a name, but asking for a name weighs the most.
fn stronger(rules: &str) -> String {
    rules
        .lines()
        .map(|l| match l.split_once(" {") {
            Some((names, rest)) if !names.starts_with('@') && !names.trim_end().ends_with('%') => {
                let names: Vec<String> = names.split(", ").map(|n| format!("{n}:not(#other)")).collect();
                format!("{} {{{rest}\n", names.join(", "))
            }
            _ => format!("{l}\n"),
        })
        .collect()
}

/// For libadwaita, which reads only the user's own style sheet, once when a program starts.
/// Both light and dark are in it, so an open program can still change between them.
pub fn libadwaita(dark: &Look, light: &Look, shape: &Shape) -> String {
    let mut out = String::from("/* Written by IterumOS whenever the design changes. Changes here are lost: use gtk.css beside it. */\n");
    for (look, scheme) in [(light, "light"), (dark, "dark")] {
        let vars: String = named(look, shape).iter().map(|(n, c)| format!("  --{}: {c};\n", n.replace('_', "-"))).collect();
        out.push_str(&format!(
            "@media (prefers-color-scheme: {scheme}) {{\n:root {{\n{vars}  --window-radius: {}px;\n}}\n{}}}\n",
            shape.corners,
            in_libadwaita(&(parts(look, shape, false) + &rules(look, shape, false) + shape.own(look.dark, false)))
        ));
    }
    out
}

/// What the usual theme of GTK 4 paints grey or blue by itself.
const GREY: &str = "
window.background, .background { background-color: @window_bg_color; color: @window_fg_color; }
headerbar, .titlebar, actionbar > revealer > box, searchbar > revealer > box, .toolbar { background: none; border-color: @headerbar_shade_color; box-shadow: none; }
headerbar { min-height: 46px; border-bottom: 1px solid @headerbar_shade_color; }
.view, iconview, textview > text, textview > border, listview, gridview, columnview, columnview.view, treeview.view, .sidebar, placessidebar { background-color: transparent; color: @window_fg_color; }
notebook, notebook > stack:not(:only-child), stackswitcher, frame, .frame, scrolledwindow { background-color: transparent; }
notebook > header, frame, .frame, separator { border-color: @card_shade_color; }
notebook > header { background-color: @card_bg_color; }
notebook > header > tabs > tab { box-shadow: none; border-color: transparent; }
notebook > header.top > tabs > tab:checked { box-shadow: inset 0 -3px @accent_bg_color; }
notebook > header.bottom > tabs > tab:checked { box-shadow: inset 0 3px @accent_bg_color; }
notebook > header.left > tabs > tab:checked { box-shadow: inset -3px 0 @accent_bg_color; }
notebook > header.right > tabs > tab:checked { box-shadow: inset 3px 0 @accent_bg_color; }
treeview.view header button, columnview > header button { background: none; border-color: @card_shade_color; }
treeview.view:selected, .view:selected, iconview:selected { background-color: alpha(@accent_bg_color, 0.26); color: @window_fg_color; }
check:checked, check:indeterminate, radio:checked, radio:indeterminate { background: @accent_bg_color; color: @accent_fg_color; border-color: transparent; }
levelbar > trough > block.filled, progressbar > trough > progress { background: @accent_bg_color; border-color: transparent; }
spinner { color: @window_fg_color; }
entry:disabled, spinbutton:disabled, dropdown > button:disabled, button:disabled, switch:disabled, scale:disabled > trough { background: @card_bg_color; opacity: 0.55; }
switch:disabled > slider, scale:disabled > trough > slider { background: @window_fg_color; opacity: 0.6; }
selection { background-color: alpha(@accent_bg_color, 0.45); color: @window_fg_color; }
link, button.link, button.link > label { color: @accent_color; }
popover > contents, popover > arrow { background-color: @popover_bg_color; color: @popover_fg_color; }
";

/// A whole theme for programs that use GTK 4 without libadwaita. They look like ours.
pub fn gtk4(look: &Look, shape: &Shape) -> String {
    format!(
        "@import url(\"resource:///org/gtk/libgtk/theme/Default/Default-{}.css\");\n{}{}window.csd {{ border-radius: {}px; }}\n",
        if look.dark { "dark" } else { "light" },
        defined(look, shape),
        stronger(
            &(crate::theme::css(look)
                + &crate::program::css(look, &shape.bar)
                + GREY
                + &rules(look, shape, false)
                + &crate::parts::css(&look.parts)
                + shape.own(look.dark, false))
        ),
        shape.corners,
    )
}

/// In GTK 3 the title row lies beside the window's surface, not on it.
const TITLE_ROW_3: &str = "\
headerbar, .titlebar:not(headerbar) { background-color: @window_bg_color; background-image: none; box-shadow: none; border-bottom: 1px solid @headerbar_shade_color; }
headerbar headerbar { background: none; }
";

/// A whole theme for GTK 3. `base` is the folder of the theme it builds on.
pub fn gtk3(look: &Look, shape: &Shape, base: &str) -> String {
    format!(
        "@import url(\"file://{base}/gtk-3.0/gtk.css\");\n{}{}decoration, window.csd {{ border-radius: {}px; }}\n",
        defined(look, shape),
        stronger(&(parts(look, shape, true) + &rules(look, shape, true) + TITLE_ROW_3 + shape.own(look.dark, true))),
        shape.corners,
    )
}

/// The fonts of a program that has its own. Usually programs hear of the font from the system.
pub fn fonts(look: &Look) -> String {
    let safe = |n: &str| n.replace(['"', '\\', '\n'], "");
    format!(
        "window, popover, tooltip {{ font-family: \"{}\"; font-size: {}pt; }}\n.monospace, textview.monospace {{ font-family: \"{}\"; }}\n",
        safe(&look.theme.font),
        look.theme.font_size,
        safe(&look.theme.code_font)
    )
}

/// `#AARRGGBB`, as Qt wants it.
fn argb(color: &str, alpha: f32) -> String {
    let c = parse_color(color).unwrap_or([0.5, 0.5, 0.5, 1.0]);
    let v = |x: f32| (x * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}{:02x}", v(alpha), v(c[0]), v(c[1]), v(c[2]))
}

/// The palette of Qt, in the order of `QPalette::ColorRole`.
pub fn qt_colors(look: &Look) -> String {
    let all = colors(look);
    let get = |n: &str| all.iter().find(|(k, _)| *k == n).map_or("#808080", |(_, v)| v.as_str());
    let (window, view) = if look.theme.material == Material::Glass { (get("tint"), get("tint")) } else { (get("bg"), get("surface")) };
    let line = |text: &str| {
        [
            text,               // window text
            get("raised"),      // button
            get("line"),        // light
            get("line"),        // midlight
            get("bg"),          // dark
            get("line"),        // mid
            text,               // text
            get("text"),        // bright text
            text,               // button text
            view,               // base
            window,             // window
            "#000000",          // shadow
            get("accent"),      // highlight
            get("on_accent"),   // highlighted text
            get("accent_text"), // link
            get("muted"),       // visited link
            get("surface"),     // alternate base
            get("text"),        // no role
            get("raised"),      // tooltip
            get("text"),        // tooltip text
        ]
        .map(|c| argb(c, 1.0))
        .into_iter()
        .chain([argb(get("text"), 0.5), argb(get("accent"), 1.0)])
        .collect::<Vec<_>>()
        .join(", ")
    };
    format!(
        "[ColorScheme]\nactive_colors={}\ndisabled_colors={}\ninactive_colors={}\n",
        line(get("text")),
        line(get("muted")),
        line(get("text"))
    )
}

/// The nearest of the nine accents that GNOME knows. Browsers and portals only ask for these.
pub fn gnome_accent(color: &str) -> &'static str {
    let all = [
        ("blue", "#3584E4"),
        ("teal", "#2190A4"),
        ("green", "#3A944A"),
        ("yellow", "#C88800"),
        ("orange", "#ED5B00"),
        ("red", "#E62D42"),
        ("pink", "#D56199"),
        ("purple", "#9141AC"),
        ("slate", "#6F8396"),
    ];
    let hue = |c: [f32; 4]| {
        let (most, least) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
        let d = most - least;
        if d < 0.08 {
            return None;
        }
        let h = if most == c[0] {
            (c[1] - c[2]) / d
        } else if most == c[1] {
            (c[2] - c[0]) / d + 2.0
        } else {
            (c[0] - c[1]) / d + 4.0
        };
        Some((h * 60.0).rem_euclid(360.0))
    };
    let Some(h) = parse_color(color).and_then(hue) else { return "slate" };
    all.iter()
        .filter(|(n, _)| *n != "slate")
        .min_by(|a, b| {
            let away = |c: &str| {
                let d = (parse_color(c).and_then(hue).unwrap_or(0.0) - h).abs();
                d.min(360.0 - d)
            };
            away(a.1).total_cmp(&away(b.1))
        })
        .map_or("blue", |(n, _)| *n)
}

#[cfg(test)]
mod tests {
    use iterum_components::{Scheme, Theme, Wallpaper, palette};

    use super::*;

    fn look(material: Material, dark: bool, high_contrast: bool) -> Look {
        let theme =
            Theme { scheme: if dark { Scheme::Dark } else { Scheme::Light }, material, high_contrast, corners: 20, ..Theme::default() };
        let palette = palette::palette(&Wallpaper::default(), dark, |_| None);
        Look { theme: theme.with(&palette), palette, dark, parts: iterum_components::Parts::default(), own: vec![] }
    }

    fn shape(mac: bool) -> Shape {
        Shape {
            bar: TitleBar { buttons_side: if mac { Side::Left } else { Side::Right }, ..TitleBar::default() },
            corners: 14,
            css: Default::default(),
        }
    }

    #[test]
    fn glass_lets_through_and_flat_does_not() {
        let window = |l: &Look| named(l, &shape(false)).into_iter().find(|(n, _)| *n == "window_bg_color").unwrap().1;
        assert!(window(&look(Material::Glass, true, false)).starts_with("alpha("));
        for l in [look(Material::Flat, true, false), look(Material::Plain, false, false), look(Material::Glass, true, true)] {
            assert!(parse_color(&window(&l)).is_some_and(|c| c[3] == 1.0), "{}", window(&l));
        }
    }

    #[test]
    fn both_schemes_are_in_the_sheet_for_libadwaita() {
        let css = libadwaita(&look(Material::Glass, true, false), &look(Material::Glass, false, false), &shape(true));
        assert!(css.contains("prefers-color-scheme: dark") && css.contains("prefers-color-scheme: light"));
        assert!(
            css.contains("--window-radius: 14px") && css.contains("dialog-host windowcontrols > button.close") && !css.contains("\nbutton")
        );
        assert_eq!(css.matches('{').count(), css.matches('}').count());
    }

    #[test]
    fn the_palette_of_qt_is_complete() {
        for line in qt_colors(&look(Material::Glass, true, false)).lines().skip(1) {
            assert_eq!(line.split(", ").count(), 22, "{line}");
        }
    }

    #[test]
    fn accents_find_their_nearest_name() {
        for (c, want) in [
            ("#74B8FF", "blue"),
            ("#FF7A5A", "orange"),
            ("#F2B01E", "yellow"),
            ("#FF4F8B", "pink"),
            ("#18B7A6", "teal"),
            ("#808080", "slate"),
            ("#A970FF", "purple"),
        ] {
            assert_eq!(gnome_accent(c), want, "{c}");
        }
    }
}
