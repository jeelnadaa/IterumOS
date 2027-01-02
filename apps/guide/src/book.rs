// SPDX-License-Identifier: GPL-3.0-or-later
//! All pages: those written by hand, and those made from the settings and shortcuts of this PC.

use std::fmt::Write;

use iterum_components::keys::{GROUPS, Line, group, lines};
use iterum_components::{Action, Bind, Shortcuts};
use iterum_config::{Config, snippet};
use iterum_schema::{ComponentInfo, Kind, Setting, TextKind};
use iterum_ui::keys::{sign, title};
use iterum_ui::tr;

use crate::text::{self, Block};

pub struct Page {
    pub id: String,
    pub title: String,
    /// The heading in the list at the side. Empty for pages that aren't in it.
    pub group: &'static str,
    pub blocks: Vec<Block>,
}

const WRITTEN: [(&str, &str, &str); 16] = [
    ("welcome", "Begin", include_str!("../pages/welcome.md")),
    ("from-windows", "Begin", include_str!("../pages/from-windows.md")),
    ("from-mac", "Begin", include_str!("../pages/from-mac.md")),
    ("from-linux", "Begin", include_str!("../pages/from-linux.md")),
    ("programs", "Every day", include_str!("../pages/programs.md")),
    ("windows", "Every day", include_str!("../pages/windows.md")),
    ("sound", "Every day", include_str!("../pages/sound.md")),
    ("bluetooth", "Every day", include_str!("../pages/bluetooth.md")),
    ("devices", "Every day", include_str!("../pages/devices.md")),
    ("easier", "Every day", include_str!("../pages/easier.md")),
    ("safety", "Every day", include_str!("../pages/safety.md")),
    ("trouble", "Every day", include_str!("../pages/trouble.md")),
    ("look", "Change it", include_str!("../pages/look.md")),
    ("css", "Change it", include_str!("../pages/css.md")),
    ("kuroko", "Use it", include_str!("../pages/kuroko.md")),
    ("commands", "Change it", include_str!("../pages/commands.md")),
];

fn page(id: &str, group: &'static str, text: &str) -> Page {
    let mut blocks = text::read(text);
    let title = match blocks.first() {
        Some(Block::Head(1, t)) => t.clone(),
        _ => id.to_string(),
    };
    if !blocks.is_empty() {
        blocks.remove(0);
    }
    Page { id: id.into(), title, group, blocks }
}

pub fn all(config: &Config) -> Vec<Page> {
    let mut all: Vec<Page> = WRITTEN.iter().map(|(id, group, text)| page(id, group, text)).collect();
    let after = all.iter().position(|p| p.id == "windows").map_or(all.len(), |i| i + 1);
    all.insert(after, page("shortcuts", "Every day", &shortcuts(&config.get())));
    all.push(page("reference", "Change it", &reference(config)));
    for i in config.components() {
        all.push(page(&format!("part-{}", i.name), "", &part(config, i)));
    }
    all
}

/// Only signs that Markdown would understand differently.
fn cell(t: &str) -> String {
    t.replace('|', "/").replace('\n', " ")
}

fn shortcuts(set: &Shortcuts) -> String {
    let real: Vec<&Bind> = set.binds.iter().filter(|b| b.action != Action::None).collect();
    let keys = |a: Action| real.iter().find(|b| b.action == a).map(|b| format!("`{}`", b.keys));
    let mut out = format!("# {}\n\n{}\n\n", tr("Shortcuts"), tr("These work on this PC now."));
    if let Some(k) = keys(Action::Shortcuts) {
        let _ = writeln!(out, "- {k}: {}", tr("shows all of them over the desktop, and finds them by typing."));
    }
    let _ = writeln!(out, "- {}", tr("Change them under [Shortcuts](setting:shortcuts): click the keys and press new ones."));
    let _ = writeln!(
        out,
        "- {}",
        tr("\"New shortcut\" there makes your own: a program, a web page, a command, a text, or several things in a row.")
    );
    let _ = writeln!(out, "- {}", tr("Another theme never changes them. Another set does, and asks what becomes of your own."));
    for g in GROUPS {
        let all = lines(real.iter().copied().filter(|b| group(b) == g));
        if all.is_empty() {
            continue;
        }
        let _ = write!(out, "\n## {}\n\n| {} | {} |\n|---|---|\n", sign(g).1, tr("Keys"), tr("What they do"));
        for l in all {
            let (keys, what) = match &l {
                Line::Same(x) => (x.iter().map(|b| format!("`{}`", b.keys)).collect::<Vec<_>>().join(", "), title(&x[0])),
                Line::Numbers(x) => {
                    let (a, z) = (&x[0], &x[x.len() - 1]);
                    (format!("`{}` – `{}`", a.keys, z.keys), title(a).replacen(&a.to, &format!("{} – {}", a.to, z.to), 1))
                }
            };
            let _ = writeln!(out, "| {keys} | {} |", cell(&what));
        }
    }
    out
}

