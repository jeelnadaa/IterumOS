// SPDX-License-Identifier: GPL-3.0-or-later
//! Looks and add-ons of others (SPEC section 5.3). The list is a file in the repository of IterumOS. It names each
//! file with its size and checksum, so it doesn't matter where the files themselves lie.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use iterum_config::{Config, Paths};
use kdl::KdlDocument;
use serde::{Deserialize, Serialize};

use crate::{Manifest, manage};

const PLACE: &str = "https://raw.githubusercontent.com/jeelnadaa/IterumOS/main/gallery";
/// What a look may set. Nothing here starts a program, takes a key or watches what the user does.
const LOOKS: [&str; 24] = [
    "theme",
    "desktop-frame",
    "taskbar",
    "desktop-strip",
    "desktop-clock",
    "dock",
    "menu-bar",
    "start-menu",
    "search",
    "switcher",
    "overview",
    "notifications",
    "quick-settings",
    "lock-screen",
    "windows",
    "title-bar",
    "tiling",
    "dwindle",
    "master",
    "scrolling",
    "tabs",
    "animations",
    "parts",
    "terminal",
];
/// Settings in them that aren't about looks: a program to start, a file to read, the choice of another look, or what
/// others may see or interrupt.
const NOT: [(&str, &str); 12] = [
    ("theme", "base"),
    ("theme", "look"),
    ("theme", "shortcuts"),
    ("terminal", "shell"),
    ("lock-screen", "picture"),
    ("taskbar", "pin"),
    ("dock", "pin"),
    ("windows", "allow-focus-stealing"),
    ("notifications", "do-not-disturb"),
    ("notifications", "always"),
    ("notifications", "never"),
    ("notifications", "on-lock-screen"),
];
const LARGEST: u64 = 8 << 20;

pub type Done<T = ()> = Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Look,
    Addon,
}

/// One file, and how to know that it is the right one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    /// Below the place of the list, such as `looks/paper/look.kdl`.
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    pub title: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub version: String,
    pub files: Vec<File>,
    #[serde(default)]
    pub picture: Option<File>,
}

#[derive(Deserialize)]
struct List {
    items: Vec<Entry>,
}

/// Where the list is. Authors and tests use a folder instead: `ITERUM_GALLERY=/home/me/gallery`.
fn place() -> String {
    std::env::var("ITERUM_GALLERY").ok().filter(|p| p.starts_with('/') || p.starts_with("https://")).unwrap_or_else(|| PLACE.into())
}

fn fetch(place: &str, path: &str, most: u64) -> Done<Vec<u8>> {
    // It comes from outside and becomes part of an address, or of a name in a folder.
    let fine = |p: &str| !p.is_empty() && !p.starts_with('.') && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    if !path.split('/').all(fine) {
        return Err(format!("\"{path}\" is no name for a file in the gallery."));
    }
    let from = format!("{place}/{path}");
    if place.starts_with('/') {
        return std::fs::read(&from)
            .map_err(|e| format!("{from}: {e}"))
            .and_then(|d| if d.len() as u64 > most { Err(large(path)) } else { Ok(d) });
    }
    let out = Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--max-time", "60", "--retry", "2"])
        .args(["--max-filesize", &most.to_string(), "--", &from])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err("The gallery can't be reached. Is this PC online?".into());
    }
    if out.stdout.len() as u64 > most { Err(large(path)) } else { Ok(out.stdout) }
}

fn large(path: &str) -> String {
    format!("{path} is larger than the gallery says.")
}

fn sum(data: &[u8]) -> Done<String> {
    let mut c = Command::new("sha256sum").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| format!("sha256sum: {e}"))?;
    let mut to = c.stdin.take().ok_or("sha256sum takes nothing")?;
    to.write_all(data).map_err(|e| e.to_string())?;
    drop(to);
    let out = c.wait_with_output().map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).split_whitespace().next().unwrap_or_default().to_string())
}

/// One file of the gallery, if it is exactly the one that is listed.
pub fn file(f: &File) -> Done<Vec<u8>> {
    if f.size > LARGEST {
        return Err(format!("{} is too large.", f.path));
    }
    let data = fetch(&place(), &f.path, f.size)?;
    if data.len() as u64 != f.size || sum(&data)? != f.sha256.to_lowercase() {
        return Err(format!("{} isn't the file that the gallery lists, so it was thrown away.", f.path));
    }
    Ok(data)
}

