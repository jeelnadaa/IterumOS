// SPDX-License-Identifier: GPL-3.0-or-later
//! What is left for GTK, in the words that GTK knows.
//!
//! GTK's CSS is close to that of a browser, but not the same: there is no `height`, no `gap`, no nesting, and its own names
//! for everything. What it can't do at all comes back as [`Extra`], for the layer that places widgets.

use iterum_schema::closest;

use crate::settings::{Target, is_program, take_program, used_variables};
use crate::value;
use crate::{Mistake, Rule, Sheet, Situation, names, select, windows};

/// Something for widgets that no style sheet of GTK can say, such as `display: none` or `order: 2`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extra {
    /// In the words of GTK.
    pub selector: String,
    pub weight: (u32, u32, u32),
    pub name: String,
    pub value: String,
    pub important: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    pub css: String,
    pub extra: Vec<Extra>,
    pub mistakes: Vec<Mistake>,
}

/// Properties that GTK knows, or that are turned into one it knows.
const KNOWN: &[&str] = &[
    "all",
    "animation",
    "animation-delay",
    "animation-direction",
    "animation-duration",
    "animation-fill-mode",
    "animation-iteration-count",
    "animation-name",
    "animation-play-state",
    "animation-timing-function",
    "background",
    "background-blend-mode",
    "background-clip",
    "background-color",
    "background-image",
    "background-origin",
    "background-position",
    "background-repeat",
    "background-size",
    "border",
    "border-bottom",
    "border-bottom-color",
    "border-bottom-left-radius",
    "border-bottom-right-radius",
    "border-bottom-style",
    "border-bottom-width",
    "border-color",
    "border-image",
    "border-image-repeat",
    "border-image-slice",
    "border-image-source",
    "border-image-width",
    "border-left",
    "border-left-color",
    "border-left-style",
    "border-left-width",
    "border-radius",
    "border-right",
    "border-right-color",
    "border-right-style",
    "border-right-width",
    "border-spacing",
    "border-style",
    "border-top",
    "border-top-color",
    "border-top-left-radius",
    "border-top-right-radius",
    "border-top-style",
    "border-top-width",
    "border-width",
    "box-shadow",
    "caret-color",
    "color",
    "filter",
    "font",
    "font-family",
    "font-feature-settings",
    "font-kerning",
    "font-size",
    "font-stretch",
    "font-style",
    "font-variant",
    "font-variant-caps",
    "font-variant-numeric",
    "font-variation-settings",
    "font-weight",
    "letter-spacing",
    "line-height",
    "margin",
    "margin-bottom",
    "margin-left",
    "margin-right",
    "margin-top",
    "min-height",
    "min-width",
    "opacity",
    "outline",
    "outline-color",
    "outline-offset",
    "outline-style",
    "outline-width",
    "padding",
    "padding-bottom",
    "padding-left",
    "padding-right",
    "padding-top",
    "text-decoration",
    "text-decoration-color",
    "text-decoration-line",
    "text-decoration-style",
    "text-shadow",
    "text-transform",
    "transform",
    "transform-origin",
    "transition",
    "transition-delay",
    "transition-duration",
    "transition-property",
    "transition-timing-function",
    "-gtk-dpi",
    "-gtk-icon-filter",
    "-gtk-icon-palette",
    "-gtk-icon-shadow",
    "-gtk-icon-size",
    "-gtk-icon-source",
    "-gtk-icon-style",
    "-gtk-icon-transform",
    "-gtk-secondary-caret-color",
];

/// Properties with another name in GTK.
const RENAMED: &[(&str, &str)] = &[
    ("height", "min-height"),
    ("width", "min-width"),
    ("gap", "border-spacing"),
    ("background-position-x", "background-position"),
    ("word-spacing", "letter-spacing"),
    ("icon-size", "-gtk-icon-size"),
];

/// What the layer for widgets does.
const PLACING: &[&str] = &[
    "display",
    "visibility",
    "order",
    "justify-content",
    "justify-self",
    "align-items",
    "align-self",
    "align-content",
    "flex",
    "flex-grow",
    "flex-direction",
    "text-align",
    "max-width",
    "text-overflow",
    "white-space",
    "overflow",
    "cursor",
    "tooltip",
    "content",
];

