// SPDX-License-Identifier: GPL-3.0-or-later
//! Packing and unpacking, with `bsdtar`, which every Arch system has.

use std::path::{Path, PathBuf};
use std::process::Command;

const ENDINGS: [&str; 17] = [
    ".zip", ".7z", ".rar", ".tar", ".tar.gz", ".tgz", ".tar.xz", ".txz", ".tar.zst", ".tar.bz2", ".tbz2", ".jar", ".iso", ".cab", ".cpio",
    ".rpm", ".deb",
];

/// The name without the ending of a packed file, if it is one.
pub fn stem(name: &str) -> Option<&str> {
    let low = name.to_lowercase();
    // The longest first, so "a.tar.gz" becomes "a".
    let end = ENDINGS.iter().filter(|e| low.ends_with(*e)).max_by_key(|e| e.len())?;
    Some(&name[..name.len() - end.len()]).filter(|s| !s.is_empty())
}

/// Unpacks into a new folder next to the file, and returns the folder.
pub fn unpack(file: &Path) -> Result<PathBuf, String> {
    let name = file.file_name().and_then(|n| n.to_str()).ok_or("This name can't be read.")?;
    let folder = file.parent().ok_or("There is no folder.")?;
    let stem = stem(name).unwrap_or(name);
    let to = (1..)
        .map(|n| folder.join(if n == 1 { stem.to_string() } else { format!("{stem} ({n})") }))
        .find(|p| !p.exists())
        .expect("there are endless numbers");
    std::fs::create_dir(&to).map_err(|e| e.to_string())?;
    // bsdtar refuses ".." and absolute paths by itself, so nothing lands outside the folder.
    let out = Command::new("bsdtar")
        .arg("-xf")
        .arg(file)
        .arg("-C")
        .arg(&to)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let _ = std::fs::remove_dir_all(&to);
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    // One folder inside with the same name would only be one click more.
    let inside: Vec<_> = std::fs::read_dir(&to).into_iter().flatten().filter_map(Result::ok).collect();
    if let [one] = inside.as_slice()
        && one.file_name().to_str() == Some(stem)
        && one.file_type().is_ok_and(|t| t.is_dir())
    {
        let aside = folder.join(format!(".{stem}.{}.unpack", std::process::id()));
        if std::fs::rename(one.path(), &aside).is_ok() && std::fs::remove_dir(&to).is_ok() {
            std::fs::rename(&aside, &to).map_err(|e| e.to_string())?;
        }
    }
    Ok(to)
}

/// Packs files of one folder. The ending of the name decides how.
pub fn pack(folder: &Path, names: &[String], to: &Path) -> Result<(), String> {
    if to.exists() {
        return Err("There is already something with this name.".into());
    }
    let mut c = Command::new("bsdtar");
    // "./" keeps a name that starts with "-" from being an option, or "@" from being an archive.
    c.arg("-a").arg("-cf").arg(to).arg("-C").arg(folder).args(names.iter().map(|n| format!("./{n}"))).stdin(std::process::Stdio::null());
    let out = c.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let _ = std::fs::remove_file(to);
    Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endings() {
        assert_eq!((stem("a.tar.gz"), stem("Photos.ZIP"), stem("a.txt"), stem(".zip")), (Some("a"), Some("Photos"), None, None));
    }

    #[test]
    fn packing_and_unpacking() {
        let d = std::env::temp_dir().join(format!("iterum-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("stuff/deep")).unwrap();
        std::fs::write(d.join("stuff/deep/ü.txt"), "text").unwrap();
        std::fs::write(d.join("-rf"), "odd name").unwrap();
        pack(&d, &["stuff".into(), "-rf".into()], &d.join("two.zip")).unwrap();
        let to = unpack(&d.join("two.zip")).unwrap();
        assert_eq!(to, d.join("two"));
        assert_eq!(std::fs::read_to_string(to.join("stuff/deep/ü.txt")).unwrap(), "text");
        assert_eq!(std::fs::read_to_string(to.join("-rf")).unwrap(), "odd name");
        assert_eq!(unpack(&d.join("two.zip")).unwrap(), d.join("two (2)"));
        // A single folder isn't put into another one with the same name.
        pack(&d, &["stuff".into()], &d.join("x.tar.gz")).unwrap();
        std::fs::rename(d.join("x.tar.gz"), d.join("other.tar.gz")).unwrap();
        assert!(unpack(&d.join("other.tar.gz")).unwrap().join("stuff/deep").exists());
        std::fs::rename(d.join("other.tar.gz"), d.join("stuff.tar.gz")).unwrap();
        assert!(unpack(&d.join("stuff.tar.gz")).unwrap().join("deep/ü.txt").exists());
        assert!(pack(&d, &["stuff".into()], &d.join("two.zip")).is_err(), "never writes over a file");
        std::fs::write(d.join("broken.zip"), "not a zip").unwrap();
        assert!(unpack(&d.join("broken.zip")).is_err());
        assert!(!d.join("broken").exists(), "nothing is left over");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
