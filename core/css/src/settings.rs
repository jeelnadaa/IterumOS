// SPDX-License-Identifier: GPL-3.0-or-later
//! Settings written in CSS: `.taskbar { --side: left; }`.
//!
//! They come from the same list as the files and the Settings program, so a new setting is here by itself, with the same
//! check and the same hints.

use std::path::PathBuf;

use iterum_schema::{ComponentInfo, Gradient, Kind, Problem, Setting, TextKind, Value, closest};

use crate::value::{self, split};
use crate::{Mistake, Rule, Sheet, Situation, moves, names, select, windows};

/// A setting that the CSS decides, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub component: &'static str,
    pub key: &'static str,
    pub value: Value,
    pub file: PathBuf,
    pub line: usize,
}

/// What starts programs, opens the PC to others, or isn't a matter of looks at all. A style that somebody shares must never
/// be able to change it, so it has no property.
const CLOSED: &[&str] = &[
    "shortcuts",
    "gestures",
    "hot-corners",
    "automation",
    "rules",
    "proxy",
    "remote",
    "bluetooth",
    "drives",
    "backup",
    "addons",
    "kuroko",
    "settings-window",
    "devices",
    "screens",
    "power",
    "sound",
    "keyboard",
    "typing",
    "mouse",
    "touchpad",
    "screen-reader",
    "parts",
];

/// Single ones of parts that are open otherwise.
const CLOSED_KEYS: &[(&str, &str)] = &[
    // They decide which files are read, so they can't come out of one of them.
    ("theme", "base"),
    ("theme", "look"),
    ("theme", "shortcuts"),
    ("theme", "css"),
    ("windows", "allow-focus-stealing"),
    // Whom a window tells what, where things are kept, and what asks before it is too late.
    ("firefox", "home"),
    ("firefox", "restore"),
    ("firefox", "quiet"),
    ("vscode", "auto-save"),
    ("search", "sources"),
    ("weather", "place"),
    ("notifications", "do-not-disturb"),
    ("notifications", "quiet-from"),
    ("notifications", "quiet-until"),
    ("notifications", "always"),
    ("notifications", "never"),
    ("notifications", "on-lock-screen"),
    ("lock-screen", "show-name"),
    ("screenshots", "folder"),
    ("screenshots", "name"),
    ("screenshots", "save"),
    ("screenshots", "copy"),
    ("terminal", "shell"),
    ("terminal", "copy-on-select"),
    ("terminal", "confirm-close"),
    ("file-manager", "confirm-trash"),
];

/// Whether a setting can be written in CSS, and if not, why.
pub fn is_open(info: &ComponentInfo, setting: &Setting) -> bool {
    let what = match setting.kind {
        Kind::Text { kind, .. } | Kind::List { kind, .. } => Some(kind),
        _ => None,
    };
    !CLOSED.contains(&info.name)
        && !CLOSED_KEYS.contains(&(info.name, setting.key))
        && !matches!(setting.kind, Kind::Records { .. })
        && !matches!(what, Some(TextKind::Command | TextKind::Keys))
}

/// Names people know from elsewhere. `:root { --accent: … }` is the accent of the theme.
const ROOT: &[(&str, &str)] = &[
    ("accent", "accent"),
    ("radius", "corners"),
    ("font", "font"),
    ("heading-font", "heading-font"),
    ("code-font", "code-font"),
    ("font-size", "font-size"),
    ("opacity", "opacity"),
    ("material", "material"),
    ("scheme", "scheme"),
    ("color-scheme", "scheme"),
    ("icons", "icons"),
    ("high-contrast", "high-contrast"),
    ("reduce-motion", "reduce-motion"),
    ("effects", "effects"),
];

/// Another name for a setting of a part.
fn known_as<'a>(info: &'a ComponentInfo, name: &str) -> Option<&'a Setting> {
    let name = name.to_lowercase();
    let find = |n: &str| info.setting(n);
    find(&name)
        .or_else(|| (name == "side").then(|| find("position")).flatten())
        // `--items` for what is written as one `item` in each line of a file.
        .or_else(|| info.settings.iter().find(|s| matches!(s.kind, Kind::List { .. }) && name.strip_suffix('s') == Some(s.key)))
}