/// Every property that can be used, for completion.
pub fn properties() -> impl Iterator<Item = &'static str> {
    KNOWN.iter().filter(|k| !k.starts_with('-')).chain(PLACING).chain(RENAMED.iter().map(|(n, _)| n)).copied()
}

/// States GTK has.
const STATES: &[&str] = &[
    "active",
    "hover",
    "focus",
    "focus-visible",
    "focus-within",
    "disabled",
    "checked",
    "indeterminate",
    "selected",
    "link",
    "visited",
    "backdrop",
    "root",
    "first-child",
    "last-child",
    "only-child",
    "nth-child",
    "nth-last-child",
    "not",
    "dir",
    "drop",
    "enabled",
];

/// Writes the rules for GTK. `app` is the name of the program that will show them. `theme` knows the variables of the
/// theme, such as `surface`.
pub fn write(sheet: &Sheet, now: Situation, app: Option<&str>, theme: &dyn Fn(&str) -> Option<String>) -> Written {
    let mut out = Written::default();
    let used = used_variables(sheet);
    // Variables that are set somewhere else than on `:root` belong to what is inside of it. GTK knows how that works.
    let own: Vec<&str> = sheet
        .rules
        .iter()
        .filter(|r| !r.selectors.iter().any(|s| s == ":root"))
        .flat_map(|r| &r.declarations)
        .filter_map(|d| d.name.strip_prefix("--"))
        .filter(|n| used.contains(*n))
        .collect();
    let vars = sheet.variables(now);
    let variable = |n: &str| {
        let given = vars.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
        // A name of the theme that is set to itself, or that the theme made of it, is taken from the theme.
        let of_theme = theme(n);
        let root = of_theme.or(given);
        if own.contains(&n) {
            return Some(match root {
                Some(r) => format!("\u{1}{n}\u{2}{r}\u{3}"),
                None => format!("\u{1}{n}\u{3}"),
            });
        }
        root
    };
    for rule in &sheet.rules {
        let holds = sheet.holds(rule, now);
        let mut lines = vec![];
        for d in &rule.declarations {
            let mut bad = |message: String, hint: &str| {
                out.mistakes.push(Mistake { file: rule.file.clone(), line: d.line, message, hint: hint.into() });
            };
            let Some(text) = value::resolve(&d.value, now.dark, &variable) else {
                // Said already for settings. Here it is for looks.
                if !d.name.starts_with("--") {
                    bad(
                        format!("A variable in \"{}\" isn't there.", d.value),
                        "Write it in :root { … }, or give another value: var(--name, 4px)",
                    );
                }
                continue;
            };
            let text = text.replace('\u{1}', "var(--").replace('\u{2}', ", ").replace('\u{3}', ")");
            if let Some(n) = d.name.strip_prefix("--") {
                if own.contains(&n) && !rule.selectors.iter().any(|s| s == ":root") {
                    lines.push((d.name.clone(), text, d.important, false));
                }
                continue;
            }
            if frames(rule, &d.name, &text) {
                continue;
            }
            match property(&d.name, &text, rule) {
                Ok((name, text, placing)) => lines.push((name, text, d.important, placing)),
                Err((why, hint)) => bad(why, &hint),
            }
        }
        let mut selectors = vec![];
        for s in &rule.selectors {
            match selector(s, app) {
                Ok(list) => selectors.extend(list.into_iter().map(|g| (g, select::weight(s)))),
                Err(Some((why, hint))) => {
                    out.mistakes.push(Mistake { file: rule.file.clone(), line: rule.line, message: why, hint });
                }
                // For another program.
                Err(None) => {}
            }
        }
        if !holds || selectors.is_empty() || lines.is_empty() {
            continue;
        }
        let plain: Vec<String> = lines
            .iter()
            .filter(|l| !l.3)
            // GTK has no `!important`, so such rules come last. See below.
            .map(|(n, v, ..)| format!("{n}: {v};"))
            .collect();
        if !plain.is_empty() {
            let names: Vec<&str> = selectors.iter().map(|(s, _)| s.as_str()).collect();
            out.css.push_str(&format!("{} {{ {} }}\n", names.join(", "), plain.join(" ")));
        }
        for (name, value, important, _) in lines.iter().filter(|l| l.3) {
            for (s, weight) in &selectors {
                out.extra.push(Extra {
                    selector: s.clone(),
                    weight: *weight,
                    name: name.clone(),
                    value: value.clone(),
                    important: *important,
                });
            }
        }
    }
    for k in &sheet.keyframes {
        let body = value::resolve(&k.body, now.dark, &variable).unwrap_or_else(|| k.body.clone());
        let body = body.replace('\u{1}', "var(--").replace('\u{2}', ", ").replace('\u{3}', ")");
        out.css.push_str(&format!("@keyframes {} {{ {body} }}\n", k.name));
    }
    let mut seen = std::collections::BTreeSet::new();
    out.mistakes.retain(|m| seen.insert((m.file.clone(), m.line, m.message.clone())));
    out
}

