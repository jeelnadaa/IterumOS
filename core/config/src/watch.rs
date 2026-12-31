// SPDX-License-Identifier: GPL-3.0-or-later
//! Tells a program when a config file changed, without checking over and over.

use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::{fs, io};

use rustix::fs::inotify;

use crate::Paths;

pub struct Watcher {
    fd: OwnedFd,
    paths: Paths,
}

fn interesting() -> inotify::WatchFlags {
    use inotify::WatchFlags as F;
    F::CLOSE_WRITE | F::MOVED_TO | F::MOVED_FROM | F::DELETE | F::CREATE | F::ONLYDIR
}

impl Watcher {
    pub fn new(paths: &Paths) -> io::Result<Self> {
        let fd = inotify::init(inotify::CreateFlags::CLOEXEC | inotify::CreateFlags::NONBLOCK)?;
        fs::create_dir_all(&paths.user)?;
        let watcher = Self { fd, paths: paths.clone() };
        watcher.refresh();
        Ok(watcher)
    }

    /// Watching the same folder twice is harmless, so this can run after every change.
    fn refresh(&self) {
        let mut folders: Vec<PathBuf> = vec![self.paths.user.clone(), self.paths.user.join("designs"), self.paths.user.join("apps")];
        for themes in &self.paths.themes {
            folders.push(themes.clone());
            folders.extend(entries(themes).into_iter().filter(|p| p.is_dir()));
        }
        // Files that are links change in the folder they point to.
        folders.extend(
            entries(&self.paths.user)
                .iter()
                .filter(|p| p.is_symlink())
                .filter_map(|p| Some(fs::canonicalize(p).ok()?.parent()?.to_path_buf())),
        );
        for f in folders {
            let _ = inotify::add_watch(&self.fd, &f, interesting());
        }
    }

    /// Call when [`AsFd::as_fd`] is readable. True if a config file may have changed.
    pub fn changed(&self) -> bool {
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut reader = inotify::Reader::new(&self.fd, &mut buffer);
        let mut changed = false;
        while let Ok(event) = reader.next() {
            let name = event.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let created_only = event.events().contains(inotify::ReadFlags::CREATE) && !event.events().contains(inotify::ReadFlags::ISDIR);
            // A new link appears with CREATE alone; a new normal file is followed by CLOSE_WRITE.
            let link = created_only && self.paths.user.join(&name).is_symlink();
            changed |= (!created_only || link) && !name.starts_with('.');
        }
        if changed {
            self.refresh();
        }
        changed
    }
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder).map(|d| d.filter_map(|e| Some(e.ok()?.path())).collect()).unwrap_or_default()
}

impl AsFd for Watcher {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}
