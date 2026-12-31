// SPDX-License-Identifier: GPL-3.0-or-later
//! Brings files, bookmarks and the wallpaper from the system that was used before (SPEC task 4.5).
//!
//! It only reads from the old system. Nothing here is replaced: a file that is there already stays, and one
//! with the same name but other content comes beside it.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

pub type Done<T = ()> = Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum From {
    Windows,
    Mac,
    Linux,
}

/// Somebody who used the other system.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Person {
    pub name: String,
    pub from: From,
    pub home: PathBuf,
    /// Folders with something in them: their name here, and where they are there.
    pub folders: Vec<(String, PathBuf)>,
    /// Files with bookmarks, and the browser they belong to.
    pub bookmarks: Vec<(String, PathBuf)>,
    pub wallpaper: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub copied: u64,
    pub bytes: u64,
    /// The same file was here already.
    pub same: u64,
    /// What couldn't be read, such as files that are only in the cloud.
    pub failed: Vec<String>,
}

const FOLDERS: [&str; 6] = ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"];
/// Windows writes these into every folder, and they mean nothing here.
const NOISE: [&str; 3] = ["desktop.ini", "Thumbs.db", ".DS_Store"];

fn has_something(p: &Path) -> bool {
    fs::read_dir(p).is_ok_and(|d| d.flatten().any(|f| !NOISE.contains(&f.file_name().to_string_lossy().as_ref())))
}

fn names(p: &Path) -> Vec<String> {
    let mut all: Vec<String> = fs::read_dir(p)
        .map(|d| d.flatten().filter(|f| f.path().is_dir()).map(|f| f.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    all.sort();
    all
}

/// Everybody on a drive, whatever system is on it.
pub fn people(drive: &Path) -> Vec<Person> {
    let users = drive.join("Users");
    let mut out: Vec<Person> = names(&users)
        .into_iter()
        .filter(|n| !["Public", "Default", "Default User", "All Users", "Shared", "Guest"].contains(&n.as_str()))
        .map(|n| {
            let home = users.join(&n);
            let from = if home.join("AppData").is_dir() { From::Windows } else { From::Mac };
            person(n, from, home)
        })
        .collect();
    out.extend(names(&drive.join("home")).into_iter().map(|n| {
        let home = drive.join("home").join(&n);
        person(n, From::Linux, home)
    }));
    out.retain(|p| !p.folders.is_empty() || !p.bookmarks.is_empty());
    out
}

fn person(name: String, from: From, home: PathBuf) -> Person {
    let mut folders = Vec::new();
    for f in FOLDERS {
        let there = if f == "Videos" && from == From::Mac { "Movies" } else { f };
        // OneDrive moves some of them into its own folder, and then the usual one is empty or missing.
        let clouds = names(&home).into_iter().filter(|n| n.starts_with("OneDrive")).map(|n| home.join(n).join(there));
        for p in std::iter::once(home.join(there)).chain(clouds) {
            if has_something(&p) {
                folders.push((f.to_string(), p));
            }
        }
    }
    let base = match from {
        From::Windows => home.join("AppData/Local"),
        From::Mac => home.join("Library/Application Support"),
        From::Linux => home.join(".config"),
    };
    let mut bookmarks = Vec::new();
    for (browser, places) in [
        ("Chrome", ["Google/Chrome/User Data", "Google/Chrome", "google-chrome"]),
        ("Edge", ["Microsoft/Edge/User Data", "Microsoft Edge", "microsoft-edge"]),
        ("Brave", ["BraveSoftware/Brave-Browser/User Data", "BraveSoftware/Brave-Browser", "BraveSoftware/Brave-Browser"]),
    ] {
        let data = base.join(places[from as usize]);
        for profile in names(&data).into_iter().filter(|n| n == "Default" || n.starts_with("Profile ")) {
            let f = data.join(profile).join("Bookmarks");
            if f.is_file() {
                bookmarks.push((browser.to_string(), f));
            }
        }
    }
    let paper = home.join("AppData/Roaming/Microsoft/Windows/Themes/TranscodedWallpaper");
    Person { name, from, wallpaper: Some(paper).filter(|p| p.is_file()), home, folders, bookmarks }
}

/// Other names for a file: "Letter (from Windows).txt", "Letter (from Windows 2).txt" and so on.
fn other_names(to: &Path, from: From) -> impl Iterator<Item = PathBuf> + use<> {
    let stem = to.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let end = to.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy()));
    let to = to.to_path_buf();
    (1..10_000).map(move |n| {
        to.with_file_name(if n == 1 { format!("{stem} (from {from:?}){end}") } else { format!("{stem} (from {from:?} {n}){end}") })
    })
}

