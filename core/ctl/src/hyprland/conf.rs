// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads `hyprland.conf`, the format up to version 0.54.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{Bind, Item, Line, Notes, Rule};

/// Files can name others, which can name others. A circle would never end.
const DEEPEST: usize = 8;

pub struct Reader {
    vars: BTreeMap<String, String>,
    mode: String,
    pub items: Vec<(Line, Item)>,
    pub notes: Notes,
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// Without the comment. `##` is a real `#`, but a line that begins with one is nothing but a comment.
fn clean(line: &str) -> String {
    if line.trim_start().starts_with('#') {
        return String::new();
    }
    let mut out = String::new();
    let mut c = line.chars().peekable();
    while let Some(x) = c.next() {
        if x != '#' {
            out.push(x);
        } else if c.peek() == Some(&'#') {
            c.next();
            out.push('#');
        } else {
            break;
        }
    }
    out.trim().to_string()
}

pub fn words(text: &str, n: usize) -> Vec<String> {
    text.splitn(n, ',').map(|w| w.trim().to_string()).collect()
}

impl Reader {
    pub fn new() -> Self {
        Self { vars: BTreeMap::new(), mode: String::new(), items: vec![], notes: vec![] }
    }

    fn fill(&self, text: &str) -> String {
        let mut out = text.to_string();
        // Longer names first: `$mod2` isn't `$mod` with a 2.
        let mut names: Vec<&String> = self.vars.keys().collect();
        names.sort_by_key(|n| std::cmp::Reverse(n.len()));
        for _ in 0..4 {
            for n in &names {
                out = out.replace(&format!("${n}"), &self.vars[*n]);
            }
            if !out.contains('$') {
                break;
            }
        }
        out
    }

    pub fn file(&mut self, path: &Path, depth: usize) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.text(&text, &name, path.parent().unwrap_or(Path::new(".")), depth);
        Ok(())
    }

    pub fn text(&mut self, text: &str, name: &str, folder: &Path, depth: usize) {
        let mut blocks: Vec<String> = Vec::new();
        // Lines of a block that is one thing, such as `device { … }`.
        let mut one: Vec<(String, String)> = Vec::new();
        for (n, raw) in text.lines().enumerate() {
            let at = Line { file: name.to_string(), number: n + 1 };
            let line = clean(raw);
            if line.is_empty() {
                continue;
            }
            if let Some(b) = line.strip_suffix('{') {
                blocks.push(b.trim().to_string());
                continue;
            }
            if line == "}" {
                let b = blocks.pop().unwrap_or_default();
                if blocks.is_empty() && matches!(b.as_str(), "device" | "monitorv2" | "windowrule" | "layerrule") {
                    let all = std::mem::take(&mut one);
                    self.block(at, &b, all);
                }
                continue;
            }
            let Some((key, value)) = line.split_once('=').map(|(k, v)| (k.trim(), v.trim())) else {
                self.notes.push((at, format!("not understood: {line}")));
                continue;
            };
            if let Some(var) = key.strip_prefix('$') {
                let v = self.fill(value);
                self.vars.insert(var.to_string(), v);
                continue;
            }
            let value = self.fill(value);
            if key == "source" {
                self.source(&at, &value, folder, depth);
            } else if blocks.first().is_some_and(|b| matches!(b.as_str(), "device" | "monitorv2" | "windowrule" | "layerrule")) {
                one.push((key.to_string(), value));
            } else if matches!(key, "bezier" | "animation") {
                // They stand inside `animations { }`, but don't have to.
                self.line(at, key, &value);
            } else {
                let whole = blocks.iter().map(String::as_str).chain([key]).collect::<Vec<_>>().join(":");
                self.line(at, &whole, &value);
            }
        }
    }

