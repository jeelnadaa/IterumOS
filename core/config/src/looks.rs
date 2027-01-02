// SPDX-License-Identifier: GPL-3.0-or-later
//! Looks that the user keeps with a name (SPEC section 5.11, "My looks").
//!
//! A look is a folder with what the user chose about how things look: one file with settings, and the CSS. Going to
//! another one is one step in the history, so it can be taken back like everything else.

use std::fs;
use std::path::PathBuf;

use iterum_css::settings::is_open;
use iterum_schema::{ComponentInfo, Kind, Problem, Setting};

use crate::history::{Entry, FileChange, History};
use crate::read;
use crate::{Change, Config, Error, Scope, snippet};

const SETTINGS: &str = "look.kdl";
const STYLE: &str = "style.css";
/// A small picture of the desktop, when there is one.
pub const PICTURE: &str = "picture.png";

/// Whether a setting belongs to the look. Shortcuts, commands and the like stay with the user.
fn looks_like(info: &ComponentInfo, s: &Setting) -> bool {
    let theirs = matches!((info.name, s.key), ("theme", "base" | "look"));
    let single = info.name == "parts" || (info.name == "animations" && matches!(s.kind, Kind::Records { .. }));
    // Programs on the bar are no matter of looks.
    theirs
        || single
        || (is_open(info, s) && !matches!((info.name, s.key), ("taskbar" | "dock", "pin") | ("file-manager" | "vscode" | "firefox", _)))
}

impl Config {
    fn looks_folder(&self) -> PathBuf {
        self.paths().state.join("looks")
    }

    fn look_folder(&self, name: &str) -> Result<PathBuf, Error> {
        let good = !name.trim().is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', '\0', '\n']) && name.len() <= 80;
        if !good {
            return Err(Error::Problem(Problem::new("That can't be the name of a look.", "Use letters and numbers, such as \"Evening\".")));
        }
        Ok(self.looks_folder().join(name.trim()))
    }

    /// The looks that were kept, by name, and the picture of each.
    pub fn looks(&self) -> Vec<(String, Option<PathBuf>)> {
        let mut all: Vec<(String, Option<PathBuf>)> = fs::read_dir(self.looks_folder())
            .map(|d| {
                d.filter_map(|e| Some(e.ok()?.path()))
                    .filter(|p| p.join(SETTINGS).is_file())
                    .filter_map(|p| Some((p.file_name()?.to_string_lossy().into_owned(), Some(p.join(PICTURE)).filter(|f| f.is_file()))))
                    .filter(|(n, _)| !n.starts_with('.'))
                    .collect()
            })
            .unwrap_or_default();
        all.sort_by_key(|(n, _)| n.to_lowercase());
        all
    }

    /// Keeps the look of now, and tells where its picture belongs. One of the same name is replaced.
    pub fn keep_look(&self, name: &str) -> Result<PathBuf, Error> {
        let folder = self.look_folder(name)?;
        let mut text = format!("// The look \"{}\", kept by IterumOS.\n", name.trim().replace('"', "'"));
        for info in self.components() {
            for s in info.settings.iter().filter(|s| looks_like(info, s)) {
                if let Some(v) = self.chosen(info.name, s.key) {
                    text.push_str(&snippet(info, s, &v));
                }
            }
        }
        let io = |p: &PathBuf| {
            let p = p.clone();
            move |e| Error::Io(p, e)
        };
        fs::create_dir_all(&folder).map_err(io(&folder))?;
        let (settings, style) = (folder.join(SETTINGS), folder.join(STYLE));
        fs::write(&settings, text).map_err(io(&settings))?;
        match fs::read(self.paths().user.join(STYLE)) {
            Ok(css) => fs::write(&style, css).map_err(io(&style))?,
            Err(_) => {
                let _ = fs::remove_file(&style);
            }
        }
        Ok(folder.join(PICTURE))
    }