fn reference(config: &Config) -> String {
    let mut out = format!(
        "# {}\n\n{}\n",
        tr("Every part and setting"),
        tr("Each part has a page with all its settings, what they accept, and lines to copy.")
    );
    let mut group = "";
    for i in config.components() {
        if i.group != group {
            group = i.group;
            let _ = write!(out, "\n## {}\n\n", tr(group));
        }
        let _ = writeln!(out, "- [{}](part:{}): {}", tr(i.title), i.name, tr(i.help).replace('\n', " "));
    }
    out
}

fn part(config: &Config, i: &'static ComponentInfo) -> String {
    let mut out = format!(
        "# {}\n\n{}\n\n[{}](setting:{}) · `~/.config/iterum/{}.kdl`\n",
        tr(i.title),
        tr(i.help),
        tr("Open in Settings"),
        i.name,
        i.file
    );
    for s in &i.settings {
        let _ = write!(out, "\n## {}\n\n{}\n\n", tr(s.title), tr(s.help));
        let _ = writeln!(out, "{} {}. [{}](setting:{}.{})\n", tr("Accepts"), accepts(s), tr("Change it"), i.name, s.key);
        if let Kind::Choice(c) | Kind::List { choices: c, .. } = s.kind {
            for c in c {
                let _ = writeln!(out, "- `{}`: {}", c.value, tr(c.help).replace('\n', " "));
            }
        }
        if let Kind::Records { settings, .. } = s.kind {
            for f in settings {
                let _ = writeln!(out, "- `{}`: {} ({})", f.key, tr(f.help).replace('\n', " "), accepts(f));
            }
        }
        // As it is now. Long lists are only begun.
        if let Some(v) = config.values(i.name).and_then(|v| v.get(s.key)) {
            let lines = snippet(i, s, v);
            let few: Vec<&str> = lines.trim_end().lines().take(8).collect();
            if !few.is_empty() {
                let _ = write!(out, "\n```\n{}\n```\n", few.join("\n"));
            }
        }
    }
    out
}

/// What can be written there, in words.
fn accepts(s: &Setting) -> String {
    match s.kind {
        Kind::Bool => "`#true` / `#false`".into(),
        Kind::Int { min, max, unit, .. } => format!("{min} – {max} {unit}").trim_end().into(),
        Kind::Float { min, max, unit, .. } => format!("{min} – {max} {unit}").trim_end().into(),
        Kind::Choice(_) => tr("one of these"),
        Kind::Gradient => tr("one to four colours, and an angle"),
        Kind::Text { kind, .. } => match kind {
            TextKind::Color => tr("a colour such as `#F2B01E`"),
            TextKind::Keys => tr("keys such as `Super+E`"),
            TextKind::App => tr("a program"),
            TextKind::Path => tr("a file"),
            TextKind::Command => tr("a command"),
            TextKind::Font => tr("a font"),
            TextKind::Plain => tr("text"),
        },
        Kind::List { choices, .. } if !choices.is_empty() => tr("several of these"),
        Kind::List { .. } => tr("a list"),
        Kind::Records { .. } => tr("several entries with"),
    }
}

pub struct Hit {
    pub page: usize,
    /// The heading above what fits.
    pub head: String,
    pub words: String,
}

/// Where all the words are: first in titles, then in headings, then in texts.
pub fn find(all: &[Page], words: &str) -> Vec<Hit> {
    let wanted: Vec<String> = words.to_lowercase().split_whitespace().map(String::from).collect();
    if wanted.is_empty() {
        return vec![];
    }
    let fits = |t: &str| {
        let t = t.to_lowercase();
        wanted.iter().all(|w| t.contains(w.as_str()))
    };
    let mut hits: Vec<(u8, Hit)> = Vec::new();
    for (n, p) in all.iter().enumerate() {
        let made = u8::from(p.group.is_empty());
        if fits(&p.title) {
            let first = p.blocks.iter().find(|b| matches!(b, Block::Text(_))).map(text::plain).unwrap_or_default();
            hits.push((made, Hit { page: n, head: String::new(), words: first }));
            continue;
        }
        let mut head = String::new();
        let mut best: Option<(u8, Hit)> = None;
        for b in &p.blocks {
            let t = text::plain(b);
            if let Block::Head(..) = b {
                head.clone_from(&t);
            }
            let whole = matches!(b, Block::Head(..)) && fits(&format!("{} {head}", p.title));
            let rank = if whole { 2 + made } else { 4 + made };
            if (whole || fits(&format!("{head} {t}"))) && best.as_ref().is_none_or(|(r, _)| rank < *r) {
                let line = t.lines().find(|l| wanted.iter().any(|w| l.to_lowercase().contains(w.as_str()))).unwrap_or(&t);
                best = Some((rank, Hit { page: n, head: head.clone(), words: line.chars().take(160).collect() }));
            }
        }
        hits.extend(best);
    }
    hits.sort_by_key(|(r, _)| *r);
    hits.into_iter().map(|(_, h)| h).take(40).collect()
}

