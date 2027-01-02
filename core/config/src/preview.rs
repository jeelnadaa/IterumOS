// SPDX-License-Identifier: GPL-3.0-or-later
//! Seeing something on the real desktop before choosing it (SPEC section 5.11).
//!
//! What is tried out is a layer of its own above everything else, in a file beside the history. The user's files aren't
//! touched, and nothing is in the history. It goes away with the file, or with the program that wrote it.

use std::fs;
use std::path::PathBuf;

use crate::{Change, Config, Error, snippet};

/// The folder is watched by every program, and has nothing else in it.
pub(crate) const FOLDER: &str = "preview";
const FILE: &str = "preview.kdl";
const OWNER: &str = "// Tried out by program ";

impl Config {
    pub(crate) fn preview_file(&self) -> PathBuf {
        self.paths().state.join(FOLDER).join(FILE)
    }

    /// Shows these values for now. What was tried out before is over.
    pub fn preview(&mut self, changes: &[Change]) -> Result<(), Error> {
        let mut text = format!("{OWNER}{}\n", std::process::id());
        for c in changes {
            let (info, s) = self.find(&c.component, &c.key)?;
            let value = match &c.value {
                Some(v) => s.check(v.clone())?,
                // Back to the theme is a value too, for somebody who looks at it.
                None => s.default.clone(),
            };
            text.push_str(&snippet(info, s, &value));
        }
        let file = self.preview_file();
        let io = |e| Error::Io(file.clone(), e);
        fs::create_dir_all(file.parent().expect("it has one")).map_err(io)?;
        // In one step, so that nobody reads half of it.
        let new = file.with_file_name(".new");
        fs::write(&new, text).and_then(|()| fs::rename(&new, &file)).map_err(io)?;
        self.reload();
        Ok(())
    }

    /// Everything is as it was.
    pub fn end_preview(&mut self) {
        if fs::remove_file(self.preview_file()).is_ok() {
            self.reload();
        }
    }

    pub fn is_preview(&self) -> bool {
        self.preview_file().is_file()
    }

    /// Whether the program that shows something has ended and left it behind.
    pub fn preview_is_left(&self) -> bool {
        let Ok(text) = fs::read_to_string(self.preview_file()) else { return false };
        let owner = text.lines().next().and_then(|l| l.strip_prefix(OWNER)?.trim().parse::<u32>().ok());
        cfg!(target_os = "linux") && owner.is_none_or(|p| !PathBuf::from(format!("/proc/{p}")).exists())
    }
}
