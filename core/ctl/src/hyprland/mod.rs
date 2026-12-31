// SPDX-License-Identifier: GPL-3.0-or-later
//! `iterumctl import-hyprland`: brings over a Hyprland config (SPEC section 5.7).
//!
//! Both formats are read into [`Item`]s and converted by the same rules, and everything that couldn't be
//! converted is listed. `data/hyprland.txt` says what each option is here.

mod conf;
mod lua;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use iterum_config::{Config, Paths, parse_value, snippet};
use iterum_schema::{ComponentInfo, Kind};

const TABLE: &str = include_str!("../../data/hyprland.txt");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub file: String,
    pub number: usize,
}

pub type Notes = Vec<(Line, String)>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rule {
    pub matches: Vec<(String, String)>,
    pub effects: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // Hyprland's own letters: l, r, o, e, n.
pub struct Bind {
    pub modifiers: String,
    pub key: String,
    /// The old name of what it does. For the mouse with `mouse:` before it.
    pub what: String,
    pub arg: String,
    pub mode: String,
    pub release: bool,
    pub long: bool,
    pub repeat: bool,
    pub locked: bool,
    pub pass: bool,
}

type Pairs = Vec<(String, String)>;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Set(String, String),
    Bind(Bind),
    Unbind(String, String),
    Monitor(Pairs),
    Device(Pairs),
    WindowRule(Rule),
    LayerRule(Rule),
    Workspace(String, Pairs),
    Curve(String, Vec<f64>),
    Spring { name: String, mass: f64, stiffness: f64, damping: f64 },
    Animation { name: String, on: bool, speed: f64, curve: String, style: String },
    Gesture { fingers: u32, direction: String, action: String, arg: String },
    Start(String),
    Env(String, String),
}

/// One line of the table.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub option: &'static str,
    /// `=`, `~`, `-` or `!`.
    pub sign: char,
    pub words: &'static str,
}

pub fn table() -> impl Iterator<Item = Entry> {
    TABLE.lines().filter(|l| !l.starts_with('#')).filter_map(|l| {
        let (option, rest) = l.split_once(' ')?;
        let (sign, words) = rest.split_once(' ')?;
        Some(Entry { option, sign: sign.chars().next()?, words })
    })
}

/// `general:col.active_border` and `general:col:active_border` are the same.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.chars().zip(b.chars()).all(|(x, y)| x == y || matches!((x, y), ('.' | ':', '.' | ':')))
}

#[derive(Default)]
pub struct Converted {
    /// Lines for each part, in the order they came.
    parts: Vec<(&'static ComponentInfo, Vec<(&'static str, String)>)>,
    /// Lines that stand by themselves: shortcuts, rules, screens.
    alone: Vec<String>,
    pub notes: Notes,
    pub done: usize,
}

/// A text as it is written in our files.
fn quoted(t: &str) -> String {
    let mut out = String::from("\"");
    for c in t.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out + "\""
}

/// `rgba(33ccffee)`, `rgb(33ccff)`, `rgba(51, 204, 255, 0.9)` and `0xee33ccff`, where the opacity is first.
fn color(t: &str) -> Option<String> {
    let t = t.trim();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        let h = format!("{h:0>8}");
        return (h.len() == 8 && h.is_ascii() && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{}{}", &h[2..], &h[..2]));
    }
    let inside = t.strip_prefix("rgba(").or_else(|| t.strip_prefix("rgb("))?.strip_suffix(')')?;
    if inside.contains(',') {
        let p: Vec<f64> = inside.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        let hex: String = p.iter().take(3).map(|v| format!("{:02x}", v.clamp(0.0, 255.0) as u8)).collect();
        let a = p.get(3).map(|a| format!("{:02x}", (a.clamp(0.0, 1.0) * 255.0).round() as u8)).unwrap_or_default();
        return (hex.len() == 6).then(|| format!("#{hex}{a}"));
    }
    (matches!(inside.len(), 6 | 8) && inside.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{inside}"))
}

fn yes(t: &str) -> bool {
    !matches!(t.trim(), "0" | "false" | "no" | "off")
}

fn direction(t: &str) -> Option<&'static str> {
    Some(match t.trim() {
        "l" | "left" => "left",
        "r" | "right" => "right",
        "u" | "t" | "up" => "up",
        "d" | "b" | "down" => "down",
        _ => return None,
    })
}

/// Desktops by number, by steps, and by name.
fn desktop(t: &str) -> Option<String> {
    let t = t.trim();
    if let Some(n) = t.strip_prefix("name:") {
        return Some(n.into());
    }
    let step = t.trim_start_matches(['e', 'm', 'r']);
    Some(match step {
        "+1" => "next".into(),
        "-1" => "previous".into(),
        "previous" | "previous_per_monitor" => "last".into(),
        s if s.parse::<u32>().is_ok_and(|n| n > 0) => s.into(),
        _ => return None,
    })
}

impl Converted {
    fn note(&mut self, at: &Line, words: impl Into<String>) {
        self.notes.push((at.clone(), words.into()));
    }

    fn put(&mut self, info: &'static ComponentInfo, key: &'static str, line: String) {
        let at = self.parts.iter().position(|(i, _)| i.name == info.name).unwrap_or_else(|| {
            self.parts.push((info, vec![]));
            self.parts.len() - 1
        });
        // The last one counts, as there.
        self.parts[at].1.retain(|(k, _)| *k != key || key.is_empty());
        self.parts[at].1.push((key, line));
        self.done += 1;
    }

    fn set(&mut self, config: &Config, at: &Line, target: &str, words: &[String]) {
        let Some((part, key)) = target.split_once('.') else { return };
        let Ok((info, s)) = config.find(part, key) else {
            self.note(at, format!("there is no {target}"));
            return;
        };
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        match parse_value(s, &words) {
            Ok(v) => {
                let bare = ComponentInfo { bare: true, ..info.clone() };
                self.put(info, s.key, snippet(&bare, s, &v).trim_end().to_string());
            }
            Err(e) => self.note(at, format!("{target}: {}", e.message)),
        }
    }

