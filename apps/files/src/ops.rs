// SPDX-License-Identifier: GPL-3.0-or-later
//! Copying, moving, deleting and undoing. No windows here, so it can be tested.
//!
//! The rules that protect people's files:
//!
//! * A copy is written under a temporary name and only then takes its real name.
//!   Whatever stops it, the file that was there before is still whole.
//! * Moving to another disk deletes the original only after the copy succeeded.
//! * One failure doesn't stop the rest, and every failure is reported.

use gtk::gio::prelude::*;
use gtk::{gio, glib};
use iterum_ui::tr;

/// What to do when the name is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// Replaces files, and merges folders.
    Replace,
    Skip,
    /// Gives the new one another name.
    KeepBoth,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Copy {
        from: Vec<gio::File>,
        to: gio::File,
        taken: Taken,
    },
    Move {
        from: Vec<gio::File>,
        to: gio::File,
        taken: Taken,
    },
    Trash(Vec<gio::File>),
    /// Gone for good.
    Delete(Vec<gio::File>),
    /// Each file goes to exactly this place. For renaming and undo.
    Place(Vec<(gio::File, gio::File)>),
    /// Out of the trash again, to where they were.
    Restore(Vec<gio::File>),
}

/// How an operation can be taken back.
#[derive(Clone, Debug, PartialEq)]
pub enum Undo {
    Place(Vec<(gio::File, gio::File)>),
    /// Copies are taken back by putting them into the trash, never by deleting.
    Trash(Vec<gio::File>),
    /// The places the files were in before they went to the trash.
    Restore(Vec<gio::File>),
}

#[derive(Debug, Default)]
pub struct Report {
    pub failed: Vec<(String, String)>,
    pub undo: Option<Undo>,
    pub stopped: bool,
    /// The new files, to select them afterwards.
    pub made: Vec<gio::File>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub name: String,
}

const LOOK: &str = "standard::name,standard::display-name,standard::type,standard::size,standard::is-symlink";
const NOFOLLOW: gio::FileQueryInfoFlags = gio::FileQueryInfoFlags::NOFOLLOW_SYMLINKS;

pub fn name_of(f: &gio::File) -> String {
    f.basename().map(|b| b.to_string_lossy().into_owned()).unwrap_or_else(|| f.uri().into())
}

fn is_folder(f: &gio::File) -> bool {
    f.query_file_type(NOFOLLOW, gio::Cancellable::NONE) == gio::FileType::Directory
}

fn exists(f: &gio::File) -> bool {
    // Not `query_exists`, which follows a link and calls a broken one missing.
    f.query_info("standard::type", NOFOLLOW, gio::Cancellable::NONE).is_ok()
}

/// "photo.jpg" → "photo (2).jpg". Keeps double endings such as ".tar.gz".
pub fn another_name(name: &str, number: u32) -> String {
    let end =
        [".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2"].iter().find(|e| name.to_lowercase().ends_with(*e)).map(|e| name.len() - e.len());
    // A dot at the start makes a hidden file, not an ending.
    let split = end.or_else(|| name.rfind('.').filter(|i| *i > 0)).unwrap_or(name.len());
    let (stem, end) = name.split_at(split);
    let stem = match stem.rsplit_once(" (") {
        Some((s, n)) if n.strip_suffix(')').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) => s,
        _ => stem,
    };
    format!("{stem} ({number}){end}")
}

/// A place in the folder that nobody uses yet.
pub fn free_place(folder: &gio::File, name: &str) -> gio::File {
    let first = folder.child(name);
    if !exists(&first) {
        return first;
    }
    (2..).map(|n| folder.child(another_name(name, n))).find(|f| !exists(f)).expect("there are endless numbers")
}

/// Names that are taken already in the folder things go to.
pub fn conflicts(from: &[gio::File], to: &gio::File) -> Vec<String> {
    from.iter().filter(|f| f.parent().is_none_or(|p| !p.equal(to))).map(name_of).filter(|n| exists(&to.child(n))).collect()
}