/// Where a file can go without replacing anything, or nothing when the same one is here already.
fn place_for(file: &Path, to: &Path, from: From) -> Option<PathBuf> {
    for p in std::iter::once(to.to_path_buf()).chain(other_names(to, from)) {
        if !p.exists() {
            return Some(p);
        }
        if same(file, &p) {
            return None;
        }
    }
    None
}

fn same(a: &Path, b: &Path) -> bool {
    use io::Read;
    let (Ok(mut a), Ok(mut b)) = (fs::File::open(a), fs::File::open(b)) else { return false };
    let size = |f: &fs::File| f.metadata().map(|m| m.len()).ok();
    if size(&a) != size(&b) {
        return false;
    }
    let (mut x, mut y) = (vec![0; 1 << 16], vec![0; 1 << 16]);
    loop {
        let Ok(n) = a.read(&mut x) else { return false };
        if n == 0 {
            return true;
        }
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return false;
        }
    }
}

/// Copies one file. Until it is complete it has another name, so that half a file never looks like a whole one.
fn copy(from: &Path, to: &Path) -> io::Result<u64> {
    let part = to.with_file_name(format!(".{}.part", to.file_name().unwrap_or_default().to_string_lossy()));
    let n = fs::copy(from, &part).inspect_err(|_| drop(fs::remove_file(&part)))?;
    if let Ok(t) = from.metadata().and_then(|m| m.modified()) {
        let _ = fs::File::options().write(true).open(&part).and_then(|f| f.set_modified(t));
    }
    // Everything on a Windows drive looks like a program.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&part, fs::Permissions::from_mode(0o644))?;
    }
    fs::rename(&part, to)?;
    Ok(n)
}

/// Copies a folder. `tell` hears of each file and says whether to go on.
fn copy_all(from: &Path, to: &Path, system: From, report: &mut Report, tell: &mut dyn FnMut(&Report, &Path) -> bool) -> Done {
    let fail = |report: &mut Report, p: &Path, e: &io::Error| report.failed.push(format!("{}: {e}", p.display()));
    if let Err(e) = fs::create_dir_all(to) {
        return Err(format!("{}: {e}", to.display()));
    }
    let list = match fs::read_dir(from) {
        Ok(l) => l,
        Err(e) => {
            fail(report, from, &e);
            return Ok(());
        }
    };
    let mut all: Vec<_> = list.flatten().collect();
    all.sort_by_key(fs::DirEntry::file_name);
    for f in all {
        let (p, name) = (f.path(), f.file_name());
        // Links of Windows lead to places that aren't here, and "My Music" inside Documents would be copied twice.
        let Ok(kind) = f.file_type() else { continue };
        if kind.is_symlink() || NOISE.contains(&name.to_string_lossy().as_ref()) {
            continue;
        }
        let target = to.join(&name);
        if kind.is_dir() {
            copy_all(&p, &target, system, report, tell)?;
            continue;
        }
        if !kind.is_file() {
            continue;
        }
        if !tell(report, &p) {
            return Err("Stopped. What was copied so far is complete.".into());
        }
        let Some(target) = place_for(&p, &target, system) else {
            report.same += 1;
            continue;
        };
        match copy(&p, &target) {
            Ok(n) => (report.copied, report.bytes) = (report.copied + 1, report.bytes + n),
            // The own drive is full: going on would only make a long list of the same.
            Err(e) if e.kind() == io::ErrorKind::StorageFull => return Err("There is no space left on this drive.".into()),
            Err(e) => fail(report, &p, &e),
        }
    }
    Ok(())
}

