// SPDX-License-Identifier: GPL-3.0-or-later
//! Layers, edits that leave the file alone, undo, and what happens with mistakes.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use iterum_config::{Change, Config, Error, Origin, Paths, Scope};
use iterum_schema::{Choice, Component, Gradient, Record, Value};

#[derive(Choice, Clone, Copy, Debug, PartialEq)]
enum Side {
    /// Bottom.
    Bottom,
    /// Top.
    Top,
}

/// The bar.
#[derive(Component, Clone, Debug, PartialEq)]
struct Taskbar {
    /// Where it is.
    #[setting(default = Side::Bottom)]
    position: Side,
    /// How high.
    #[setting(default = 48u32, range = 24..=96, unit = "px")]
    height: u32,
    /// See-through.
    #[setting(default = 0.9, range = 0.0..=1.0)]
    opacity: f64,
    /// Label.
    #[setting(default = "Start")]
    label: String,
    /// Frame.
    #[setting(default = "#F2B01E")]
    border: Gradient,
    /// Parts.
    #[setting(node = "item", default = vec!["start".to_string(), "clock".to_string()])]
    items: Vec<String>,
}

/// One shortcut.
#[derive(Component, Clone, Debug, PartialEq)]
struct Bind {
    /// Keys.
    #[setting(positional, identity, kind = "Keys")]
    keys: String,
    /// Mode.
    #[setting(identity)]
    mode: Option<String>,
    /// What happens.
    action: String,
    /// With what.
    app: Option<String>,
    /// Long text on its own line.
    #[setting(child)]
    note: Option<String>,
}

/// All shortcuts.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(bare)]
struct Shortcuts {
    /// Shortcut.
    #[setting(node = "bind", records, merge)]
    binds: Vec<Bind>,
}