    fn option(&mut self, config: &Config, at: &Line, all: &BTreeMap<String, String>, name: &str, value: &str) {
        // Names of older versions, which most configs in the wild still have.
        let name = match name.replace('.', ":").as_str() {
            "decoration:drop_shadow" => "decoration:shadow:enabled",
            "decoration:shadow_range" => "decoration:shadow:range",
            "decoration:shadow_render_power" => "decoration:shadow:render_power",
            "decoration:shadow_offset" => "decoration:shadow:offset",
            "decoration:shadow_ignore_window" => "decoration:shadow:ignore_window",
            "decoration:col:shadow" => "decoration:shadow:color",
            "decoration:blur" => "decoration:blur:enabled",
            "decoration:blur_size" => "decoration:blur:size",
            "decoration:blur_passes" => "decoration:blur:passes",
            "decoration:blur_new_optimizations" => "decoration:blur:new_optimizations",
            "master:new_is_master" => {
                return self.option(config, at, all, "master:new_status", if yes(value) { "master" } else { "slave" });
            }
            "gestures:workspace_swipe" => {
                let old =
                    |name: &str, usual: u32| all.iter().find(|(k, _)| same(k, name)).and_then(|(_, v)| v.parse().ok()).unwrap_or(usual);
                let fingers = old("gestures:workspace_swipe_fingers", 3).clamp(3, 5);
                if yes(value) {
                    for (motion, to) in [("swipe-left", "next"), ("swipe-right", "previous")] {
                        self.alone(config, at, format!("gesture \"{motion}\" fingers={fingers} action=\"desktop\" to=\"{to}\""));
                    }
                }
                return;
            }
            // Said together with the one before.
            "gestures:workspace_swipe_fingers" => return,
            _ => name,
        };
        let number = |t: &str| t.split([',', ' ']).next().and_then(|n| n.parse::<f64>().ok());
        // A few are said in two options there and in one here, or in another unit.
        match name.replace('.', ":").as_str() {
            "decoration:dim_inactive" => {
                let strength = all.get("decoration:dim_strength").and_then(|s| number(s)).unwrap_or(0.5);
                let v = if yes(value) { strength } else { 0.0 };
                return self.set(config, at, "windows.dim-inactive", &[v.to_string()]);
            }
            "decoration:dim_strength" => return,
            "decoration:shadow:offset" => {
                let p: Vec<String> = value
                    .split([' ', ','])
                    .filter(|p| !p.is_empty())
                    .map(|p| p.parse::<f64>().map_or(p.into(), |n| format!("{}", n.round() as i64)))
                    .collect();
                if let [x, y] = p.as_slice() {
                    self.set(config, at, "windows.shadow-x", std::slice::from_ref(x));
                    self.set(config, at, "windows.shadow-y", std::slice::from_ref(y));
                }
                return;
            }
            "decoration:blur:vibrancy" => {
                let v = 1.0 + number(value).unwrap_or(0.0);
                return self.set(config, at, "windows.blur-saturation", &[format!("{v:.2}")]);
            }
            _ => {}
        }
        let Some(e) = table().find(|e| same(e.option, name)) else {
            self.note(at, format!("not known: {name}"));
            return;
        };
        match e.sign {
            '=' => {
                let mut w = e.words.split_whitespace();
                let target = w.next().unwrap_or("");
                let map: Vec<(&str, &str)> = w.filter_map(|p| p.split_once(':')).collect();
                if !map.is_empty() {
                    let usual = match value {
                        "yes" | "on" | "1" if map.iter().any(|m| m.0 == "true") => "true",
                        "no" | "off" | "0" if map.iter().any(|m| m.0 == "false") => "false",
                        v => v,
                    };
                    match map.iter().find(|m| m.0 == usual) {
                        Some((_, v)) => self.set(config, at, target, &[(*v).to_string()]),
                        None => self.note(at, format!("{name} = {value}: this value doesn't exist here")),
                    }
                    return;
                }
                let kind = target.split_once('.').and_then(|(p, k)| config.find(p, k).ok()).map(|(_, s)| &s.kind);
                match kind {
                    Some(Kind::Gradient) => {
                        let mut words = Vec::new();
                        for w in value.split_whitespace() {
                            match (w.strip_suffix("deg"), color(w)) {
                                (Some(a), _) => words.push(format!("angle={a}")),
                                (_, Some(c)) => words.push(c),
                                _ => return self.note(at, format!("{name}: {w} isn't a colour")),
                            }
                        }
                        words.sort_by_key(|w| w.starts_with("angle="));
                        self.set(config, at, target, &words);
                    }
                    Some(Kind::Text { kind: iterum_schema::TextKind::Color, .. }) => match color(value) {
                        Some(c) => self.set(config, at, target, &[c]),
                        None => self.note(at, format!("{name}: {value} isn't a colour")),
                    },
                    Some(Kind::Int { .. }) => {
                        // Gaps can be four numbers there, one for each side.
                        let all: Vec<&str> = value.split([',', ' ']).filter(|p| !p.is_empty()).collect();
                        if all.iter().any(|p| *p != all[0]) {
                            self.note(at, format!("{name} = {value}: one number for all sides here, so {} is used", all[0]));
                        }
                        let v = number(value).map_or_else(|| value.to_string(), |n| format!("{}", n.round() as i64));
                        self.set(config, at, target, &[v]);
                    }
                    Some(Kind::Bool) => self.set(config, at, target, &[yes(value).to_string()]),
                    _ => self.set(config, at, target, &[value.to_string()]),
                }
            }
            '~' => self.note(at, format!("{name}: in another way here: {}", e.words)),
            '!' => self.note(at, format!("{name}: missing here. {}", e.words)),
            _ => {}
        }
    }

    fn alone(&mut self, config: &Config, at: &Line, line: String) {
        // Read like a file of the user, so nothing is written that wouldn't work.
        match check(config, &line) {
            Ok(()) => {
                self.alone.push(line);
                self.done += 1;
            }
            Err(e) => self.note(at, e),
        }
    }

    fn bind(&mut self, config: &Config, at: &Line, b: &Bind) {
        let keys = combo(&b.modifiers, &b.key);
        let action = match action(b) {
            Ok(a) => a,
            Err(e) => return self.note(at, format!("{keys}: {e}")),
        };
        let mut line = format!("bind {} {action}", quoted(&keys));
        if !b.mode.is_empty() {
            line += &format!(" mode={}", quoted(&b.mode));
        }
        if b.release || b.long {
            line += if b.long { " on=\"long-press\"" } else { " on=\"release\"" };
        }
        for (on, name) in [(b.repeat, "repeat"), (b.locked, "locked"), (b.pass, "pass")] {
            if on {
                line += &format!(" {name}=#true");
            }
        }
        self.alone(config, at, line);
    }

