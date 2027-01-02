// SPDX-License-Identifier: GPL-3.0-or-later
//! Which program used the camera, the microphone or the screen, and when (SPEC section 10).
//!
//! It is written by the desktop and stays on this PC, in the folder of the user, for thirty days.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Older ones are forgotten.
const DAYS: u64 = 30;
/// A program that asks for the microphone again and again must not fill the disk.
const MOST: usize = 1000;
/// Away for less than this and back is still one use: a call that changes its microphone, for example.
const PAUSE: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    Camera,
    Microphone,
    Screen,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Use {
    pub what: What,
    /// The program.
    pub who: String,
    /// Seconds since 1970.
    pub from: u64,
    /// Not there while it goes on.
    pub until: Option<u64>,
}

pub fn file() -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
    let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    state.unwrap_or_else(|| home.join(".local/state")).join("iterum/privacy.jsonl")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Every use, the newest first. A line that can't be read is left out.
pub fn read(file: &Path) -> Vec<Use> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let mut all: Vec<Use> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    all.sort_by_key(|u| std::cmp::Reverse(u.from));
    all
}

/// Nothing is remembered any more.
pub fn forget(file: &Path) -> io::Result<()> {
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Keeps what is going on now, and writes it down when that changes.
pub struct Log {
    file: PathBuf,
    now: BTreeMap<What, Vec<String>>,
}

impl Log {
    /// What was still open when the desktop ended last time is closed: nobody knows when it stopped.
    pub fn new(file: PathBuf) -> Self {
        let log = Self { file, now: BTreeMap::new() };
        let mut all = read(&log.file);
        if all.iter().any(|u| u.until.is_none()) {
            for u in all.iter_mut().filter(|u| u.until.is_none()) {
                u.until = Some(u.from);
            }
            log.write(all);
        }
        log
    }

    /// These programs use it now, and no others.
    pub fn update(&mut self, what: What, who: &[String]) {
        self.update_at(what, who, now());
    }

    fn update_at(&mut self, what: What, who: &[String], time: u64) {
        let before = self.now.get(&what).cloned().unwrap_or_default();
        let mut who = who.to_vec();
        who.sort();
        who.dedup();
        if before == who {
            return;
        }
        // Read anew each time, because somebody may have emptied it meanwhile.
        let mut all = read(&self.file);
        for w in before.iter().filter(|w| !who.contains(w)) {
            if let Some(u) = all.iter_mut().find(|u| u.what == what && u.who == *w && u.until.is_none()) {
                u.until = Some(time);
            }
        }
        for w in who.iter().filter(|w| !before.contains(w)) {
            let again = all.iter_mut().find(|u| u.what == what && u.who == *w && u.until.is_some_and(|t| time.saturating_sub(t) <= PAUSE));
            match again {
                Some(u) => u.until = None,
                None => all.insert(0, Use { what, who: w.clone(), from: time, until: None }),
            }
        }
        all.retain(|u| time.saturating_sub(u.from) < DAYS * 86_400);
        all.truncate(MOST);
        self.write(all);
        self.now.insert(what, who);
    }

    fn write(&self, mut all: Vec<Use>) {
        all.reverse();
        let text: String = all.iter().filter_map(|u| serde_json::to_string(u).ok()).map(|l| l + "\n").collect();
        let save = || -> io::Result<()> {
            std::fs::create_dir_all(self.file.parent().unwrap_or(Path::new(".")))?;
            let new = self.file.with_extension("new");
            std::fs::write(&new, text)?;
            std::fs::rename(&new, &self.file)
        };
        if let Err(e) = save() {
            eprintln!("What was used can't be written down: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_are_written_down_from_begin_to_end() {
        let f = std::env::temp_dir().join(format!("iterum-privacy-{}/p.jsonl", std::process::id()));
        let _ = std::fs::remove_dir_all(f.parent().unwrap());
        let who = |l: &[&str]| l.iter().map(ToString::to_string).collect::<Vec<_>>();
        let day = 86_400;
        let mut log = Log::new(f.clone());
        log.update_at(What::Microphone, &who(&["Old"]), 100);
        log.update_at(What::Microphone, &[], 200);
        let t = 100 + DAYS * day + 10;
        log.update_at(What::Microphone, &who(&["Zoom", "Zoom", "Firefox"]), t);
        log.update_at(What::Camera, &who(&["Zoom"]), t + 1);
        log.update_at(What::Microphone, &who(&["Zoom"]), t + 60);
        log.update_at(What::Microphone, &[], t + 70);
        // Back after a moment: the same call.
        log.update_at(What::Microphone, &who(&["Zoom"]), t + 72);
        log.update_at(What::Microphone, &[], t + 90);
        log.update_at(What::Microphone, &who(&["Zoom"]), t + 200);
        let got: Vec<_> = read(&f).into_iter().map(|u| (u.what, u.who, u.from - t, u.until.map(|x| x - t))).collect();
        assert_eq!(got.len(), 4, "{got:?}");
        assert_eq!(got[0], (What::Microphone, "Zoom".into(), 200, None));
        assert!(
            got.contains(&(What::Microphone, "Zoom".into(), 0, Some(90)))
                && got.contains(&(What::Microphone, "Firefox".into(), 0, Some(60)))
        );
        assert!(got.contains(&(What::Camera, "Zoom".into(), 1, None)));
        // The desktop ended in the middle.
        let _ = Log::new(f.clone());
        assert!(read(&f).iter().all(|u| u.until.is_some()));
        forget(&f).unwrap();
        forget(&f).unwrap();
        assert!(read(&f).is_empty());
        std::fs::remove_dir_all(f.parent().unwrap()).unwrap();
    }
}