/// Copies the folders of a person into the own ones. `here` gives the place of a folder such as "Pictures".
pub fn files(p: &Person, here: impl Fn(&str) -> PathBuf, tell: &mut dyn FnMut(&Report, &Path) -> bool) -> Done<Report> {
    let mut report = Report::default();
    for (name, there) in &p.folders {
        copy_all(there, &here(name), p.from, &mut report, tell)?;
    }
    Ok(report)
}

fn escape(t: &str) -> String {
    t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Bookmarks of Chrome and its relatives as the file every browser can read.
pub fn bookmarks_as_page(json: &str, title: &str) -> Done<(String, usize)> {
    fn put(node: &Value, out: &mut String, count: &mut usize, depth: usize) {
        let name = escape(node["name"].as_str().unwrap_or(""));
        let pad = "    ".repeat(depth);
        if let Some(url) = node["url"].as_str() {
            // Small programs in a bookmark don't come along.
            if !url.starts_with("javascript:") {
                *count += 1;
                let _ = writeln!(out, "{pad}<DT><A HREF=\"{}\">{name}</A>", escape(url));
            }
        } else if let Some(inside) = node["children"].as_array().filter(|c| !c.is_empty() && depth < 40) {
            let _ = writeln!(out, "{pad}<DT><H3>{name}</H3>\n{pad}<DL><p>");
            inside.iter().for_each(|c| put(c, out, count, depth + 1));
            let _ = writeln!(out, "{pad}</DL><p>");
        }
    }
    let v: Value = serde_json::from_str(json).map_err(|e| format!("The bookmarks can't be read: {e}"))?;
    let roots = v["roots"].as_object().ok_or("The bookmarks can't be read.")?;
    let mut out = format!(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n    <DT><H3>{}</H3>\n    <DL><p>\n",
        escape(title)
    );
    let mut count = 0;
    for key in ["bookmark_bar", "other", "synced"] {
        if let Some(n) = roots.get(key) {
            put(n, &mut out, &mut count, 2);
        }
    }
    out += "    </DL><p>\n</DL><p>\n";
    Ok((out, count))
}

/// Writes the bookmarks of every browser into one folder each, as files to import. Returns them with how many are in it.
pub fn bookmarks(p: &Person, to: &Path) -> Done<Vec<(PathBuf, usize)>> {
    let mut out = Vec::new();
    for (browser, file) in &p.bookmarks {
        let text = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let title = format!("{browser} ({:?})", p.from);
        let (page, count) = bookmarks_as_page(&text, &title)?;
        if count == 0 {
            continue;
        }
        fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
        let mut f = to.join(format!("Bookmarks {title}.html"));
        if f.exists() && fs::read_to_string(&f).is_ok_and(|t| t != page) {
            f = other_names(&f, p.from).find(|x| fs::read_to_string(x).is_ok_and(|t| t == page) || !x.exists()).unwrap_or(f);
        }
        fs::write(&f, page).map_err(|e| format!("{}: {e}", f.display()))?;
        out.push((f, count));
    }
    Ok(out)
}

/// Copies the wallpaper and returns where it is now. Windows gives it no ending, so that is found out.
pub fn wallpaper(p: &Person, pictures: &Path) -> Done<PathBuf> {
    let from = p.wallpaper.as_ref().ok_or("There is no wallpaper.")?;
    let mut start = [0u8; 12];
    let bad = |e: io::Error| format!("{}: {e}", from.display());
    io::Read::read(&mut fs::File::open(from).map_err(bad)?, &mut start).map_err(bad)?;
    let end = match start {
        [0xff, 0xd8, ..] => "jpg",
        [0x89, b'P', b'N', b'G', ..] => "png",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => "webp",
        _ => return Err("The wallpaper has a format that isn't known.".into()),
    };
    fs::create_dir_all(pictures).map_err(|e| format!("{}: {e}", pictures.display()))?;
    let to = pictures.join(format!("Wallpaper from {:?}.{end}", p.from));
    if !(to.exists() && same(from, &to)) {
        copy(from, &to).map_err(bad)?;
    }
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("iterum-move-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            Self(d)
        }

        fn put(&self, name: &str, text: &[u8]) {
            let p = self.0.join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const MARKS: &str = r#"{"roots": {"bookmark_bar": {"name": "Bookmarks bar", "children": [
        {"name": "News & more", "type": "url", "url": "https://example.org/?a=1&b=2"},
        {"name": "Trick", "type": "url", "url": "javascript:alert(1)"},
        {"name": "Work", "children": [{"name": "<Tools>", "url": "https://example.com/"}]},
        {"name": "Empty", "children": []}]}, "other": {"name": "Other", "children": []}}, "version": 1}"#;

    fn windows(name: &str) -> Temp {
        let t = Temp::new(name);
        t.put("win/Users/Ada/AppData/Local/Google/Chrome/User Data/Default/Bookmarks", MARKS.as_bytes());
        t.put("win/Users/Ada/AppData/Local/Google/Chrome/User Data/System Profile/Bookmarks", b"{}");
        t.put(
            "win/Users/Ada/AppData/Roaming/Microsoft/Windows/Themes/TranscodedWallpaper",
            &[0xff, 0xd8, 0xff, 0xe0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
        );
        t.put("win/Users/Ada/Documents/Letter.txt", b"dear bob");
        t.put("win/Users/Ada/Documents/deep/er/Plan.txt", b"plan");
        t.put("win/Users/Ada/Documents/desktop.ini", b"x");
        t.put("win/Users/Ada/Music/desktop.ini", b"x");
        t.put("win/Users/Ada/OneDrive - Work/Pictures/cat.jpg", b"cat");
        t.put("win/Users/Public/Documents/all.txt", b"x");
        fs::create_dir_all(t.0.join("win/Users/Empty/AppData")).unwrap();
        t
    }

    #[test]
    fn finds_who_was_there() {
        let t = windows("who");
        let all = people(&t.0.join("win"));
        assert_eq!(all.len(), 1, "{all:?}");
        let ada = &all[0];
        assert_eq!((ada.name.as_str(), ada.from), ("Ada", From::Windows));
        let folders: Vec<&str> = ada.folders.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(folders, ["Documents", "Pictures"], "empty ones aren't offered, and OneDrive is found");
        assert_eq!(ada.bookmarks.len(), 1);
        assert!(ada.wallpaper.is_some());
        t.put("mac/Users/bob/Movies/a.mov", b"x");
        t.put("mac/Users/bob/Library/Application Support/Google/Chrome/Default/Bookmarks", MARKS.as_bytes());
        let bob = &people(&t.0.join("mac"))[0];
        assert_eq!((bob.from, bob.folders[0].0.as_str(), bob.bookmarks.len()), (From::Mac, "Videos", 1));
        t.put("linux/home/eve/Documents/a", b"x");
        assert_eq!(people(&t.0.join("linux"))[0].from, From::Linux);
        assert!(people(&t.0.join("nothing")).is_empty());
    }

    #[test]
    fn copies_without_ever_replacing() {
        let t = windows("copy");
        t.put("home/Documents/Letter.txt", b"another letter");
        t.put("home/Documents/deep/er/Plan.txt", b"plan");
        let ada = people(&t.0.join("win")).remove(0);
        let here = |n: &str| t.0.join("home").join(n);
        let mut seen = 0;
        let r = files(&ada, here, &mut |_, _| {
            seen += 1;
            true
        })
        .unwrap();
        assert_eq!((r.copied, r.same, r.bytes, seen), (2, 1, 11, 3));
        assert!(r.failed.is_empty());
        let read = |n: &str| fs::read_to_string(t.0.join("home").join(n)).unwrap();
        assert_eq!(read("Documents/Letter.txt"), "another letter", "what was here stays");
        assert_eq!(read("Documents/Letter (from Windows).txt"), "dear bob");
        assert_eq!(read("Pictures/cat.jpg"), "cat");
        assert!(!t.0.join("home/Documents/desktop.ini").exists());
        let again = files(&ada, here, &mut |_, _| true).unwrap();
        assert_eq!((again.copied, again.same), (0, 3), "a second time brings nothing twice");
        assert_eq!(fs::read_to_string(t.0.join("win/Users/Ada/Documents/Letter.txt")).unwrap(), "dear bob", "the old system isn't touched");
    }

    #[test]
    fn can_be_stopped_between_files() {
        let t = windows("stop");
        let ada = people(&t.0.join("win")).remove(0);
        let r = files(&ada, |n| t.0.join("home").join(n), &mut |r, _| r.copied < 1);
        assert!(r.unwrap_err().contains("Stopped"));
        let parts = fs::read_dir(t.0.join("home/Documents"))
            .unwrap()
            .flatten()
            .filter(|f| f.file_name().to_string_lossy().ends_with(".part"))
            .count();
        assert_eq!(parts, 0, "no half files");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_read_is_named() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let t = windows("bad");
        symlink("/nowhere", t.0.join("win/Users/Ada/Documents/My Music")).unwrap();
        let bad = t.0.join("win/Users/Ada/Documents/Letter.txt");
        fs::set_permissions(&bad, fs::Permissions::from_mode(0o000)).unwrap();
        let ada = people(&t.0.join("win")).remove(0);
        let r = files(&ada, |n| t.0.join("home").join(n), &mut |_, _| true).unwrap();
        // The administrator can read everything, so there it is copied.
        if fs::File::open(&bad).is_err() {
            assert_eq!(r.failed.len(), 1);
            assert!(r.failed[0].contains("Letter.txt"));
        }
        assert!(!t.0.join("home/Documents/My Music").exists());
        let mode = fs::metadata(t.0.join("home/Pictures/cat.jpg")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o644, "a picture is no program");
    }

    #[test]
    fn bookmarks_become_a_page_every_browser_reads() {
        let (page, n) = bookmarks_as_page(MARKS, "Chrome").unwrap();
        assert_eq!(n, 2);
        assert!(page.starts_with("<!DOCTYPE NETSCAPE-Bookmark-file-1>"));
        assert!(page.contains("<A HREF=\"https://example.org/?a=1&amp;b=2\">News &amp; more</A>"));
        assert!(page.contains("<H3>Work</H3>") && page.contains("&lt;Tools&gt;"));
        assert!(!page.contains("javascript") && !page.contains("Empty"));
        assert_eq!(page.matches("<DL>").count(), page.matches("</DL>").count());
        assert!(bookmarks_as_page("{}", "x").is_err() && bookmarks_as_page("no", "x").is_err());
        let t = windows("marks");
        let ada = people(&t.0.join("win")).remove(0);
        let out = bookmarks(&ada, &t.0.join("home")).unwrap();
        assert_eq!((out.len(), out[0].1), (1, 2));
        assert!(out[0].0.ends_with("Bookmarks Chrome (Windows).html"));
        assert_eq!(bookmarks(&ada, &t.0.join("home")).unwrap(), out, "a second time makes no second file");
    }

    #[test]
    fn the_wallpaper_gets_its_ending() {
        let t = windows("paper");
        let mut ada = people(&t.0.join("win")).remove(0);
        let to = wallpaper(&ada, &t.0.join("home/Pictures")).unwrap();
        assert!(to.ends_with("Wallpaper from Windows.jpg") && to.exists());
        t.put("x", b"no picture at all");
        ada.wallpaper = Some(t.0.join("x"));
        assert!(wallpaper(&ada, &t.0).is_err());
    }
}