    fn source(&mut self, at: &Line, value: &str, folder: &Path, depth: usize) {
        let path = match value.strip_prefix("~/") {
            Some(r) => home().join(r),
            None => folder.join(value),
        };
        if value.contains('*') {
            let mut all: Vec<PathBuf> = path
                .parent()
                .and_then(|p| std::fs::read_dir(p).ok())
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "conf"))
                .collect();
            all.sort();
            for p in all {
                self.next_file(at, &p, depth);
            }
        } else {
            self.next_file(at, &path, depth);
        }
    }

    fn next_file(&mut self, at: &Line, path: &Path, depth: usize) {
        if depth >= DEEPEST {
            self.notes.push((at.clone(), "files that name each other in a circle".into()));
        } else if let Err(e) = self.file(path, depth + 1) {
            self.notes.push((at.clone(), e));
        }
    }

    fn block(&mut self, at: Line, kind: &str, all: Vec<(String, String)>) {
        let item = match kind {
            "device" => Item::Device(all),
            "monitorv2" => Item::Monitor(all.into_iter().map(|(k, v)| (if k == "output" { "name".into() } else { k }, v)).collect()),
            _ => {
                let mut r = Rule::default();
                for (k, v) in all.into_iter().filter(|(k, _)| k != "name") {
                    match k.strip_prefix("match:") {
                        Some(m) => r.matches.push((m.to_string(), v)),
                        None => r.effects.push((k, v)),
                    }
                }
                if kind == "windowrule" { Item::WindowRule(r) } else { Item::LayerRule(r) }
            }
        };
        self.items.push((at, item));
    }

    fn line(&mut self, at: Line, key: &str, value: &str) {
        let item = match key {
            "submap" => {
                self.mode = if value == "reset" { String::new() } else { value.to_string() };
                return;
            }
            "unbind" => {
                let w = words(value, 2);
                Item::Unbind(w.first().cloned().unwrap_or_default(), w.get(1).cloned().unwrap_or_default())
            }
            k if k.starts_with("bind") && k.len() <= 10 && !k.contains(':') => self.bind(&k[4..], value),
            "monitor" => Item::Monitor(monitor(value)),
            "env" | "envd" => {
                let w = words(value, 2);
                Item::Env(w[0].clone(), w.get(1).cloned().unwrap_or_default())
            }
            "exec-once" | "execr-once" => Item::Start(value.to_string()),
            "exec" | "execr" => {
                self.notes.push((at.clone(), "runs at the start only, and not again when a file changes".into()));
                Item::Start(value.to_string())
            }
            "exec-shutdown" => {
                self.notes.push((at, format!("a command at the end isn't possible: {value}")));
                return;
            }
            "bezier" => {
                let w = words(value, 5);
                Item::Curve(w[0].clone(), w[1..].iter().filter_map(|n| n.parse().ok()).collect())
            }
            "animation" => {
                let w = words(value, 5);
                let get = |i: usize| w.get(i).cloned().unwrap_or_default();
                Item::Animation { name: get(0), on: get(1) != "0", speed: get(2).parse().unwrap_or(8.0), curve: get(3), style: get(4) }
            }
            "workspace" => {
                let w = words(value, 64);
                Item::Workspace(
                    w[0].clone(),
                    w[1..].iter().filter_map(|r| r.split_once(':')).map(|(k, v)| (k.trim().into(), v.trim().into())).collect(),
                )
            }
            "windowrule" | "windowrulev2" | "layerrule" => {
                let r = rule(value, key == "layerrule");
                if key == "layerrule" { Item::LayerRule(r) } else { Item::WindowRule(r) }
            }
            "gesture" => {
                let w = words(value, 4);
                let get = |i: usize| w.get(i).cloned().unwrap_or_default();
                Item::Gesture { fingers: get(0).parse().unwrap_or(3), direction: get(1), action: get(2), arg: get(3) }
            }
            "permission" | "plugin" => {
                self.notes.push((at, format!("not needed here: {key} = {value}")));
                return;
            }
            _ => Item::Set(key.to_string(), value.to_string()),
        };
        self.items.push((at, item));
    }

    fn bind(&self, flags: &str, value: &str) -> Item {
        // With a description there is one more part.
        let described = flags.contains('d');
        let w = words(value, if described { 5 } else { 4 });
        let get = |i: usize| w.get(i).cloned().unwrap_or_default();
        let (what, arg) = if described { (get(3), get(4)) } else { (get(2), get(3)) };
        let has = |f: char| flags.contains(f);
        Item::Bind(Bind {
            modifiers: get(0),
            key: get(1),
            what: if has('m') { format!("mouse:{what}") } else { what },
            arg,
            mode: self.mode.clone(),
            release: has('r'),
            long: has('o'),
            repeat: has('e'),
            locked: has('l'),
            pass: has('n'),
        })
    }
}

/// `DP-1, 1920x1080@144, 0x0, 1, transform, 1`
pub fn monitor(value: &str) -> Vec<(String, String)> {
    let w = words(value, 64);
    let mut out = vec![("name".to_string(), w[0].clone())];
    let mut rest = w[1..].iter();
    if w.get(1).is_some_and(|m| m == "disable") {
        out.push(("disabled".into(), "true".into()));
        return out;
    }
    if w.get(1).is_some_and(|m| m == "addreserved") {
        for (n, v) in ["reserve-top", "reserve-bottom", "reserve-left", "reserve-right"].iter().zip(&w[2..]) {
            out.push(((*n).into(), v.clone()));
        }
        return out;
    }
    for n in ["mode", "position", "scale"] {
        if let Some(v) = rest.next() {
            out.push((n.into(), v.clone()));
        }
    }
    while let (Some(k), Some(v)) = (rest.next(), rest.next()) {
        out.push((k.clone(), v.clone()));
    }
    out
}