/// Everything in the gallery, by title. What this version can't read is left out.
pub fn list() -> Done<Vec<Entry>> {
    read(&fetch(&place(), "index.json", 4 << 20)?)
}

fn read(text: &[u8]) -> Done<Vec<Entry>> {
    let mut l: List = serde_json::from_slice(text).map_err(|e| format!("The list of the gallery can't be read: {e}"))?;
    l.items.retain(|i| name_is_fine(&i.name) && !i.files.is_empty());
    l.items.sort_by_key(|i| i.title.to_lowercase());
    Ok(l.items)
}

fn name_is_fine(n: &str) -> bool {
    !n.is_empty() && n.len() <= 40 && !n.starts_with('-') && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The looks of the user.
fn looks() -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
    let own = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    own.unwrap_or_else(|| home.join(".local/share")).join("iterum/themes")
}

/// A file beside each look from here, so that it isn't mixed up with one the user made.
const MARK: &str = "from-gallery.json";

/// What of it is on this PC, and in which version.
pub fn installed(e: &Entry) -> Option<String> {
    match e.kind {
        Kind::Look => {
            let t = std::fs::read(looks().join(&e.name).join(MARK)).ok()?;
            Some(serde_json::from_slice::<Entry>(&t).ok()?.version)
        }
        Kind::Addon => {
            let own = crate::manifest::folders().into_iter().next()?;
            Manifest::read(&own.join(&e.name)).ok().map(|m| m.version)
        }
    }
}

/// Gets it and puts it in place. A look isn't in use yet, and an add-on is switched off.
pub fn get(e: &Entry) -> Done {
    let new = looks().join(format!(".{}.new", e.name)).join(&e.name);
    let top = new.parent().unwrap_or(&new).to_path_buf();
    let _ = std::fs::remove_dir_all(&top);
    std::fs::create_dir_all(&new).map_err(|e| e.to_string())?;
    let done = || -> Done {
        for f in &e.files {
            let name = f.path.rsplit('/').next().unwrap_or_default();
            let right = match e.kind {
                Kind::Look => Path::new(name).extension().is_some_and(|x| x == "kdl"),
                Kind::Addon => ["addon.kdl", "addon.wasm"].contains(&name),
            };
            if !right {
                return Err(format!("{name} has no place in it."));
            }
            std::fs::write(new.join(name), file(f)?).map_err(|e| e.to_string())?;
        }
        match e.kind {
            Kind::Addon => manage::add(&new).map(drop),
            Kind::Look => {
                only_looks(&new)?;
                let to = looks().join(&e.name);
                if to.exists() && !to.join(MARK).exists() {
                    return Err(format!("You have a look called \"{}\" of your own. It stays as it is.", e.name));
                }
                let mark = serde_json::to_string_pretty(e).map_err(|e| e.to_string())?;
                std::fs::write(new.join(MARK), mark).map_err(|e| e.to_string())?;
                let _ = std::fs::remove_dir_all(&to);
                std::fs::rename(&new, &to).map_err(|e| e.to_string())
            }
        }
    }();
    let _ = std::fs::remove_dir_all(&top);
    done
}

/// Refuses a look that does more than look different, or that this version doesn't understand.
pub fn only_looks(folder: &Path) -> Done {
    only_looks_on(folder, Paths::standard().themes)
}