struct Work<'a> {
    stop: &'a gio::Cancellable,
    tell: &'a mut dyn FnMut(&Progress),
    progress: Progress,
    report: Report,
}

pub fn run(job: &Job, stop: &gio::Cancellable, tell: &mut dyn FnMut(&Progress)) -> Report {
    let mut w = Work { stop, tell, progress: Progress::default(), report: Report::default() };
    match job {
        Job::Copy { from, to, taken } => w.transfer(from, to, *taken, false),
        Job::Move { from, to, taken } => w.transfer(from, to, *taken, true),
        Job::Trash(files) => w.trash(files),
        Job::Delete(files) => {
            w.progress.total = files.iter().map(|f| w.entries(f)).sum();
            for f in files {
                if w.stopped() {
                    break;
                }
                w.delete(f);
            }
        }
        Job::Place(pairs) => w.place(pairs),
        Job::Restore(places) => w.restore(places),
    }
    w.report.stopped = stop.is_cancelled();
    w.report
}

impl Work<'_> {
    fn stopped(&self) -> bool {
        self.stop.is_cancelled()
    }

    fn fail(&mut self, f: &gio::File, e: &glib::Error) {
        if !e.matches(gio::IOErrorEnum::Cancelled) {
            self.report.failed.push((name_of(f), e.message().to_string()));
        }
    }

    fn step(&mut self, name: String, by: u64) {
        self.progress.done += by;
        self.progress.name = name;
        (self.tell)(&self.progress);
    }

    /// Bytes for files. Each entry also counts a little, so many empty files show progress too.
    fn count(&self, f: &gio::File) -> u64 {
        if self.stopped() {
            return 0;
        }
        let Ok(i) = f.query_info(LOOK, NOFOLLOW, Some(self.stop)) else { return 0 };
        if i.file_type() != gio::FileType::Directory {
            return i.size().max(0) as u64 + 1;
        }
        1 + children(f, self.stop).unwrap_or_default().iter().map(|c| self.count(c)).sum::<u64>()
    }

    /// How many things a deletion has to remove.
    fn entries(&self, f: &gio::File) -> u64 {
        let inside = if is_folder(f) && !f.has_uri_scheme("trash") { children(f, self.stop).unwrap_or_default() } else { vec![] };
        1 + inside.iter().map(|c| self.entries(c)).sum::<u64>()
    }

    fn transfer(&mut self, from: &[gio::File], to: &gio::File, taken: Taken, moving: bool) {
        self.progress.total = from.iter().map(|f| self.count(f)).sum();
        let mut pairs = Vec::new();
        for f in from {
            if self.stopped() {
                break;
            }
            let name = name_of(f);
            let inside = f.equal(to) || to.has_prefix(f);
            if inside && is_folder(f) {
                self.report.failed.push((name, tr("A folder can't go into itself.")));
                continue;
            }
            let here = f.parent().is_some_and(|p| p.equal(to));
            if here && moving {
                continue;
            }
            let mut place = to.child(&name);
            // A copy in the same folder always gets a new name.
            let taken = if here { Taken::KeepBoth } else { taken };
            let there = exists(&place);
            if there {
                match taken {
                    // Two folders are put together, and only the files inside are skipped.
                    Taken::Skip if is_folder(f) && is_folder(&place) => {}
                    Taken::Skip => {
                        let n = self.count(f);
                        self.step(name, n);
                        continue;
                    }
                    Taken::KeepBoth => place = free_place(to, &name),
                    Taken::Replace => {}
                }
            }
            let ok = if moving { self.shift(f, &place, taken) } else { self.copy(f, &place, taken) };
            if ok {
                self.report.made.push(place.clone());
                // What replaced something, or went into a folder with other files, can't be taken back.
                if !(there && taken != Taken::KeepBoth) {
                    pairs.push((place, f.clone()));
                }
            }
        }
        if !pairs.is_empty() {
            self.report.undo = Some(if moving { Undo::Place(pairs) } else { Undo::Trash(pairs.into_iter().map(|(new, _)| new).collect()) });
        }
    }

    /// Moves one thing, by renaming if it is the same disk.
    fn shift(&mut self, from: &gio::File, to: &gio::File, taken: Taken) -> bool {
        let merge = is_folder(from) && is_folder(to);
        if !merge {
            // Replacing a folder with a file, or the other way round, is never what anyone wants.
            if exists(to) && (is_folder(from) || is_folder(to)) {
                self.report.failed.push((name_of(from), tr("There is a folder with this name, and a file can't replace it.")));
                return false;
            }
            let mut how =
                gio::FileCopyFlags::NOFOLLOW_SYMLINKS | gio::FileCopyFlags::ALL_METADATA | gio::FileCopyFlags::NO_FALLBACK_FOR_MOVE;
            if taken == Taken::Replace {
                how |= gio::FileCopyFlags::OVERWRITE;
            }
            let size = self.count(from);
            match from.move_(to, how, Some(self.stop), None) {
                Ok(()) => {
                    self.step(name_of(from), size);
                    return true;
                }
                // Another disk. Copy, then delete.
                Err(e) if e.matches(gio::IOErrorEnum::NotSupported) || e.matches(gio::IOErrorEnum::WouldRecurse) => {}
                Err(e) => {
                    self.fail(from, &e);
                    return false;
                }
            }
        }
        let before = self.report.failed.len();
        let copied = self.copy(from, to, taken);
        // With anything missing or skipped inside, the original stays.
        if copied && self.report.failed.len() == before && !self.stopped() && self.same(from, to) {
            self.remove(from);
            return true;
        }
        copied
    }

    /// Whether everything in `a` is also in `b`, with the same sizes.
    fn same(&self, a: &gio::File, b: &gio::File) -> bool {
        let look = |f: &gio::File| f.query_info(LOOK, NOFOLLOW, gio::Cancellable::NONE);
        let (Ok(x), Ok(y)) = (look(a), look(b)) else { return false };
        if x.file_type() != y.file_type() {
            return false;
        }
        if x.file_type() != gio::FileType::Directory {
            return x.size() == y.size();
        }
        children(a, self.stop).is_ok_and(|c| c.iter().all(|f| self.same(f, &b.child(name_of(f)))))
    }

    fn copy(&mut self, from: &gio::File, to: &gio::File, taken: Taken) -> bool {
        if self.stopped() {
            return false;
        }
        if is_folder(from) {
            return self.copy_folder(from, to, taken);
        }
        if exists(to) {
            if taken == Taken::Skip {
                let n = self.count(from);
                self.step(name_of(from), n);
                return true;
            }
            if is_folder(to) {
                self.report.failed.push((name_of(from), tr("There is a folder with this name, and a file can't replace it.")));
                return false;
            }
        }
        let Some(folder) = to.parent() else { return false };
        let part = folder.child(format!(".{}.{}.part", name_of(to), std::process::id()));
        let how = gio::FileCopyFlags::NOFOLLOW_SYMLINKS | gio::FileCopyFlags::ALL_METADATA | gio::FileCopyFlags::OVERWRITE;
        let (start, name) = (self.progress.done, name_of(from));
        self.progress.name = name.clone();
        let size = self.count(from);
        let result = {
            let progress = std::cell::RefCell::new(self.progress.clone());
            let tell = std::cell::RefCell::new(&mut *self.tell);
            let mut each = |now: i64, _: i64| {
                progress.borrow_mut().done = start + now.max(0) as u64;
                (tell.borrow_mut())(&progress.borrow());
            };
            from.copy(&part, how, Some(self.stop), Some(&mut each))
        };
        // The real name only once all of it is there.
        let result = result.and_then(|()| {
            part.move_(to, gio::FileCopyFlags::OVERWRITE | gio::FileCopyFlags::NOFOLLOW_SYMLINKS, gio::Cancellable::NONE, None)
        });
        self.progress.done = start;
        match result {
            Ok(()) => {
                self.step(name, size);
                true
            }
            Err(e) => {
                let _ = part.delete(gio::Cancellable::NONE);
                self.fail(from, &e);
                self.step(name, size);
                false
            }
        }
    }

    fn copy_folder(&mut self, from: &gio::File, to: &gio::File, taken: Taken) -> bool {
        if exists(to) {
            if !is_folder(to) {
                self.report.failed.push((name_of(from), tr("There is a file with this name, and a folder can't replace it.")));
                return false;
            }
        } else if let Err(e) = to.make_directory(Some(self.stop)) {
            self.fail(from, &e);
            return false;
        }
        self.step(name_of(from), 1);
        let inside = match children(from, self.stop) {
            Ok(c) => c,
            Err(e) => {
                self.fail(from, &e);
                return false;
            }
        };
        for c in inside {
            if self.stopped() {
                return false;
            }
            let place = to.child(name_of(&c));
            // Inside a folder that already existed, the same answer counts.
            let place = if taken == Taken::KeepBoth && exists(&place) && !(is_folder(&c) && is_folder(&place)) {
                free_place(to, &name_of(&c))
            } else {
                place
            };
            self.copy(&c, &place, taken);
        }
        // Last, because writing into the folder changes its date and may need rights it gives away.
        let _ = from.copy_attributes(to, gio::FileCopyFlags::NOFOLLOW_SYMLINKS | gio::FileCopyFlags::ALL_METADATA, gio::Cancellable::NONE);
        true
    }

    fn trash(&mut self, files: &[gio::File]) {
        self.progress.total = files.len() as u64;
        let mut gone = Vec::new();
        for f in files {
            if self.stopped() {
                break;
            }
            match f.trash(Some(self.stop)) {
                Ok(()) => gone.push(f.clone()),
                Err(e) => self.fail(f, &e),
            }
            self.step(name_of(f), 1);
        }
        if !gone.is_empty() {
            self.report.undo = Some(Undo::Restore(gone));
        }
    }

    fn delete(&mut self, f: &gio::File) {
        if self.stopped() {
            return;
        }
        // A link to a folder is only the link, so what it points to stays.
        // What lies in the trash goes as a whole; its content can't be deleted one by one.
        if is_folder(f) && !f.has_uri_scheme("trash") {
            for c in children(f, self.stop).unwrap_or_default() {
                self.delete(&c);
            }
        }
        if let Err(e) = f.delete(Some(self.stop)) {
            self.fail(f, &e);
        }
        self.step(name_of(f), 1);
    }

    /// Deletes what was moved to another disk.
    fn remove(&mut self, f: &gio::File) {
        let (done, total) = (self.progress.done, self.progress.total);
        self.delete(f);
        self.progress.done = done;
        self.progress.total = total;
    }

    /// Out of the trash. The service that shows it lists a file only some time after it was thrown away, so the
    /// folder it lies in is read directly, as freedesktop.org describes it.
    fn restore(&mut self, places: &[gio::File]) {
        let mut found = Vec::new();
        let mut notes = Vec::new();
        for p in places {
            match p.path().and_then(|path| thrown_away(&path)) {
                Some((file, note)) => {
                    found.push((gio::File::for_path(&file), p.clone()));
                    notes.push((file, note));
                }
                None => self.report.failed.push((name_of(p), tr("It isn't in the trash any more."))),
            }
        }
        self.place(&found);
        // The note about a file belongs to it. One without a file would show something that isn't there.
        for (_, note) in notes.iter().filter(|(file, _)| !file.exists() && !file.is_symlink()) {
            let _ = std::fs::remove_file(note);
        }
        // Doing it again means throwing it away again, not moving it into that folder.
        self.report.undo = Some(self.report.made.clone()).filter(|m| !m.is_empty()).map(Undo::Trash);
    }

    fn place(&mut self, pairs: &[(gio::File, gio::File)]) {
        self.progress.total = pairs.iter().map(|(f, _)| self.count(f)).sum();
        let mut back = Vec::new();
        for (from, to) in pairs {
            if self.stopped() {
                break;
            }
            if exists(to) {
                // Changing only the case of a name is fine where the disk ignores case.
                self.report.failed.push((name_of(to), tr("There is already something with this name.")));
                continue;
            }
            if self.shift(from, to, Taken::Skip) {
                self.report.made.push(to.clone());
                back.push((to.clone(), from.clone()));
            }
        }
        if !back.is_empty() {
            self.report.undo = Some(Undo::Place(back));
        }
    }
}

