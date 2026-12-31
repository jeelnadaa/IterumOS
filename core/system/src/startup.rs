// SPDX-License-Identifier: GPL-3.0-or-later
//! Programs that start by themselves at login, by the freedesktop autostart rules.
//!
//! The system's folder is never changed. Switching something off writes a file
//! with the same name in the user's folder, which wins.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Entry {
    /// The file name without `.desktop`.
    pub id: String,
    pub name: String,
    pub command: String,
    pub icon: String,
    pub enabled: bool,
}

pub struct Startup {
    user: PathBuf,
    system: Vec<PathBuf>,
}

fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    // Only the first group. Others describe extra menu entries.
    text.lines().skip_while(|l| l.trim() != "[Desktop Entry]").skip(1).take_while(|l| !l.trim_start().starts_with('[')).find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then_some(v.trim())
    })
}

fn read(id: &str, text: &str) -> Option<Entry> {
    let list = |k: &str| value(text, k).map(|v| v.split(';').any(|d| d.eq_ignore_ascii_case("iterum")));
    // Some are only for other desktops, and we don't list what would never start.
    if list("OnlyShowIn") == Some(false) || list("NotShowIn") == Some(true) || value(text, "Exec").is_none_or(str::is_empty) {
        return None;
    }
    let off = value(text, "Hidden") == Some("true") || value(text, "X-GNOME-Autostart-enabled") == Some("false");
    Some(Entry {
        id: id.into(),
        name: value(text, "Name").unwrap_or(id).into(),
        command: value(text, "Exec").unwrap_or("").into(),
        icon: value(text, "Icon").unwrap_or("").into(),
        enabled: !off,
    })
}

impl Startup {
    pub fn of_this_user() -> Self {
        let env = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
        let user = env("XDG_CONFIG_HOME").map_or_else(|| PathBuf::from(env("HOME").unwrap_or_default()).join(".config"), PathBuf::from);
        let system = env("XDG_CONFIG_DIRS").unwrap_or_else(|| "/etc/xdg".into());
        Self { user: user.join("autostart"), system: system.split(':').map(|d| Path::new(d).join("autostart")).collect() }
    }

    fn files(&self) -> BTreeMap<String, String> {
        let mut found = BTreeMap::new();
        for folder in std::iter::once(&self.user).chain(&self.system) {
            for e in std::fs::read_dir(folder).into_iter().flatten().filter_map(Result::ok) {
                let name = e.file_name().to_string_lossy().into_owned();
                if let (Some(id), Ok(text)) = (name.strip_suffix(".desktop"), std::fs::read_to_string(e.path())) {
                    found.entry(id.to_string()).or_insert(text);
                }
            }
        }
        found
    }

    pub fn list(&self) -> Vec<Entry> {
        self.files().iter().filter_map(|(id, text)| read(id, text)).collect()
    }

    pub fn set(&self, id: &str, on: bool) -> Result<(), String> {
        let text = self.files().remove(id).ok_or_else(|| format!("Nothing called \"{id}\" starts by itself."))?;
        let mut lines: Vec<String> = Vec::new();
        let mut first = false;
        for l in text.lines() {
            let key = l.split('=').next().unwrap_or("").trim();
            if first && (key == "Hidden" || key == "X-GNOME-Autostart-enabled") {
                continue;
            }
            if l.trim_start().starts_with('[') {
                first = l.trim() == "[Desktop Entry]";
            }
            lines.push(l.into());
            if first && l.trim() == "[Desktop Entry]" {
                lines.push(format!("Hidden={}", !on));
            }
        }
        self.write(id, &(lines.join("\n") + "\n"))
    }

    /// Lets a program that is installed start at login. `text` is its `.desktop` file.
    pub fn add(&self, id: &str, text: &str) -> Result<(), String> {
        self.write(id, text)
    }

    fn write(&self, id: &str, text: &str) -> Result<(), String> {
        if id.contains(['/', '\\']) || id.starts_with('.') {
            return Err(format!("\"{id}\" isn't a name for a program."));
        }
        std::fs::create_dir_all(&self.user).map_err(|e| e.to_string())?;
        std::fs::write(self.user.join(format!("{id}.desktop")), text).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_leaves_the_system_alone() {
        let base = std::env::temp_dir().join(format!("iterum-startup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let s = Startup { user: base.join("user"), system: vec![base.join("sys")] };
        std::fs::create_dir_all(base.join("sys")).unwrap();
        let text = "[Desktop Entry]\nName=Cloud\nExec=cloud --quiet\nIcon=cloud\n[Desktop Action x]\nExec=other\nHidden=true\n";
        std::fs::write(base.join("sys/cloud.desktop"), text).unwrap();
        std::fs::write(base.join("sys/gnome.desktop"), "[Desktop Entry]\nExec=x\nOnlyShowIn=GNOME;\n").unwrap();
        std::fs::write(base.join("sys/broken.desktop"), "nonsense").unwrap();
        let on = |s: &Startup| s.list().iter().map(|e| (e.id.clone(), e.enabled)).collect::<Vec<_>>();
        assert_eq!(on(&s), [("cloud".into(), true)]);
        assert_eq!((s.list()[0].name.as_str(), s.list()[0].command.as_str()), ("Cloud", "cloud --quiet"));
        s.set("cloud", false).unwrap();
        s.set("cloud", false).unwrap();
        assert_eq!(on(&s), [("cloud".into(), false)]);
        assert_eq!(std::fs::read_to_string(base.join("sys/cloud.desktop")).unwrap(), text);
        assert_eq!(
            std::fs::read_to_string(base.join("user/cloud.desktop")).unwrap().matches("Hidden=true").count(),
            2,
            "the other group keeps its line"
        );
        s.set("cloud", true).unwrap();
        assert_eq!(on(&s), [("cloud".into(), true)]);
        assert!(s.set("nothing", true).is_err());
        assert!(s.add("../evil", "x").is_err());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
