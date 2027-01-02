// SPDX-License-Identifier: GPL-3.0-or-later
//! `iterumctl css`: the user's own CSS (SPEC section 5.10).

use std::path::Path;

use iterum_config::{Config, Layer, Origin};
use iterum_css::{names, settings};
use iterum_schema::{ComponentInfo, Value};
use serde_json::json;

use crate::settings::kind;

type Result = std::result::Result<(), String>;

pub fn run(args: &[&str], as_json: bool) -> Option<Result> {
    let mut config = iterum_components::load();
    Some(match args {
        [] => state(&config, as_json),
        ["check"] => check(&config, as_json),
        ["check", file] => check_file(&config, Path::new(file), as_json),
        ["names"] => list(&config, as_json),
        ["names", part] => inside(&config, part, as_json),
        ["of", part] => of(&config, part),
        ["on" | "off"] => {
            let on = args[0] == "on";
            config.set("theme", "css", Some(Value::Bool(on))).map_err(|e| e.to_string())
        }
        _ => return None,
    })
}

fn user(config: &Config) -> Option<&Layer> {
    config.sheets().iter().find(|l| l.origin == Origin::Css)
}

fn state(config: &Config, as_json: bool) -> Result {
    let on = config.get::<iterum_components::Theme>().css;
    let mut files: Vec<String> = vec![];
    for r in user(config).into_iter().flat_map(|l| &l.sheet.rules) {
        let f = r.file.display().to_string();
        if !files.contains(&f) {
            files.push(f);
        }
    }
    let bad = mistakes(config).len();
    if as_json {
        println!("{}", json!({ "on": on, "files": files, "mistakes": bad }));
        return Ok(());
    }
    if !on {
        println!("Your CSS is switched off. Turn it on with: iterumctl css on");
    } else if files.is_empty() {
        println!("You have no CSS yet. Write it in {}", config.paths().user.join("style.css").display());
    } else {
        println!("In use:");
        for f in files {
            println!("  {f}");
        }
    }
    if bad > 0 {
        println!("{bad} {} in it. See them with: iterumctl css check", if bad == 1 { "mistake is" } else { "mistakes are" });
    }
    Ok(())
}

fn mistakes(config: &Config) -> Vec<&iterum_config::Diagnostic> {
    config.problems().iter().filter(|p| p.file.extension().is_some_and(|e| e == "css")).collect()
}

fn said(problems: &[&iterum_config::Diagnostic], as_json: bool) -> Result {
    if as_json {
        println!("{}", serde_json::to_string_pretty(problems).map_err(|e| e.to_string())?);
    } else {
        problems.iter().for_each(|p| println!("{p}"));
    }
    match problems.len() {
        0 => {
            if !as_json {
                println!("No mistakes found.");
            }
            Ok(())
        }
        1 => Err("1 mistake found. Its line is left out, and the rest counts.".into()),
        n => Err(format!("{n} mistakes found. Their lines are left out, and the rest counts.")),
    }
}

fn check(config: &Config, as_json: bool) -> Result {
    if !config.get::<iterum_components::Theme>().css && !as_json {
        println!("Your CSS is switched off, so only files of the look were read.");
    }
    said(&mistakes(config), as_json)
}

/// A file that isn't in use, such as one that somebody sent.
fn check_file(config: &Config, file: &Path, as_json: bool) -> Result {
    let sheet = iterum_css::read(file).ok_or_else(|| format!("{} can't be read.", file.display()))?;
    let found = config.check_css(&sheet);
    said(&found.iter().collect::<Vec<_>>(), as_json)
}

