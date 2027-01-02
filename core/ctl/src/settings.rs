// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands that read and change settings.

use iterum_config::{Change, Config, Origin, Scope, parse_value, snippet};
use iterum_schema::{ComponentInfo, Kind, Setting, Value};
use serde_json::json;

type Result = std::result::Result<(), String>;

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn split(target: &str) -> std::result::Result<(&str, &str), String> {
    target.split_once('.').ok_or_else(|| format!("Write it as PART.SETTING, such as {target}.position"))
}

fn part(config: &Config, name: &str) -> std::result::Result<&'static ComponentInfo, String> {
    config.components().iter().copied().find(|i| i.name == name).ok_or_else(|| {
        // Reuses the suggestion for a wrong name.
        config.find(name, "").err().map_or_else(String::new, text)
    })
}

fn origin(o: Origin) -> &'static str {
    match o {
        Origin::Default => "built-in default",
        Origin::Theme => "from the theme",
        Origin::Look => "from the look",
        Origin::User => "set by you",
        Origin::Design => "set by you for this design",
        Origin::App => "set by you for this program",
        Origin::Css => "set in your CSS",
        Origin::Preview => "only tried out",
    }
}

/// Where a value comes from, and the line when it is in a style.
fn whence(config: &Config, name: &str, key: &str) -> String {
    let from = origin(config.origin(name, key));
    match config.css_place(name, key) {
        Some((file, line)) => format!("{from}, {}:{line}", file.display()),
        None => from.into(),
    }
}

/// The lines for one setting without the surrounding `part { }`.
fn lines(info: &'static ComponentInfo, s: &Setting, v: &Value) -> String {
    let bare = ComponentInfo { bare: true, ..info.clone() };
    snippet(&bare, s, v).trim_end().to_string()
}

pub fn kind(s: &Setting) -> String {
    match s.kind {
        Kind::Bool => "#true or #false".into(),
        Kind::Int { min, max, unit, .. } => format!("{min} to {max} {unit}").trim_end().into(),
        Kind::Float { min, max, unit, .. } => format!("{min} to {max} {unit}").trim_end().into(),
        Kind::Choice(c) => c.iter().map(|c| c.value).collect::<Vec<_>>().join(", "),
        Kind::Gradient => "one to four colours, and angle=".into(),
        Kind::Text { kind, .. } => match kind {
            iterum_schema::TextKind::Color => "a colour such as \"#F2B01E\"".into(),
            iterum_schema::TextKind::Keys => "keys such as \"Super+E\"".into(),
            iterum_schema::TextKind::App => "a program".into(),
            iterum_schema::TextKind::Path => "a file".into(),
            iterum_schema::TextKind::Command => "a command".into(),
            iterum_schema::TextKind::Font => "a font".into(),
            iterum_schema::TextKind::Plain => "text".into(),
        },
        Kind::List { choices, .. } if !choices.is_empty() => {
            format!("a list of: {}", choices.iter().map(|c| c.value).collect::<Vec<_>>().join(", "))
        }
        Kind::List { .. } => "a list".into(),
        Kind::Records { .. } => "a list of entries".into(),
    }
}

