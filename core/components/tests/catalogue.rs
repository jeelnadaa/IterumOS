// SPDX-License-Identifier: GPL-3.0-or-later
//! Checks that hold for every setting, now and later.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use iterum_components::{Action, Bind, Dock, Event, Keyboard, Shortcuts, Taskbar, Theme, TitleBar, all};
use iterum_config::{Config, Paths};
use iterum_schema::{Choice, Kind, Setting, Value, parse_color};

fn walk(settings: &'static [Setting], path: &str, visit: &mut dyn FnMut(&str, &'static Setting)) {
    for s in settings {
        let name = format!("{path}.{}", s.key);
        visit(&name, s);
        if let Kind::Records { settings, .. } = s.kind {
            walk(settings, &name, visit);
        }
    }
}

#[test]
fn every_setting_is_complete() {
    let mut count = 0;
    for info in all() {
        assert!(!info.group.is_empty(), "{} has no page in Settings", info.name);
        walk(&info.settings, info.name, &mut |name, s| {
            count += 1;
            // The name of an entry has no default: leaving it out is a mistake.
            if !(s.identity && s.positional) {
                assert_eq!(s.check(s.default.clone()).as_ref(), Ok(&s.default), "{name}: the default breaks its own rules");
            }
            assert!(s.help.ends_with('.'), "{name}: help should be a sentence: {:?}", s.help);
            assert!(!s.title.is_empty());
            if let Kind::Int { min, max, .. } = s.kind {
                assert!(min < max, "{name}");
                assert!(max < i64::from(u32::MAX) || s.key == "x" || s.key == "y", "{name}: a slider needs a range");
            }
            if let Kind::Float { min, max, step, .. } = s.kind {
                assert!((min < max && step > 0.0 && max < 1e6) || s.key == "amount", "{name}: a slider needs a range");
            }
        });
    }
    assert!(count > 350, "only {count} settings");
}

#[test]
fn names_are_unique() {
    let mut seen = BTreeSet::new();
    for info in all() {
        let names: Vec<&str> = if info.bare { info.settings.iter().map(|s| s.key).collect() } else { vec![info.name] };
        for n in names {
            assert!(seen.insert(n), "{n} is used twice at the top of a file");
        }
    }
    let actions: BTreeSet<_> = Action::ALL.iter().map(Choice::as_str).collect();
    assert_eq!(actions.len(), Action::ALL.len());
    assert!(!Event::ALL.is_empty());
}

fn themes() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes")
}

/// Every config example in the documents must work as written.
#[test]
fn the_examples_in_the_documents_work() {
    let root = themes().join("..");
    let mut count = 0;
    let mut folders = vec![root.clone()];
    while let Some(folder) = folders.pop() {
        for path in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() && !name.starts_with('.') && !["target", "node_modules", "out"].contains(&name.as_str()) {
                folders.push(path);
            } else if name.ends_with(".md") {
                let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
                for block in text.split("```kdl\n").skip(1).map(|b| b.split("```").next().unwrap()) {
                    count += 1;
                    // Answers for the installer look the same, but aren't settings.
                    if block.trim_start().starts_with("install {") {
                        let read = iterum_install::answers::read(block);
                        assert!(read.is_ok(), "{}: {read:?}", path.display());
                        continue;
                    }
                    // What an add-on says about itself isn't a setting either.
                    if let Some(name) = block.trim_start().strip_prefix("addon \"").and_then(|b| b.split('"').next()) {
                        let read = iterum_runtime::Manifest::parse(block, std::path::Path::new("/addons").join(name).as_path());
                        assert!(read.is_ok(), "{}: {read:?}", path.display());
                        continue;
                    }
                    let dir = std::env::temp_dir().join(format!("iterum-example-{}-{count}", std::process::id()));
                    std::fs::create_dir_all(dir.join("user")).unwrap();
                    std::fs::write(dir.join("user/x.kdl"), block).unwrap();
                    let c = Config::load(Paths { themes: vec![themes()], user: dir.join("user"), state: dir.join("state") }, all());
                    let problems: Vec<_> = c.problems().iter().map(ToString::to_string).collect();
                    assert!(problems.is_empty(), "{}: {problems:#?}", path.display());
                    std::fs::remove_dir_all(dir).unwrap();
                }
            }
        }
    }
    assert!(count >= 3, "found only {count} examples");
}

