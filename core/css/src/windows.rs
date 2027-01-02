// SPDX-License-Identifier: GPL-3.0-or-later
//! Usual properties for what GTK doesn't draw: the frame of windows, their title bars, glass, the wallpaper and the start.
//!
//! `window { border: 2px solid red; }` becomes the setting for it. So it counts for every window, whoever drew what is in
//! it, and everything that knows settings knows it: the editor, the commands and the pages of Settings.

use iterum_schema::{Gradient, Problem, Value};

use crate::settings::Target;
use crate::value::{self, split};

type Set = (&'static str, &'static str, Value);

/// The settings that a property stands for. `None` when it is for GTK, and a [`Problem`] when it can't be done.
pub fn settings(t: &Target, property: &str, value: Option<&str>) -> Option<Result<Vec<Set>, Problem>> {
    let list = match t.component {
        "windows" => window(t, property, value?),
        "title-bar" => title(t, property, value?),
        "wallpaper" => wallpaper(property, value?),
        "boot-animation" => boot(property, value?),
        "desktop-frame" => frame(property, value?),
        "taskbar" => bar(property, value?),
        "" if t.root => root(property, value?),
        _ => return None,
    };
    match list {
        Ok(l) if l.is_empty() => None,
        other => Some(other),
    }
}

fn px(text: &str) -> Result<f64, Problem> {
    value::length(text).ok_or_else(|| Problem::new(format!("\"{text}\" isn't a length."), "Such as: 12px"))
}

fn whole(text: &str) -> Result<Value, Problem> {
    Ok(Value::Int(px(text)?.round() as i64))
}

fn color(text: &str) -> Result<String, Problem> {
    value::color(text).ok_or_else(|| Problem::new(format!("\"{text}\" isn't a colour."), "Such as: #F2B01E, rgb(20 24 32 / 80%) or gold"))
}

/// One colour or a gradient.
fn paint(text: &str) -> Result<Value, Problem> {
    if let Some((colors, angle)) = value::gradient(text) {
        return Ok(Value::Gradient(Gradient { colors, angle }));
    }
    if text == "accent" {
        return Ok(Value::Gradient(Gradient::solid("accent")));
    }
    color(text).map(|c| Value::Gradient(Gradient::solid(&c)))
}

/// `setting-active` and `setting-inactive`, depending on which windows are meant.
fn which(t: &Target, active: &'static str, inactive: &'static str, v: &Value) -> Vec<Set> {
    let mut out = vec![];
    if t.focused != Some(false) {
        out.push(("windows", active, v.clone()));
    }
    if t.focused != Some(true) {
        out.push(("windows", inactive, v.clone()));
    }
    out
}

fn window(t: &Target, property: &str, text: &str) -> Result<Vec<Set>, Problem> {
    let set = |k: &'static str, v: Value| Ok(vec![("windows", k, v)]);
    match property {
        "border" if text == "none" || text == "0" => set("border-width", Value::Int(0)),
        "border" => {
            let mut out = vec![];
            for w in split(text, ' ') {
                if let Some(n) = value::length(&w) {
                    out.push(("windows", "border-width", Value::Int(n.round() as i64)));
                } else if matches!(w.as_str(), "none" | "hidden") {
                    out.push(("windows", "border-width", Value::Int(0)));
                } else if w != "solid" {
                    if matches!(w.as_str(), "dashed" | "dotted" | "double" | "groove" | "ridge" | "inset" | "outset") {
                        return Err(Problem::new(format!("The border of a window can't be {w}."), "Write solid."));
                    }
                    out.extend(which(t, "border-active", "border-inactive", &paint(&w)?));
                }
            }
            Ok(out)
        }
        "border-width" => set("border-width", whole(text)?),
        "border-style" if text == "none" => set("border-width", Value::Int(0)),
        "border-style" if text == "solid" => Err(Problem::new("The border of a window is always solid.", "This line isn't needed.")),
        "border-color" => Ok(which(t, "border-active", "border-inactive", &paint(text)?)),
        // `linear-gradient(…) 1`, as in a browser.
        "border-image" | "border-image-source" => {
            let first = split(text, ' ').into_iter().next().unwrap_or_default();
            Ok(which(t, "border-active", "border-inactive", &paint(&first)?))
        }
        "border-radius" => {
            let all = split(text, ' ');
            if all.iter().any(|a| *a != all[0]) {
                return Err(Problem::new("All corners of a window are the same.", format!("Write only: border-radius: {};", all[0])));
            }
            set("corner-radius", whole(&all[0])?)
        }
        "opacity" => {
            let v = value::share(text).ok_or_else(|| Problem::new(format!("\"{text}\" isn't a share."), "From 0.1 to 1."))?;
            if t.fullscreen {
                return set("opacity-fullscreen", Value::Float(v));
            }
            Ok(which(t, "opacity-active", "opacity-inactive", &Value::Float(v)))
        }
        "gap" => set("gap-inner", whole(text)?),
        "margin" => set("gap-outer", whole(text)?),
        "box-shadow" => shadow(t, text),
        "backdrop-filter" => glass(text),
        "filter" => match (t.focused, value_of(text, "brightness")) {
            (Some(false), Some(b)) => set("dim-inactive", Value::Float((1.0 - b).clamp(0.0, 1.0))),
            _ => Err(Problem::new(
                "Only windows that aren't in use can be darkened.",
                "Write it as: window.unfocused { filter: brightness(0.8); }",
            )),
        },
        _ => Ok(vec![]),
    }
}

