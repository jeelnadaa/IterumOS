// SPDX-License-Identifier: GPL-3.0-or-later
//! Every change to the user's files, so any of them can be taken back.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs, io};

use iterum_schema::Value;
use serde::{Deserialize, Serialize};

const KEEP: usize = 100;
/// Moving a slider makes many changes. Those this close together count as one.
const JOIN_SECONDS: u64 = 2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileChange {
    pub path: PathBuf,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingChange {
    pub component: String,
    pub key: String,
    /// What the user's own files said. `None` when the theme's value was used.
    pub before: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Seconds since 1970.
    pub time: u64,
    pub title: String,
    pub files: Vec<FileChange>,
    pub settings: Vec<SettingChange>,
    pub undone: bool,
}

impl Entry {
    pub fn new(title: &str, files: Vec<FileChange>, settings: Vec<SettingChange>) -> Self {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Self { time, title: title.into(), files, settings, undone: false }
    }
}

#[derive(Default)]
pub struct History {
    pub entries: Vec<Entry>,
}

fn file(state: &Path) -> PathBuf {
    state.join("history.jsonl")
}

impl History {
    /// Lines that can't be read are dropped: losing old history must not block a change.
    pub fn load(state: &Path) -> Self {
        let text = fs::read_to_string(file(state)).unwrap_or_default();
        Self { entries: text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect() }
    }

    pub fn save(&self, state: &Path) -> io::Result<()> {
        let first = self.entries.len().saturating_sub(KEEP);
        let mut text = String::new();
        for e in &self.entries[first..] {
            text.push_str(&serde_json::to_string(e).map_err(io::Error::other)?);
            text.push('\n');
        }
        let temporary = state.join(format!(".history.{}.new", std::process::id()));
        fs::write(&temporary, text)?;
        fs::rename(&temporary, file(state))
    }

    pub fn add(&mut self, entry: Entry) {
        let undone = self.entries.iter().any(|e| e.undone);
        self.entries.retain(|e| !e.undone);
        if !undone
            && let Some(last) = self.entries.last_mut()
            && entry.time.saturating_sub(last.time) <= JOIN_SECONDS
            // Typing in the editor for CSS is one step too, as long as it goes on.
            && (!entry.settings.is_empty() || (entry.title == last.title && entry.files.iter().all(|f| f.path.extension().is_some_and(|e| e == "css"))))
            && last.settings.len() == entry.settings.len()
            && last.settings.iter().zip(&entry.settings).all(|(a, b)| (&a.component, &a.key) == (&b.component, &b.key))
            && last.files.len() == entry.files.len()
            && last.files.iter().zip(&entry.files).all(|(a, b)| a.path == b.path && a.after == b.before)
        {
            last.time = entry.time;
            for (a, b) in last.files.iter_mut().zip(entry.files) {
                a.after = b.after;
            }
            return;
        }
        self.entries.push(entry);
    }

    /// Makes the newest changes one, so that a single undo takes all of them back.
    pub fn join_last(&mut self, n: usize) {
        if n < 2 || self.entries.len() < n || self.entries.iter().any(|e| e.undone) {
            return;
        }
        let mut all = self.entries.split_off(self.entries.len() - n).into_iter();
        let Some(mut one) = all.next() else { return };
        for e in all {
            one.time = e.time;
            for f in e.files {
                match one.files.iter_mut().find(|o| o.path == f.path) {
                    Some(o) => o.after = f.after,
                    None => one.files.push(f),
                }
            }
            for s in e.settings {
                // What it was before the first of them is what an undo brings back.
                if !one.settings.iter().any(|o| (&o.component, &o.key) == (&s.component, &s.key)) {
                    one.settings.push(s);
                }
            }
        }
        self.entries.push(one);
    }

    /// The text we last left in a file. `None` if we never touched it.
    fn known(&self, path: &Path) -> Option<&Option<String>> {
        // Undone entries are always the newest, so the first of them decides.
        let undone = self.entries.iter().find(|e| e.undone && e.files.iter().any(|f| f.path == path));
        let pick = |e: &'_ Entry| e.files.iter().position(|f| f.path == path);
        if let Some(e) = undone {
            return pick(e).map(|i| &e.files[i].before);
        }
        self.entries.iter().rev().find_map(|e| pick(e).map(|i| &e.files[i].after))
    }

    /// Adds edits the user made in a text editor, so they can be undone too.
    pub fn note_hand_edits(&mut self, folder: &Path) {
        let mut paths: Vec<PathBuf> =
            self.entries.iter().flat_map(|e| e.files.iter().map(|f| f.path.clone())).filter(|p| p.starts_with(folder)).collect();
        paths.sort();
        paths.dedup();
        for path in paths {
            let now = match fs::read_to_string(&path) {
                Ok(t) => Some(t),
                Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                Err(_) => continue,
            };
            let Some(before) = self.known(&path).cloned() else { continue };
            if before != now {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.add(Entry::new(&format!("Edited {name} by hand"), vec![FileChange { path, before, after: now }], vec![]));
            }
        }
    }

    pub fn back(&mut self) -> Option<Entry> {
        let e = self.entries.iter_mut().rfind(|e| !e.undone)?;
        e.undone = true;
        Some(e.clone())
    }

    pub fn forward(&mut self) -> Option<Entry> {
        let e = self.entries.iter_mut().find(|e| e.undone)?;
        e.undone = false;
        Some(e.clone())
    }
}