fn children(f: &gio::File, stop: &gio::Cancellable) -> Result<Vec<gio::File>, glib::Error> {
    let all = f.enumerate_children("standard::name", NOFOLLOW, Some(stop))?;
    all.map(|i| i.map(|i| f.child(i.name()))).collect()
}

/// The job that takes an operation back.
pub fn back(undo: &Undo) -> Job {
    match undo {
        Undo::Place(p) => Job::Place(p.clone()),
        Undo::Trash(f) => Job::Trash(f.clone()),
        Undo::Restore(places) => Job::Restore(places.clone()),
    }
}

/// What was thrown away last from a place: where it lies now, and the note about it.
fn thrown_away(path: &std::path::Path) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let user = std::fs::metadata("/proc/self").map(|m| std::os::unix::fs::MetadataExt::uid(&m)).unwrap_or(0);
    // That of the user, where paths are whole, and those of other disks, where they begin at the disk.
    let mut all = vec![(glib::user_data_dir().join("Trash"), std::path::PathBuf::from("/"))];
    for top in path.ancestors().skip(1) {
        all.push((top.join(format!(".Trash-{user}")), top.into()));
        all.push((top.join(format!(".Trash/{user}")), top.into()));
    }
    let mut last: Option<(String, std::path::PathBuf, std::path::PathBuf)> = None;
    for (trash, top) in all {
        for note in std::fs::read_dir(trash.join("info")).into_iter().flatten().flatten().map(|f| f.path()) {
            let Some(name) = note.file_name().and_then(|n| n.to_str()?.strip_suffix(".trashinfo").map(String::from)) else { continue };
            let Ok(text) = std::fs::read_to_string(&note) else { continue };
            let get = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='));
            let (Some(from), Some(when)) = (get("Path"), get("DeletionDate")) else { continue };
            let Ok(from) = glib::Uri::unescape_bytes(from, None) else { continue };
            let from = top.join(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(&from));
            let file = trash.join("files").join(name);
            let there = file.exists() || file.is_symlink();
            if from == path && there && last.as_ref().is_none_or(|l| l.0.as_str() <= when) {
                last = Some((when.to_string(), file, note));
            }
        }
    }
    last.map(|(_, file, note)| (file, note))
}

