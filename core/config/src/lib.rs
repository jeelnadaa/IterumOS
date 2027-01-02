// SPDX-License-Identifier: GPL-3.0-or-later
//! The config files of IterumOS.
//!
//! * [`Config`] reads every layer, checks it, and gives each program its settings.
//! * [`Config::set`] changes one setting in the user's file and leaves the rest
//!   of the file exactly as it was: comments, order and spacing.
//! * Every change can be undone, including edits made by hand.
//! * The user's CSS can say all of it too, and comes last (see `iterum_css`).
//! * A broken file never breaks the desktop: the last working version stays.

mod css;
mod edit;
mod history;
mod load;
mod looks;
mod preview;
mod read;
#[cfg(target_os = "linux")]
mod watch;

use std::fmt;
use std::path::PathBuf;

pub use css::{Layer, set_evening};
pub use edit::{node_text, snippet};
pub use history::Entry;
pub use load::{Change, Config, Origin, Paths, Scope, is_safe};
pub use looks::PICTURE;
pub use read::parse_value;
#[cfg(target_os = "linux")]
pub use watch::Watcher;

/// Something wrong in a file, with the place and what to do.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Diagnostic {
    pub file: PathBuf,
    pub line: usize,
    pub column: usize,
    pub message: String,
    pub hint: String,
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}: {}", self.file.display(), self.line, self.column, self.message)?;
        if self.hint.is_empty() { Ok(()) } else { write!(f, " {}", self.hint) }
    }
}

/// Reads one component from a text, for files outside the config folder. Any mistake is an error.
pub fn read_one<C: iterum_schema::Component>(path: &std::path::Path, text: &str) -> Result<C, Vec<Diagnostic>> {
    let source = read::parse(path, text).map_err(|d| vec![d])?;
    let mut problems = Vec::new();
    let values = read::component(C::info(), &source, &mut problems);
    read::strays(&[C::info()], &source, &mut problems);
    if problems.is_empty() { Ok(C::from_values(&values)) } else { Err(problems) }
}

#[derive(Debug)]
pub enum Error {
    /// The value or the name is not allowed.
    Problem(iterum_schema::Problem),
    /// The user's file can't be read as it is, so it is not touched.
    Broken(Diagnostic),
    Io(PathBuf, std::io::Error),
    NothingToUndo,
    NothingToRedo,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Problem(p) => p.fmt(f),
            Self::Broken(d) => write!(f, "The file has a mistake, so it was not changed. {d}"),
            Self::Io(path, e) => write!(f, "{}: {e}", path.display()),
            Self::NothingToUndo => f.write_str("There is nothing to undo."),
            Self::NothingToRedo => f.write_str("There is nothing to redo."),
        }
    }
}

impl std::error::Error for Error {}

impl From<iterum_schema::Problem> for Error {
    fn from(p: iterum_schema::Problem) -> Self {
        Self::Problem(p)
    }
}