/// `None` when the command isn't about settings.
pub fn run(command: &str, args: &[&str], as_json: bool) -> Option<Result> {
    let mut config = iterum_components::load();
    // `--app NAME` and `--design NAME` can stand anywhere after the command.
    let mut args = args.to_vec();
    let mut scope = Scope::Everything;
    if ["list", "get", "set", "add", "remove", "reset"].contains(&command) {
        while let Some(i) = args.iter().position(|a| ["--app", "--design"].contains(a)) {
            let flag = args.remove(i);
            if i >= args.len() {
                return Some(Err(format!(
                    "{flag} needs a name after it, such as {flag} {}",
                    if flag == "--app" { "firefox" } else { "mac" }
                )));
            }
            let name = args.remove(i).to_string();
            scope = if flag == "--app" { Scope::App(name) } else { Scope::Design(name) };
        }
        if let Scope::Design(d) = &scope
            && !config.themes().contains(d)
        {
            return Some(Err(format!("There is no design \"{d}\". There are: {}", config.themes().join(", "))));
        }
        if scope != Scope::Everything {
            config.set_scope(scope);
        }
    }
    let args = args.as_slice();
    Some(match (command, args) {
        ("apps", []) => {
            for a in config.apps() {
                println!("{a}");
            }
            Ok(())
        }
        ("list", []) => list(&config, as_json),
        ("list", [name]) => part(&config, name).map(|info| list_part(&config, info, as_json)),
        ("get", [target]) => get(&config, target, as_json),
        ("set", [target, values @ ..]) if !values.is_empty() => set(&mut config, target, values),
        ("add", [target, value]) => add(&mut config, target, value),
        ("remove", [target, value]) => remove(&mut config, target, value),
        ("reset", [target]) => reset(&mut config, target),
        ("theme", []) => {
            println!("{}", config.get::<iterum_components::Theme>().base);
            Ok(())
        }
        ("theme", [name]) => theme(&mut config, name),
        ("looks", []) => looks(&config, as_json),
        ("looks", ["keep", name]) => {
            config.keep_look(name).map(|_| println!("Kept. Come back to it with: iterumctl looks use \"{name}\"")).map_err(text)
        }
        ("looks", ["use", name]) => config.use_look(name).map_err(text),
        ("looks", ["next"]) => match config.next_look() {
            Some(n) => config.use_look(&n).map(|()| println!("{n}")).map_err(text),
            None => Err("You have kept no look yet. Keep this one with: iterumctl looks keep NAME".into()),
        },
        ("looks", ["forget", name]) => config.forget_look(name).map_err(text),
        ("undo", []) => config.undo().map(|t| println!("Undone: {t}")).map_err(text),
        ("redo", []) => config.redo().map(|t| println!("Done again: {t}")).map_err(text),
        ("history", []) => history(&config, as_json),
        ("check", []) => check(&config, as_json),
        ("help", [target]) => help(&config, target),
        ("looks" | "list" | "get" | "set" | "add" | "remove" | "reset" | "theme" | "undo" | "redo" | "history" | "check" | "help", _) => {
            Err(format!("\"{command}\" needs something else after it. See: iterumctl help"))
        }
        _ => return None,
    })
}

fn list(config: &Config, as_json: bool) -> Result {
    if as_json {
        println!("{}", serde_json::to_string_pretty(&schema(config)).map_err(text)?);
        return Ok(());
    }
    let mut group = "";
    for info in config.components() {
        if info.group != group {
            group = info.group;
            println!("{group}");
        }
        println!("  {:<16} {}", info.name, info.help);
    }
    Ok(())
}

fn describe(s: &'static Setting) -> serde_json::Value {
    let fields = if let Kind::Records { settings, .. } = s.kind { settings.iter().map(describe).collect() } else { vec![] };
    let options = if let Kind::Choice(all) | Kind::List { choices: all, .. } = s.kind {
        all.iter().map(|o| json!({ "value": o.value, "title": o.title, "help": o.help })).collect()
    } else {
        vec![]
    };
    json!({ "key": s.key, "title": s.title, "help": s.help, "accepts": kind(s), "options": options, "default": s.default, "advanced": s.advanced, "optional": s.optional, "fields": fields })
}

fn schema(config: &Config) -> serde_json::Value {
    let part = |i: &&'static ComponentInfo| json!({ "name": i.name, "title": i.title, "help": i.help, "group": i.group, "file": format!("{}.kdl", i.file), "settings": i.settings.iter().map(describe).collect::<Vec<_>>() });
    config.components().iter().map(part).collect()
}