/// What a rule such as `window[title*="Invoices"]` says about the frame of the windows it means. It becomes a rule for
/// windows, with the same words.
#[derive(Clone, Debug, PartialEq)]
pub struct Titled {
    pub values: std::collections::BTreeMap<&'static str, Value>,
}

/// Everything the CSS says about settings now. For one program its own rules count, too.
#[derive(Default)]
pub struct Settings {
    pub found: Vec<Found>,
    pub titled: Vec<Titled>,
    /// Panels by the name the compositor knows, and whether what is behind them is softened.
    pub panels: Vec<(String, bool)>,
    pub moves: Vec<moves::Move>,
    pub mistakes: Vec<Mistake>,
}

/// One setting named in a rule, before it is known which rule wins.
struct Named<'a> {
    component: &'static str,
    setting: &'static Setting,
    weight: (u32, u32, u32),
    important: bool,
    value: Result<Value, Problem>,
    rule: &'a Rule,
    line: usize,
}

/// Looks for settings in a sheet. `app` is the name of the program they are for.
pub fn collect(sheet: &Sheet, now: Situation, all: &[&'static ComponentInfo], app: Option<&str>) -> Settings {
    let mut mistakes = vec![];
    let mut named: Vec<Named> = vec![];
    let mut out = Settings::default();
    let used = used_variables(sheet);
    let vars = sheet.variables(now);
    for rule in &sheet.rules {
        let counts = sheet.holds(rule, now);
        for selector in &rule.selectors {
            if let Some(d) = rule.declarations.iter().rfind(|d| d.name == "backdrop-filter")
                && let Some(panel) = names::panel(selector)
            {
                if d.value != "none" && !d.value.starts_with("blur") {
                    mistakes.push(Mistake {
                        file: rule.file.clone(),
                        line: d.line,
                        message: format!("\"{}\" isn't there for a panel.", d.value),
                        hint: "There are blur() and none. How strong it is counts for everything: window { backdrop-filter: blur(20px); }"
                            .into(),
                    });
                } else if counts {
                    out.panels.push((panel, d.value != "none"));
                }
            }
            for d in rule.declarations.iter().filter(|d| matches!(d.name.as_str(), "animation" | "transition")) {
                let Some(moment) = moves::moment(selector).filter(|_| moves::is_ours(selector, &d.value)) else { continue };
                let look = |n: &str| vars.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
                match value::resolve(&d.value, now.dark, &look).ok_or_else(|| no_variable(&d.value)).and_then(|t| moves::read(moment, &t)) {
                    Ok(m) if counts => out.moves.push(m),
                    Ok(_) => {}
                    Err(p) => mistakes.push(Mistake { file: rule.file.clone(), line: d.line, message: p.message, hint: p.hint }),
                }
            }
            let whose = target(selector, all);
            let Some(whose) = whose else { continue };
            let other = whose.app.as_deref().is_some_and(|a| !app.is_some_and(|b| is_program(a, b)));
            let weight = select::weight(selector);
            let mut single = Titled { values: titled(&whose) };
            let conditions = single.values.len();
            for d in &rule.declarations {
                let bad = |p: Problem| Mistake { file: rule.file.clone(), line: d.line, message: p.message, hint: p.hint };
                let look = |n: &str| vars.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
                let given = value::resolve(&d.value, now.dark, &look);
                let settings: Vec<(&'static ComponentInfo, &'static Setting, Result<Value, Problem>)> = if let Some(name) =
                    d.name.strip_prefix("--")
                {
                    match whose.setting(name, all) {
                        Some((info, s)) if is_open(info, s) => {
                            let v = given.ok_or_else(|| no_variable(&d.value)).and_then(|t| read(s, &t));
                            vec![(info, s, v)]
                        }
                        Some((info, s)) => {
                            mistakes.push(bad(Problem::new(
                                format!("\"{}\" of \"{}\" can't be set in CSS.", s.key, info.name),
                                format!("Styles can be shared, so they only change looks. Write it in {}.kdl, or use Settings.", info.file),
                            )));
                            continue;
                        }
                        // On `:root` and for what is used further down, it is a variable of the user.
                        None if whose.root || used.contains(name) => continue,
                        None => {
                            mistakes.push(bad(whose.unknown(name, all)));
                            continue;
                        }
                    }
                } else {
                    let Some(list) = windows::settings(&whose, &d.name, given.as_deref()) else { continue };
                    match list {
                        Ok(list) => list
                            .into_iter()
                            .filter_map(|(c, k, v)| {
                                let info = all.iter().find(|i| i.name == c)?;
                                let s = info.setting(k)?;
                                Some((*info, s, s.check(v)))
                            })
                            .collect(),
                        Err(p) => {
                            mistakes.push(bad(p));
                            continue;
                        }
                    }
                };
                for (info, setting, value) in settings {
                    if let Err(p) = &value {
                        mistakes.push(bad(p.clone()));
                        continue;
                    }
                    if whose.title.is_some() {
                        match for_one(info.name, setting.key) {
                            Some(k) => {
                                single.values.extend(value.ok().map(|v| (k, v)));
                            }
                            None => mistakes.push(bad(Problem::new(
                                format!("\"{}\" can't be different for one window.", d.name),
                                "It can for all windows of a program: window.firefox { … }",
                            ))),
                        }
                        continue;
                    }
                    if counts && !other {
                        named.push(Named { component: info.name, setting, weight, important: d.important, value, rule, line: d.line });
                    }
                }
            }
            if counts && single.values.len() > conditions {
                out.titled.push(single);
            }
        }
    }
    // The same order as everywhere in CSS: `!important`, then how exact it is, then what comes last.
    named.sort_by_key(|n| (n.important, n.weight));
    let found = &mut out.found;
    for n in named {
        let Ok(value) = n.value else { continue };
        found.retain(|f| (f.component, f.key) != (n.component, n.setting.key));
        found.push(Found { component: n.component, key: n.setting.key, value, file: n.rule.file.clone(), line: n.line });
    }
    let mut seen = std::collections::BTreeSet::new();
    mistakes.retain(|m: &Mistake| seen.insert((m.file.clone(), m.line, m.message.clone())));
    out.mistakes = mistakes;
    out
}

/// The conditions of a rule for windows with a title, in the words of `rules.kdl`.
fn titled(t: &Target) -> std::collections::BTreeMap<&'static str, Value> {
    let mut all = std::collections::BTreeMap::new();
    let Some(title) = &t.title else { return all };
    all.insert("title", Value::Text(title.clone()));
    if let Some(a) = &t.app {
        let name = a.strip_prefix("iterum-").map_or_else(|| format!("*{a}"), |n| format!("org.iterum.{n}"));
        all.insert("app", Value::Text(name));
    }
    if let Some(f) = t.focused {
        all.insert("focused", Value::Bool(f));
    }
    all
}