    fn window_rule(&mut self, config: &Config, at: &Line, r: &Rule) {
        let mut head = String::from("window-rule");
        for (k, v) in &r.matches {
            let k = k.replace("initial_", "initial");
            let regex = || quoted(&format!("/{}/", v.trim_matches('/').replace('/', "\\/")));
            head += &match k.trim_start_matches("initial").to_lowercase().as_str() {
                "class" => format!(" app={}", regex()),
                "title" => format!(" title={}", regex()),
                "xwayland" => format!(" x11=#{}", yes(v)),
                "floating" | "float" => format!(" is-floating=#{}", yes(v)),
                "focus" => format!(" focused=#{}", yes(v)),
                "tag" => format!(" tagged={}", quoted(v.trim_end_matches('*'))),
                "workspace" | "onworkspace" => match desktop(v) {
                    Some(d) => format!(" on-desktop={}", quoted(&d)),
                    None => return self.note(at, format!("a rule for the desktop {v}")),
                },
                _ => return self.note(at, format!("a rule for windows with {k} {v} isn't possible")),
            };
        }
        if r.matches.is_empty() {
            return self.note(at, "a rule without windows it is for");
        }
        let mut body = Vec::new();
        for (k, v) in &r.effects {
            match effect(&k.replace(['_', '-'], "").to_lowercase(), v) {
                Ok(l) => body.extend(l),
                Err(e) => self.note(at, format!("rule {k} {v}: {e}")),
            }
        }
        if !body.is_empty() {
            self.alone(config, at, format!("{head} {{\n    {}\n}}", body.join("\n    ")));
        }
    }

    fn layer_rule(&mut self, config: &Config, at: &Line, r: &Rule) {
        let Some((_, name)) = r.matches.iter().find(|(k, _)| k == "namespace") else {
            return self.note(at, "a rule without panels it is for");
        };
        let mut body = Vec::new();
        for (k, v) in &r.effects {
            match k.replace(['_', '-'], "").to_lowercase().as_str() {
                "blur" => body.push(format!("blur #{}", yes(v))),
                "noanim" => body.push(format!("animate #{}", !yes(v))),
                "dimaround" => body.push(format!("dim-behind #{}", yes(v))),
                "ignorealpha" | "ignorezero" => body.push(format!("blur-from-opacity {}", v.parse::<f64>().unwrap_or(0.0))),
                "noscreenshare" => body.push(format!("hide-from-sharing #{}", yes(v))),
                "order" => body.push(format!("order {v}")),
                _ => self.note(at, format!("panel rule {k} {v}")),
            }
        }
        if !body.is_empty() {
            let name = if name.contains(['^', '$', '(', '*', '|']) { format!("/{name}/") } else { name.clone() };
            self.alone(config, at, format!("panel-rule {} {{\n    {}\n}}", quoted(&name), body.join("\n    ")));
        }
    }

    fn monitor(&mut self, config: &Config, at: &Line, all: &Pairs) {
        let get = |k: &str| all.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        let name = match get("name").unwrap_or("") {
            "" => "*",
            n => n,
        };
        let mut body = Vec::new();
        for (k, v) in all {
            match (k.as_str(), v.as_str()) {
                ("name", _) => {}
                ("disabled", v) => body.push(format!("enabled #{}", !yes(v))),
                ("mode", "" | "preferred" | "highres" | "highrr" | "maxwidth") | ("position", "" | "auto") | ("scale", "" | "auto") => {}
                ("mode", v) => body.push(format!("mode {}", quoted(v))),
                ("position", v) if v.starts_with("auto") => self.note(at, format!("the place {v} of the screen {name}")),
                ("position", v) => body.push(format!("position {}", quoted(&v.replace('x', ",")))),
                ("scale", v) => body.push(format!("scale {v}")),
                ("transform", t) => match t {
                    "0" => {}
                    "1" => body.push("rotation \"90\"".into()),
                    "2" => body.push("rotation \"180\"".into()),
                    "3" => body.push("rotation \"270\"".into()),
                    "4" => body.push("rotation \"flipped\"".into()),
                    _ => self.note(at, format!("the turn {t} of the screen {name}")),
                },
                ("mirror", m) => body.push(format!("mirror {}", quoted(m))),
                ("vrr", v) => body.push(format!(
                    "variable-refresh \"{}\"",
                    ["off", "on", "fullscreen"].get(v.parse::<usize>().unwrap_or(0)).unwrap_or(&"fullscreen")
                )),
                (r, v) if r.starts_with("reserve-") => body.push(format!("{r} {v}")),
                ("bitdepth", _) => {}
                (k, v) => self.note(at, format!("{k} {v} of the screen {name}")),
            }
        }
        if !body.is_empty() {
            self.alone(config, at, format!("screen {} {{\n    {}\n}}", quoted(name), body.join("\n    ")));
        }
    }

    fn device(&mut self, config: &Config, at: &Line, all: &Pairs) {
        let Some((_, name)) = all.iter().find(|(k, _)| k == "name") else { return self.note(at, "a device without a name") };
        let mut body = Vec::new();
        for (k, v) in all.iter().filter(|(k, _)| k != "name") {
            body.push(match k.as_str() {
                "enabled" => format!("enabled #{}", yes(v)),
                "sensitivity" => format!("speed {v}"),
                "accel_profile" => format!("acceleration {}", quoted(v)),
                "natural_scroll" => format!("natural-scroll #{}", yes(v)),
                "scroll_factor" => format!("scroll-speed {v}"),
                "left_handed" => format!("left-handed #{}", yes(v)),
                "tap-to-click" => format!("tap-to-click #{}", yes(v)),
                "kb_layout" => format!("layout {}", quoted(v)),
                "kb_variant" => format!("variant {}", quoted(v)),
                "kb_options" => format!("options {}", quoted(v)),
                _ => {
                    self.note(at, format!("{k} {v} of the device {name}"));
                    continue;
                }
            });
        }
        if !body.is_empty() {
            self.alone(config, at, format!("device {} {{\n    {}\n}}", quoted(name), body.join("\n    ")));
        }
    }