/// Whether the compositor has this, so it is no matter for GTK.
fn frames(rule: &Rule, name: &str, text: &str) -> bool {
    let all_frames = |s: &String| {
        let mut parts = select::parts(s);
        let (app, whole) = take_program(&mut parts);
        let t = match parts.as_slice() {
            [] if app.is_some() && !whole => Target { root: true, app, ..Target::default() },
            [(_, c)] if s == ":root" => Target { root: c.states.iter().any(|s| s == ":root"), ..Target::default() },
            [(_, c)] if c.kind == "window" => Target { component: "windows", ..Target::default() },
            [.., (_, c)] if c.kind == "titlebar" => Target { component: "title-bar", ..Target::default() },
            [(_, c)] => match names::PARTS
                .iter()
                .find(|n| c.classes.iter().any(|k| n.name.strip_prefix('.') == Some(k)) || n.name.strip_prefix('.') == Some(&c.kind))
            {
                Some(n) => Target { component: n.settings, ..Target::default() },
                None => return false,
            },
            _ => return false,
        };
        // A title row in a program is GTK's, and the colours of the bar above it are the compositor's. It gets both.
        t.component != "title-bar" && windows::settings(&t, name, Some(text)).is_some()
    };
    rule.selectors.iter().all(all_frames)
}

type Why = (String, String);

/// A property in the words of GTK, and whether the layer for widgets has to do it.
fn property(name: &str, text: &str, rule: &Rule) -> Result<(String, String, bool), Why> {
    if PLACING.contains(&name) {
        return Ok((name.into(), text.into(), true));
    }
    let to = RENAMED.iter().find(|(n, _)| *n == name).map_or(name, |(_, t)| t);
    if !KNOWN.contains(&to) {
        let all = KNOWN.iter().chain(PLACING).copied().chain(RENAMED.iter().map(|(n, _)| *n));
        let hint = match closest(name, all) {
            Some(k) => format!("Did you mean \"{k}\"?"),
            None if matches!(name, "position" | "float" | "top" | "left" | "right" | "bottom" | "z-index") => {
                "Parts of the desktop are placed with their settings, such as --side and --items, and with order and align-self.".into()
            }
            None if name == "backdrop-filter" => "It is there for window, and counts for the panels too.".into(),
            None => String::new(),
        };
        return Err((format!("\"{name}\" isn't known here."), hint));
    }
    if text.contains("url(") {
        return Ok((to.into(), local_urls(text, rule)?, false));
    }
    check(to, text)?;
    Ok((to.into(), units(text), false))
}

/// Pictures are looked for beside the file, and never on the internet.
fn local_urls(text: &str, rule: &Rule) -> Result<String, Why> {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("url(") {
        let (inside, then) = after.split_once(')').ok_or_else(|| ("This \"url(\" has no end.".to_string(), String::new()))?;
        let path = inside.trim().trim_matches(['"', '\'']);
        if path.contains(':') && !path.starts_with("file:///") || path.starts_with("//") {
            return Err(("An address on the internet can't be used in a style.".into(), "Save the file, and write its path.".into()));
        }
        let path = path.trim_start_matches("file://");
        let whole = if path.starts_with('/') {
            path.to_string()
        } else {
            rule.file.parent().unwrap_or(&rule.file).join(path).to_string_lossy().replace('\\', "/")
        };
        out.push_str(&format!("{before}url(\"file://{}\")", whole.replace('"', "%22").replace(' ', "%20")));
        rest = then;
    }
    Ok(out + rest)
}

/// Units that GTK doesn't have.
fn units(text: &str) -> String {
    let word = |w: &str| {
        let end = w.trim_end_matches([',', ')']);
        match value::quantity(end) {
            Some(q) if q.unit == "rem" => format!("{}px{}", q.number * 16.0, &w[end.len()..]),
            _ => w.to_string(),
        }
    };
    text.split(' ').map(word).collect::<Vec<_>>().join(" ")
}

