// SPDX-License-Identifier: GPL-3.0-or-later
//! A faster start (SPEC section 9): the files that the desktop needs are read while the system still starts, when the disk
//! has little to do and the desktop isn't there yet.
//!
//! Once a login went well, the desktop is asked which files it has open. The list is for the next start.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

use crate::system::{Done, Root};

const LIST: &str = "/var/lib/iterum/start-files";
/// What everybody waits for after switching on.
const PROGRAMS: [&str; 6] = ["iterum-composit", "iterum-shell", "iterum-lock", "greetd", "pipewire", "wireplumber"];
/// More than this isn't needed to see the desktop, and would push other things out of the memory.
const MOST: u64 = 400 << 20;

/// The files a process has in its memory map. Each line is an area, with the path at the end.
fn mapped(maps: &str) -> impl Iterator<Item = &str> {
    maps.lines().filter(|l| !l.ends_with("(deleted)")).filter_map(|l| l.split_whitespace().nth(5)).filter(|p| p.starts_with("/usr/"))
}

/// Writes down what the desktop that runs now has read.
pub fn remember(root: &Root) -> Done<usize> {
    let mut files = BTreeSet::new();
    for p in std::fs::read_dir(root.at("/proc")).into_iter().flatten().flatten() {
        let name = std::fs::read_to_string(p.path().join("comm")).unwrap_or_default();
        if PROGRAMS.contains(&name.trim()) {
            files.extend(mapped(&std::fs::read_to_string(p.path().join("maps")).unwrap_or_default()).map(String::from));
        }
    }
    if files.is_empty() {
        return Err("No desktop runs now.".into());
    }
    let text: String = files.iter().map(|f| format!("{f}\n")).collect();
    if root.read(LIST).as_deref() != Some(&text) {
        root.write(LIST, &text)?;
    }
    Ok(files.len())
}

/// Reads them, so that they are in the memory when they are needed. Files that are gone are left out.
pub fn read(root: &Root) -> Done<u64> {
    let Some(list) = root.read(LIST) else { return Ok(0) };
    let mut all = 0;
    let mut buffer = vec![0; 1 << 20];
    for f in list.lines().filter(|f| f.starts_with("/usr/") && !Path::new(f).components().any(|c| c.as_os_str() == "..")) {
        let Ok(mut file) = std::fs::File::open(root.at(f)) else { continue };
        while let Ok(n) = file.read(&mut buffer) {
            all += n as u64;
            if n == 0 || all > MOST {
                break;
            }
        }
        if all > MOST {
            break;
        }
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_desktop_has_open_is_read_next_time() {
        let t = std::env::temp_dir().join(format!("iter-ahead-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let r = Root(t);
        assert!(remember(&r).is_err() && read(&r) == Ok(0));
        let maps = "7f00-7f01 r-xp 00000000 08:01 12   /usr/lib/libgtk-4.so\n7f02-7f03 rw-p 00000000 00:00 0\n7f04-7f05 r--p 0 08:01 9 /usr/bin/iterum-shell\n7f06-7f07 r--p 0 08:01 9 /home/ada/secret.so\n7f08-7f09 r--p 0 08:01 9 /usr/lib/old.so (deleted)\n";
        r.write("/proc/12/comm", "iterum-shell\n").unwrap();
        r.write("/proc/12/maps", maps).unwrap();
        r.write("/proc/13/comm", "firefox\n").unwrap();
        r.write("/proc/13/maps", "1-2 r--p 0 08:01 9 /usr/lib/firefox/big.so\n").unwrap();
        assert_eq!(remember(&r), Ok(2));
        let list = r.read(LIST).unwrap();
        assert!(list.contains("libgtk-4") && !list.contains("secret") && !list.contains("firefox"), "{list}");
        r.write("/usr/lib/libgtk-4.so", "12345").unwrap();
        r.write("/usr/bin/iterum-shell", "123").unwrap();
        r.write(LIST, &format!("{list}/usr/../etc/shadow\n/etc/passwd\n")).unwrap();
        assert_eq!(read(&r), Ok(8), "only what is there, and only programs and their parts");
        std::fs::remove_dir_all(&r.0).unwrap();
    }
}