/// The share in `brightness(80%)`.
fn value_of(text: &str, name: &str) -> Option<f64> {
    split(text, ' ').iter().find_map(|f| value::share(f.strip_prefix(name)?.strip_prefix('(')?.strip_suffix(')')?))
}

fn shadow(t: &Target, text: &str) -> Result<Vec<Set>, Problem> {
    if text == "none" {
        return Ok(if t.focused.is_none() {
            vec![("windows", "shadow", Value::Bool(false)), ("windows", "glow", Value::Bool(false))]
        } else {
            which(t, "shadow-color", "shadow-color-inactive", &Value::Text("#00000000".into()))
        });
    }
    let mut out = vec![];
    for (i, one) in split(text, ',').iter().enumerate() {
        let words = split(one, ' ');
        if words.iter().any(|w| w == "inset") {
            return Err(Problem::new("A window has no shadow inside.", "Glass has light on its edge: .glass { --edge-light: 0.5; }"));
        }
        let sizes: Vec<f64> = words.iter().filter_map(|w| value::length(w)).collect();
        let paint = match words.iter().find(|w| value::length(w).is_none()) {
            Some(c) => color(c)?,
            None => "#00000066".into(),
        };
        let [x, y, rest @ ..] = sizes.as_slice() else {
            return Err(Problem::new(format!("\"{one}\" isn't a shadow."), "Such as: 0 8px 24px rgb(0 0 0 / 40%)"));
        };
        if rest.get(1).is_some_and(|s| *s != 0.0) {
            return Err(Problem::new("The shadow of a window can't be spread.", "It can be larger or smaller: --shadow-scale: 1.1;"));
        }
        // The second one is the light around the window.
        if i == 1 && *x == 0.0 && *y == 0.0 {
            out.push(("windows", "glow", Value::Bool(true)));
            out.extend(which(t, "glow-color", "glow-color-inactive", &Value::Text(paint)));
            continue;
        }
        if i > 0 {
            return Err(Problem::new("A window has one shadow and one light around it.", "The light has no distance: 0 0 20px gold"));
        }
        out.push(("windows", "shadow", Value::Bool(true)));
        out.push(("windows", "shadow-x", Value::Int(x.round() as i64)));
        out.push(("windows", "shadow-y", Value::Int(y.round() as i64)));
        if let Some(blur) = rest.first() {
            out.push(("windows", "shadow-size", Value::Int(blur.round() as i64)));
            out.push(("windows", "shadow-hard", Value::Bool(*blur == 0.0)));
        }
        out.extend(which(t, "shadow-color", "shadow-color-inactive", &Value::Text(paint)));
    }
    Ok(out)
}

fn glass(text: &str) -> Result<Vec<Set>, Problem> {
    if text == "none" {
        return Ok(vec![("windows", "blur", Value::Bool(false))]);
    }
    let mut out = vec![];
    for f in split(text, ' ') {
        let (name, inside) = f.strip_suffix(')').and_then(|f| f.split_once('(')).unwrap_or((&f, ""));
        let part =
            || value::share(inside).ok_or_else(|| Problem::new(format!("\"{inside}\" isn't a share."), format!("Such as: {name}(120%)")));
        match name {
            "blur" => {
                out.push(("windows", "blur", Value::Bool(true)));
                // Three passes over the picture, each half as large, spread a step of 1 over 8 pixels.
                out.push(("windows", "blur-passes", Value::Int(3)));
                out.push(("windows", "blur-size", Value::Float((px(inside)? / 8.0).clamp(0.5, 20.0))));
            }
            "saturate" => out.push(("windows", "blur-saturation", Value::Float(part()?))),
            "brightness" => out.push(("glass", "brightness", Value::Float(part()?))),
            "contrast" => out.push(("glass", "contrast", Value::Float(part()?))),
            _ => {
                return Err(Problem::new(
                    format!("\"{name}\" isn't there for what is behind a window."),
                    "There are blur, saturate, brightness and contrast.",
                ));
            }
        }
    }
    Ok(out)
}