/// Theme.
#[derive(Component, Clone, Debug, PartialEq)]
struct Theme {
    /// Base.
    #[setting(default = "windows")]
    base: String,
    /// Look.
    look: String,
    /// Light or dark.
    #[setting(default = "dark")]
    scheme: String,
    /// The user's CSS.
    #[setting(default = true)]
    css: bool,
}

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("iterum-config-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&dir);
        for d in ["user", "state", "themes/windows", "themes/mac"] {
            fs::create_dir_all(dir.join(d)).unwrap();
        }
        let s = Self(dir);
        s.put(
            "themes/windows/all.kdl",
            "taskbar { height 40; }\nbind \"Super+E\" action=\"open\" app=\"files\"\nbind \"Super+L\" action=\"lock\"\n",
        );
        s.put("themes/mac/all.kdl", "taskbar { position \"top\"; }\n");
        s
    }
    fn paths(&self) -> Paths {
        Paths { themes: vec![self.0.join("themes")], user: self.0.join("user"), state: self.0.join("state") }
    }
    fn put(&self, name: &str, text: &str) {
        fs::write(self.0.join(name), text).unwrap();
    }
    fn user(&self, name: &str) -> String {
        fs::read_to_string(self.0.join("user").join(name)).unwrap_or_default()
    }
    fn load(&self) -> Config {
        Config::load(self.paths(), vec![Taskbar::info(), Shortcuts::info(), Theme::info()])
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(s: &str) -> Value {
    Value::Text(s.into())
}

#[test]
fn the_narrowest_choice_wins() {
    let s = Sandbox::new();
    let mut c = s.load();
    c.set("taskbar", "label", Some(text("all"))).unwrap();
    c.set_scope(Scope::Design("windows".into()));
    c.set("taskbar", "label", Some(text("windows"))).unwrap();
    c.set_scope(Scope::App("org.a.B".into()));
    assert_eq!(c.get::<Taskbar>().label, "windows", "what isn't chosen comes from the next wider one");
    assert_eq!(c.origin("taskbar", "label"), Origin::Design);
    c.set("taskbar", "label", Some(text("b"))).unwrap();
    assert_eq!((c.get::<Taskbar>().label.as_str(), c.origin("taskbar", "label")), ("b", Origin::App));
    assert_eq!(s.user("apps/org.a.B.kdl"), "taskbar {\n    label \"b\"\n}\n");
    assert_eq!(s.user("taskbar.kdl"), "taskbar {\n    label \"all\"\n}\n", "the others stay as they were");
    assert_eq!(c.apps(), ["org.a.B"]);

    // Each program sees its own, and everything else sees none of it.
    let all = || vec![Taskbar::info(), Shortcuts::info(), Theme::info()];
    let label = |app: Option<&str>| Config::load_for(s.paths(), all(), app).get::<Taskbar>().label;
    assert_eq!([label(None), label(Some("org.a.B")), label(Some("org.c.D"))], ["windows", "b", "windows"]);

    // Another design leaves the choice for this one behind.
    c.set_scope(Scope::Everything);
    c.set("theme", "base", Some(text("mac"))).unwrap();
    assert_eq!([label(None), label(Some("org.a.B"))], ["all", "b"]);

    // The same value as below is no choice of its own.
    c.set_scope(Scope::App("org.a.B".into()));
    c.set("taskbar", "label", Some(text("all"))).unwrap();
    assert_eq!(c.origin("taskbar", "label"), Origin::User);
    c.undo().unwrap();
    assert_eq!(c.get::<Taskbar>().label, "b", "undo works for every scope");
    assert!(c.set("theme", "base", Some(text("mac"))).is_err(), "one program can't have a desktop of its own");
    c.set_scope(Scope::App("../../etc/x".into()));
    assert!(c.set("taskbar", "label", Some(text("evil"))).is_err(), "names can't lead out of the folder");
}

#[test]
fn layers_apply_in_order() {
    let s = Sandbox::new();
    s.put("user/taskbar.kdl", "taskbar {\n    label \"Go\"\n}\n");
    let mut c = s.load();
    let t: Taskbar = c.get();
    assert_eq!((t.position, t.height, t.label.as_str()), (Side::Bottom, 40, "Go"));
    assert_eq!(c.origin("taskbar", "position"), Origin::Default);
    assert_eq!(c.origin("taskbar", "height"), Origin::Theme);
    assert_eq!(c.origin("taskbar", "label"), Origin::User);
    // Another theme: the user's own change stays.
    c.set("theme", "base", Some(text("mac"))).unwrap();
    let t: Taskbar = c.get();
    assert_eq!((t.position, t.height, t.label.as_str()), (Side::Top, 48, "Go"));
    assert!(c.problems().is_empty(), "{:?}", c.problems());
}

const HAND_WRITTEN: &str = "// Größe — mine\n/* keep */ taskbar   {\n\n  // about the height\n  height   44   // px, not %\n\tlabel \"ü\"; opacity 0.5\n\n  item \"start\" // first\n  // then the clock\n  item \"clock\"\n}\n\n\n// end";

#[test]
fn an_edit_changes_only_its_own_value() {
    let s = Sandbox::new();
    s.put("user/taskbar.kdl", HAND_WRITTEN);
    let mut c = s.load();
    c.set("taskbar", "height", Some(Value::Int(60))).unwrap();
    let mut want = HAND_WRITTEN.replace("height   44", "height   60");
    assert_eq!(s.user("taskbar.kdl"), want);
    c.set("taskbar", "label", Some(text("a \"b\" \\ \n é"))).unwrap();
    want = want.replace("\"ü\"", "\"a \\\"b\\\" \\\\ \\n é\"");
    assert_eq!(s.user("taskbar.kdl"), want);
    assert_eq!(c.get::<Taskbar>().label, "a \"b\" \\ \n é");
    c.set("taskbar", "opacity", Some(Value::Int(1))).unwrap();
    want = want.replace("opacity 0.5", "opacity 1.0");
    assert_eq!(s.user("taskbar.kdl"), want);
}

#[test]
fn new_settings_go_into_the_existing_block() {
    let s = Sandbox::new();
    s.put("user/taskbar.kdl", HAND_WRITTEN);
    let mut c = s.load();
    c.set("taskbar", "position", Some(text("top"))).unwrap();
    assert_eq!(s.user("taskbar.kdl"), HAND_WRITTEN.replace("\"clock\"\n}", "\"clock\"\n  position \"top\"\n}"));
    for (before, after) in [
        ("", "taskbar {\n    height 50\n}\n"),
        ("taskbar", "taskbar {\n    height 50\n}"),
        ("taskbar {}", "taskbar {\n    height 50\n}"),
        ("taskbar { label \"a\" }", "taskbar { label \"a\"; height 50 }"),
        ("taskbar { label \"a\"; }", "taskbar { label \"a\"; height 50 }"),
        ("taskbar {\n  label \"a\" }", "taskbar {\n  label \"a\"; height 50 }"),
        ("taskbar {\n\tlabel \"a\"\n}", "taskbar {\n\tlabel \"a\"\n\theight 50\n}"),
        ("// only a comment", "// only a comment\ntaskbar {\n    height 50\n}\n"),
    ] {
        s.put("user/taskbar.kdl", before);
        let mut c = s.load();
        c.set("taskbar", "height", Some(Value::Int(50))).unwrap();
        assert_eq!(s.user("taskbar.kdl"), after, "from {before:?}");
    }
}

#[test]
fn lists_move_only_what_changed() {
    let s = Sandbox::new();
    s.put("user/taskbar.kdl", HAND_WRITTEN);
    let mut c = s.load();
    let mut list = |items: &[&str]| {
        c.set("taskbar", "item", Some(Value::List(items.iter().map(|i| (*i).to_string()).collect()))).unwrap();
        assert_eq!(c.get::<Taskbar>().items, items);
        s.user("taskbar.kdl")
    };
    assert_eq!(list(&["start", "tray", "clock"]), HAND_WRITTEN.replace("// first\n", "// first\n  item \"tray\"\n"));
    assert_eq!(list(&["start", "clock"]).matches("tray").count(), 0);
    let swapped = list(&["clock", "start"]);
    assert!(swapped.find("\"clock\"").unwrap() < swapped.find("\"start\"").unwrap());
    assert!(swapped.contains("// then the clock") && swapped.contains("// about the height"));
    // The defaults again, so the lines aren't needed any more.
    assert!(!list(&["start", "clock"]).contains("item"));
    // An empty list is different from "not set".
    assert!(list(&[]).contains("  item\n"));
    assert_eq!(s.load().get::<Taskbar>().items, Vec::<String>::new());
}

fn bind(keys: &str, action: &str) -> Record {
    [("keys".to_string(), text(keys)), ("action".to_string(), text(action))].into()
}

#[test]
fn shortcuts_merge_with_the_theme() {
    let s = Sandbox::new();
    let mut c = s.load();
    let keys = |c: &Config| c.get::<Shortcuts>().binds.iter().map(|b| format!("{} {}", b.keys, b.action)).collect::<Vec<_>>();
    assert_eq!(keys(&c), ["Super+E open", "Super+L lock"]);
    // Change one, remove one, add one. Only that is written.
    c.set("shortcuts", "bind", Some(Value::Records(vec![bind("win+e", "menu"), bind("Super+T", "terminal")]))).unwrap();
    assert_eq!(s.user("shortcuts.kdl"), "bind \"Super+E\" action=\"menu\"\nbind \"Super+T\" action=\"terminal\"\nbind \"Super+L\"\n");
    assert_eq!(keys(&c), ["Super+E menu", "Super+T terminal"]);
    // A new shortcut in the theme reaches the user, because only differences were saved.
    s.put("themes/windows/more.kdl", "bind \"Super+R\" action=\"run\"\n");
    c.reload();
    assert_eq!(keys(&c), ["Super+E menu", "Super+R run", "Super+T terminal"]);
    c.set("shortcuts", "bind", None).unwrap();
    assert_eq!(keys(&c), ["Super+E open", "Super+L lock", "Super+R run"]);
    assert_eq!(s.user("shortcuts.kdl"), "");
}

#[test]
fn an_entry_keeps_its_comments_when_changed() {
    let s = Sandbox::new();
    let file = "// mine\nbind \"Super+T\"  app=\"foot\" action = \"open\" {\n  // why\n  note \"x\" // here\n}\nbind \"Super+T\" mode=\"resize\" action=\"grow\"\n";
    s.put("user/shortcuts.kdl", file);
    let mut c = s.load();
    assert!(c.problems().is_empty(), "{:?}", c.problems());
    let mut binds = c.get::<Shortcuts>().binds;
    assert_eq!(binds.len(), 4, "the same keys in another mode are another shortcut");
    let i = binds.iter().position(|b| b.keys == "Super+T" && b.mode.is_none()).unwrap();
    binds[i].app = Some("kitty".into());
    binds[i].note = Some("y".into());
    let v = Shortcuts { binds: binds.clone() }.values().remove("bind");
    c.set("shortcuts", "bind", v).unwrap();
    assert_eq!(s.user("shortcuts.kdl"), file.replace("foot", "kitty").replace("\"x\"", "\"y\""));
    binds[i].note = None;
    binds[i].app = None;
    let v = Shortcuts { binds }.values().remove("bind");
    c.set("shortcuts", "bind", v).unwrap();
    assert_eq!(
        s.user("shortcuts.kdl"),
        "// mine\nbind \"Super+T\" action = \"open\" {\n  // why\n}\nbind \"Super+T\" mode=\"resize\" action=\"grow\"\n"
    );
}

#[test]
fn colours_with_a_direction() {
    let s = Sandbox::new();
    s.put("user/taskbar.kdl", "taskbar {\n    border \"#fff\" \"#000\" angle=45 // nice\n}\n");
    let mut c = s.load();
    assert_eq!(c.get::<Taskbar>().border, Gradient { colors: vec!["#fff".into(), "#000".into()], angle: 45 });
    c.set("taskbar", "border", Some(text("#123456"))).unwrap();
    assert_eq!(s.user("taskbar.kdl"), "taskbar {\n    border \"#123456\" // nice\n}\n");
    c.set("taskbar", "border", Some(Value::Gradient(Gradient { colors: vec!["#111".into(), "#222".into()], angle: 90 }))).unwrap();
    assert_eq!(s.user("taskbar.kdl"), "taskbar {\n    border \"#111\" \"#222\" angle=90 // nice\n}\n");
}

#[test]
fn files_can_be_split_and_joined_freely() {
    let s = Sandbox::new();
    s.put("user/a.kdl", "taskbar { height 50; }\nbind \"Super+A\" action=\"a\"\n");
    s.put("user/z.kdl", "taskbar {\n    height 70\n    item \"x\"\n}\n");
    s.put("user/.hidden.kdl", "taskbar { height 24; }\n");
    let mut c = s.load();
    assert_eq!(c.get::<Taskbar>().height, 70, "the last file wins");
    c.set("taskbar", "height", Some(Value::Int(72))).unwrap();
    assert_eq!(s.user("a.kdl"), "taskbar {}\nbind \"Super+A\" action=\"a\"\n".replace("{}", "{ }"), "the hidden duplicate is gone");
    assert_eq!(s.user("z.kdl"), "taskbar {\n    height 72\n    item \"x\"\n}\n");
    c.set("taskbar", "height", None).unwrap();
    assert_eq!(c.get::<Taskbar>().height, 40);
}

#[test]
fn undo_and_redo() {
    let s = Sandbox::new();
    s.put("user/taskbar.kdl", HAND_WRITTEN);
    let mut c = s.load();
    assert!(matches!(c.undo(), Err(Error::NothingToUndo)));
    c.set("taskbar", "height", Some(Value::Int(60))).unwrap();
    c.set("taskbar", "label", Some(text("Go"))).unwrap();
    c.set("shortcuts", "bind", Some(Value::Records(vec![]))).unwrap();
    assert_eq!(c.undo().unwrap(), "Shortcuts: Bind");
    assert!(!s.0.join("user/shortcuts.kdl").exists(), "a file made by the change is removed again");
    assert_eq!(c.undo().unwrap(), "Taskbar: Label");
    assert_eq!(c.undo().unwrap(), "Taskbar: Height");
    assert_eq!(s.user("taskbar.kdl"), HAND_WRITTEN);
    assert!(matches!(c.undo(), Err(Error::NothingToUndo)));
    assert_eq!(c.redo().unwrap(), "Taskbar: Height");
    assert_eq!(c.get::<Taskbar>().height, 60);
    // A new change ends the redo list.
    c.set("taskbar", "opacity", Some(Value::Float(0.25))).unwrap();
    assert!(matches!(c.redo(), Err(Error::NothingToRedo)));
    // Another program sees the same history.
    assert_eq!(s.load().undo().unwrap(), "Taskbar: Opacity");
}

#[test]
fn an_edit_by_hand_can_be_undone_and_is_never_lost() {
    let s = Sandbox::new();
    let mut c = s.load();
    c.set("taskbar", "height", Some(Value::Int(60))).unwrap();
    s.put("user/taskbar.kdl", "taskbar {\n    height 61 // by hand\n}\n");
    // `c` hasn't noticed yet. The edit on disk must survive.
    c.set("taskbar", "label", Some(text("Go"))).unwrap();
    assert_eq!(s.user("taskbar.kdl"), "taskbar {\n    height 61 // by hand\n    label \"Go\"\n}\n");
    assert_eq!(c.undo().unwrap(), "Taskbar: Label");
    assert_eq!(c.undo().unwrap(), "Edited taskbar.kdl by hand");
    assert_eq!(c.get::<Taskbar>().height, 60);
    assert_eq!(c.redo().unwrap(), "Edited taskbar.kdl by hand");
    assert_eq!(c.get::<Taskbar>().height, 61);
}

#[test]
fn moving_a_slider_is_one_step() {
    let s = Sandbox::new();
    let mut c = s.load();
    for h in 50..80 {
        c.set("taskbar", "height", Some(Value::Int(h))).unwrap();
    }
    assert_eq!(c.history().len(), 1);
    c.undo().unwrap();
    assert_eq!(c.get::<Taskbar>().height, 40);
}

#[test]
fn several_changes_are_all_made_or_none() {
    let s = Sandbox::new();
    let mut c = s.load();
    let change = |key: &str, v: Value| Change { component: "taskbar".into(), key: key.into(), value: Some(v) };
    assert!(c.apply("x", &[change("height", Value::Int(60)), change("height", Value::Int(6000))]).is_err());
    assert_eq!(s.user("taskbar.kdl"), "");
    assert!(c.history().is_empty());
    c.apply("Bigger", &[change("height", Value::Int(60)), change("label", text("L"))]).unwrap();
    assert_eq!(s.user("taskbar.kdl"), "taskbar {\n    height 60\n    label \"L\"\n}\n");
    assert_eq!(c.undo().unwrap(), "Bigger");
    assert_eq!(c.get::<Taskbar>().height, 40);
}

#[test]
fn a_broken_file_keeps_the_last_working_version() {
    let s = Sandbox::new();
    s.put("user/taskbar.kdl", "taskbar {\n    height 60\n}\n");
    let mut c = s.load();
    s.put("user/taskbar.kdl", "taskbar {\n    height 70\n");
    c.reload();
    assert_eq!(c.get::<Taskbar>().height, 60);
    let p = &c.problems()[0];
    assert_eq!((p.line, p.message.as_str()), (1, "A \"{\" is never closed."));
    // Also after a restart, when nothing is in memory.
    let mut c = s.load();
    assert_eq!(c.get::<Taskbar>().height, 60);
    // And the visual editor must not overwrite what the user is typing.
    assert!(matches!(c.set("taskbar", "height", Some(Value::Int(50))), Err(Error::Broken(_))));
    assert_eq!(s.user("taskbar.kdl"), "taskbar {\n    height 70\n");
    s.put("user/taskbar.kdl", "taskbar {\n    height 70\n}\n");
    c.reload();
    assert_eq!(c.get::<Taskbar>().height, 70);
    assert!(c.problems().is_empty());
}

#[test]
fn one_bad_setting_does_not_stop_the_others() {
    let s = Sandbox::new();
    s.put("user/taskbar.kdl", "taskbar {\n    height 60\n    label \"a\"\n}\n");
    let mut c = s.load();
    s.put("user/taskbar.kdl", "taskbar {\n    height 6000\n    label \"b\"\n    hieght 3\n}\ntaskbra {}\n");
    c.reload();
    let t: Taskbar = c.get();
    assert_eq!((t.height, t.label.as_str()), (60, "b"), "the bad one keeps its last good value");
    let found: Vec<_> = c.problems().iter().map(|p| (p.line, p.column, p.hint.as_str())).collect();
    assert_eq!(found, [(2, 12, "6000px is outside that."), (4, 5, "Did you mean \"height\"?"), (6, 1, "Did you mean \"taskbar\"?")]);
}

#[test]
fn common_mistakes_get_plain_answers() {
    let s = Sandbox::new();
    for (file, line, words) in [
        ("taskbar { height 48px; }", 1, "Write only the number: 48"),
        ("taskbar {\n  autohide true\n}", 2, "Write #true"),
        ("taskbar {\n  height = 48\n}", 2, "with a space between"),
        ("taskbar { label \"a }", 1, "closing quote"),
        ("taskbar { }\n}", 2, "matching"),
        ("height 48", 1, "Put it inside: taskbar { }"),
        ("taskbar { height; }", 1, "For example: height 48"),
        ("taskbar { height 48 49; }", 1, "more than one value"),
        ("bind action=\"x\"", 1, "\"keys\" is missing"),
        ("bind \"Super+E\" acton=\"x\"", 1, "Did you mean \"action\"?"),
        ("bind \"Super+Entre\" action=\"x\"", 1, "Did you mean \"Enter\"?"),
        ("theme { base \"nope\"; }", 1, "isn't installed"),
        ("theme { base \"../../etc\"; }", 1, "isn't installed"),
    ] {
        s.put("user/x.kdl", file);
        let c = s.load();
        assert_eq!(c.problems().len(), 1, "{file:?}: {:?}", c.problems());
        let p = &c.problems()[0];
        assert!(p.to_string().contains(words), "{file:?} gave {p}");
        assert_eq!(p.line, line, "{file:?}");
    }
    fs::write(s.0.join("user/x.kdl"), [0xff, 0xfe, 0]).unwrap();
    assert!(s.load().problems()[0].message.contains("plain text"));
}

#[test]
fn wrong_requests_are_refused() {
    let s = Sandbox::new();
    let mut c = s.load();
    let msg = |r: Result<(), Error>| r.unwrap_err().to_string();
    assert!(msg(c.set("taskbr", "height", None)).contains("Did you mean \"taskbar\"?"));
    assert!(msg(c.set("taskbar", "heigth", None)).contains("Did you mean \"height\"?"));
    assert!(msg(c.set("taskbar", "height", Some(text("big")))).contains("whole number"));
}

/// A small, repeatable source of random numbers.
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len() as u64) as usize]
    }
}