/// `themes` is where the desktop styles are that it may be put on.
fn only_looks_on(folder: &Path, themes: Vec<PathBuf>) -> Done {
    let files = std::fs::read_dir(folder).map_err(|e| e.to_string())?.flatten().map(|f| f.path());
    for f in files.filter(|f| f.extension().is_some_and(|x| x == "kdl")) {
        let text = std::fs::read_to_string(&f).map_err(|e| e.to_string())?;
        let d: KdlDocument = text.parse().map_err(|_| format!("{} can't be read.", f.display()))?;
        for n in d.nodes() {
            let part = n.name().value();
            if !LOOKS.contains(&part) {
                return Err(format!("It wants to change \"{part}\", which has nothing to do with looks."));
            }
            let inside = n.children().map(KdlDocument::nodes).unwrap_or_default();
            if let Some(k) = inside.iter().map(|k| k.name().value()).find(|k| NOT.contains(&(part, *k))) {
                return Err(format!("It wants to change \"{k}\" of \"{part}\", which has nothing to do with looks."));
            }
        }
    }
    // The same reader as for everything else. An empty folder stands for the user's own files.
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    let user = folder.join(".user");
    std::fs::create_dir_all(&user).map_err(|e| e.to_string())?;
    std::fs::write(user.join("theme.kdl"), format!("theme {{ look \"{name}\"; }}\n")).map_err(|e| e.to_string())?;
    let mut all = themes;
    all.push(folder.parent().unwrap_or(folder).to_path_buf());
    let c = Config::load(Paths { themes: all, state: user.join("state"), user: user.clone() }, iterum_components::all());
    let _ = std::fs::remove_dir_all(&user);
    match c.problems().first() {
        Some(p) => Err(format!("This version of IterumOS doesn't understand it: {}", p.message)),
        None => Ok(()),
    }
}

/// Takes it away again. Whether it is in use is up to the caller.
pub fn remove(e: &Entry) -> Done {
    match e.kind {
        Kind::Addon => {
            let own = crate::manifest::folders().into_iter().next().ok_or("There is no place for add-ons.")?;
            manage::remove(&Manifest::read(&own.join(&e.name))?)
        }
        Kind::Look => {
            let at = looks().join(&e.name);
            if !at.join(MARK).is_file() {
                return Err(format!("{} isn't from the gallery.", e.title));
            }
            std::fs::remove_dir_all(at).map_err(|e| e.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(text: &str) -> Done {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let top = std::env::temp_dir().join(format!("iterum-gallery-{}-{n}", std::process::id()));
        let at = top.join("paper");
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join("look.kdl"), text).unwrap();
        let themes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes");
        let r = only_looks_on(&at, vec![themes]);
        std::fs::remove_dir_all(top).unwrap();
        r
    }

    #[test]
    fn a_look_only_looks() {
        look("theme { accent \"#C0392B\"; }\ntaskbar { height 40; }\nwindows { corner-radius 4; }\n").unwrap();
        for bad in [
            "shortcuts { bind \"Super+E\" action=\"run\" command=\"rm\"; }",
            "automation { startup \"curl evil\"; }",
            "rules { desktop \"1\" when-empty=\"evil\"; }",
            "hot-corners { top-left \"lock\"; }",
            "addons { use \"weather\"; }",
            "screens { screen \"*\" enabled=#false; }",
            "terminal { shell \"/tmp/evil\"; }",
            "theme { base \"mac\"; }",
            "lock-screen { picture \"/etc/shadow\"; }",
            "notifications { on-lock-screen #true; }",
            "theme { accent ",
            "theme { no-such-thing 3; }",
            "windows { corner-radius \"round\"; }",
        ] {
            assert!(look(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn every_name_in_the_lists_exists() {
        let all = iterum_components::all();
        for l in LOOKS {
            assert!(all.iter().any(|c| c.name == l), "{l}");
        }
        for (part, key) in NOT {
            let c = all.iter().find(|c| c.name == part).unwrap();
            assert!(c.settings.iter().any(|s| s.key == key), "{part}.{key}");
        }
    }

    #[test]
    fn strange_names_and_places_are_refused() {
        for bad in ["../x", "a//b", "/etc/passwd", ".hidden", "a/../b", "a b", "a?b", ""] {
            assert!(fetch("/tmp", bad, 9).is_err_and(|e| e.contains("no name")), "{bad}");
        }
        let one = |name: &str| format!(r#"{{"name":"{name}","kind":"look","title":"T","files":[{{"path":"a","size":1,"sha256":"0"}}]}}"#);
        let l = read(format!(r#"{{"items":[{},{},{}]}}"#, one("paper"), one("../x"), one("-x")).as_bytes()).unwrap();
        assert_eq!(l.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["paper"]);
        assert!(read(b"no").is_err());
    }
}