fn list_part(config: &Config, info: &'static ComponentInfo, as_json: bool) {
    let values = config.values(info.name).cloned().unwrap_or_default();
    if as_json {
        println!("{}", json!(values));
        return;
    }
    for s in &info.settings {
        let mark = if config.origin(info.name, s.key) >= Origin::User { "*" } else { " " };
        let shown = lines(info, s, &values[s.key]);
        let first = shown.lines().next().unwrap_or(s.key);
        let more = shown.lines().count();
        println!("{mark} {first}{}", if more > 1 { format!("   (and {} more)", more - 1) } else { String::new() });
    }
    println!("\n* set by you. Explain one with: iterumctl help {}.SETTING", info.name);
}

fn get(config: &Config, target: &str, as_json: bool) -> Result {
    let Some((name, key)) = target.split_once('.') else {
        return part(config, target).map(|i| list_part(config, i, as_json));
    };
    let (info, s) = config.find(name, key).map_err(text)?;
    let value = &config.values(name).ok_or("missing")?[s.key];
    if as_json {
        println!("{}", json!(value));
    } else {
        println!("{}", lines(info, s, value));
        eprintln!("({})", whence(config, name, key));
    }
    Ok(())
}

fn set(config: &mut Config, target: &str, values: &[&str]) -> Result {
    let (name, key) = split(target)?;
    let (_, s) = config.find(name, key).map_err(text)?;
    let value = parse_value(s, values).map_err(text)?;
    config.set(name, key, Some(value)).map_err(text)?;
    if let Some((file, line)) = config.css_place(name, key) {
        eprintln!("It is saved, but your CSS says something else, and that counts: {}:{line}", file.display());
    }
    Ok(())
}

fn add(config: &mut Config, target: &str, value: &str) -> Result {
    let (name, key) = split(target)?;
    let (_, s) = config.find(name, key).map_err(text)?;
    let new = parse_value(s, &[value]).map_err(text)?;
    let mut now = config.values(name).ok_or("missing")?[s.key].clone();
    match (&mut now, new) {
        (Value::List(l), Value::List(n)) => l.extend(n),
        (Value::Records(l), Value::Records(n)) => {
            // A shortcut for keys that are in use replaces the old one.
            let Kind::Records { settings, .. } = s.kind else { return Err("not a list".into()) };
            let has_identity = settings.iter().any(|s| s.identity);
            for r in n {
                let same = |o: &iterum_schema::Record| {
                    settings.iter().filter(|s| s.identity).all(|s| o.get(s.key).unwrap_or(&s.default) == r.get(s.key).unwrap_or(&s.default))
                };
                l.retain(|o| !(has_identity && same(o)));
                l.push(r);
            }
        }
        _ => return Err(format!("\"{key}\" isn't a list. Use: iterumctl set {target} VALUE")),
    }
    config.set(name, key, Some(now)).map_err(text)
}

fn remove(config: &mut Config, target: &str, value: &str) -> Result {
    let (name, key) = split(target)?;
    let (_, s) = config.find(name, key).map_err(text)?;
    let mut now = config.values(name).ok_or("missing")?[s.key].clone();
    let before = match (&mut now, s.kind) {
        (Value::List(l), _) => {
            let n = l.len();
            if let Some(i) = l.iter().position(|v| v == value) {
                l.remove(i);
            }
            n - l.len()
        }
        (Value::Records(l), Kind::Records { settings, .. }) => {
            let n = l.len();
            // Matches the first setting, such as the keys, or the number in the list.
            let first = settings.iter().find(|s| s.positional);
            let wanted = first.and_then(|s| s.check(Value::Text(value.into())).ok());
            match (first, wanted, value.parse::<usize>()) {
                (Some(f), Some(w), _) => l.retain(|r| r.get(f.key) != Some(&w)),
                (None, _, Ok(i)) if (1..=l.len()).contains(&i) => {
                    l.remove(i - 1);
                }
                _ => {}
            }
            n - l.len()
        }
        _ => return Err(format!("\"{key}\" isn't a list. Use: iterumctl reset {target}")),
    };
    if before == 0 {
        return Err(format!("\"{value}\" isn't in {target}. See: iterumctl get {target}"));
    }
    config.set(name, key, Some(now)).map_err(text)
}

