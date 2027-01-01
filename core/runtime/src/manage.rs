// SPDX-License-Identifier: GPL-3.0-or-later
//! Switching add-ons on and off, and what they may do. Settings and `iterumctl` both do it with this.

use std::path::{Path, PathBuf};

use iterum_components::Addons;

use crate::{Manifest, Right};

/// With one add-on switched on or off. What it may do is given with switching it on, and taken with switching
/// it off, so nothing old is left when somebody tries it again later.
pub fn switched(set: &Addons, m: &Manifest, on: bool) -> Addons {
    let begins = format!("{} ", m.name);
    let mut new = set.clone();
    new.used.retain(|u| *u != m.name);
    new.allowed.retain(|a| !a.starts_with(&begins));
    if on {
        new.used.push(m.name.clone());
        new.allowed.extend(m.wants.iter().map(|r| Addons::line(&m.name, r.words())));
    } else {
        // Its place goes too, so that nothing of it is left.
        new = new.placed(&m.name, None);
    }
    new
}

/// With one right given or taken.
pub fn allowed(set: &Addons, m: &Manifest, right: &Right, on: bool) -> Addons {
    let line = Addons::line(&m.name, right.words());
    let mut new = set.clone();
    new.allowed.retain(|a| *a != line);
    if on {
        new.allowed.push(line);
    }
    new
}

fn own_folder() -> Result<PathBuf, String> {
    crate::manifest::folders().into_iter().next().ok_or_else(|| "There is no place for add-ons.".into())
}

/// Copies an add-on from a folder to where those of the user are. It stays switched off.
pub fn add(from: &Path) -> Result<Manifest, String> {
    let from = from.canonicalize().map_err(|e| format!("{}: {e}", from.display()))?;
    let m = Manifest::read(&from)?;
    let to = own_folder()?.join(&m.name);
    if to == from {
        return Ok(m);
    }
    // Only what an add-on consists of. A folder can hold anything, also links to elsewhere.
    let bad = |e: std::io::Error| e.to_string();
    let new = to.with_extension("new");
    let _ = std::fs::remove_dir_all(&new);
    std::fs::create_dir_all(&new).map_err(bad)?;
    for f in ["addon.kdl", "addon.wasm"] {
        std::fs::write(new.join(f), std::fs::read(from.join(f)).map_err(bad)?).map_err(bad)?;
    }
    let _ = std::fs::remove_dir_all(&to);
    std::fs::rename(&new, &to).map_err(bad)?;
    Manifest::read(&to)
}

/// Deletes an add-on of the user. Those of the system belong to a package.
pub fn remove(m: &Manifest) -> Result<(), String> {
    if m.folder.parent() != Some(own_folder()?.as_path()) {
        return Err(format!("{} comes with the system. It can only be switched off.", m.title));
    }
    std::fs::remove_dir_all(&m.folder).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock() -> Manifest {
        Manifest {
            name: "clock".into(),
            title: "Clock".into(),
            about: String::new(),
            version: "1".into(),
            author: String::new(),
            license: String::new(),
            wants: vec![Right::Network("a.org".into()), Right::Clipboard],
            folder: "/x/clock".into(),
        }
    }

    #[test]
    fn rights_come_and_go_with_the_switch() {
        let set = Addons {
            used: vec!["clock-two".into()],
            allowed: vec!["clock-two clipboard".into(), "clock run old".into()],
            desktop: vec!["clock-two 10 10".into()],
        };
        let on = switched(&set, &clock(), true);
        assert_eq!(on.used, ["clock-two", "clock"]);
        assert_eq!(on.allowed, ["clock-two clipboard", "clock network a.org", "clock clipboard"], "nothing old is left");
        assert!(on.allows("clock", Right::Clipboard.words()) && !on.allows("clock", Right::Run("old".into()).words()));
        let less = allowed(&on, &clock(), &Right::Clipboard, false);
        assert!(!less.allows("clock", Right::Clipboard.words()) && less.allows("clock-two", Right::Clipboard.words()));
        // Switched off, nothing of it is left, not even its place. Another one with a similar name keeps its own.
        let off = switched(&on.placed("clock", Some((0.5, 0.5))), &clock(), false);
        assert_eq!(off, Addons { allowed: vec!["clock-two clipboard".into()], ..set });
    }
}