/// The usual mistakes in values. Whatever this doesn't know is for GTK to judge.
fn check(name: &str, text: &str) -> Result<(), Why> {
    let words = value::split(text, ' ');
    let special = |w: &str| {
        w.contains('(')
            || w.starts_with('@')
            || matches!(w, "inherit" | "initial" | "unset" | "currentColor" | "currentcolor" | "auto" | "none")
    };
    let color = name == "color" || name.ends_with("-color");
    if color {
        for w in words.iter().filter(|w| !special(w)) {
            if value::color(w).is_none() {
                return Err((format!("\"{w}\" isn't a colour."), "Such as: #F2B01E, rgb(20 24 32 / 80%) or gold".into()));
            }
        }
    }
    let length = matches!(name, "min-height" | "min-width" | "border-spacing" | "font-size" | "letter-spacing")
        || ["margin", "padding", "border-radius", "outline-offset"].iter().any(|p| name.starts_with(p))
        || name.starts_with("border-") && (name.ends_with("-width") || name.ends_with("-radius"));
    if length && name != "border-image-width" {
        for w in words.iter().filter(|w| !special(w) && *w != "/") {
            match value::quantity(w) {
                Some(q) if q.unit.is_empty() && q.number != 0.0 => {
                    return Err((format!("\"{w}\" has no unit."), format!("Write {w}px.")));
                }
                Some(q) if matches!(q.unit.as_str(), "px" | "em" | "rem" | "pt" | "%" | "pc" | "in" | "cm" | "mm" | "ex" | "") => {}
                _ if name == "font-size"
                    && matches!(
                        w.as_str(),
                        "small" | "smaller" | "medium" | "large" | "larger" | "x-small" | "xx-small" | "x-large" | "xx-large"
                    ) => {}
                _ => return Err((format!("\"{w}\" isn't a length."), "Such as: 12px".into())),
            }
        }
    }
    if name == "opacity" && !words.iter().all(|w| special(w) || value::share(w).is_some()) {
        return Err((format!("\"{text}\" isn't a share."), "From 0 to 1.".into()));
    }
    Ok(())
}

/// One of our selectors in the words of GTK: none when it is for something that GTK doesn't draw, and several when a name
/// stands for several things. `Err(None)` when it is for another program.
pub fn selector(text: &str, app: Option<&str>) -> Result<Vec<String>, Option<Why>> {
    if text == ":root" {
        return Ok(vec![APP_WINDOW.into(), "window.bare".into()]);
    }
    let mut out = vec![];
    for one in spread(text) {
        let mut all = select::parts(&one);
        let (program, whole) = take_program(&mut all);
        if let Some(p) = &program
            && !app.is_some_and(|a| is_program(p, a))
        {
            // Mistakes in it are found all the same, by the one who checks.
            states(&all)?;
            return Err(None);
        }
        if all.is_empty() && !whole {
            out.push(APP_WINDOW.to_string());
            continue;
        }
        states(&all)?;
        out.extend(translate(&all)?);
    }
    Ok(out)
}

/// A window of a program, and not one of the panels of the desktop, which are windows for GTK too.
const APP_WINDOW: &str = "window.background:not(.bare):not(.lock)";

/// `:is(a, b) c` becomes `a c` and `b c`.
fn spread(text: &str) -> Vec<String> {
    for name in [":is(", ":where("] {
        if let Some((before, after)) = text.split_once(name) {
            let mut depth = 1;
            let Some(end) = after.char_indices().find_map(|(i, c)| {
                depth += i32::from(c == '(') - i32::from(c == ')');
                (depth == 0).then_some(i)
            }) else {
                break;
            };
            return value::split(&after[..end], ',').iter().flat_map(|a| spread(&format!("{before}{a}{}", &after[end + 1..]))).collect();
        }
    }
    vec![text.to_string()]
}