fn list(config: &Config, as_json: bool) -> Result {
    let common: Vec<&names::Name> = names::all().filter(|n| n.inside.is_empty() && !names::is_part(n)).collect();
    if as_json {
        let all: Vec<_> = names::all()
            .map(|n| json!({ "name": n.name, "inside": n.inside.split_whitespace().collect::<Vec<_>>(), "settings": n.settings, "help": n.help }))
            .collect();
        let vars: Vec<_> = names::VARIABLES.iter().map(|(n, h)| json!({ "name": format!("--{n}"), "help": h })).collect();
        println!("{}", json!({ "names": all, "variables": vars }));
        return Ok(());
    }
    println!("Parts of the desktop. What is inside of one: iterumctl css names taskbar");
    for n in names::PARTS {
        println!("  {:<22} {}", n.name, n.help);
    }
    println!("\nIn every program");
    for n in common {
        println!("  {:<22} {}", n.name, n.help);
    }
    println!("\nWindows. app.NAME and window.NAME are those of one program.");
    println!("  {:<22} The frame of windows: border, border-radius, box-shadow, opacity, backdrop-filter.", "window");
    for (n, h) in names::STATES {
        println!("  {:<22} {h}", format!("window.{n}"));
    }
    println!("\nSettings only");
    for i in config.components().iter().filter(|i| names::of_settings(i.name).is_none() && i.name != "theme" && open(i).next().is_some()) {
        println!("  {:<22} {}", format!(".{}", i.name), i.help);
    }
    println!("\nVariables, for var(--NAME). Written in :root {{ }}, they change everything that uses them.");
    for (n, h) in names::VARIABLES {
        println!("  {:<22} {h}", format!("--{n}"));
    }
    Ok(())
}

fn open(info: &'static ComponentInfo) -> impl Iterator<Item = &'static iterum_schema::Setting> {
    info.settings.iter().filter(move |s| settings::is_open(info, s))
}

/// The name of a part with its dot, and its settings.
fn find(config: &Config, part: &str) -> std::result::Result<(String, Option<&'static ComponentInfo>), String> {
    let plain = part.trim_start_matches('.');
    let all = config.components();
    let info = |n: &str| all.iter().copied().find(|i| i.name == n);
    if plain == "window" || plain == "windows" {
        return Ok(("window".into(), info("windows")));
    }
    if plain == ":root" || plain == "theme" {
        return Ok((":root".into(), info("theme")));
    }
    let named = names::all().find(|n| n.inside.is_empty() && n.name.trim_start_matches('.') == plain);
    if let Some(n) = named {
        return Ok((n.name.into(), info(n.settings)));
    }
    if let Some(i) = info(plain) {
        return Ok((names::of_settings(plain).map_or(format!(".{plain}"), |n| n.name.into()), Some(i)));
    }
    let known = names::all().filter(|n| n.inside.is_empty()).map(|n| n.name.trim_start_matches('.')).chain(all.iter().map(|i| i.name));
    let hint = iterum_schema::closest(plain, known)
        .map_or_else(|| "See all with: iterumctl css names".into(), |k| format!("Did you mean \"{k}\"?"));
    Err(format!("There is nothing called \"{part}\". {hint}"))
}

fn inside(config: &Config, part: &str, as_json: bool) -> Result {
    let (name, info) = find(config, part)?;
    let within: Vec<&names::Name> = names::all().filter(|n| n.inside.split(' ').any(|i| i == name)).collect();
    if as_json {
        let all: Vec<_> = within.iter().map(|n| json!({ "name": n.name, "help": n.help })).collect();
        let set: Vec<_> = info
            .into_iter()
            .flat_map(open)
            .map(|s| json!({ "name": format!("--{}", s.key), "help": s.help, "accepts": kind(s) }))
            .collect();
        println!("{}", json!({ "name": name, "inside": all, "settings": set }));
        return Ok(());
    }
    if !within.is_empty() {
        println!("Inside of {name}");
        for n in &within {
            println!("  {:<22} {}", n.name, n.help);
        }
    }
    if let Some(i) = info {
        println!("{}Settings, as in {name} {{ --… }}", if within.is_empty() { "" } else { "\n" });
        for s in open(i) {
            println!("  {:<28} {}  ({})", format!("--{}", s.key), s.help, kind(s));
        }
    }
    if within.is_empty() && info.is_none() {
        println!("{name} has no parts and no settings. Its colours, sizes and distances can be written in {name} {{ }}.");
    }
    Ok(())
}

/// How a part is now, as CSS to begin with.
fn of(config: &Config, part: &str) -> Result {
    let (name, info) = find(config, part)?;
    let Some(info) = info else { return Err(format!("{name} has no settings. What is in it: iterumctl css names {part}")) };
    println!("{name} {{");
    for s in open(info) {
        let value = config.values(info.name).and_then(|v| v.get(s.key)).unwrap_or(&s.default);
        if let Some(t) = settings::text(s, value) {
            let mark = if config.origin(info.name, s.key) >= Origin::User { "  /* set by you */" } else { "" };
            println!("    --{}: {t};{mark}", s.key);
        }
    }
    println!("}}");
    Ok(())
}