/// Three ways to write a rule, from oldest to newest:
/// `float, ^(kitty)$`, `float, class:^(kitty)$, title:^(x)$`, `match:class kitty, float on`.
fn rule(value: &str, layer: bool) -> Rule {
    let mut r = Rule::default();
    let parts = words(value, 64);
    let known = [
        "class",
        "title",
        "initialClass",
        "initialTitle",
        "xwayland",
        "floating",
        "fullscreen",
        "pinned",
        "focus",
        "workspace",
        "onworkspace",
        "tag",
        "namespace",
        "group",
        "content",
    ];
    let newest = parts.iter().any(|p| p.starts_with("match:"));
    for (i, p) in parts.iter().enumerate() {
        if let Some(m) = p.strip_prefix("match:") {
            let (k, v) = m.split_once(' ').unwrap_or((m, "1"));
            r.matches.push((k.trim().into(), v.trim().into()));
        } else if let Some((k, v)) = p.split_once(':').filter(|(k, _)| known.contains(k) && !newest) {
            r.matches.push((k.into(), v.into()));
        } else if i > 0 && !newest && r.matches.is_empty() && i + 1 == parts.len() {
            r.matches.push((if layer { "namespace" } else { "class" }.into(), p.clone()));
        } else {
            let (k, v) = p.split_once(' ').unwrap_or((p, ""));
            r.effects.push((k.into(), v.trim().into()));
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Reader {
        let mut r = Reader::new();
        r.text(text, "test.conf", Path::new("."), 0);
        r
    }

    #[test]
    fn blocks_variables_and_comments() {
        let r = read(
            "$mod = SUPER\n$mod2 = $mod SHIFT # both\ngeneral { \n  gaps_in = 5 # five\n  col.active_border = rgba(33ccffee) 45deg\n}\ndecoration {\n blur {\n  size = 3\n }\n}\nbind = $mod2, Q, exec, echo ##1 $HOME\nmisc:vfr = true\n##### a frame #####\nnonsense\n",
        );
        let set = |i: usize| match &r.items[i].1 {
            Item::Set(k, v) => (k.clone(), v.clone()),
            o => panic!("{o:?}"),
        };
        assert_eq!(set(0), ("general:gaps_in".into(), "5".into()));
        assert_eq!(set(2), ("decoration:blur:size".into(), "3".into()));
        let Item::Bind(b) = &r.items[3].1 else { panic!() };
        assert_eq!((b.modifiers.as_str(), b.key.as_str(), b.arg.as_str()), ("SUPER SHIFT", "Q", "echo #1 $HOME"));
        assert_eq!(set(4).0, "misc:vfr");
        assert_eq!((r.notes.len(), r.notes[0].0.number), (1, 15));
    }

    #[test]
    fn every_way_to_write_a_rule() {
        let one = |t: &str| rule(t, false);
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(one("float, ^(kitty)$"), Rule { matches: vec![pair("class", "^(kitty)$")], effects: vec![pair("float", "")] });
        assert_eq!(
            one("size 800 600, class:a, title:b"),
            Rule { matches: vec![pair("class", "a"), pair("title", "b")], effects: vec![pair("size", "800 600")] }
        );
        assert_eq!(
            one("match:class a|b, float on, opacity 0.8 0.7"),
            Rule { matches: vec![pair("class", "a|b")], effects: vec![pair("float", "on"), pair("opacity", "0.8 0.7")] }
        );
    }

    #[test]
    fn modes_and_flags() {
        let r = read(
            "submap = resize\nbindel = , XF86AudioRaiseVolume, exec, up\nbindm = SUPER, mouse:272, movewindow\nbindd = SUPER, H, Say hello, exec, notify-send a, b\nsubmap = reset\nbindr = SUPER, SUPER_L, exec, menu\n",
        );
        let b = |i: usize| match &r.items[i].1 {
            Item::Bind(b) => b.clone(),
            o => panic!("{o:?}"),
        };
        assert!(b(0).repeat && b(0).locked && b(0).mode == "resize" && b(0).modifiers.is_empty());
        assert_eq!(b(1).what, "mouse:movewindow");
        assert_eq!((b(2).what.as_str(), b(2).arg.as_str()), ("exec", "notify-send a, b"));
        assert!(b(3).release && b(3).mode.is_empty());
    }

    #[test]
    fn a_circle_of_files_ends() {
        let t = std::env::temp_dir().join(format!("iterum-hypr-{}", std::process::id()));
        std::fs::create_dir_all(&t).unwrap();
        std::fs::write(t.join("a.conf"), "source = b.conf\ngeneral:gaps_in = 1\n").unwrap();
        std::fs::write(t.join("b.conf"), "source = a.conf\n").unwrap();
        let mut r = Reader::new();
        r.file(&t.join("a.conf"), 0).unwrap();
        assert!(r.notes.iter().any(|(_, n)| n.contains("circle")) && !r.items.is_empty());
        assert!(r.file(&t.join("none.conf"), 0).is_err());
        std::fs::remove_dir_all(t).unwrap();
    }
}
