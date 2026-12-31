// SPDX-License-Identifier: GPL-3.0-or-later
//! Throws away what the system keeps and nobody needs any more.

use crate::system::{Done, Root};

/// Packages that were downloaded and are installed by now. Going back to an older state doesn't need them,
/// because a snapshot has the installed files themselves. Returns how many bytes became free.
pub fn packages(root: &Root) -> Done<u64> {
    let folder = root.at("/var/cache/pacman/pkg");
    let Ok(all) = std::fs::read_dir(&folder) else { return Ok(0) };
    let mut free = 0;
    for f in all.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        // Only what is a package. Anything else in there was put there by somebody.
        let is = name.contains(".pkg.tar.") && f.file_type().is_ok_and(|t| t.is_file());
        if is {
            let size = f.metadata().map_or(0, |m| m.len());
            std::fs::remove_file(f.path()).map_err(|e| format!("{}: {e}", f.path().display()))?;
            free += size;
        }
    }
    Ok(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_packages_and_nothing_else() {
        let root = Root(std::env::temp_dir().join(format!("iter-clean-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&root.0);
        assert_eq!(packages(&root), Ok(0), "no folder, nothing to do");
        let p = root.at("/var/cache/pacman/pkg");
        std::fs::create_dir_all(p.join("folder.pkg.tar.zst")).unwrap();
        for (n, len) in [("a-1-1-x86_64.pkg.tar.zst", 1000), ("a-1-1-x86_64.pkg.tar.zst.sig", 24), ("notes.txt", 5)] {
            std::fs::write(p.join(n), vec![0; len]).unwrap();
        }
        assert_eq!(packages(&root), Ok(1024));
        let mut left: Vec<_> = std::fs::read_dir(&p).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["folder.pkg.tar.zst", "notes.txt"]);
        std::fs::remove_dir_all(&root.0).unwrap();
    }
}