fn states(all: &[(char, select::Compound)]) -> Result<(), Option<Why>> {
    for s in all.iter().flat_map(|(_, c)| &c.states) {
        if s.starts_with("::") {
            return Err(Some((
                format!("\"{s}\" can't be drawn here."),
                "Use background-image, border or box-shadow for decoration.".into(),
            )));
        }
        if s.starts_with('[') {
            return Err(Some((
                format!("\"{s}\" asks for an attribute, and there are none here."),
                "Use a class or a state, such as :checked.".into(),
            )));
        }
        let name = s.trim_start_matches(':').split('(').next().unwrap_or_default();
        if !STATES.contains(&name) {
            let hint = closest(name, STATES.iter().copied()).map_or_else(String::new, |k| format!("Did you mean \":{k}\"?"));
            return Err(Some((format!("\":{name}\" isn't known here."), hint)));
        }
    }
    Ok(())
}

fn translate(all: &[(char, select::Compound)]) -> Result<Vec<String>, Option<Why>> {
    let mut results: Vec<Vec<(char, select::Compound)>> = vec![vec![]];
    let mut part: Option<&'static str> = None;
    for (between, c) in all {
        let mut c = c.clone();
        for s in &mut c.states {
            if s == ":enabled" {
                *s = ":not(:disabled)".into();
            }
        }
        if c.kind == "window" {
            c.kind = String::new();
            let mut w = select::parts(APP_WINDOW).remove(0).1;
            for (class, state) in [("focused", ":not(:backdrop)"), ("unfocused", ":backdrop")] {
                if c.has(class) {
                    c.classes.retain(|x| x != class);
                    w.states.push(state.into());
                }
            }
            w.classes.append(&mut c.classes);
            w.states.append(&mut c.states);
            w.id = c.id;
            results.iter_mut().for_each(|r| r.push((*between, w.clone())));
            continue;
        }
        // The name that stands for something: a class, or an element as in HTML. `taskbar` and `.taskbar` are the same.
        let class = c.classes.iter().find_map(|k| names::find(&format!(".{k}"), part).map(|n| (Some(k.clone()), n)));
        let kind = (!c.kind.is_empty())
            .then(|| names::find(&c.kind, part).or_else(|| names::find(&format!(".{}", c.kind), part)).map(|n| (None, n)))
            .flatten();
        let Some((class, name)) = class.or(kind) else {
            if let Some(why) = nearly(&c, part) {
                return Err(Some(why));
            }
            results.iter_mut().for_each(|r| r.push((*between, c.clone())));
            continue;
        };
        if names::is_part(name) {
            part = Some(name.name);
            if name.gtk.is_empty() {
                return Ok(vec![]);
            }
        }
        match class {
            Some(k) => c.classes.retain(|x| *x != k),
            None => c.kind = String::new(),
        }
        let mut next = vec![];
        for g in value::split(name.gtk, ',') {
            let mut pieces = select::parts(&g);
            let last = &mut pieces.last_mut().expect("never empty").1;
            last.classes.extend(c.classes.iter().cloned());
            last.states.extend(c.states.iter().cloned());
            if !c.id.is_empty() {
                last.id.clone_from(&c.id);
            }
            if !c.kind.is_empty() {
                last.kind.clone_from(&c.kind);
            }
            pieces[0].0 = *between;
            for r in &results {
                next.push(r.iter().cloned().chain(pieces.iter().cloned()).collect());
            }
        }
        results = next;
    }
    Ok(results.iter().map(|r| select::join(r)).collect())
}