fn title(t: &Target, property: &str, text: &str) -> Result<Vec<Set>, Problem> {
    let both = |active: &'static str, inactive: &'static str, v: Value| -> Vec<Set> {
        which(t, active, inactive, &v).into_iter().map(|(_, k, v)| ("title-bar", k, v)).collect()
    };
    Ok(match property {
        "height" | "min-height" => vec![("title-bar", "height", whole(text)?)],
        "background" | "background-color" => both("background", "background-inactive", Value::Text(color(text)?)),
        "color" => both("text", "text-inactive", Value::Text(color(text)?)),
        "display" if text == "none" => vec![("title-bar", "enabled", Value::Bool(false))],
        "text-align" => vec![("title-bar", "center-title", Value::Bool(text == "center"))],
        _ => vec![],
    })
}

/// The address in `url(…)`, if there is one.
fn picture(text: &str) -> Option<String> {
    split(text, ' ').iter().find_map(|w| Some(w.strip_prefix("url(")?.strip_suffix(')')?.trim_matches(['"', '\'']).to_string()))
}

fn inside_pc(p: String) -> Result<Value, Problem> {
    if p.contains("://") && !p.starts_with("file://") {
        return Err(Problem::new("An address on the internet can't be used in a style.", "Save the picture, and write its path."));
    }
    Ok(Value::Text(p.trim_start_matches("file://").into()))
}

fn wallpaper(property: &str, text: &str) -> Result<Vec<Set>, Problem> {
    let fit = |w: &str| Value::Text(w.into());
    Ok(match property {
        "background" | "background-image" | "background-color" => {
            let mut out = vec![];
            if let Some(p) = picture(text) {
                out.push(("wallpaper", "picture", inside_pc(p)?));
            } else if text == "none" {
                out.push(("wallpaper", "picture", Value::Text(String::new())));
            } else {
                if property != "background-color" {
                    out.push(("wallpaper", "picture", Value::Text(String::new())));
                }
                out.push(("wallpaper", "color", Value::Text(color(text)?)));
            }
            out
        }
        "background-size" | "object-fit" => vec![(
            "wallpaper",
            "fit",
            fit(match text {
                "cover" => "fill",
                "contain" => "fit",
                "100% 100%" | "fill" => "stretch",
                "auto" | "none" => "center",
                _ => {
                    return Err(Problem::new(
                        format!("\"{text}\" isn't known for the wallpaper."),
                        "There are cover, contain, 100% 100% and auto.",
                    ));
                }
            }),
        )],
        "background-repeat" if text == "repeat" => vec![("wallpaper", "fit", fit("tile"))],
        _ => vec![],
    })
}

fn boot(property: &str, text: &str) -> Result<Vec<Set>, Problem> {
    let key = match property {
        "background" | "background-color" => "background",
        "color" => "foreground",
        "accent-color" => "accent",
        _ => return Ok(vec![]),
    };
    Ok(vec![("boot-animation", key, Value::Text(color(text)?))])
}

fn frame(property: &str, text: &str) -> Result<Vec<Set>, Problem> {
    Ok(match property {
        "background" | "background-color" => vec![("desktop-frame", "color", Value::Text(color(text)?))],
        "border-radius" => vec![("desktop-frame", "radius", whole(text)?)],
        "padding" | "border-width" => vec![("desktop-frame", "size", whole(text)?)],
        "display" => vec![("desktop-frame", "enabled", Value::Bool(text != "none"))],
        _ => vec![],
    })
}

/// The room for the bar is kept free by the compositor, so its size is a setting.
fn bar(property: &str, text: &str) -> Result<Vec<Set>, Problem> {
    Ok(match property {
        "height" => vec![("taskbar", "height", whole(text)?)],
        "margin" => vec![("taskbar", "margin", whole(text)?)],
        "display" => vec![("taskbar", "enabled", Value::Bool(text != "none"))],
        _ => vec![],
    })
}