    fn desktop_rule(&mut self, config: &Config, at: &Line, which: &str, all: &Pairs) {
        let Some(d) = desktop(which).filter(|_| !which.starts_with("special")) else {
            return self.note(at, format!("a rule for the desktop {which}"));
        };
        let mut body = Vec::new();
        for (k, v) in all {
            match k.replace('_', "").to_lowercase().as_str() {
                "monitor" => body.push(format!("screen {}", quoted(v))),
                "gapsin" => body.push(format!("gap-inner {}", v.split([' ', ',']).next().unwrap_or("0"))),
                "gapsout" => body.push(format!("gap-outer {}", v.split([' ', ',']).next().unwrap_or("0"))),
                "bordersize" => body.push(format!("border-width {v}")),
                "border" if !yes(v) => body.push("border-width 0".into()),
                "rounding" if !yes(v) => body.push("corner-radius 0".into()),
                "shadow" => body.push(format!("shadow #{}", yes(v))),
                "border" | "rounding" | "persistent" | "default" => {}
                "on-created-empty" | "oncreatedempty" => body.push(format!("when-empty {}", quoted(v))),
                _ => self.note(at, format!("{k} {v} of the desktop {which}")),
            }
        }
        if !body.is_empty() {
            self.alone(config, at, format!("desktop-rule {} {{\n    {}\n}}", quoted(&d), body.join("\n    ")));
        }
    }

    fn movement(&mut self, config: &Config, at: &Line, a: &Item, curves: &[String]) {
        let Item::Animation { name, on, speed, curve, style } = a else { return };
        let moment = match name.as_str() {
            "windows" | "windowsIn" => "window-open",
            "windowsOut" => "window-close",
            "windowsMove" => "window-move",
            "border" => "border",
            "fade" => "fade",
            "workspaces" => "desktop",
            "specialWorkspace" => "hidden-desktop",
            "layers" => "panel",
            "global" => return,
            _ => return self.note(at, format!("the movement {name} belongs to another one here")),
        };
        let mut line = format!("animation \"{moment}\"");
        let mut from = None;
        let how = if on == &false {
            "none"
        } else {
            match style.split_whitespace().next().unwrap_or("") {
                "popin" => {
                    from = style.split_whitespace().nth(1).and_then(|p| p.trim_end_matches('%').parse::<f64>().ok()).map(|p| p / 100.0);
                    "grow"
                }
                "slide" => "slide",
                "slidevert" => "slide-vertical",
                "slidefade" | "slidefadevert" => "slide",
                "fade" => "fade",
                "" | "default" => "default",
                other => {
                    self.note(at, format!("the style {other} of the movement {name}"));
                    "default"
                }
            }
        };
        if how != "default" {
            line += &format!(" style=\"{how}\"");
        }
        if *on {
            line += &format!(" duration={}", (speed * 100.0).round().clamp(0.0, 3000.0) as i64);
            if curves.contains(curve) {
                line += &format!(" curve={}", quoted(curve));
            }
        }
        if let Some(f) = from {
            line += &format!(" from={}", f.clamp(0.0, 1.0));
        }
        self.inside(config, at, "animations", line);
    }

    /// An entry that stands inside of its part.
    fn inside(&mut self, config: &Config, at: &Line, part: &str, line: String) {
        let Some(info) = config.components().iter().copied().find(|i| i.name == part) else { return };
        match check(config, &format!("{part} {{\n{line}\n}}")) {
            Ok(()) => {
                // A movement said twice, such as for all windows and then for new ones: the last one counts.
                if let Some(moment) = line.strip_prefix("animation \"").and_then(|l| l.split('"').next()) {
                    let same = format!("animation \"{moment}\"");
                    if let Some((_, l)) = self.parts.iter_mut().find(|(i, _)| i.name == part) {
                        l.retain(|(_, l)| !l.starts_with(&same));
                    }
                }
                self.put(info, "", line);
            }
            Err(e) => self.note(at, e),
        }
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        for (info, lines) in &self.parts {
            let all = lines.iter().flat_map(|(_, l)| l.lines());
            if info.bare {
                out += &all.map(|l| format!("{l}\n")).collect::<String>();
            } else {
                out += &format!("{} {{\n{}}}\n", info.name, all.map(|l| format!("    {l}\n")).collect::<String>());
            }
        }
        if !self.alone.is_empty() && !out.is_empty() {
            out.push('\n');
        }
        out + &self.alone.iter().map(|l| format!("{l}\n")).collect::<String>()
    }
}

/// Whether these lines work in a file of the user.
fn check(config: &Config, text: &str) -> Result<(), String> {
    let t = std::env::temp_dir().join(format!("iterum-import-{}-{:?}", std::process::id(), std::thread::current().id()));
    let paths = Paths { user: t.clone(), ..config.paths().clone() };
    let r =
        std::fs::create_dir_all(&t).and_then(|()| std::fs::write(t.join("import.kdl"), text)).map_err(|e| e.to_string()).and_then(|()| {
            match Config::load(paths, config.components().to_vec()).problems().iter().find(|p| p.file.starts_with(&t)) {
                None => Ok(()),
                Some(p) => Err(p.message.clone()),
            }
        });
    let _ = std::fs::remove_dir_all(t);
    r
}

fn combo(modifiers: &str, key: &str) -> String {
    // Hyprland looks for the names anywhere in the text, so "CTRLALTSHIFT" is three of them.
    let text = modifiers.to_uppercase();
    let mut out: Vec<String> = [
        ("Super", ["SUPER", "WIN", "LOGO", "MOD4", "META"].as_slice()),
        ("Ctrl", &["CTRL", "CONTROL"]),
        ("Alt", &["ALT", "MOD1"]),
        ("Shift", &["SHIFT"]),
    ]
    .iter()
    .filter(|(_, names)| names.iter().any(|n| text.contains(n)))
    .map(|m| m.0.to_string())
    .collect();
    // What isn't known stays as it is, so that the note about it says what stood there.
    if out.is_empty() {
        out.extend(modifiers.split(|c: char| !c.is_alphanumeric()).filter(|m| !m.is_empty()).map(String::from));
    }
    let k = match key.to_lowercase().as_str() {
        "mouse_down" => "WheelDown".into(),
        "mouse_up" => "WheelUp".into(),
        "mouse_left" => "WheelLeft".into(),
        "mouse_right" => "WheelRight".into(),
        // The key alone, when it is let go.
        "super_l" | "super_r" => "Super".into(),
        "alt_l" | "alt_r" => "Alt".into(),
        "control_l" | "control_r" => "Ctrl".into(),
        "shift_l" | "shift_r" => "Shift".into(),
        _ => key.to_string(),
    };
    if !k.is_empty() && !out.contains(&k) {
        out.push(k);
    }
    out.join("+")
}