/// A name that is nearly one of ours is a typing mistake. Everything else may be a name of some other program.
fn nearly(c: &select::Compound, part: Option<&str>) -> Option<Why> {
    let word = c.classes.first()?;
    if word.chars().count() < 5 {
        return None;
    }
    let here = |n: &&names::Name| match part {
        Some(p) => n.inside.split(' ').any(|i| i == p),
        None => n.inside.is_empty(),
    };
    let all = names::all().filter(here).filter_map(|n| n.name.strip_prefix('.'));
    let k = closest(word, all)?;
    Some((format!("There is nothing called \".{word}\"."), format!("Did you mean \".{k}\"?")))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn run(text: &str, app: Option<&str>) -> Written {
        let theme = |n: &str| (n == "surface").then(|| "#202020".to_string());
        write(&crate::parse(Path::new("/home/me/style.css"), text), Situation { dark: true, ..Situation::default() }, app, &theme)
    }

    fn good(text: &str) -> String {
        let w = run(text, Some("org.iterum.Files"));
        assert_eq!(w.mistakes, [], "{text}");
        w.css.trim().replace('\n', " | ")
    }

    #[test]
    fn our_names_become_those_of_gtk() {
        for (text, want) in [
            (".taskbar { background: red }", ".bar { background: red; }"),
            (".taskbar .app:hover { opacity: .5 }", ".bar button.task:hover { opacity: .5; }"),
            (".taskbar .app.firefox > .indicator { height: 4px }", ".bar button.task.firefox > .mark { min-height: 4px; }"),
            ("taskbar .start:active { color: red }", ".bar button.start:active { color: red; }"),
            (
                ".start-menu .field { gap: 4px }",
                "window.layer-menu-start .sheet entry.find, window.layer-menu-start .sheet entry { border-spacing: 4px; }",
            ),
            (".search { padding: 1rem }", "window.layer-menu-search .sheet { padding: 16px; }"),
            (".primary:hover { color: var(--surface) }", "button.suggested-action:hover { color: #202020; }"),
            (
                "window.focused titlebar { color: red }",
                "window.background:not(.bare):not(.lock):not(:backdrop) headerbar, window.background:not(.bare):not(.lock):not(:backdrop) .head { color: red; }",
            ),
            (":is(.dock, .taskbar) img { opacity: 1 }", ".dock image, .dock picture, .bar image, .bar picture { opacity: 1; }"),
            ("app.iterum-files .pathbar button { margin: 0 }", ".pathbar button { margin: 0; }"),
            ("app.iterum-files { background: red }", "window.background:not(.bare):not(.lock) { background: red; }"),
            ("app.firefox button { margin: 0 }", ""),
            (".wallpaper { background: navy }", ""),
            ("window { border: 1px solid red; background: blue }", "window.background:not(.bare):not(.lock) { background: blue; }"),
            ("input:enabled { color: red }", "entry:not(:disabled), spinbutton:not(:disabled) { color: red; }"),
            (".a { background: url(pics/a b.png) }", ".a { background: url(\"file:///home/me/pics/a%20b.png\"); }"),
        ] {
            assert_eq!(good(text), want, "{text}");
        }
    }

    #[test]
    fn variables_of_a_part_stay_with_it() {
        assert_eq!(
            good(":root { --c: blue } .taskbar { --c: red; --height: 40px; .app { color: var(--c) } }"),
            ".bar { --c: red; } | .bar button.task { color: var(--c, blue); }"
        );
        assert_eq!(
            good(".dock { --m: 4px; .app { margin: var(--m) } }"),
            ".dock { --m: 4px; } | .dock button.it-app { margin: var(--m); }"
        );
    }

    #[test]
    fn what_gtk_cant_do_goes_to_the_layer() {
        let w = run(".taskbar .search { display: none; color: red } @keyframes a { from { opacity: 0 } }", None);
        assert_eq!(w.css, ".bar .it-search { color: red; }\n@keyframes a { from { opacity: 0 } }\n");
        assert_eq!(
            w.extra.iter().map(|e| (e.selector.as_str(), e.name.as_str(), e.value.as_str())).collect::<Vec<_>>(),
            [(".bar .it-search", "display", "none")]
        );
    }

    #[test]
    fn mistakes_come_with_the_right_word() {
        for (text, want) in [
            (".a { colr: red }", "Did you mean \"color\"?"),
            (".a { color: redd }", "isn't a colour"),
            (".a { padding: 4 }", "Write 4px."),
            (".a { opacity: much }", "isn't a share"),
            (".a { margin: wide }", "isn't a length"),
            (".a:hovr { color: red }", "Did you mean \":hover\"?"),
            (".a::before { color: red }", "can't be drawn"),
            (".a[x=\"1\"] { color: red }", "attribute"),
            (".tasbar { color: red }", "Did you mean \".taskbar\"?"),
            (".taskbar .indicater { color: red }", "Did you mean \".indicator\"?"),
            (".a { background: url(https://example.org/spy.png) }", "internet"),
            (".a { color: var(--gone) }", "isn't there"),
            (".a { position: absolute }", "--items"),
            ("app.firefox .a:hovr { color: red }", "Did you mean \":hover\"?"),
        ] {
            let w = run(text, None);
            let all: Vec<String> = w.mistakes.iter().map(|m| format!("{} {}", m.message, m.hint)).collect();
            assert!(all.len() == 1 && all[0].contains(want), "{text}: {all:?}");
        }
        assert_eq!(run(".boxed-list.own { color: red }", None).mistakes, [], "a name of another program");
    }
}