fn root(property: &str, text: &str) -> Result<Vec<Set>, Problem> {
    let first = split(text, ',').into_iter().next().unwrap_or_default();
    Ok(match property {
        "accent-color" => vec![("theme", "accent", Value::Text(color(text)?))],
        "font-family" => vec![("theme", "font", Value::Text(first.trim_matches(['"', '\'']).into()))],
        "font-size" => {
            let pt = value::quantity(text).filter(|q| q.unit == "pt").map(|q| q.number);
            let pt = pt.map_or_else(|| px(text).map(|p| p * 0.75), Ok)?;
            vec![("theme", "font-size", Value::Int(pt.round() as i64))]
        }
        "color-scheme" => {
            let scheme = match text {
                "dark" | "light" => text,
                _ => "auto",
            };
            vec![("theme", "scheme", Value::Text(scheme.into()))]
        }
        _ => vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(t: &Target, p: &str, v: &str) -> String {
        match settings(t, p, Some(v)) {
            None => "gtk".into(),
            Some(Err(p)) => format!("! {}", p.message),
            Some(Ok(l)) => l
                .iter()
                .map(|(_, k, v)| {
                    let v = match v {
                        Value::Gradient(g) => format!("{} {}", g.colors.join("+"), g.angle),
                        Value::Text(t) => t.clone(),
                        v => serde_json::to_string(v).unwrap(),
                    };
                    format!("{k}={v}")
                })
                .collect::<Vec<_>>()
                .join(" "),
        }
    }

    #[test]
    fn the_frame_of_a_window() {
        let all = Target { component: "windows", ..Target::default() };
        let (front, back) = (Target { focused: Some(true), ..all.clone() }, Target { focused: Some(false), ..all.clone() });
        for (t, p, v, want) in [
            (&all, "border", "2px solid red", "border-width=2 border-active=#FF0000 0 border-inactive=#FF0000 0"),
            (&front, "border-color", "linear-gradient(to right, red, blue)", "border-active=#FF0000+#0000FF 0"),
            (&back, "border", "none", "border-width=0"),
            (&all, "border", "1px dashed red", "! The border of a window can't be dashed."),
            (&all, "border-radius", "14px", "corner-radius=14"),
            (&all, "border-radius", "14px 2px", "! All corners of a window are the same."),
            (&back, "opacity", "80%", "opacity-inactive=0.8"),
            (
                &all,
                "box-shadow",
                "0 8px 30px rgb(0 0 0 / 50%)",
                "shadow=true shadow-x=0 shadow-y=8 shadow-size=30 shadow-hard=false shadow-color=#00000080 shadow-color-inactive=#00000080",
            ),
            (
                &front,
                "box-shadow",
                "4px 4px 0 black, 0 0 10px gold",
                "shadow=true shadow-x=4 shadow-y=4 shadow-size=0 shadow-hard=true shadow-color=#000000 glow=true glow-color=#FFD700",
            ),
            (&all, "box-shadow", "none", "shadow=false glow=false"),
            (&all, "box-shadow", "big", "! \"big\" isn't a colour."),
            (&all, "box-shadow", "inset 0 1px 0 white", "! A window has no shadow inside."),
            (
                &all,
                "backdrop-filter",
                "blur(40px) saturate(180%) contrast(0.9)",
                "blur=true blur-passes=3 blur-size=5.0 blur-saturation=1.8 contrast=0.9",
            ),
            (&all, "backdrop-filter", "sepia(1)", "! \"sepia\" isn't there for what is behind a window."),
            (&back, "filter", "brightness(0.75)", "dim-inactive=0.25"),
            (&all, "color", "red", "gtk"),
        ] {
            assert_eq!(on(t, p, v), want, "{p}: {v}");
        }
    }

    #[test]
    fn what_else_the_compositor_draws() {
        let t = |component| Target { component, ..Target::default() };
        let root = Target { root: true, ..Target::default() };
        for (t, p, v, want) in [
            (t("title-bar"), "background", "#101418", "background=#101418 background-inactive=#101418"),
            (Target { focused: Some(false), ..t("title-bar") }, "color", "gray", "text-inactive=#808080"),
            (t("title-bar"), "display", "none", "enabled=false"),
            (t("wallpaper"), "background-image", "url(\"/home/me/a b.jpg\")", "picture=/home/me/a b.jpg"),
            (t("wallpaper"), "background", "url(https://example.org/a.jpg)", "! An address on the internet can't be used in a style."),
            (t("wallpaper"), "background", "navy", "picture= color=#000080"),
            (t("wallpaper"), "background-size", "contain", "fit=fit"),
            (t("boot-animation"), "background", "#101418", "background=#101418"),
            (t("desktop-frame"), "padding", "12px", "size=12"),
            (t("taskbar"), "height", "52px", "height=52"),
            (t("taskbar"), "background", "red", "gtk"),
            (root.clone(), "font-family", "\"Fira Sans\", sans-serif", "font=Fira Sans"),
            (root.clone(), "font-size", "16px", "font-size=12"),
            (root, "color-scheme", "light dark", "scheme=auto"),
        ] {
            assert_eq!(on(&t, p, v), want, "{p}: {v}");
        }
    }
}
