// SPDX-License-Identifier: GPL-3.0-or-later
//! How windows, desktops and panels move: `window { animation: grow 300ms ease-out; }`.
//!
//! The compositor moves them, with the styles of `animations.kdl`. The names are the same there.

use iterum_schema::{Problem, Value, closest};

use crate::select;
use crate::settings::take_program;
use crate::value::{self, split};

/// One kind of movement, in the words of `animations.kdl`.
#[derive(Clone, Debug, PartialEq)]
pub struct Move {
    pub moment: &'static str,
    pub style: Option<String>,
    /// In milliseconds.
    pub duration: Option<i64>,
    pub curve: Option<Curve>,
    /// The size it grows from.
    pub from: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    /// One that is there, such as `bounce`.
    Named(String),
    Bezier([f64; 4]),
}

/// What moves, by its name in CSS.
const MOMENTS: &[(&str, &str, &str)] = &[
    ("window.opening", "window-open", "A window that opens."),
    ("window.closing", "window-close", "A window that closes."),
    ("window.moving", "window-move", "A window that changes place or size."),
    ("window.minimizing", "window-minimize", "A window that is minimized or comes back."),
    ("window.fading", "fade", "Windows when another one gets the focus."),
    ("window.border", "border", "The border when it changes its colour."),
    (".desktop", "desktop", "One desktop that makes way for another."),
    (".hidden-desktop", "hidden-desktop", "A hidden desktop that slides in."),
    (".overview", "overview", "All windows and desktops at once."),
    (".panel", "panel", "A menu or panel that opens or closes."),
    (":root", "look", "The whole desktop when it gets another look."),
];

const STYLES: &[&str] = &[
    "default",
    "fade",
    "slide",
    "slide-horizontal",
    "slide-vertical",
    "grow",
    "to-icon",
    "genie",
    "drawer",
    "unfold",
    "panes",
    "drop",
    "repeat",
    "none",
];

/// Every name that can be given a movement, and what it is.
pub fn all() -> impl Iterator<Item = (&'static str, &'static str)> {
    MOMENTS.iter().map(|(n, _, h)| (*n, *h))
}

pub fn styles() -> &'static [&'static str] {
    STYLES
}

/// What a selector means for movement. `window` alone is a window that opens.
pub fn moment(selector: &str) -> Option<&'static str> {
    if selector == "window" {
        return Some("window-open");
    }
    MOMENTS.iter().find(|(n, ..)| *n == selector).map(|(_, m, _)| *m)
}

/// Whether the compositor moves it, and not GTK.
pub fn is_ours(selector: &str, text: &str) -> bool {
    let window = {
        let mut parts = select::parts(selector);
        let (app, whole) = take_program(&mut parts);
        app.is_none() && whole && parts.len() == 1
    };
    // A panel can have a movement of its own, with `@keyframes`. That is for GTK.
    moment(selector).is_some() && (window || selector == ".desktop" || selector == ".hidden-desktop" || named(text).is_some())
}

fn named(text: &str) -> Option<&'static str> {
    split(text, ' ').iter().find_map(|w| STYLES.iter().find(|s| *s == w).copied())
}

/// Reads `animation: grow 300ms ease-out` and `transition: 200ms`.
pub fn read(moment: &'static str, text: &str) -> Result<Move, Problem> {
    let mut m = Move { moment, style: None, duration: None, curve: None, from: None };
    if text == "none" {
        m.style = Some("none".into());
        return Ok(m);
    }
    for w in split(text, ' ') {
        if let Some(t) = value::time(&w) {
            // The second time is how long it waits, and nothing here does.
            if m.duration.is_some() {
                return Err(Problem::new("These movements can't wait before they begin.", "Write only one time."));
            }
            m.duration = Some(t.round() as i64);
        } else if let Some(s) = STYLES.iter().find(|s| **s == w) {
            m.style = Some((*s).into());
        } else if let Some(c) = curve(&w)? {
            m.curve = Some(c);
        } else if let Some(s) = w.strip_prefix("scale(").and_then(|s| s.strip_suffix(')')).and_then(value::share) {
            m.from = Some(s);
        } else if !matches!(w.as_str(), "all" | "both" | "forwards" | "backwards" | "normal" | "1") {
            let hint = closest(&w, STYLES.iter().copied())
                .map_or_else(|| format!("There are {}.", STYLES.join(", ")), |k| format!("Did you mean \"{k}\"?"));
            return Err(Problem::new(format!("There is no movement called \"{w}\"."), hint));
        }
    }
    Ok(m)
}