/// What a setting is called in a rule for single windows.
fn for_one(component: &str, key: &str) -> Option<&'static str> {
    Some(match (component, key) {
        ("windows", "border-width") => "border-width",
        ("windows", "border-active") => "border-active",
        ("windows", "border-inactive") => "border-inactive",
        ("windows", "corner-radius") => "corner-radius",
        ("windows", "corner-shape") => "corner-shape",
        ("windows", "opacity-active") => "opacity",
        ("windows", "opacity-inactive") => "opacity-inactive",
        ("windows", "shadow") => "shadow",
        ("windows", "blur") => "blur",
        ("title-bar", "enabled") => "title-bar",
        _ => return None,
    })
}

/// `[title*="Invoices"]` as a pattern with stars, as rules for windows have it.
pub fn title_pattern(state: &str) -> Option<String> {
    let inside = state.strip_prefix('[')?.strip_suffix(']')?;
    let (name, text) = inside.split_once('=')?;
    let text = text.trim().trim_matches(['"', '\'']);
    let (name, how) = name.trim().split_at(name.trim().trim_end_matches(['*', '^', '$', '~', '|']).len());
    if name != "title" || text.is_empty() {
        return None;
    }
    Some(match how {
        "" => text.into(),
        "^" => format!("{text}*"),
        "$" => format!("*{text}"),
        "*" | "~" => format!("*{text}*"),
        _ => return None,
    })
}