fn comments(text: &str) -> Vec<String> {
    let mut found: Vec<String> = text.lines().filter(|l| l.trim_start().starts_with("//")).map(|l| l.trim().to_string()).collect();
    found.sort();
    found
}

/// Thousands of random files and random edits. After each one: the value is what
/// was asked, everything else kept its value, and no comment line is lost.
#[test]
fn random_edits_round_trip() {
    let s = Sandbox::new();
    let mut r = Random(0x1735_u64);
    let words = ["a", "b \\\"q\\\"", "ü", "", "// no", "}", "{", ";", "#true"];
    for round in 0..400 {
        let mut file = String::new();
        for i in 0..1 + r.below(3) {
            file.push_str(r.pick(&["", "\n", "// top }\n", "/* a\n { b */\n"]));
            file.push_str(r.pick(&["taskbar {", "taskbar  {\n", "taskbar { // open\n", "taskbar /* x */ {\n"]));
            for _ in 0..r.below(6) {
                file.push_str(r.pick(&["", "  ", "\t", "\n"]));
                file.push_str(&match r.below(6) {
                    0 => format!("height {}", 24 + r.below(70)),
                    1 => format!("label \"{}\"", r.pick(&words)),
                    2 => format!("item \"{}\"", r.pick(&words)),
                    3 => "border \"#fff\" \"#000\" angle=9".into(),
                    4 => format!("opacity 0.{}", 1 + r.below(8)),
                    _ => "position \"top\"".into(),
                });
                file.push_str(r.pick(&["\n", ";", "; ", " // note\n", "\n\n", "\n  // line { ;\n"]));
            }
            file.push_str(r.pick(&["}", "}\n", "\n}\n", "\n  } // done\n"]));
            if !file.ends_with('\n') && i < 2 {
                file.push('\n');
            }
        }
        for _ in 0..r.below(4) {
            if !file.is_empty() && !file.ends_with('\n') {
                file.push('\n');
            }
            file.push_str(&format!(
                "bind \"Super+{}\" action=\"{}\"{}\n",
                r.pick(&["A", "B", "C"]),
                r.pick(&words),
                r.pick(&["", " app=\"x\"", " mode=\"m\"", " {\n  // in\n  note \"n\"\n}", " // tail"])
            ));
        }
        s.put("user/x.kdl", &file);
        let _ = fs::remove_dir_all(s.0.join("state"));
        let mut c = s.load();
        assert!(c.problems().is_empty(), "round {round}: {:?}\n{file}", c.problems());
        // Quick changes to one setting are one step, so undo goes back to the first of them.
        let mut step = (String::new(), 0);
        for _ in 0..8 {
            let before = s.user("x.kdl");
            let (old_bar, old_keys) = (c.get::<Taskbar>(), c.get::<Shortcuts>());
            let mut bar = old_bar.clone();
            let mut keys = old_keys.clone();
            let (component, key) = match r.below(8) {
                0 => ("taskbar", {
                    bar.height = 24 + r.below(70) as u32;
                    "height"
                }),
                1 => ("taskbar", {
                    bar.label = r.pick(&["x", "y\n", "\"", "}", "\u{202e}z"]).into();
                    "label"
                }),
                2 => ("taskbar", {
                    bar.items = (0..r.below(5)).map(|_| r.pick(&["a", "ü", "", "n"]).to_string()).collect();
                    "item"
                }),
                3 => ("taskbar", {
                    bar.border.angle = r.below(360) as i64;
                    "border"
                }),
                4 => ("taskbar", {
                    bar.position = if r.below(2) == 0 { Side::Top } else { Side::Bottom };
                    "position"
                }),
                5 => ("taskbar", {
                    bar.opacity = r.below(100) as f64 / 100.0;
                    "opacity"
                }),
                _ => {
                    match r.below(4) {
                        0 if !keys.binds.is_empty() => {
                            let i = r.below(keys.binds.len() as u64) as usize;
                            keys.binds.remove(i);
                        }
                        1 if !keys.binds.is_empty() => {
                            let i = r.below(keys.binds.len() as u64) as usize;
                            keys.binds[i].note = (r.below(2) == 0).then(|| "new".into());
                            keys.binds[i].action = "z".into();
                        }
                        2 => keys.binds.retain(|b| b.keys != "Super+A"),
                        _ => {
                            keys.binds.retain(|b| b.keys != "Super+Z");
                            keys.binds.push(Bind { keys: "Super+Z".into(), action: r.pick(&["p", "q"]).into(), ..Bind::default() });
                        }
                    }
                    ("shortcuts", "bind")
                }
            };
            let value = if component == "taskbar" { bar.values() } else { keys.values() }.remove(key);
            c.set(component, key, value.clone()).unwrap_or_else(|e| panic!("round {round} {key} {value:?}: {e}\n{before}"));
            let after = s.user("x.kdl");
            assert_eq!(c.get::<Taskbar>(), bar, "round {round} {key}\n{before}\n---\n{after}");
            let sorted = |mut b: Vec<Bind>| {
                b.sort_by_key(|b| (b.keys.clone(), b.mode.clone()));
                b
            };
            assert_eq!(sorted(c.get::<Shortcuts>().binds), sorted(keys.binds), "round {round}\n{before}\n---\n{after}");
            if component == "taskbar" {
                // Removing the setting in front of a comment can leave it on a line of its own.
                let mut left = comments(&after);
                for c in comments(&before) {
                    let i = left.iter().position(|l| *l == c);
                    assert!(i.is_some(), "round {round} {key}: lost {c:?}\n{before}\n---\n{after}");
                    left.remove(i.unwrap());
                }
            }
            if before != after {
                if c.history().len() != step.1 {
                    step = (before.clone(), c.history().len());
                }
                c.undo().unwrap();
                assert_eq!(s.user("x.kdl"), step.0, "round {round}");
                c.redo().unwrap();
                assert_eq!(s.user("x.kdl"), after, "round {round}");
            }
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_linked_file_stays_a_link_and_is_watched() {
    use rustix::event::{PollFd, PollFlags, poll};
    let s = Sandbox::new();
    fs::create_dir_all(s.0.join("dotfiles")).unwrap();
    s.put("dotfiles/bar.kdl", "taskbar {\n    height 50\n}\n");
    std::os::unix::fs::symlink(s.0.join("dotfiles/bar.kdl"), s.0.join("user/taskbar.kdl")).unwrap();
    let mut c = s.load();
    let w = iterum_config::Watcher::new(&s.paths()).unwrap();
    let wait = || {
        let mut fds = [PollFd::new(&w, PollFlags::IN)];
        let limit = rustix::event::Timespec { tv_sec: 2, tv_nsec: 0 };
        poll(&mut fds, Some(&limit)).unwrap() == 1 && w.changed()
    };
    c.set("taskbar", "height", Some(Value::Int(55))).unwrap();
    assert!(s.0.join("user/taskbar.kdl").is_symlink());
    assert!(fs::read_to_string(s.0.join("dotfiles/bar.kdl")).unwrap().contains("55"));
    assert!(wait(), "a change made by IterumOS is noticed");
    let before = std::time::Instant::now();
    s.put("dotfiles/bar.kdl", "taskbar {\n    height 56\n}\n");
    assert!(wait(), "a change behind a link is noticed");
    assert_eq!(c.reload(), ["taskbar"]);
    assert!(before.elapsed().as_millis() < 50, "took {:?}", before.elapsed());
    s.put("user/new.kdl", "taskbar { label \"n\"; }\n");
    assert!(wait(), "a new file is noticed");
}

#[cfg(target_os = "linux")]
#[test]
fn a_change_right_after_reading_is_noticed() {
    use rustix::event::{PollFd, PollFlags, poll};
    let s = Sandbox::new();
    s.put("user/taskbar.kdl", "taskbar {\n    height 50\n}\n");
    let (mut c, w) = iterum_config::Config::load_watched(s.paths(), vec![Taskbar::info(), Shortcuts::info(), Theme::info()], None);
    let w = w.unwrap();
    // The program isn't ready to listen yet. The news has to wait for it.
    s.put("user/taskbar.kdl", "taskbar {\n    height 51\n}\n");
    let mut fds = [PollFd::new(&w, PollFlags::IN)];
    let now = rustix::event::Timespec { tv_sec: 0, tv_nsec: 0 };
    assert_eq!(poll(&mut fds, Some(&now)).unwrap(), 1, "it waits already");
    assert!(w.changed());
    assert_eq!(c.reload(), ["taskbar"]);
}

#[test]
fn the_state_folder_can_be_missing_or_damaged() {
    let s = Sandbox::new();
    s.put("state/history.jsonl", "not json\n{}\n");
    let mut c = s.load();
    c.set("taskbar", "height", Some(Value::Int(60))).unwrap();
    assert_eq!(c.history().len(), 1);
    assert!(Path::new(&s.0.join("state/lock")).exists());
}

// -- the user's own CSS

#[test]
fn css_comes_last_and_says_where() {
    let s = Sandbox::new();
    s.put("user/taskbar.kdl", "taskbar { height 50; label \"Go\"; }\n");
    s.put("user/style.css", ".taskbar {\n  --height: 60px;\n  --side: top;\n  --items: a, b;\n  color: red;\n}\n");
    let mut c = s.load();
    let t: Taskbar = c.get();
    assert_eq!((t.height, t.position, t.label.as_str(), t.items.len()), (60, Side::Top, "Go", 2));
    assert_eq!((c.origin("taskbar", "height"), c.origin("taskbar", "label")), (Origin::Css, Origin::User));
    let place = c.css_place("taskbar", "height").map(|(f, l)| (f.file_name().unwrap().to_owned(), l));
    assert_eq!(place, Some(("style.css".into(), 2)));
    assert_eq!(c.css_place("taskbar", "label"), None);
    assert!(c.problems().is_empty(), "{:?}", c.problems());
    // A change goes into the file as always. It counts again when the CSS is turned off.
    c.set("taskbar", "height", Some(Value::Int(70))).unwrap();
    assert!(s.user("taskbar.kdl").contains("height 70"));
    assert_eq!(c.get::<Taskbar>().height, 60);
    c.set("theme", "css", Some(Value::Bool(false))).unwrap();
    assert_eq!((c.get::<Taskbar>().height, c.origin("taskbar", "height")), (70, Origin::User));
    assert!(c.sheets().is_empty());
    c.undo().unwrap();
    assert_eq!(c.get::<Taskbar>().height, 60);
}

#[test]
fn css_of_a_design_a_program_and_a_look() {
    let s = Sandbox::new();
    s.put("themes/windows/style.css", ".taskbar { --height: 30px; --opacity: 0.1 }");
    s.put("user/style.css", ".taskbar { --label: all; --items: a } @media (prefers-color-scheme: light) { .taskbar { --label: bright } }");
    for d in ["designs", "apps"] {
        fs::create_dir_all(s.0.join("user").join(d)).unwrap();
    }
    s.put("user/designs/mac.css", ".taskbar { --label: mac }");
    s.put("user/apps/org.a.B.css", ":root { } .taskbar { --label: b } window:hover { color: red }");
    let all = || vec![Taskbar::info(), Shortcuts::info(), Theme::info()];
    let of = |app: Option<&str>| Config::load_for(s.paths(), all(), app);
    let label = |app: Option<&str>| of(app).get::<Taskbar>().label;
    let c = of(None);
    let t: Taskbar = c.get();
    assert_eq!((t.label.as_str(), t.height, c.origin("taskbar", "height")), ("all", 30, Origin::Theme), "a theme's file said 40");
    assert_eq!([label(None), label(Some("org.a.B")), label(Some("org.c.D"))], ["all", "b", "all"]);
    assert_eq!(c.apps(), ["org-a-b"]);
    // What the user chose counts more than the CSS of a theme.
    s.put("user/taskbar.kdl", "taskbar { height 44; }\n");
    assert_eq!(of(None).get::<Taskbar>().height, 44);
    s.put("user/theme.kdl", "theme { base \"mac\"; scheme \"light\"; }\n");
    assert_eq!(label(None), "mac");
    s.put("user/theme.kdl", "theme { scheme \"light\"; }\n");
    assert_eq!(label(None), "bright");
    // The CSS may choose light itself.
    s.put("user/theme.kdl", "theme { scheme \"dark\"; }\n");
    s.put("user/designs/windows.css", ":root { --scheme: light }");
    assert_eq!(label(None), "bright");
}

#[test]
fn mistakes_in_css_are_named_and_the_rest_counts() {
    let s = Sandbox::new();
    s.put("user/style.css", ".taskbar {\n  --heigth: 60px;\n  --label: ok;\n  colr: red;\n}\n.taskbar { --label: fine }");
    let mut c = s.load();
    let said: Vec<String> = c.problems().iter().map(ToString::to_string).collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].contains("style.css:2:1") && said[0].contains("--height"), "{said:?}");
    assert!(said[1].contains("style.css:4:1") && said[1].contains("color"), "{said:?}");
    assert_eq!(c.get::<Taskbar>().label, "fine");
    // Written by a program, it is a step that can be undone, and everybody is told of a change that is no setting.
    c.take_changed();
    let file = s.0.join("user/style.css");
    c.write_css("Style", &file, ".taskbar { color: red }").unwrap();
    assert!(c.problems().is_empty() && c.take_changed().contains(&"css"));
    assert_eq!(c.get::<Taskbar>().label, "Start");
    c.undo().unwrap();
    assert_eq!(c.get::<Taskbar>().label, "fine");
    assert!(c.write_css("Style", &s.0.join("other.css"), "").is_err() && c.write_css("Style", &s.0.join("user/theme.kdl"), "").is_err());
}

#[test]
fn looks_are_kept_and_come_back() {
    let s = Sandbox::new();
    s.put("user/taskbar.kdl", "taskbar {\n    height 50 // mine\n}\nbind \"Super+Q\" action=\"close\"\n");
    s.put("user/style.css", ".taskbar { color: red }");
    let mut c = s.load();
    assert!(c.looks().is_empty() && c.next_look().is_none());
    c.keep_look("Evening").unwrap();
    c.set("taskbar", "height", Some(Value::Int(60))).unwrap();
    c.set("taskbar", "label", Some(text("x"))).unwrap();
    c.set("theme", "base", Some(text("mac"))).unwrap();
    s.put("user/style.css", ".taskbar { color: blue }");
    let mut c = s.load();
    c.keep_look("Day").unwrap();
    assert_eq!(c.looks().into_iter().map(|(n, _)| n).collect::<Vec<_>>(), ["Day", "Evening"]);
    assert_eq!(c.next_look().as_deref(), Some("Evening"));
    let before = c.history().len();
    c.use_look("Evening").unwrap();
    let t: Taskbar = c.get();
    assert_eq!((t.height, t.label.as_str(), c.get::<Theme>().base.as_str()), (50, "Start", "windows"));
    assert_eq!(s.user("style.css"), ".taskbar { color: red }");
    assert!(
        s.user("taskbar.kdl").contains("// mine") && s.user("taskbar.kdl").contains("Super+Q"),
        "the rest stays: {}",
        s.user("taskbar.kdl")
    );
    assert_eq!(c.history().len(), before + 1, "it is one step");
    c.undo().unwrap();
    let t: Taskbar = c.get();
    assert_eq!((t.height, s.user("style.css").as_str()), (60, ".taskbar { color: blue }"));
    assert!(c.use_look("None").unwrap_err().to_string().contains("Day, Evening"));
    for bad in ["", "../x", ".a", "a/b"] {
        assert!(c.keep_look(bad).is_err() && c.use_look(bad).is_err() && c.forget_look(bad).is_err(), "{bad}");
    }
    c.forget_look("Day").unwrap();
    assert_eq!(c.looks().len(), 1);
}

#[test]
fn something_can_be_tried_out_without_touching_a_file() {
    let s = Sandbox::new();
    s.put("user/taskbar.kdl", "taskbar { height 50; }\n");
    s.put("user/style.css", ".taskbar { --label: css }");
    let mut c = s.load();
    let now = |c: &Config| (c.get::<Taskbar>().height, c.get::<Taskbar>().position, c.get::<Taskbar>().label);
    let change = |component: &str, key: &str, v: Value| Change { component: component.into(), key: key.into(), value: Some(v) };
    c.preview(&[change("taskbar", "height", Value::Int(70)), change("taskbar", "label", text("x")), change("theme", "base", text("mac"))])
        .unwrap();
    assert_eq!(now(&c), (70, Side::Top, "x".into()), "another design brings its own, and even the CSS waits");
    assert_eq!(now(&s.load()), (70, Side::Top, "x".into()), "every program sees it");
    assert_eq!(c.origin("taskbar", "height"), Origin::Preview);
    assert!(c.is_preview() && c.history().is_empty() && s.user("taskbar.kdl") == "taskbar { height 50; }\n");
    c.end_preview();
    assert_eq!((now(&c), c.origin("taskbar", "height")), ((50, Side::Bottom, "css".into()), Origin::User));
    // Choosing it while it is shown.
    c.preview(&[change("taskbar", "height", Value::Int(70))]).unwrap();
    c.set("taskbar", "height", Some(Value::Int(70))).unwrap();
    c.end_preview();
    assert_eq!((c.get::<Taskbar>().height, c.history().len()), (70, 1));
    assert!(c.preview(&[change("taskbar", "height", Value::Int(7000))]).is_err() && !c.is_preview());
}