fn load(base: &str, look: &str) -> (Config, PathBuf) {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("iterum-themes-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("user")).unwrap();
    std::fs::write(dir.join("user/theme.kdl"), format!("theme {{\n    base \"{base}\"\n    look \"{look}\"\n}}\n")).unwrap();
    (Config::load(Paths { themes: vec![themes()], user: dir.join("user"), state: dir.join("state") }, all()), dir)
}

#[test]
fn every_theme_is_free_of_mistakes() {
    for base in ["iterum", "windows", "mac", "tiling"] {
        for look in ["", "light-pc"] {
            let (c, dir) = load(base, look);
            let problems: Vec<_> = c.problems().iter().map(ToString::to_string).collect();
            assert!(problems.is_empty(), "{base}: {problems:#?}");
            assert_eq!(c.get::<Theme>().base, base);
            for b in c.get::<Shortcuts>().binds {
                check_bind(base, &b);
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

/// A shortcut must give its action what it needs, and nothing it ignores.
fn check_bind(theme: &str, b: &Bind) {
    let what = format!("{theme}: {}", b.keys);
    assert_eq!(b.action == Action::Open, !b.app.is_empty(), "{what}");
    assert_eq!(b.action == Action::Run, !b.run.is_empty(), "{what}");
    let needs = b.action.to();
    if needs.is_empty() {
        assert!(b.to.is_empty(), "{what} has a \"to\" it doesn't use");
    }
    let free = ["name", "number", "keys", "1"].iter().any(|w| needs.contains(w));
    if !b.to.is_empty() && !free {
        assert!(
            needs.split(", ").any(|t| t == b.to) || b.to.contains('x') && needs.contains("800x600"),
            "{what}: {} is not one of {needs}",
            b.to
        );
    }
}

#[test]
fn themes_differ_where_people_expect_it() {
    let find = |c: &Config, action: Action| {
        c.get::<Shortcuts>().binds.into_iter().filter(|b| b.action == action).map(|b| b.keys).collect::<Vec<_>>()
    };
    let (win, d1) = load("windows", "");
    let (mac, d2) = load("mac", "");
    assert!(win.get::<Taskbar>().enabled && !win.get::<Dock>().enabled);
    assert!(!mac.get::<Taskbar>().enabled && mac.get::<Dock>().enabled);
    assert_eq!(win.get::<TitleBar>().buttons.last().unwrap().as_str(), "close");
    assert_eq!(mac.get::<TitleBar>().buttons.first().unwrap().as_str(), "close");
    assert_eq!(find(&win, Action::Close), ["Alt+F4"]);
    assert_eq!(find(&mac, Action::Close), ["Super+W"]);
    std::fs::remove_dir_all(d1).unwrap();
    std::fs::remove_dir_all(d2).unwrap();
}

/// SPEC section 4: Windows, macOS or IterumOS shortcuts work with any design.
#[test]
fn shortcuts_can_come_from_another_design() {
    let (mut c, dir) = load("windows", "");
    let (mac, d2) = load("mac", "");
    let theme = dir.join("user/theme.kdl");
    std::fs::write(&theme, "theme {\n    base \"windows\"\n    shortcuts \"mac\"\n}\n").unwrap();
    assert!(c.reload().contains(&"shortcuts"));
    assert_eq!(c.get::<Shortcuts>(), mac.get::<Shortcuts>());
    assert_eq!(c.get::<Keyboard>().cmd_key, mac.get::<Keyboard>().cmd_key);
    assert!(c.get::<Taskbar>().enabled && !c.get::<Dock>().enabled, "the rest stays as it was");
    // One of your own still counts.
    std::fs::write(&theme, "theme {\n    shortcuts \"mac\"\n}\nbind \"Super+W\" action=\"overview\"\n").unwrap();
    c.reload();
    let own = c.get::<Shortcuts>().binds.into_iter().find(|b| b.keys == "Super+W").unwrap();
    assert_eq!(own.action, Action::Overview);
    std::fs::write(&theme, "theme {\n    shortcuts \"nothing\"\n}\n").unwrap();
    c.reload();
    assert!(c.problems().iter().any(|p| p.to_string().contains("nothing")), "{:?}", c.problems());
    assert!(!c.get::<Shortcuts>().binds.is_empty(), "the shortcuts of the design are used until then");
    std::fs::remove_dir_all(dir).unwrap();
    std::fs::remove_dir_all(d2).unwrap();
}

#[test]
fn the_colours_in_the_defaults_are_colours() {
    for info in all() {
        for s in &info.settings {
            if let (Kind::Gradient, Value::Gradient(g)) = (s.kind, &s.default) {
                assert!(g.colors.iter().all(|c| parse_color(c).is_some()), "{}.{}", info.name, s.key);
            }
        }
    }
}