fn action(b: &Bind) -> Result<String, String> {
    let arg = b.arg.trim();
    let simple = |a: &str| Ok(format!("action=\"{a}\""));
    let to = |a: &str, t: &str| Ok(format!("action=\"{a}\" to={}", quoted(t)));
    let way = |a: &str| direction(arg).map_or_else(|| Err(format!("\"{arg}\" isn't a direction")), |d| to(a, d));
    let place = |a: &str| desktop(arg).map_or_else(|| Err(format!("the desktop \"{arg}\"")), |d| to(a, &d));
    let special = |t: &str| {
        t.strip_prefix("special")
            .map(|n| if n.trim_start_matches(':').is_empty() { "hidden".to_string() } else { n.trim_start_matches(':').to_string() })
    };
    let steps = |a: &str| {
        let n: Vec<f64> = arg.trim_start_matches("exact ").split_whitespace().filter_map(|n| n.parse().ok()).collect();
        match n.as_slice() {
            [x, y] if arg.starts_with("exact ") => to(a, &if a == "move" { format!("{x},{y}") } else { format!("{x}x{y}") }),
            [x, 0.0] => Ok(format!("action=\"{a}\" to=\"{}\" amount={}", if *x < 0.0 { "left" } else { "right" }, x.abs())),
            [0.0, y] => Ok(format!("action=\"{a}\" to=\"{}\" amount={}", if *y < 0.0 { "up" } else { "down" }, y.abs())),
            _ => Err(format!("{arg}: only one direction at a time")),
        }
    };
    match b.what.as_str() {
        "exec" | "execr" => {
            // `[float; size 800 600] kitty`: rules for this one start.
            let line = if arg.starts_with('[') { arg.split_once(']').map_or(arg, |(_, r)| r.trim()) } else { arg };
            Ok(format!("action=\"run\" run={}", quoted(line)))
        }
        "killactive" => simple("close"),
        "forcekillactive" => simple("force-quit"),
        "workspace" => match special(arg) {
            Some(n) => to("hidden-desktop", &n),
            None => place("desktop"),
        },
        "togglespecialworkspace" => to("hidden-desktop", if arg.is_empty() { "hidden" } else { arg }),
        "movetoworkspace" | "movetoworkspacesilent" => match special(arg) {
            Some(n) => to("move-to-hidden-desktop", &n),
            None => place(if b.what.ends_with("silent") { "send-to-desktop" } else { "move-to-desktop" }),
        },
        "togglefloating" | "setfloating" | "settiled" => simple("toggle-floating"),
        "fullscreen" | "fullscreenstate" => simple(if arg.starts_with('1') { "maximize" } else { "fullscreen" }),
        "movefocus" => way("focus"),
        "movewindow" | "movewindoworgroup" => match arg.strip_prefix("mon:") {
            Some(m) => to("move-to-screen", direction(m).unwrap_or(m)),
            None => way("move"),
        },
        "swapwindow" => way("swap"),
        "mouse:movewindow" => simple("drag-move"),
        "mouse:resizewindow" => simple("drag-resize"),
        "centerwindow" => simple("center"),
        "resizeactive" => steps("resize"),
        "moveactive" => steps("move"),
        "cyclenext" => to("focus", if arg.contains("prev") { "previous" } else { "next" }),
        "swapnext" => to("swap", if arg.contains("prev") { "previous" } else { "next" }),
        "focusurgentorlast" => to("focus", "urgent"),
        "focuscurrentorlast" => to("focus", "last"),
        "focusmonitor" => to(
            "focus-screen",
            match arg {
                "+1" => "next",
                a => direction(a).unwrap_or(a),
            },
        ),
        "movecurrentworkspacetomonitor" => to(
            "move-desktop-to-screen",
            match arg {
                "+1" => "next",
                a => direction(a).unwrap_or(a),
            },
        ),
        "pin" => simple("all-desktops"),
        "exit" => simple("log-out"),
        "submap" => Ok(if arg == "reset" { "action=\"mode\"".into() } else { format!("action=\"mode\" to={}", quoted(arg)) }),
        "togglesplit" => simple("toggle-split"),
        "togglegroup" => simple("toggle-tabs"),
        "changegroupactive" => simple(if arg.starts_with('b') { "previous-tab" } else { "next-tab" }),
        "moveintogroup" => way("move-into-tabs"),
        "moveoutofgroup" => simple("move-out-of-tabs"),
        "lockactivegroup" | "lockgroups" => simple("lock-tabs"),
        "dpms" if arg.starts_with("off") || arg.starts_with("toggle") => simple("screens-off"),
        "splitratio" => match arg.trim_start_matches("exact ").parse::<f64>() {
            Ok(n) => Ok(format!("action=\"main-size\" amount={n}")),
            Err(_) => Err(format!("\"{arg}\" isn't a number")),
        },
        "layoutmsg" => {
            let (what, rest) = arg.split_once(' ').unwrap_or((arg, ""));
            match what {
                "togglesplit" | "swapsplit" => simple("toggle-split"),
                "swapwithmaster" => simple("make-main"),
                "addmaster" => Ok("action=\"main-count\" amount=1".into()),
                "removemaster" => Ok("action=\"main-count\" amount=-1".into()),
                "mfact" => rest
                    .trim_start_matches("exact ")
                    .parse::<f64>()
                    .map(|n| format!("action=\"main-size\" amount={n}"))
                    .map_err(|_| format!("\"{rest}\" isn't a number")),
                "preselect" => direction(rest).map_or_else(|| Err(format!("\"{rest}\" isn't a direction")), |d| to("next-split", d)),
                "colresize" => rest
                    .parse::<f64>()
                    .map(|n| format!("action=\"column-width\" amount={n}"))
                    .map_err(|_| format!("\"{rest}\" isn't a number")),
                "cyclenext" => to("focus", "next"),
                "cycleprev" => to("focus", "previous"),
                _ => Err(format!("layoutmsg {arg} isn't possible here")),
            }
        }
        w => Err(format!("{w} {arg} isn't possible here")),
    }
}