/// Every link in the text of a page.
#[cfg(test)]
fn links(all: &[Page]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for p in all {
        for b in &p.blocks {
            let texts: Vec<&String> = match b {
                Block::Head(_, t) | Block::Text(t) => vec![t],
                Block::List(_, l) => l.iter().collect(),
                Block::Table(r) => r.iter().flatten().collect(),
                Block::Code(_) => vec![],
            };
            for t in texts {
                for piece in t.split("](").skip(1) {
                    out.push((p.id.clone(), piece.split(')').next().unwrap_or("").to_string()));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> (Config, Vec<Page>) {
        let c = iterum_components::load();
        let all = all(&c);
        (c, all)
    }

    #[test]
    fn every_link_leads_somewhere() {
        let (c, all) = book();
        let pages = [
            "look",
            "wallpaper",
            "windows",
            "shortcuts",
            "sound",
            "network",
            "bluetooth",
            "printers",
            "storage",
            "backup",
            "move-in",
            "drivers",
            "screens",
            "power",
            "programs",
            "security",
            "css",
        ];
        for (from, to) in links(&all) {
            let Some((kind, name)) = to.split_once(':') else { panic!("{from}: {to}") };
            let ok = match kind {
                "page" => all.iter().any(|p| p.id == name),
                "part" => all.iter().any(|p| p.id == format!("part-{name}")),
                "setting" => match name.split_once('.') {
                    Some((part, key)) => c.find(part, key).is_ok(),
                    None => pages.contains(&name) || c.components().iter().any(|i| i.name == name),
                },
                "open" => name.starts_with("org.iterum."),
                "https" => name.starts_with("//"),
                _ => false,
            };
            assert!(ok, "on the page {from}: {to}");
        }
    }

    #[test]
    fn every_setting_has_a_place_with_help() {
        let (c, all) = book();
        for i in c.components() {
            let p = all.iter().find(|p| p.id == format!("part-{}", i.name)).unwrap();
            for s in &i.settings {
                assert!(p.blocks.contains(&Block::Head(2, s.title.into())), "{}.{}", i.name, s.key);
                assert!(s.help.len() > 3, "{}.{} needs help", i.name, s.key);
            }
        }
    }

    #[test]
    fn searching_finds_the_right_page_first() {
        let (_, all) = book();
        let first = |w: &str| find(&all, w).first().map(|h| all[h.page].id.clone()).unwrap_or_default();
        assert_eq!(first("bluetooth"), "bluetooth");
        assert_eq!(first("coming mac"), "from-mac");
        assert_eq!(first("install"), "programs");
        assert_eq!(first("taskbar height"), "part-taskbar", "a setting by its part and name");
        assert!(find(&all, "taskbar").iter().any(|h| all[h.page].id == "part-taskbar"));
        assert!(find(&all, "").is_empty() && find(&all, "qqqq").is_empty());
    }

    #[test]
    fn code_on_the_pages_is_right() {
        let (c, all) = book();
        // Every example with a part is read like a file of the user.
        for p in &all {
            for b in &p.blocks {
                let Block::Code(code) = b else { continue };
                if p.group.is_empty() || !code.contains('{') {
                    continue;
                }
                let t = std::env::temp_dir().join(format!("iterum-guide-{}-{}", p.id, std::process::id()));
                std::fs::create_dir_all(&t).unwrap();
                // The page about CSS has examples of that.
                std::fs::write(t.join(if p.id == "css" { "style.css" } else { "example.kdl" }), code).unwrap();
                let paths = iterum_config::Paths { user: t.clone(), ..c.paths().clone() };
                let read = Config::load(paths, iterum_components::all());
                assert!(read.problems().is_empty(), "{}: {:?}", p.id, read.problems());
                std::fs::remove_dir_all(t).unwrap();
            }
        }
    }
}