fn no_variable(value: &str) -> Problem {
    Problem::new(format!("A variable in \"{value}\" isn't there."), "Write it in :root { … }, or give another value: var(--name, 4px)")
}

/// The variables that values ask for.
pub fn used_variables(sheet: &Sheet) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    for d in sheet.rules.iter().flat_map(|r| &r.declarations) {
        for piece in d.value.split("var(").skip(1) {
            if let Some(name) = piece.trim_start().strip_prefix("--") {
                out.insert(name.chars().take_while(|c| c.is_alphanumeric() || "-_".contains(*c)).collect());
            }
        }
    }
    out
}

/// Whose settings a rule is about.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    /// `:root`, or `app.NAME` itself.
    pub root: bool,
    /// Only for this program.
    pub app: Option<String>,
    /// The part, by the name of its settings.
    pub component: &'static str,
    /// `true` for the window in use, `false` for the others, `None` for both.
    pub focused: Option<bool>,
    pub fullscreen: bool,
    /// Only windows with such a title.
    pub title: Option<String>,
}

impl Target {
    fn setting(&self, name: &str, all: &[&'static ComponentInfo]) -> Option<(&'static ComponentInfo, &'static Setting)> {
        let part = |n: &str| all.iter().find(|i| i.name == n).copied();
        let in_part = |n: &str, key: &str| part(n).and_then(|i| Some((i, known_as(i, key)?)));
        if self.root {
            // What the program itself can do comes first: `app.firefox { --tabs: left; }`.
            let own = self.app.as_deref().and_then(|a| in_part(adapter(a), name));
            return own.or_else(|| {
                let key = ROOT.iter().find(|(n, _)| n.eq_ignore_ascii_case(name))?.1;
                in_part("theme", key)
            });
        }
        in_part(self.component, name)
    }

    fn unknown(&self, name: &str, all: &[&'static ComponentInfo]) -> Problem {
        let info = all.iter().find(|i| i.name == self.component);
        let hint = match info.and_then(|i| closest(name, i.settings.iter().filter(|s| is_open(i, s)).map(|s| s.key))) {
            Some(k) => format!("Did you mean \"--{k}\"?"),
            None => format!("\"iterumctl css names {}\" shows all.", self.component),
        };
        Problem::new(format!("\"{}\" has no setting \"--{name}\".", self.component), hint)
    }
}

/// The name of the settings for a program that has its own.
fn adapter(app: &str) -> &str {
    match app {
        "code" | "visual-studio-code" | "code-oss" | "vscodium" => "vscode",
        "files" | "iterum-files" => "file-manager",
        "iterum-taskmanager" | "tasks" => "task-manager",
        a => a.strip_prefix("iterum-").unwrap_or(a),
    }
}

/// Finds out what a selector means for settings. `None` when it is about something inside of a part, which only looks can
/// be given to.
pub fn target(selector: &str, all: &[&'static ComponentInfo]) -> Option<Target> {
    let mut parts = select::parts(selector);
    if selector == ":root" {
        return Some(Target { root: true, ..Target::default() });
    }
    let (app, whole) = take_program(&mut parts);
    let mut t = Target { app, ..Target::default() };
    let last = match parts.as_slice() {
        [] if t.app.is_some() && !whole => {
            t.root = true;
            return Some(t);
        }
        [(_, c)] => c.clone(),
        [(_, w), (_, c)] if w.kind == "window" => {
            let mut c = c.clone();
            c.states.extend(w.states.iter().cloned());
            c.classes.extend(w.classes.iter().cloned());
            c
        }
        _ => return None,
    };
    for s in last.states.iter().map(String::as_str) {
        match s {
            ":focus" | ":focus-within" | ":active" => t.focused = Some(true),
            ":not(.focused)" | ":not(:focus)" | ":not(:focus-within)" | ":backdrop" => t.focused = Some(false),
            s => t.title = Some(title_pattern(s)?),
        }
    }
    let mut names = last.classes.clone();
    names.retain(|c| match c.as_str() {
        "focused" => {
            t.focused = Some(true);
            false
        }
        "unfocused" => {
            t.focused = Some(false);
            false
        }
        "fullscreen" => {
            t.fullscreen = true;
            false
        }
        _ => true,
    });
    t.component = match (last.kind.as_str(), names.as_slice()) {
        ("window", []) => "windows",
        ("titlebar", []) => "title-bar",
        // Names with a dash look like an element in HTML, so both ways are right.
        (k, []) if !k.is_empty() => known(&format!(".{k}"), k, all).filter(|_| t.app.is_none())?,
        ("", [one]) => known(&format!(".{one}"), one, all)?,
        _ => return None,
    };
    Some(t)
}

fn known(name: &str, plain: &str, all: &[&'static ComponentInfo]) -> Option<&'static str> {
    let part = names::PARTS.iter().find(|n| n.name == name).map(|n| n.settings).filter(|s| !s.is_empty());
    part.or_else(|| all.iter().find(|i| i.name == plain).map(|i| i.name))
}

/// Takes `app.NAME` or `window.NAME` from the front of a selector. Whether anything about the window itself is left is the
/// second answer.
pub fn take_program(parts: &mut Vec<(char, select::Compound)>) -> (Option<String>, bool) {
    let Some((_, first)) = parts.first_mut() else { return (None, false) };
    match first.kind.as_str() {
        "app" => {
            let name = if first.classes.is_empty() { None } else { Some(first.classes.remove(0)) };
            if first.classes.is_empty() && first.states.is_empty() {
                parts.remove(0);
            } else {
                // `app.firefox:backdrop` is about its window.
                first.kind = "window".into();
            }
            (name, false)
        }
        "window" => {
            let own =
                |c: &String| !names::STATES.iter().any(|(s, _)| s == c) && !GTK_WINDOWS.contains(&c.as_str()) && !c.starts_with("it-");
            let name = first.classes.iter().position(own).map(|i| first.classes.remove(i));
            (name, true)
        }
        _ => (None, false),
    }
}

/// Classes that GTK gives to windows.
const GTK_WINDOWS: &[&str] =
    &["background", "csd", "ssd", "dialog", "message", "popup", "tooltip", "bare", "lock", "maximized", "tiled", "iterum", "devel"];

/// Whether a name in CSS means this program. `firefox` is `org.mozilla.firefox`, and `iterum-terminal` is
/// `org.iterum.Terminal`.
pub fn is_program(name: &str, app: &str) -> bool {
    let plain = |t: &str| t.to_lowercase().replace(['.', '_', ' '], "-");
    let (name, full) = (plain(name), plain(app));
    let last = plain(app.rsplit('.').next().unwrap_or(app));
    name == full || name == last || (full.starts_with("org-iterum-") && name.strip_prefix("iterum-") == Some(&last))
}

/// Turns what CSS says into the value of a setting.
pub fn read(s: &Setting, text: &str) -> Result<Value, Problem> {
    let text = text.trim();
    let bare = text.trim_matches(['"', '\'']);
    let number = |unit: &str| -> Option<f64> {
        let t = match unit {
            "px" => value::length(text),
            "ms" => value::time(text),
            "s" => value::time(text).map(|t| t / 1000.0),
            "°" | "deg" => value::angle(text),
            "%" => value::quantity(text).filter(|q| q.unit == "%").map(|q| q.number),
            "pt" => value::quantity(text).filter(|q| q.unit == "pt").map(|q| q.number).or_else(|| value::length(text).map(|p| p * 0.75)),
            // 80% and 0.8 are the same for what goes from 0 to 1.
            "" => value::share(text),
            _ => None,
        };
        // Without a unit it is what the file would say.
        t.or_else(|| value::quantity(text).filter(|q| q.unit.is_empty()).map(|q| q.number))
    };
    let value = match &s.kind {
        Kind::Bool => match bare.to_lowercase().as_str() {
            "true" | "yes" | "on" | "1" => Value::Bool(true),
            "false" | "no" | "off" | "none" | "0" => Value::Bool(false),
            _ => return Err(Problem::new(format!("\"{}\" needs yes or no.", s.key), format!("Such as: --{}: on;", s.key))),
        },
        Kind::Int { unit, .. } => match number(unit) {
            Some(n) => Value::Int(n.round() as i64),
            None => Value::Text(bare.into()),
        },
        Kind::Float { unit, .. } => number(unit).map_or_else(|| Value::Text(bare.into()), Value::Float),
        Kind::Text { kind: TextKind::Color, suggest } => match value::color(bare) {
            Some(c) if !suggest.split('|').any(|w| w == bare) => Value::Text(c),
            _ => Value::Text(bare.into()),
        },
        Kind::Text { kind: TextKind::Path, .. } => {
            let inside = bare.strip_prefix("url(").and_then(|t| t.strip_suffix(')')).unwrap_or(bare).trim_matches(['"', '\'']);
            if inside.contains("://") && !inside.starts_with("file://") {
                return Err(Problem::new("An address on the internet can't be used in a style.", "Save the file, and write its path."));
            }
            Value::Text(inside.trim_start_matches("file://").into())
        }
        // `"Inter", sans-serif`: the first one is what is wanted.
        Kind::Text { kind: TextKind::Font, .. } => Value::Text(split(text, ',').first().map_or("", |f| f.trim_matches(['"', '\''])).into()),
        Kind::Text { .. } | Kind::Choice(_) => Value::Text(bare.into()),
        Kind::List { .. } if bare == "none" => Value::List(vec![]),
        Kind::List { .. } => Value::List(split(text, ',').iter().map(|w| w.trim_matches(['"', '\'']).to_string()).collect()),
        Kind::Gradient => match value::gradient(text) {
            Some((colors, angle)) => Value::Gradient(Gradient { colors, angle }),
            None => Value::Gradient(Gradient::solid(&value::color(bare).unwrap_or_else(|| bare.into()))),
        },
        Kind::Records { .. } => return Err(Problem::new(format!("\"{}\" has entries of its own.", s.key), "Write it in its file.")),
    };
    s.check(value)
}

/// The opposite: how a value is written in CSS. `None` for one that isn't set, and for lists of entries.
pub fn text(s: &Setting, value: &Value) -> Option<String> {
    let quoted = |t: &str| {
        let plain = !t.is_empty() && t.chars().all(|c| c.is_alphanumeric() || "-_#".contains(c));
        if plain { t.to_string() } else { format!("\"{}\"", t.replace('"', "'")) }
    };
    let unit = match s.kind {
        Kind::Int { unit, .. } | Kind::Float { unit, .. } => match unit {
            "px" | "ms" | "s" | "%" | "pt" => unit,
            "°" | "deg" => "deg",
            _ => "",
        },
        _ => "",
    };
    Some(match value {
        Value::None | Value::Records(_) => return None,
        Value::Bool(b) => if *b { "on" } else { "off" }.into(),
        Value::Int(i) => format!("{i}{unit}"),
        Value::Float(f) => format!("{}{unit}", (f * 1e4).round() / 1e4),
        Value::Text(t) => quoted(t),
        Value::List(l) if l.is_empty() => "none".into(),
        Value::List(l) => l.iter().map(|t| quoted(t)).collect::<Vec<_>>().join(", "),
        Value::Gradient(g) => match g.colors.as_slice() {
            [one] => one.clone(),
            // 0 is from left to right in the files, and CSS counts from below.
            all => format!("linear-gradient({}deg, {})", (g.angle + 90) % 360, all.join(", ")),
        },
    })
}

#[cfg(test)]
mod tests {
    use iterum_schema::{Choice, Component};

    use super::*;

    #[derive(Choice, Clone, Copy, Debug, PartialEq)]
    enum Edge {
        /// Left.
        Left,
        /// Bottom.
        Bottom,
    }

    /// The bar.
    #[derive(Component, Clone, Debug, PartialEq)]
    #[component(name = "taskbar", group = "Desktop")]
    struct Bar {
        /// Where.
        #[setting(default = Edge::Bottom)]
        position: Edge,
        /// How thick.
        #[setting(default = 48u32, range = 24..=96, unit = "px")]
        height: u32,
        /// Words.
        #[setting(default = false)]
        labels: bool,
        /// Pieces.
        #[setting(node = "item", default = vec![Edge::Left])]
        items: Vec<Edge>,
        /// Runs.
        #[setting(default = "", kind = "Command")]
        run: String,
    }

    /// Colours.
    #[derive(Component, Clone, Debug, PartialEq)]
    #[component(name = "theme", group = "Look")]
    struct Look {
        /// Accent.
        #[setting(default = "wallpaper", kind = "Color", suggest = "wallpaper")]
        accent: String,
        /// Round.
        #[setting(default = 8u32, range = 0..=32, unit = "px")]
        corners: u32,
        /// Font.
        #[setting(default = "Inter", kind = "Font")]
        font: String,
        /// Solid.
        #[setting(default = 0.8, range = 0.0..=1.0)]
        opacity: f64,
        /// Style.
        #[setting(default = "windows")]
        base: String,
    }

    /// Windows.
    #[derive(Component, Clone, Debug, PartialEq)]
    #[component(name = "windows", group = "Windows")]
    struct Frames {
        /// Border.
        #[setting(default = 1u32, range = 0..=20, unit = "px")]
        border_width: u32,
        /// In use.
        #[setting(default = "#000")]
        border_active: Gradient,
        /// Others.
        #[setting(default = "#000")]
        border_inactive: Gradient,
    }

    fn run(text: &str, app: Option<&str>) -> (Vec<String>, Vec<String>) {
        let all = [Bar::info(), Look::info(), Frames::info()];
        let s =
            collect(&crate::parse(std::path::Path::new("style.css"), text), Situation { dark: true, ..Situation::default() }, &all, app);
        let show = |v: &Value| serde_json::to_string(v).unwrap().replace('"', "");
        let found = s.found.iter().map(|f| format!("{}.{}={}@{}", f.component, f.key, show(&f.value), f.line)).collect();
        (found, s.mistakes.iter().map(|m| format!("{}: {} {}", m.line, m.message, m.hint)).collect())
    }

    #[test]
    fn settings_of_parts() {
        let (found, bad) = run(
            ".taskbar {\n --side: left;\n --height: calc(var(--h) + 2px);\n --labels: on;\n --items: left, bottom;\n --mine: 3px;\n .app { width: var(--mine) } }\n:root { --accent: rgb(255 0 0); --h: 50px; --radius: 1em; --opacity: 70%; --font: 'Fira Sans', serif; --other: 1 }",
            None,
        );
        assert_eq!(bad, [""; 0]);
        for want in [
            "taskbar.position=left@2",
            "taskbar.height=52@3",
            "taskbar.labels=true@4",
            "taskbar.item=[left,bottom]@5",
            "theme.accent=#FF0000@8",
            "theme.corners=16@8",
            "theme.opacity=0.7@8",
            "theme.font=Fira Sans@8",
        ] {
            assert!(found.contains(&want.to_string()), "{want} isn't in {found:?}");
        }
        assert_eq!(found.len(), 8);
    }

    #[test]
    fn mistakes_have_hints_and_nothing_dangerous_gets_in() {
        for (text, want) in [
            (".taskbar { --heigth: 4px }", "Did you mean \"--height\"?"),
            (".taskbar { --height: 400px }", "400px is outside"),
            (".taskbar { --side: lef }", "Did you mean \"left\"?"),
            (".taskbar { --run: rm }", "can't be set in CSS"),
            (".taskbar { --height: var(--gone) }", "isn't there"),
            (".taskbar { --labels: maybe }", "yes or no"),
            ("window { border: 1px dotted red }", "can't be dotted"),
            ("window.focused { --border-widht: 3px }", "--border-width"),
        ] {
            let (found, bad) = run(text, None);
            assert!(found.is_empty() && bad.len() == 1 && bad[0].contains(want), "{text}: {found:?} {bad:?}");
        }
        // Which files are read isn't decided in one of them. On the root it is a name like any other.
        assert_eq!(run(":root { --base: mac }", None), (vec![], vec![]));
    }

    #[test]
    fn the_more_exact_rule_wins_and_the_later_one_among_equals() {
        let (found, _) = run(
            ".taskbar { --height: 30px } taskbar { --height: 40px } .taskbar { --labels: on !important } .taskbar { --labels: off }",
            None,
        );
        assert_eq!(found, ["taskbar.height=30@1", "taskbar.labels=true@1"]);
        let (found, _) = run("window { border-color: red } window.focused { border-color: blue } window { border-color: green }", None);
        assert!(found.contains(&"windows.border-active={colors:[#0000FF],angle:0}@1".to_string()), "{found:?}");
        assert!(found.contains(&"windows.border-inactive={colors:[#008000],angle:0}@1".to_string()), "{found:?}");
        let (found, _) = run(
            "@media (prefers-color-scheme: light) { .taskbar { --height: 30px } } @media (prefers-color-scheme: dark) { .taskbar { --height: 40px } }",
            None,
        );
        assert_eq!(found, ["taskbar.height=40@1"]);
    }

    #[test]
    fn one_window_by_its_title_and_glass_of_one_panel() {
        let all = [Bar::info(), Look::info(), Frames::info()];
        let run = |t: &str| collect(&crate::parse(std::path::Path::new("s.css"), t), Situation::default(), &all, None);
        let s =
            run("window.iterum-files[title*=\"In voices\"].focused { border: 3px solid red } window[title^=A] titlebar { height: 20px }");
        assert!(s.found.is_empty());
        let show: Vec<String> = s.titled.iter().map(|t| serde_json::to_string(&t.values).unwrap()).collect();
        assert_eq!(
            show,
            [
                r##"{"app":"org.iterum.files","border-active":{"colors":["#FF0000"],"angle":0},"border-width":3,"focused":true,"title":"*In voices*"}"##
            ]
        );
        for (t, want) in [("[title=a]", Some("a")), ("[title$='a b']", Some("*a b")), ("[name=a]", None), ("[title]", None)] {
            assert_eq!(title_pattern(t).as_deref(), want);
        }
        let s = run(".taskbar { backdrop-filter: none } .start-menu { backdrop-filter: blur(4px) } .dock { backdrop-filter: sepia(1) }");
        assert_eq!(s.panels, [("iterum-taskbar".to_string(), false), ("iterum-menu-start".to_string(), true)]);
        assert_eq!(s.mistakes.len(), 1);
    }

    #[test]
    fn one_program_only() {
        let css = ":root { --accent: red } app.firefox { --accent: blue } window.iterum-terminal { border: 3px solid red }";
        let one = |app| run(css, app).0.join(" ");
        assert_eq!(one(None), "theme.accent=#FF0000@1");
        assert_eq!(one(Some("org.mozilla.firefox")), "theme.accent=#0000FF@1");
        assert!(one(Some("org.iterum.Terminal")).contains("windows.border-width=3"));
        assert!(
            is_program("google-chrome", "google-chrome")
                && is_program("textEditor", "org.gnome.TextEditor")
                && !is_program("fire", "firefox")
        );
        let t = |s: &str| target(s, &[Bar::info(), Look::info(), Frames::info()]);
        assert!(t(".taskbar .app").is_none() && t("button").is_none() && t("window button").is_none());
        assert_eq!(
            t("window.firefox.focused titlebar").map(|t| (t.app, t.component, t.focused)),
            Some((Some("firefox".into()), "title-bar", Some(true)))
        );
    }
}
