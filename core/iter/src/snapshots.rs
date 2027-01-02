// SPDX-License-Identifier: GPL-3.0-or-later
//! Older states of the system. Your own files are not part of them.
//!
//! A snapshot takes a moment and almost no space: btrfs only stores what changes
//! afterwards. They are on the same disk, so they are no backup.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::boot;
use crate::system::{Done, Root, run};

const FOLDER: &str = "/.snapshots";
/// The state the installer left. It is only deleted when somebody asks for exactly that.
pub const FIRST: u32 = 0;
/// More than the start menu shows, for going back further by command.
const KEEP: usize = 12;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub number: u32,
    pub time: u64,
    pub why: String,
}

impl Snapshot {
    pub fn when_text(&self) -> String {
        date(self.time)
    }
}

/// "2026-12-31 05:20", in the time zone of the PC.
fn date(time: u64) -> String {
    run("date", &["-d", &format!("@{time}"), "+%Y-%m-%d %H:%M"]).map_or_else(|_| format!("{time}"), |t| t.trim().to_string())
}

/// All snapshots, oldest first.
pub fn list(root: &Root) -> Vec<Snapshot> {
    let files = std::fs::read_dir(root.at(FOLDER))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"));
    let mut all: Vec<Snapshot> = files
        .filter_map(|e| serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok())
        .filter(|s: &Snapshot| root.at(&format!("{FOLDER}/{}", s.number)).is_dir())
        .collect();
    all.sort_by_key(|s| s.number);
    all
}

fn is_btrfs(root: &Root) -> bool {
    run("stat", &["--file-system", "--format=%T", &root.at("/").to_string_lossy()]).is_ok_and(|t| t.trim() == "btrfs")
        && root.at(FOLDER).is_dir()
}

/// Keeps the system as the installer made it, for starting over one day.
pub fn keep_first_day(root: &Root) -> Done {
    if list(root).iter().any(|s| s.number == FIRST) {
        return Err("The state of the first day is kept already.".into());
    }
    keep(root, FIRST, "as it was installed")
}

/// Keeps the system as it is now.
pub fn create(root: &Root, why: &str) -> Done<u32> {
    let all = list(root);
    let number = all.last().map_or(1, |s| s.number + 1);
    keep(root, number, why)?;
    // The one that runs now is never deleted.
    let busy = boot::started(&root.read("/proc/cmdline").unwrap_or_default());
    let extra = (all.iter().filter(|s| s.number != FIRST).count() + 1).saturating_sub(KEEP);
    for old in all.iter().filter(|s| s.number != FIRST && busy != boot::Started::Snapshot(s.number)).take(extra) {
        let _ = delete(root, old.number);
    }
    Ok(number)
}

fn keep(root: &Root, number: u32, why: &str) -> Done {
    if !is_btrfs(root) {
        return Err("This system has no snapshots, because its disk isn't set up for them.".into());
    }
    let to = root.at(&format!("{FOLDER}/{number}"));
    // It can be started, and a system needs to write a little, so it isn't read-only.
    run("btrfs", &["subvolume", "snapshot", &root.at("/").to_string_lossy(), &to.to_string_lossy()])?;
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let why: String = why.chars().filter(|c| !c.is_control()).take(80).collect();
    let s = Snapshot { number, time, why };
    root.write(&format!("{FOLDER}/{number}.json"), &serde_json::to_string(&s).map_err(|e| e.to_string())?)?;
    Ok(())
}

pub fn delete(root: &Root, number: u32) -> Done {
    if !list(root).iter().any(|s| s.number == number) {
        return Err(format!("There is no snapshot {number}."));
    }
    if boot::started(&root.read("/proc/cmdline").unwrap_or_default()) == boot::Started::Snapshot(number) {
        return Err("The PC runs from this snapshot now.".into());
    }
    run("btrfs", &["subvolume", "delete", &root.at(&format!("{FOLDER}/{number}")).to_string_lossy()])?;
    let _ = std::fs::remove_file(root.at(&format!("{FOLDER}/{number}.json")));
    let _ = std::fs::remove_dir_all(root.at(&format!("/boot/iterum/{number}")));
    Ok(())
}

/// Makes a snapshot the system from the next start on. The current state is kept as a snapshot too.
pub fn go_back(root: &Root, number: u32) -> Done {
    go_back_with(root, number, &format!("before going back to {number}"), &|_| Ok(()))
}

