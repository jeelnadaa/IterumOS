// SPDX-License-Identifier: GPL-3.0-or-later
//! What the assistant did, for looking back. It stays on this PC, and what was written into a field is not in it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::step::Step;

/// How long it is kept, and how many at most.
const DAYS: u64 = 30;
const MOST: usize = 2000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Seconds since 1970.
    pub at: u64,
    pub step: Step,
    /// Why it wasn't done. Empty if it was.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub not: String,
}

/// Where the files of the assistant are that aren't settings.
pub fn folder() -> PathBuf {
    let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    state.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state")).join("iterum/kuroko")
}

pub fn file() -> PathBuf {
    folder().join("log")
}

/// Without anything that may be private: what was typed can be a letter, or a password in the wrong field.
fn without_words(s: &Step) -> Step {
    let hide = |t: &str| format!("({} letters)", t.chars().count());
    match s {
        Step::Type { text } => Step::Type { text: hide(text) },
        Step::Fill { name, text } => Step::Fill { name: name.clone(), text: hide(text) },
        Step::Do { action, to, app, window } if action == "type-text" => {
            Step::Do { action: action.clone(), to: hide(to), app: app.clone(), window: *window }
        }
        s => s.clone(),
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn add(to: &Path, step: &Step, not: &str) -> std::io::Result<()> {
    let e = Entry { at: now(), step: without_words(step), not: not.into() };
    std::fs::create_dir_all(to.parent().unwrap_or(to))?;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(to)?;
    f.write_all(format!("{}\n", serde_json::to_string(&e).map_err(std::io::Error::other)?).as_bytes())
}

/// The newest first.
pub fn read(from: &Path) -> Vec<Entry> {
    let text = std::fs::read_to_string(from).unwrap_or_default();
    text.lines().rev().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// Takes away what is too old. Once when the service starts is often enough.
pub fn tidy(at: &Path) -> std::io::Result<()> {
    let all = read(at);
    let oldest = now().saturating_sub(DAYS * 86_400);
    let keep: Vec<&Entry> = all.iter().filter(|e| e.at >= oldest).take(MOST).collect();
    if keep.len() == all.len() {
        return Ok(());
    }
    let text: String = keep.iter().rev().filter_map(|e| serde_json::to_string(e).ok()).map(|l| l + "\n").collect();
    let new = at.with_extension("new");
    std::fs::write(&new, text)?;
    std::fs::rename(new, at)
}

pub fn forget(at: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(at) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_kept_without_private_words_and_not_for_ever() {
        let f = std::env::temp_dir().join(format!("iterum-kuroko-log-{}", std::process::id()));
        let _ = std::fs::remove_file(&f);
        add(&f, &Step::open("files"), "").unwrap();
        add(&f, &Step::Type { text: "my secret".into() }, "").unwrap();
        add(&f, &Step::to("type-text", "my secret"), "You said no.").unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        assert!(!text.contains("secret") && text.contains("(9 letters)"));
        let all = read(&f);
        assert_eq!((all.len(), all[2].step.clone(), all[0].not.as_str()), (3, Step::open("files"), "You said no."));
        std::fs::write(&f, format!("{{\"at\":5,\"step\":{{\"step\":\"undo\"}}}}\nbroken\n{text}")).unwrap();
        tidy(&f).unwrap();
        assert_eq!(read(&f), all);
        forget(&f).unwrap();
        forget(&f).unwrap();
        assert!(read(&f).is_empty());
    }
}