fn reset(config: &mut Config, target: &str) -> Result {
    let (name, key) = target.split_once('.').map_or((target, None), |(n, k)| (n, Some(k)));
    let info = part(config, name)?;
    let keys: Vec<&str> = key.map_or_else(|| info.settings.iter().map(|s| s.key).collect(), |k| vec![k]);
    let changes: Vec<Change> = keys.iter().map(|k| Change { component: name.into(), key: (*k).into(), value: None }).collect();
    config.apply(&format!("{}: back to the theme", info.title), &changes).map_err(text)
}

fn theme(config: &mut Config, name: &str) -> Result {
    let all = config.themes();
    if !all.iter().any(|t| t == name) {
        return Err(format!("There is no desktop style \"{name}\". Installed: {}.", all.join(", ")));
    }
    config.set("theme", "base", Some(Value::Text(name.into()))).map_err(text)?;
    let set = iterum_components::keys::set_in_use(&config.get::<iterum_components::Theme>()).to_string();
    if set != name {
        println!("Your shortcuts stay those of \"{set}\". Those of this style: iterumctl shortcuts preset {name}");
    }
    Ok(())
}

fn looks(config: &Config, as_json: bool) -> Result {
    let all = config.looks();
    if as_json {
        println!("{}", json!(all.iter().map(|(n, p)| json!({ "name": n, "picture": p })).collect::<Vec<_>>()));
        return Ok(());
    }
    if all.is_empty() {
        println!("You have kept no look yet. Keep this one with: iterumctl looks keep NAME");
    }
    for (n, _) in all {
        println!("{n}");
    }
    Ok(())
}

fn history(config: &Config, as_json: bool) -> Result {
    let all = config.history();
    if as_json {
        println!("{}", serde_json::to_string_pretty(&all).map_err(text)?);
        return Ok(());
    }
    if all.is_empty() {
        println!("No changes yet.");
    }
    for e in all.iter().rev() {
        println!("{}{}", e.title, if e.undone { "   (undone)" } else { "" });
    }
    Ok(())
}

fn check(config: &Config, as_json: bool) -> Result {
    let problems = config.problems();
    if as_json {
        println!("{}", serde_json::to_string_pretty(problems).map_err(text)?);
    } else {
        for p in problems {
            println!("{p}");
        }
    }
    match problems.len() {
        0 => {
            if !as_json {
                println!("No mistakes found.");
            }
            Ok(())
        }
        n => Err(format!("{n} {} found. The last working values are in use.", if n == 1 { "mistake" } else { "mistakes" })),
    }
}

fn help(config: &Config, target: &str) -> Result {
    let Some((name, key)) = target.split_once('.') else {
        let info = part(config, target)?;
        println!("{}\n{}\n\nFile: ~/.config/iterum/{}.kdl\n", info.title, info.help, info.file);
        for s in &info.settings {
            println!("  {:<22} {}", s.key, s.help);
        }
        return Ok(());
    };
    let (info, s) = config.find(name, key).map_err(text)?;
    println!("{}: {}\n{}\n", info.title, s.title, s.help);
    println!("Accepts: {}", kind(s));
    if let Kind::Choice(choices) | Kind::List { choices, .. } = s.kind {
        for c in choices {
            println!("  {:<18} {}", c.value, c.help);
        }
    }
    if let Kind::Records { settings, .. } = s.kind {
        for f in settings {
            println!("  {:<22} {}  ({})", f.key, f.help, kind(f));
        }
    }
    let now = config.values(name).ok_or("missing")?[s.key].clone();
    println!("\nIn ~/.config/iterum/{}.kdl:\n", info.file);
    let example = snippet(info, s, &now);
    for l in example.lines().take(12) {
        println!("  {l}");
    }
    println!("\n({})", whence(config, name, key));
    Ok(())
}