/// The same. `prepare` changes something in the new system before it takes the place of the old one.
pub fn go_back_with(root: &Root, number: u32, why: &str, prepare: &dyn Fn(&Path) -> Done) -> Done {
    let all = list(root);
    let Some(s) = all.iter().find(|s| s.number == number) else {
        return Err(format!("There is no snapshot {number}. See: iter snapshots"));
    };
    let device = run("findmnt", &["--noheadings", "--nofsroot", "--output", "SOURCE", "/"])?.trim().to_string();
    let top = root.at("/run/iterum-top");
    std::fs::create_dir_all(&top).map_err(|e| e.to_string())?;
    let t = top.to_string_lossy().into_owned();
    run("mount", &["-o", "subvolid=5", &device, &t])?;
    let result = switch(root, &top, &all, s, why, prepare);
    let _ = run("umount", &[&t]);
    result
}

fn switch(root: &Root, top: &Path, all: &[Snapshot], s: &Snapshot, why: &str, prepare: &dyn Fn(&Path) -> Done) -> Done {
    let p = |n: &str| top.join(n).to_string_lossy().into_owned();
    // The new one is made first. If that fails, nothing has changed.
    let _ = run("btrfs", &["subvolume", "delete", &p("@new")]);
    run("btrfs", &["subvolume", "snapshot", &p(&format!("@snapshots/{}", s.number)), &p("@new")])?;
    if let Err(e) = prepare(&top.join("@new")) {
        let _ = run("btrfs", &["subvolume", "delete", &p("@new")]);
        return Err(e);
    }
    let number = all.last().map_or(1, |s| s.number + 1);
    let old = format!("@snapshots/{number}");
    let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let kept = Snapshot { number, time, why: why.into() };
    // The kernel in use belongs to the state that is put aside.
    let _ = boot::keep_kernel(root, number);
    // Two renames. Between them there is no "@", so nothing else happens there.
    std::fs::rename(top.join("@"), top.join(&old)).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(top.join("@new"), top.join("@")) {
        let _ = std::fs::rename(top.join(&old), top.join("@"));
        return Err(e.to_string());
    }
    root.write(&format!("{FOLDER}/{number}.json"), &serde_json::to_string(&kept).map_err(|e| e.to_string())?)?;
    // Its kernel has to match its modules.
    let own = root.at(&format!("/boot/iterum/{}", s.number));
    if own.join("vmlinuz-linux").exists() {
        for f in ["vmlinuz-linux", "initramfs-linux.img"] {
            std::fs::copy(own.join(f), root.at(&format!("/boot/{f}"))).map_err(|e| format!("The kernel couldn't be put back: {e}"))?;
        }
    } else {
        // Its own copy was dropped to save space, so it is made again from the packages in it.
        let at = p("@");
        let modules = std::fs::read_dir(top.join("@/usr/lib/modules"))
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|m| m.join("vmlinuz").exists())
            .ok_or("The older system has no kernel.")?;
        std::fs::copy(modules.join("vmlinuz"), root.at("/boot/vmlinuz-linux")).map_err(|e| e.to_string())?;
        run("mount", &["--bind", &root.at("/boot").to_string_lossy(), &format!("{at}/boot")])?;
        let made = run("arch-chroot", &[&at, "mkinitcpio", "--preset", "linux"]);
        let _ = run("umount", &[&format!("{at}/boot")]);
        made?;
    }
    boot::write_menu(root, &list(root), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_or_missing_ones_are_left_out() {
        let p = std::env::temp_dir().join(format!("iter-snap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        let r = Root(p.clone());
        assert!(list(&r).is_empty());
        for n in [10u32, 9, 2] {
            std::fs::create_dir_all(r.at(&format!("/.snapshots/{n}"))).unwrap();
            r.write(&format!("/.snapshots/{n}.json"), &format!(r#"{{"number":{n},"time":5,"why":"x"}}"#)).unwrap();
        }
        r.write("/.snapshots/3.json", r#"{"number":3,"time":5,"why":"its folder is gone"}"#).unwrap();
        r.write("/.snapshots/4.json", "{broken").unwrap();
        assert_eq!(list(&r).iter().map(|s| s.number).collect::<Vec<_>>(), [2, 9, 10]);
        assert!(delete(&r, 77).is_err() && go_back(&r, 77).is_err());
        std::fs::remove_dir_all(&p).unwrap();
    }
}