/// Why a name can't be used, or nothing if it is fine.
pub fn bad_name(name: &str) -> Option<String> {
    match name.trim() {
        "" => Some(tr("A name is needed.")),
        "." | ".." => Some(tr("This name means a folder itself.")),
        n if n.contains('/') => Some(tr("A name can't contain \"/\".")),
        n if n.len() > 255 => Some(tr("This name is too long.")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    struct Place(PathBuf);
    impl Place {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!("iterum-ops-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn put(&self, name: &str, text: &str) -> gio::File {
            let p = self.0.join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, text).unwrap();
            gio::File::for_path(p)
        }
        fn at(&self, name: &str) -> gio::File {
            gio::File::for_path(self.0.join(name))
        }
        fn read(&self, name: &str) -> Option<String> {
            fs::read_to_string(self.0.join(name)).ok()
        }
        /// All names, to see that nothing is left over.
        fn all(&self) -> Vec<String> {
            fn walk(base: &Path, p: &Path, out: &mut Vec<String>) {
                for e in fs::read_dir(p).unwrap() {
                    let e = e.unwrap();
                    out.push(e.path().strip_prefix(base).unwrap().to_string_lossy().into_owned());
                    if e.file_type().unwrap().is_dir() {
                        walk(base, &e.path(), out);
                    }
                }
            }
            let mut out = vec![];
            walk(&self.0, &self.0, &mut out);
            out.sort();
            out
        }
    }
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn go(job: Job) -> Report {
        let mut last = Progress::default();
        let r = run(&job, &gio::Cancellable::new(), &mut |p| {
            assert!(p.done >= last.done, "progress never goes back: {last:?} to {p:?}");
            assert!(p.done <= p.total, "{p:?}");
            last = p.clone();
        });
        assert_eq!(last.done, last.total, "all work is counted");
        r
    }

    #[test]
    fn the_last_one_thrown_away_comes_back() {
        // The trash of another disk, made by hand as another program would.
        let d = std::env::temp_dir().join(format!("iterum-trash-{}", std::process::id()));
        let user = std::os::unix::fs::MetadataExt::uid(&fs::metadata("/proc/self").unwrap());
        let trash = d.join(format!(".Trash-{user}"));
        for f in ["info", "files"] {
            fs::create_dir_all(trash.join(f)).unwrap();
        }
        for (name, from, when) in [
            ("a", "my%20file", "2027-01-01T10:00:00"),
            ("a.2", "my%20file", "2027-01-01T11:00:00"),
            ("a.3", "other", "2027-01-01T12:00:00"),
            ("gone", "my%20file", "2027-01-01T13:00:00"),
        ] {
            fs::write(trash.join("info").join(format!("{name}.trashinfo")), format!("[Trash Info]\nPath={from}\nDeletionDate={when}\n"))
                .unwrap();
            if name != "gone" {
                fs::write(trash.join("files").join(name), name).unwrap();
            }
        }
        let place = d.join("my file");
        let r = run(&Job::Restore(vec![gio::File::for_path(&place)]), &gio::Cancellable::new(), &mut |_| {});
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        assert_eq!(fs::read_to_string(&place).unwrap(), "a.2", "the newest that is really there");
        assert!(!trash.join("info/a.2.trashinfo").exists() && trash.join("info/a.trashinfo").exists());
        let r = run(&Job::Restore(vec![gio::File::for_path(d.join("never"))]), &gio::Cancellable::new(), &mut |_| {});
        assert_eq!(r.failed.len(), 1);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn names() {
        for (n, want) in [
            ("a.jpg", "a (2).jpg"),
            ("a", "a (2)"),
            (".hidden", ".hidden (2)"),
            ("a (2).jpg", "a (2).jpg"),
            ("x.tar.gz", "x (2).tar.gz"),
            ("a (b).txt", "a (b) (2).txt"),
            ("a.b.c", "a.b (2).c"),
        ] {
            assert_eq!(another_name(n, 2), want);
        }
        assert!(bad_name("a/b").is_some() && bad_name(" ").is_some() && bad_name("..").is_some() && bad_name(&"x".repeat(300)).is_some());
        assert!(bad_name("ok.txt").is_none() && bad_name(".config").is_none());
    }

    #[test]
    fn copies_a_tree_with_links() {
        let d = Place::new();
        d.put("a/one.txt", "1");
        d.put("a/deep/two.txt", "2");
        symlink("one.txt", d.0.join("a/link")).unwrap();
        symlink("nowhere", d.0.join("a/broken")).unwrap();
        fs::create_dir(d.0.join("to")).unwrap();
        let r = go(Job::Copy { from: vec![d.at("a")], to: d.at("to"), taken: Taken::Skip });
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        assert_eq!(d.read("to/a/deep/two.txt").as_deref(), Some("2"));
        assert_eq!(fs::read_link(d.0.join("to/a/link")).unwrap(), Path::new("one.txt"));
        assert_eq!(fs::read_link(d.0.join("to/a/broken")).unwrap(), Path::new("nowhere"));
        assert_eq!(d.read("a/one.txt").as_deref(), Some("1"), "the original stays");
        assert!(d.all().iter().all(|n| !n.contains(".part")), "{:?}", d.all());
        assert!(matches!(&r.undo, Some(Undo::Trash(f)) if f.len() == 1 && f[0].equal(&d.at("to/a"))), "{:?}", r.undo);
    }

    #[test]
    fn answers_for_taken_names() {
        for (taken, old, new) in [(Taken::Skip, "old", None), (Taken::Replace, "new", None), (Taken::KeepBoth, "old", Some("new"))] {
            let d = Place::new();
            let f = d.put("from/x.txt", "new");
            d.put("to/x.txt", "old");
            assert_eq!(conflicts(std::slice::from_ref(&f), &d.at("to")), ["x.txt"]);
            let r = go(Job::Copy { from: vec![f], to: d.at("to"), taken });
            assert_eq!((d.read("to/x.txt").as_deref(), d.read("to/x (2).txt").as_deref()), (Some(old), new), "{taken:?}");
            assert_eq!(r.undo.is_some(), taken == Taken::KeepBoth, "only what is safe can be undone");
        }
    }

    #[test]
    fn folders_merge() {
        let d = Place::new();
        d.put("from/f/new.txt", "n");
        d.put("from/f/both.txt", "from");
        d.put("to/f/both.txt", "to");
        d.put("to/f/old.txt", "o");
        go(Job::Copy { from: vec![d.at("from/f")], to: d.at("to"), taken: Taken::Replace });
        assert_eq!(
            (d.read("to/f/new.txt"), d.read("to/f/both.txt"), d.read("to/f/old.txt")),
            (Some("n".into()), Some("from".into()), Some("o".into()))
        );
    }

    #[test]
    fn a_folder_never_goes_into_itself() {
        let d = Place::new();
        d.put("a/b/x", "1");
        for job in [
            Job::Copy { from: vec![d.at("a")], to: d.at("a/b"), taken: Taken::Replace },
            Job::Move { from: vec![d.at("a")], to: d.at("a"), taken: Taken::Replace },
        ] {
            let r = run(&job, &gio::Cancellable::new(), &mut |_| {});
            assert_eq!(r.failed.len(), 1);
        }
        assert_eq!(d.all(), ["a", "a/b", "a/b/x"]);
        // But a folder with a similar name is no problem.
        fs::create_dir(d.0.join("a2")).unwrap();
        assert!(go(Job::Copy { from: vec![d.at("a")], to: d.at("a2"), taken: Taken::Skip }).failed.is_empty());
    }

    #[test]
    fn a_file_and_a_folder_never_replace_each_other() {
        let d = Place::new();
        d.put("from/x", "file");
        d.put("to/x/inside", "precious");
        let r =
            run(&Job::Move { from: vec![d.at("from/x")], to: d.at("to"), taken: Taken::Replace }, &gio::Cancellable::new(), &mut |_| {});
        assert_eq!(r.failed.len(), 1);
        assert_eq!((d.read("to/x/inside").as_deref(), d.read("from/x").as_deref()), (Some("precious"), Some("file")));
        d.put("from2/y/inside", "precious");
        d.put("to/y", "file");
        let r =
            run(&Job::Copy { from: vec![d.at("from2/y")], to: d.at("to"), taken: Taken::Replace }, &gio::Cancellable::new(), &mut |_| {});
        assert_eq!((r.failed.len(), d.read("to/y").as_deref()), (1, Some("file")));
    }

    #[test]
    fn moving_and_taking_it_back() {
        let d = Place::new();
        d.put("from/a.txt", "a");
        d.put("from/dir/b.txt", "b");
        fs::create_dir(d.0.join("to")).unwrap();
        let r = go(Job::Move { from: vec![d.at("from/a.txt"), d.at("from/dir")], to: d.at("to"), taken: Taken::Skip });
        assert_eq!(d.all(), ["from", "to", "to/a.txt", "to/dir", "to/dir/b.txt"]);
        let r = go(back(&r.undo.unwrap()));
        assert!(r.failed.is_empty());
        assert_eq!(d.all(), ["from", "from/a.txt", "from/dir", "from/dir/b.txt", "to"]);
        go(back(&r.undo.unwrap()));
        assert_eq!(d.read("to/a.txt").as_deref(), Some("a"), "and again");
    }

    #[test]
    fn moving_to_another_disk() {
        // /dev/shm is memory, so never the same disk as the temporary folder... unless that is memory too.
        let d = Place::new();
        let far = PathBuf::from(format!("/dev/shm/iterum-ops-{}", std::process::id()));
        fs::create_dir_all(&far).unwrap();
        use std::os::unix::fs::MetadataExt;
        let other = fs::metadata(&far).unwrap().dev() != fs::metadata(&d.0).unwrap().dev();
        d.put("m/a.txt", "a");
        d.put("m/n/b.txt", "b");
        d.put("m/taken.txt", "mine");
        fs::create_dir(far.join("m")).unwrap();
        fs::write(far.join("m/taken.txt"), "theirs").unwrap();
        let r = run(
            &Job::Move { from: vec![d.at("m")], to: gio::File::for_path(&far), taken: Taken::Skip },
            &gio::Cancellable::new(),
            &mut |_| {},
        );
        let copied = fs::read_to_string(far.join("m/n/b.txt"));
        let theirs = fs::read_to_string(far.join("m/taken.txt"));
        fs::remove_dir_all(&far).unwrap();
        assert!(other, "this test needs two disks");
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        assert_eq!((copied.unwrap(), theirs.unwrap()), ("b".into(), "theirs".into()));
        assert_eq!(d.read("m/taken.txt").as_deref(), Some("mine"), "what was skipped is not deleted");
    }

    #[test]
    fn stopping_leaves_no_half_files() {
        let d = Place::new();
        d.put("big", &"x".repeat(60_000_000));
        d.put("to/big", "old");
        let stop = gio::Cancellable::new();
        let s = stop.clone();
        let r = run(&Job::Copy { from: vec![d.at("big")], to: d.at("to"), taken: Taken::Replace }, &stop, &mut |_| s.cancel());
        assert!(r.stopped && r.failed.is_empty(), "{r:?}");
        assert_eq!(d.read("to/big").as_deref(), Some("old"));
        assert_eq!(d.all(), ["big", "to", "to/big"]);
    }

    #[test]
    fn a_failure_is_reported_and_the_rest_goes_on() {
        let d = Place::new();
        d.put("from/good", "g");
        fs::create_dir(d.0.join("to")).unwrap();
        let r = run(
            &Job::Copy { from: vec![d.at("from/missing"), d.at("from/good")], to: d.at("to"), taken: Taken::Skip },
            &gio::Cancellable::new(),
            &mut |_| {},
        );
        assert_eq!(r.failed.len(), 1);
        assert_eq!(r.failed[0].0, "missing");
        assert_eq!(d.read("to/good").as_deref(), Some("g"));
    }

    #[test]
    fn deleting_follows_no_links() {
        let d = Place::new();
        d.put("precious/file", "keep");
        d.put("bin/x", "1");
        symlink(d.0.join("precious"), d.0.join("bin/link")).unwrap();
        let r = go(Job::Delete(vec![d.at("bin")]));
        assert!(r.failed.is_empty() && r.undo.is_none());
        assert_eq!(d.all(), ["precious", "precious/file"]);
    }

    #[test]
    fn renaming_never_replaces() {
        let d = Place::new();
        d.put("a", "a");
        d.put("b", "b");
        let r = run(&Job::Place(vec![(d.at("a"), d.at("b"))]), &gio::Cancellable::new(), &mut |_| {});
        assert_eq!((r.failed.len(), d.read("a").as_deref(), d.read("b").as_deref()), (1, Some("a"), Some("b")));
        let r = go(Job::Place(vec![(d.at("a"), d.at("c"))]));
        assert_eq!((d.read("c").as_deref(), r.made.len()), (Some("a"), 1));
    }
}