/// What a rule for windows does, as lines of ours.
fn effect(name: &str, v: &str) -> Result<Vec<String>, String> {
    let one = |l: String| Ok(vec![l]);
    let flag = |n: &str| one(format!("{n} #{}", yes(v)));
    let not = |n: &str| one(format!("{n} #{}", !yes(v)));
    let two: Vec<&str> = v.split_whitespace().filter(|w| !matches!(*w, "override" | "exact")).collect();
    let sizes = |a: &str, b: &str| -> Result<Vec<String>, String> {
        let n: Vec<i64> = two.iter().filter_map(|n| n.parse::<f64>().ok()).map(|n| n.round() as i64).collect();
        match n.as_slice() {
            [x, y] => Ok(vec![format!("{a} {x}"), format!("{b} {y}")]),
            _ => Err("only numbers of points are possible here".into()),
        }
    };
    match name {
        "float" => flag("floating"),
        "tile" => not("floating"),
        "size" => sizes("width", "height"),
        "minsize" => sizes("min-width", "min-height"),
        "maxsize" => sizes("max-width", "max-height"),
        "move" => sizes("x", "y"),
        "center" => flag("center"),
        "fullscreen" => flag("fullscreen"),
        "maximize" => flag("maximized"),
        "pin" => flag("all-desktops"),
        "noblur" => not("blur"),
        "noshadow" => not("shadow"),
        "noanim" => not("animate"),
        "nodim" => not("dim"),
        "nofocus" => not("focusable"),
        "noinitialfocus" => not("focus-on-open"),
        "noborder" => one("border-width 0".into()),
        "norounding" => one("corner-radius 0".into()),
        "bordersize" => one(format!("border-width {v}")),
        "rounding" => one(format!("corner-radius {v}")),
        "dimaround" => one("dim-around 0.4".into()),
        "immediate" => flag("allow-tearing"),
        "idleinhibit" => one(format!("keep-awake #{}", v != "none")),
        "keepaspectratio" => flag("keep-aspect"),
        "noscreenshare" => flag("hide-from-sharing"),
        "scrollmouse" | "scrolltouchpad" => one(format!("scroll-speed {v}")),
        "tag" => one(format!("tag {}", quoted(v.trim_start_matches('+')))),
        "monitor" => one(format!("screen {}", quoted(v))),
        "workspace" => {
            let v = v.trim_end_matches(" silent");
            match v.strip_prefix("special") {
                Some(n) => one(format!("hidden-desktop {}", quoted(if n.is_empty() { "hidden" } else { n.trim_start_matches(':') }))),
                None => {
                    desktop(v).map_or_else(|| Err("this desktop isn't possible here".into()), |d| one(format!("desktop {}", quoted(&d))))
                }
            }
        }
        "opacity" => match two.as_slice() {
            [a] => one(format!("opacity {a}")),
            [a, b, ..] => Ok(vec![format!("opacity {a}"), format!("opacity-inactive {b}")]),
            [] => Err("without a number".into()),
        },
        "bordercolor" => {
            let c: Vec<String> = v.split_whitespace().filter_map(color).map(|c| quoted(&c)).collect();
            if c.is_empty() { Err("not a colour".into()) } else { one(format!("border-active {}", c.join(" "))) }
        }
        _ => Err("isn't possible here".into()),
    }
}