fn curve(word: &str) -> Result<Option<Curve>, Problem> {
    if let Some(inside) = word.strip_prefix("cubic-bezier(").and_then(|w| w.strip_suffix(')')) {
        let n: Vec<f64> = split(inside, ',').iter().filter_map(|p| p.parse().ok()).collect();
        let [x1, y1, x2, y2] = n.as_slice() else {
            return Err(Problem::new("A curve has four numbers.", "Such as: cubic-bezier(0.2, 1.3, 0.4, 1)"));
        };
        if ![x1, x2].iter().all(|x| (0.0..=1.0).contains(*x)) || ![y1, y2].iter().all(|y| (-3.0..=4.0).contains(*y)) {
            return Err(Problem::new("This curve leads back in time.", "The first and the third number go from 0 to 1."));
        }
        return Ok(Some(Curve::Bezier([*x1, *y1, *x2, *y2])));
    }
    Ok(match word {
        "linear" | "smooth" | "ease" | "snappy" | "bounce" | "spring" => Some(Curve::Named(word.into())),
        "ease-in" => Some(Curve::Bezier([0.42, 0.0, 1.0, 1.0])),
        "ease-out" => Some(Curve::Bezier([0.0, 0.0, 0.58, 1.0])),
        "ease-in-out" => Some(Curve::Bezier([0.42, 0.0, 0.58, 1.0])),
        _ => None,
    })
}

/// Puts movements from the CSS over those of `animations.kdl`: an entry for the same moment is changed, and otherwise there
/// is a new one. `animations` and `curves` are lists of entries as in the file.
pub fn over(moves: &[Move], animations: &mut Value, curves: &mut Value) {
    let (Value::Records(all), Value::Records(own)) = (animations, curves) else { return };
    for m in moves {
        let is = |r: &iterum_schema::Record| r.get("moment") == Some(&Value::Text(m.moment.into()));
        let i = all.iter().position(is).unwrap_or_else(|| {
            all.push([("moment".to_string(), Value::Text(m.moment.into()))].into());
            all.len() - 1
        });
        let r = &mut all[i];
        if let Some(s) = &m.style {
            r.insert("style".into(), Value::Text(s.clone()));
        }
        if let Some(d) = m.duration {
            r.insert("duration".into(), Value::Int(d.clamp(0, 3000)));
        }
        if let Some(f) = m.from {
            r.insert("from".into(), Value::Float(f.clamp(0.0, 1.0)));
        }
        match &m.curve {
            Some(Curve::Named(n)) => {
                r.insert("curve".into(), Value::Text(n.clone()));
            }
            Some(Curve::Bezier([x1, y1, x2, y2])) => {
                let name = format!("css-{}", m.moment);
                r.insert("curve".into(), Value::Text(name.clone()));
                own.retain(|c| c.get("name") != Some(&Value::Text(name.clone())));
                own.push(
                    [
                        ("name", Value::Text(name)),
                        ("x1", Value::Float(*x1)),
                        ("y1", Value::Float(*y1)),
                        ("x2", Value::Float(*x2)),
                        ("y2", Value::Float(*y2)),
                    ]
                    .map(|(k, v)| (k.to_string(), v))
                    .into(),
                );
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names;

    #[test]
    fn movements_are_read() {
        let r = |t: &str| read("window-open", t).map(|m| (m.style, m.duration, m.curve, m.from)).map_err(|p| p.message);
        assert_eq!(r("grow 0.3s ease-out"), Ok((Some("grow".into()), Some(300), Some(Curve::Bezier([0.0, 0.0, 0.58, 1.0])), None)));
        assert_eq!(r("200ms bounce scale(50%)"), Ok((None, Some(200), Some(Curve::Named("bounce".into())), Some(0.5))));
        assert_eq!(r("none"), Ok((Some("none".into()), None, None, None)));
        assert!(
            r("grwo 1s").unwrap_err().contains("grwo")
                && r("1s 2s").is_err()
                && r("cubic-bezier(2, 0, 0, 1)").is_err()
                && r("cubic-bezier(1, 0)").is_err()
        );
        assert!(is_ours("window", "x") && is_ours(".panel", "slide 1s") && !is_ours(".panel", "mine 1s") && !is_ours(".taskbar", "slide"));
        assert!(!is_ours("window.firefox", "grow"), "one program moves like the others");
    }

    #[test]
    fn they_lie_over_those_of_the_file() {
        let text = |t: &str| Value::Text(t.into());
        let mut all = Value::Records(vec![
            [("moment".to_string(), text("window-open")), ("style".into(), text("slide")), ("duration".into(), Value::Int(90))].into(),
        ]);
        let mut curves = Value::Records(vec![]);
        let m = |moment, t| read(moment, t).unwrap();
        over(&[m("window-open", "500ms"), m("desktop", "fade 1s cubic-bezier(0, 1, 1, 1)")], &mut all, &mut curves);
        let Value::Records(a) = all else { panic!() };
        assert_eq!((a.len(), &a[0]["style"], &a[0]["duration"]), (2, &text("slide"), &Value::Int(500)));
        assert_eq!((&a[1]["curve"], &a[1]["style"]), (&text("css-desktop"), &text("fade")));
        assert!(matches!(curves, Value::Records(c) if c.len() == 1 && c[0]["y1"] == Value::Float(1.0)));
    }

    #[test]
    fn names_are_known() {
        for (n, m, h) in MOMENTS {
            assert!(h.ends_with('.') && moment(n) == Some(m));
            // Those that are parts, too, mean the same there.
            assert!(!n.starts_with('.') || names::all().any(|x| x.name == *n) || *n == ".hidden-desktop", "{n}");
        }
    }
}