    /// What would change with a look that was kept. Its CSS comes on top of that.
    pub fn look_changes(&self, name: &str) -> Result<Vec<Change>, Error> {
        let file = self.look_folder(name)?.join(SETTINGS);
        let text = fs::read_to_string(&file).map_err(|_| {
            let all: Vec<String> = self.looks().into_iter().map(|(n, _)| n).collect();
            let hint = if all.is_empty() { "None was kept yet.".to_string() } else { format!("There are: {}.", all.join(", ")) };
            Error::Problem(Problem::new(format!("There is no look \"{name}\"."), hint))
        })?;
        let source = read::parse(&file, &text).map_err(Error::Broken)?;
        let mut changes = vec![];
        for info in self.components() {
            let mut values = read::component(info, &source, &mut vec![]);
            for s in info.settings.iter().filter(|s| looks_like(info, s)) {
                let (new, now) = (values.remove(s.key), self.chosen(info.name, s.key));
                if new != now {
                    changes.push(Change { component: info.name.into(), key: s.key.into(), value: new });
                }
            }
        }
        // The style decides what the rest starts from, so it comes first.
        changes.sort_by_key(|c| (c.component.as_str(), c.key.as_str()) != ("theme", "base"));
        Ok(changes)
    }

    /// Goes to a look that was kept. What isn't a matter of looks stays.
    pub fn use_look(&mut self, name: &str) -> Result<(), Error> {
        let folder = self.look_folder(name)?;
        self.set_scope(Scope::Everything);
        let changes = self.look_changes(name)?;
        // Its shortcuts don't come along (DECISIONS 44), which `apply` sees to.
        let title = format!("Look: {}", name.trim());
        let before = self.history().len();
        self.apply(&title, &changes)?;
        let style = self.paths().user.join(STYLE);
        let new = fs::read_to_string(folder.join(STYLE)).ok();
        let old = fs::read_to_string(&style).ok();
        if new != old {
            let _lock = self.lock()?;
            let state = self.paths().state.clone();
            let change = FileChange { path: style, before: old, after: new };
            crate::load::write_all(std::slice::from_ref(&change), false)?;
            let mut history = History::load(&state);
            history.add(Entry::new(&title, vec![change], vec![]));
            let n = history.entries.len().saturating_sub(before);
            history.join_last(n);
            history.save(&state).map_err(|e| Error::Io(state.clone(), e))?;
        }
        self.reload();
        Ok(())
    }

    /// The name of the one after the look of now, for going through them with a key.
    pub fn next_look(&self) -> Option<String> {
        let all = self.looks();
        let style = fs::read_to_string(self.paths().user.join(STYLE)).ok();
        let here = all.iter().position(|(n, _)| {
            let folder = self.looks_folder().join(n);
            let Some(source) = fs::read_to_string(folder.join(SETTINGS)).ok().and_then(|t| read::parse(&folder.join(SETTINGS), &t).ok())
            else {
                return false;
            };
            fs::read_to_string(folder.join(STYLE)).ok() == style
                && self.components().iter().all(|info| {
                    let values = read::component(info, &source, &mut vec![]);
                    info.settings
                        .iter()
                        .filter(|s| looks_like(info, s))
                        .all(|s| values.get(s.key) == self.chosen(info.name, s.key).as_ref())
                })
        });
        let next = here.map_or(0, |i| i + 1);
        all.get(next % all.len().max(1)).map(|(n, _)| n.clone())
    }

    pub fn forget_look(&self, name: &str) -> Result<(), Error> {
        let folder = self.look_folder(name)?;
        if !folder.join(SETTINGS).is_file() {
            return Err(Error::Problem(Problem::new(format!("There is no look \"{name}\"."), "")));
        }
        for f in [SETTINGS, STYLE, PICTURE] {
            let _ = fs::remove_file(folder.join(f));
        }
        fs::remove_dir(&folder).map_err(|e| Error::Io(folder.clone(), e))
    }
}