pub fn convert(config: &Config, items: &[(Line, Item)], notes: Notes) -> Converted {
    let mut c = Converted { notes, ..Converted::default() };
    let all: BTreeMap<String, String> =
        items.iter().filter_map(|(_, i)| if let Item::Set(k, v) = i { Some((k.replace('.', ":"), v.clone())) } else { None }).collect();
    let curves: Vec<String> = items
        .iter()
        .filter_map(|(_, i)| match i {
            Item::Curve(n, p) if p.len() == 4 => Some(n.clone()),
            Item::Spring { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    for (at, i) in items {
        match i {
            Item::Set(k, v) => c.option(config, at, &all, k, v),
            Item::Bind(b) => c.bind(config, at, b),
            Item::Unbind(m, k) => c.alone(config, at, format!("bind {} action=\"none\"", quoted(&combo(m, k)))),
            Item::Monitor(p) => c.monitor(config, at, p),
            Item::Device(p) => c.device(config, at, p),
            Item::WindowRule(r) => c.window_rule(config, at, r),
            Item::LayerRule(r) => c.layer_rule(config, at, r),
            Item::Workspace(d, p) => c.desktop_rule(config, at, d, p),
            Item::Curve(n, p) => match p.as_slice() {
                [a, b, x, y] => c.inside(config, at, "animations", format!("curve {} x1={a} y1={b} x2={x} y2={y}", quoted(n))),
                _ => c.note(at, format!("the curve {n} needs four numbers")),
            },
            Item::Spring { name, mass, stiffness, damping } => {
                // Ours is a share of the damping at which nothing swings any more.
                let share = (damping / (2.0 * (stiffness * mass).sqrt())).clamp(0.1, 2.0);
                c.inside(config, at, "animations", format!("spring {} stiffness={stiffness} damping={share:.3} mass={mass}", quoted(name)));
            }
            Item::Animation { .. } => c.movement(config, at, i, &curves),
            Item::Gesture { fingers, direction, action, arg } => {
                let ways: &[(&str, &str)] = match (direction.as_str(), action.as_str()) {
                    ("horizontal" | "swipe", "workspace") => {
                        &[("swipe-left", "action=\"desktop\" to=\"next\""), ("swipe-right", "action=\"desktop\" to=\"previous\"")]
                    }
                    ("vertical", "workspace") => {
                        &[("swipe-up", "action=\"desktop\" to=\"next\""), ("swipe-down", "action=\"desktop\" to=\"previous\"")]
                    }
                    ("up", "fullscreen") => &[("swipe-up", "action=\"fullscreen\"")],
                    ("down", "close") => &[("swipe-down", "action=\"close\"")],
                    ("down", "float") => &[("swipe-down", "action=\"toggle-floating\"")],
                    _ => &[],
                };
                if ways.is_empty() {
                    c.note(at, format!("the gesture {fingers} {direction} {action} {arg}"));
                }
                for (motion, what) in ways {
                    c.alone(config, at, format!("gesture \"{motion}\" fingers={fingers} {what}"));
                }
            }
            Item::Start(l) => {
                let built_in = [
                    "waybar",
                    "dunst",
                    "mako",
                    "swaync",
                    "hyprpaper",
                    "swww-daemon",
                    "swww",
                    "awww-daemon",
                    "hypridle",
                    "nm-applet",
                    "blueman-applet",
                    "hyprpolkitagent",
                    "polkit-gnome",
                    "ags",
                    "eww",
                    "quickshell",
                ];
                let first = l.split_whitespace().next().unwrap_or("").rsplit('/').next().unwrap_or("");
                if built_in.contains(&first) || l.contains("hyprpolkitagent") || l.contains("polkit-gnome") {
                    c.note(at, format!("not started, because it is built in here: {l}"));
                } else {
                    c.alone(config, at, format!("startup {}", quoted(l)));
                }
            }
            Item::Env(k, _) if k.starts_with("HYPR") => c.note(at, format!("not needed here: {k}")),
            Item::Env(k, v) => c.alone(config, at, format!("environment {} {}", quoted(k), quoted(v))),
        }
    }
    c
}

pub fn read(path: &Path) -> Result<(Vec<(Line, Item)>, Notes), String> {
    if path.extension().is_some_and(|e| e == "lua") {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut r = lua::Reader::new(&text, &name)?;
        r.read();
        return Ok((r.items, r.notes));
    }
    let mut r = conf::Reader::new();
    r.file(path, 0)?;
    Ok((r.items, r.notes))
}

/// The file Hyprland itself would read.
fn usual() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
    ["hypr/hyprland.lua", "hypr/hyprland.conf"].iter().map(|f| config.join(f)).find(|p| p.exists())
}

/// `import-hyprland [FILE] [--try]`
pub fn run(args: &[&str]) -> Option<Result<(), String>> {
    if args == ["--page"] {
        print!("{}", page(&iterum_components::load()));
        return Some(Ok(()));
    }
    let trying = args.contains(&"--try");
    let files: Vec<&&str> = args.iter().filter(|a| **a != "--try").collect();
    if files.len() > 1 || files.iter().any(|f| f.starts_with("--")) {
        return None;
    }
    Some((|| {
        let path = files
            .first()
            .map(|f| PathBuf::from(**f))
            .or_else(usual)
            .ok_or("There is no Hyprland config here. Give its place: iterumctl import-hyprland FILE")?;
        let (items, notes) = read(&path)?;
        let config = iterum_components::load();
        let c = convert(&config, &items, notes);
        let text = c.text();
        for (at, n) in &c.notes {
            eprintln!("{}:{}  {n}", at.file, at.number);
        }
        if trying {
            print!("{text}");
            eprintln!("\n{} converted, {} not. Nothing was written.", c.done, c.notes.len());
            return Ok(());
        }
        let to = config.paths().user.join("from-hyprland.kdl");
        if to.exists() {
            return Err(format!("{} is already there. Move it away first, or look with --try.", to.display()));
        }
        std::fs::create_dir_all(&config.paths().user).map_err(|e| e.to_string())?;
        std::fs::write(
            &to,
            format!("// From {} with \"iterumctl import-hyprland\". It counts now. Delete it to go back.\n\n{text}", path.display()),
        )
        .map_err(|e| e.to_string())?;
        println!(
            "{} converted, {} not (listed above).\nThey are in {} and count now. Delete it to go back.",
            c.done,
            c.notes.len(),
            to.display()
        );
        Ok(())
    })())
}

/// docs/hyprland.md, made from the table.
pub fn page(config: &Config) -> String {
    let count = |s: char| table().filter(|e| e.sign == s).count();
    let mut out = format!(
        "# Coming from Hyprland\n\n<!-- Made by: iterumctl import-hyprland --page. Change core/ctl/data/hyprland.txt instead. -->\n\n\
         Bring your config over with one command. It reads `hyprland.conf` and `hyprland.lua` (which it never runs), and lists what it couldn't convert:\n\n\
         ```bash\niterumctl import-hyprland --try     # only look\niterumctl import-hyprland           # from ~/.config/hypr\n```\n\n\
         This page lists every option of Hyprland 0.54.3 and 0.57.2. Of {} options, **{} are the same here, {} work in another way, {} aren't needed, and {} are missing**. \
         Most of those missing are effects. Shortcuts, rules, screens, devices, animations and layouts are converted too.\n",
        table().count(),
        count('='),
        count('~'),
        count('-'),
        count('!')
    );
    let mut group = "";
    for e in table() {
        let g = e.option.split(':').next().unwrap_or("");
        if g != group {
            group = g;
            out += &format!("\n## {g}\n\n| Hyprland | Here | |\n|---|---|---|\n");
        }
        let (state, words) = match e.sign {
            '=' => {
                let t = e.words.split_whitespace().next().unwrap_or("");
                let title = t
                    .split_once('.')
                    .and_then(|(p, k)| config.find(p, k).ok())
                    .map_or(String::new(), |(i, s)| format!("{}: {}", i.title, s.title));
                ("the same", format!("`{t}` ({title})"))
            }
            '~' => ("another way", e.words.to_string()),
            '-' => ("not needed", e.words.to_string()),
            _ => ("**missing**", e.words.to_string()),
        };
        out += &format!("| `{}` | {} | {state} |\n", e.option.split_once(':').map_or(e.option, |o| o.1), words.replace('|', "/"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn converted(text: &str) -> Converted {
        let mut r = conf::Reader::new();
        r.text(text, "t.conf", Path::new("."), 0);
        convert(&iterum_components::load(), &r.items, r.notes)
    }

    #[test]
    fn older_spellings() {
        assert_eq!(combo("CTRLALTSHIFT", "T"), "Ctrl+Alt+Shift+T");
        assert_eq!(combo("super_shift", "Q"), "Super+Shift+Q");
        let c = converted(
            "decoration {\n drop_shadow = yes\n shadow_range = 12\n col.shadow = rgba(1a1a1aee)\n}\nmaster {\n new_is_master = true\n}\ngestures {\n workspace_swipe = on\n workspace_swipe_fingers = 4\n}\nbind = SUPERSHIFT, E, exit\n",
        );
        for part in ["shadow", "gesture \"swipe-left\" fingers=4 action=\"desktop\" to=\"next\"", "bind \"Super+Shift+E\""] {
            assert!(c.text().contains(part), "{part} in {}", c.text());
        }
        assert!(!format!("{:?}", c.notes).contains("not known"), "{:?}", c.notes);
    }

    #[test]
    fn every_option_leads_to_a_setting_that_exists() {
        let c = iterum_components::load();
        let mut seen = Vec::new();
        for e in table() {
            assert!("=~-!".contains(e.sign) && !e.words.is_empty(), "{}", e.option);
            assert!(!seen.contains(&e.option), "{} is there twice", e.option);
            seen.push(e.option);
            if e.sign == '=' {
                let mut w = e.words.split_whitespace();
                let (p, k) = w.next().unwrap().split_once('.').unwrap();
                let (_, s) = c.find(p, k).unwrap_or_else(|_| panic!("{}: {}", e.option, e.words));
                for m in w {
                    let v = m.split_once(':').unwrap().1;
                    assert!(parse_value(s, &[v]).is_ok(), "{}: {m}", e.option);
                }
            }
        }
        assert!(seen.len() >= 400);
        let lines = TABLE.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).count();
        assert_eq!(lines, seen.len(), "a line of the table isn't understood");
    }

    #[test]
    fn the_page_is_made_from_the_table() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/hyprland.md");
        let there = std::fs::read_to_string(file).unwrap().replace("\r\n", "\n");
        assert!(there == page(&iterum_components::load()), "make it again: iterumctl import-hyprland --page > docs/hyprland.md");
    }

    #[test]
    fn a_usual_config_is_converted() {
        let c = converted(
            "$mod = SUPER\nmonitor = DP-1, 2560x1440@144, 0x0, 1.25, transform, 1, vrr, 1\nmonitor=,preferred,auto,1\nexec-once = waybar\nexec-once = nextcloud --background\nenv = XCURSOR_SIZE,24\n\
             general {\n gaps_in = 5\n gaps_out = 20,20,10,20\n border_size = 2\n col.active_border = rgba(33ccffee) rgba(00ff99ee) 45deg\n layout = dwindle\n}\n\
             decoration {\n rounding = 10\n dim_inactive = true\n dim_strength = 0.2\n shadow {\n  color = 0xee1a1a1a\n  offset = 0 5\n }\n blur {\n  size = 3\n  vibrancy = 0.17\n  xray = true\n }\n}\n\
             animations {\n enabled = yes\n bezier = quick, 0.15, 0, 0.1, 1\n animation = windows, 1, 7, quick, popin 80%\n animation = workspaces, 0, 1, default\n}\n\
             input {\n kb_layout = us,de\n follow_mouse = 1\n sensitivity = -0.5\n touchpad {\n  natural_scroll = yes\n }\n}\n\
             bind = $mod, Q, exec, kitty --title \"a b\"\nbind = $mod SHIFT, 1, movetoworkspace, 1\nbind = $mod, mouse_down, workspace, e+1\nbindm = $mod, mouse:272, movewindow\nbindel = , XF86AudioRaiseVolume, exec, wpctl up\nbind = $mod, S, togglespecialworkspace, magic\nbind = $mod, P, pseudo\n\
             windowrulev2 = float, class:^(pavucontrol)$\nwindowrule = match:class steam, workspace 4 silent, no_blur on\nlayerrule = blur, waybar\nworkspace = 2, monitor:DP-1, gapsout:0\ngesture = 3, horizontal, workspace\ndevice {\n name = my-mouse\n sensitivity = 0.3\n}\n",
        );
        let t = c.text();
        for l in [
            "    gap-inner 5",
            "    gap-outer 20",
            "    border-active \"#33ccffee\" \"#00ff99ee\" angle=45",
            "    corner-radius 10",
            "    dim-inactive 0.2",
            "    shadow-color \"#1a1a1aee\"",
            "    shadow-y 5",
            "    blur-saturation 1.17",
            "    layout \"dwindle\"",
            "    curve \"quick\" x1=0.15 y1=0 x2=0.1 y2=1",
            "    animation \"window-open\" style=\"grow\" duration=700 curve=\"quick\" from=0.8",
            "    animation \"desktop\" style=\"none\"",
            "    focus \"hover\"",
            "    speed -0.5",
            "bind \"Super+Q\" action=\"run\" run=\"kitty --title \\\"a b\\\"\"",
            "bind \"Super+Shift+1\" action=\"move-to-desktop\" to=\"1\"",
            "bind \"Super+WheelDown\" action=\"desktop\" to=\"next\"",
            "bind \"Super+mouse:272\" action=\"drag-move\"",
            "bind \"XF86AudioRaiseVolume\" action=\"run\" run=\"wpctl up\" repeat=#true locked=#true",
            "bind \"Super+S\" action=\"hidden-desktop\" to=\"magic\"",
            "startup \"nextcloud --background\"",
            "environment \"XCURSOR_SIZE\" \"24\"",
            "screen \"DP-1\" {\n    mode \"2560x1440@144\"\n    position \"0,0\"\n    scale 1.25\n    rotation \"90\"\n    variable-refresh \"on\"\n}",
            "window-rule app=\"/^(pavucontrol)$/\" {\n    floating #true\n}",
            "window-rule app=\"/steam/\" {\n    desktop \"4\"\n    blur #false\n}",
            "panel-rule \"waybar\" {\n    blur #true\n}",
            "desktop-rule \"2\" {\n    screen \"DP-1\"\n    gap-outer 0\n}",
            "gesture \"swipe-left\" fingers=3 action=\"desktop\" to=\"next\"",
            "device \"my-mouse\" {\n    speed 0.3\n}",
        ] {
            assert!(t.contains(l), "missing: {l}\n--- in\n{t}\n--- notes {:?}", c.notes);
        }
        check(&iterum_components::load(), &t).unwrap();
        let notes: Vec<&str> = c.notes.iter().map(|(_, n)| n.as_str()).collect();
        assert!(notes.iter().any(|n| n.contains("waybar") && n.contains("built in")), "{notes:?}");
        assert!(notes.iter().any(|n| n.contains("gaps_out") && n.contains("20 is used")), "{notes:?}");
        assert!(notes.iter().any(|n| n.contains("xray")) && notes.iter().any(|n| n.contains("pseudo")), "{notes:?}");
        assert_eq!(notes.len(), 4, "{notes:?}");
    }

    #[test]
    fn nothing_breaks_out_of_a_text() {
        let c = converted(
            "bind = SUPER, Q, exec, echo \"}\\n\" action=\"log-out\nexec-once = a\" \"b\nwindowrule = match:title x\" {, float on\n",
        );
        let config = iterum_components::load();
        check(&config, &c.text()).unwrap();
        assert!(!c.text().contains("\nlog-out") && c.text().lines().filter(|l| l.starts_with("bind")).count() == 1, "{}", c.text());
    }

    #[test]
    fn colours_in_every_form() {
        for (a, b) in [
            ("rgba(33ccffee)", Some("#33ccffee")),
            ("rgb(33ccff)", Some("#33ccff")),
            ("0xee1a1a1a", Some("#1a1a1aee")),
            ("rgba(255, 0, 0, 0.5)", Some("#ff000080")),
            ("red", None),
            ("rgba(12)", None),
            ("0xzz", None),
        ] {
            assert_eq!(color(a).as_deref(), b, "{a}");
        }
    }
}
