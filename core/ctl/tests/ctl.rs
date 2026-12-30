// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs the real `iterumctl` against a config folder of its own.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let dir = env::temp_dir().join(format!("iterumctl-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("data/iterum")).unwrap();
        copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes"), &dir.join("data/iterum/themes"));
        Self(dir)
    }
    fn run(&self, args: &[&str]) -> (bool, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_iterumctl"))
            .args(args)
            .env("HOME", &self.0)
            .env("XDG_CONFIG_HOME", self.0.join("config"))
            .env("XDG_STATE_HOME", self.0.join("state"))
            .env("XDG_DATA_HOME", self.0.join("data"))
            .env("XDG_DATA_DIRS", self.0.join("none"))
            .output()
            .unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap() + &String::from_utf8(out.stderr).unwrap())
    }
    fn ok(&self, args: &[&str]) -> String {
        let (ok, text) = self.run(args);
        assert!(ok, "{args:?}: {text}");
        text
    }
    fn fails(&self, args: &[&str]) -> String {
        let (ok, text) = self.run(args);
        assert!(!ok, "{args:?} should fail: {text}");
        text
    }
    fn file(&self, name: &str) -> String {
        fs::read_to_string(self.0.join("config/iterum").join(name)).unwrap_or_default()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        if e.path().is_dir() {
            copy(&e.path(), &to.join(e.file_name()))
        } else {
            fs::copy(e.path(), to.join(e.file_name())).map(drop).unwrap()
        }
    }
}

#[test]
fn settings_can_be_read_changed_and_undone() {
    let h = Home::new("set");
    assert!(h.ok(&["get", "taskbar.position"]).contains("position \"bottom\"\n(built-in default)"));
    h.ok(&["set", "taskbar.position", "top"]);
    h.ok(&["set", "taskbar.labels", "on"]);
    h.ok(&["set", "windows.border-active", "#F2B01E", "#C27A00", "angle=45"]);
    h.ok(&["set", "taskbar.item", "start", "clock"]);
    assert_eq!(h.file("taskbar.kdl"), "taskbar {\n    position \"top\"\n    labels #true\n    item \"start\"\n    item \"clock\"\n}\n");
    assert!(h.ok(&["get", "taskbar.position"]).contains("set by you"));
    assert_eq!(h.ok(&["get", "taskbar.item", "--json"]).trim(), "[\"start\",\"clock\"]");
    assert!(h.ok(&["undo"]).contains("Taskbar: Item"));
    assert!(h.ok(&["redo"]).contains("Taskbar: Item"));
    assert!(h.ok(&["history"]).lines().count() == 4);
    h.ok(&["reset", "taskbar"]);
    assert_eq!(h.file("taskbar.kdl"), "taskbar {\n}\n");
}

#[test]
fn shortcuts_can_be_added_and_removed() {
    let h = Home::new("bind");
    h.ok(&["add", "shortcuts.bind", "\"super+t\" action=\"open\" app=\"foot\""]);
    h.ok(&["add", "shortcuts.bind", "bind \"Super+E\" action=\"search\""]);
    h.ok(&["remove", "shortcuts.bind", "super+l"]);
    assert_eq!(
        h.file("shortcuts.kdl"),
        "bind \"Super+T\" action=\"open\" app=\"foot\"\nbind \"Super+E\" action=\"search\"\nbind \"Super+L\"\n"
    );
    assert!(h.fails(&["remove", "shortcuts.bind", "Super+F9"]).contains("isn't in"));
    assert!(h.fails(&["add", "shortcuts.bind", "\"Super+T\" acton=\"x\""]).contains("Did you mean \"action\"?"));
}

#[test]
fn themes_switch() {
    let h = Home::new("theme");
    assert_eq!(h.ok(&["theme"]).trim(), "windows");
    h.ok(&["theme", "mac"]);
    assert_eq!(h.ok(&["get", "dock.enabled", "--json"]).trim(), "true");
    assert!(h.fails(&["theme", "nope"]).contains("light-pc, mac, tiling, windows"));
}

#[test]
fn mistakes_are_explained() {
    let h = Home::new("wrong");
    assert!(h.fails(&["set", "taskbar.hieght", "4"]).contains("Did you mean \"height\"?"));
    assert!(h.fails(&["set", "taskbr.height", "4"]).contains("Did you mean \"taskbar\"?"));
    assert!(h.fails(&["set", "taskbar.height", "4000"]).contains("24 to 96"));
    assert!(h.fails(&["get", "taskbr"]).contains("Did you mean"));
    assert!(h.fails(&["dance"]).contains("no command"));
    assert!(h.fails(&["set", "taskbar.height"]).contains("needs something"));
    assert!(h.ok(&["check"]).contains("No mistakes"));
    fs::create_dir_all(h.0.join("config/iterum")).unwrap();
    fs::write(h.0.join("config/iterum/x.kdl"), "taskbar { height 48px; }").unwrap();
    assert!(h.fails(&["check"]).contains("Write only the number: 48"));
}

#[test]
fn everything_has_help() {
    let h = Home::new("help");
    let all: serde_json::Value = serde_json::from_str(&h.ok(&["list", "--json"])).unwrap();
    for part in all.as_array().unwrap() {
        let name = part["name"].as_str().unwrap();
        assert!(h.ok(&["help", name]).contains(part["help"].as_str().unwrap()));
        for s in part["settings"].as_array().unwrap().iter().take(3) {
            let key = s["key"].as_str().unwrap();
            assert!(h.ok(&["help", &format!("{name}.{key}")]).contains("Accepts: "), "{name}.{key}");
        }
    }
}
