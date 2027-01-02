// SPDX-License-Identifier: GPL-3.0-or-later
//! Helps an installed system from the USB stick: makes it start again, goes back to an earlier state, or opens a
//! console inside it. The files of the people on it are never touched.

use std::fs;
use std::process::Command;

use serde::Serialize;

use crate::disks::{self, Disk, Kind, Part};
use crate::run::{Done, News, TARGET, Work, at, boot_loader, clean_up, copy_kernel};

/// An IterumOS on a disk of this PC.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Installed {
    pub disk: String,
    /// The name of the disk, as its maker calls it.
    pub on: String,
    pub system: String,
    pub boot: String,
    pub size: u64,
    /// It needs the password of the disk.
    pub locked: bool,
}

/// Looks for the two partitions our installer makes.
pub fn find(disks: &[Disk]) -> Vec<Installed> {
    let mut all = Vec::new();
    for d in disks.iter().filter(|d| !d.live) {
        let is = |p: &Part, name: &str| p.label.eq_ignore_ascii_case(name);
        let Some(boot) = d.parts.iter().find(|p| is(p, "ITERUMBOOT") || is(p, "IterumOS start files")) else { continue };
        for p in d.parts.iter().filter(|p| p.kind == Kind::Linux && p.path != boot.path) {
            let locked = p.fs == "crypto_LUKS";
            if is(p, "IterumOS") || is(p, "IterumOS-locked") {
                all.push(Installed {
                    disk: d.path.clone(),
                    on: d.name.clone(),
                    system: p.path.clone(),
                    boot: boot.path.clone(),
                    size: p.size,
                    locked,
                });
            }
        }
    }
    all
}

/// An installed system that is open. It is closed again when this goes away.
pub struct Open<'a> {
    w: Work<'a>,
    disk: String,
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        clean_up(&mut self.w);
    }
}

impl<'a> Open<'a> {
    pub fn new(i: &Installed, password: &str, tell: &'a mut dyn FnMut(News)) -> Done<Self> {
        let mut o = Self { w: Work::new(tell)?, disk: i.disk.clone() };
        clean_up(&mut o.w);
        let root = if i.locked { o.w.unlock(&i.system, password)? } else { i.system.clone() };
        fs::create_dir_all(TARGET).map_err(|e| e.to_string())?;
        o.w.run("mount", &["-o", "subvol=@", &root, TARGET])?;
        if !at("/etc/fstab").exists() {
            return Err("There is no IterumOS on this partition any more.".into());
        }
        // Everything else as the system itself does it, but below our folder.
        o.w.run("mount", &["--all", "--target-prefix", TARGET, "--fstab", &at("/etc/fstab").to_string_lossy()])?;
        Ok(o)
    }

    /// Makes everything new that the PC starts from: the kernel, its first files, the starter and its menu.
    pub fn start(&mut self) -> Done {
        self.w.stage("Copying the kernel", 10);
        copy_kernel()?;
        self.w.stage("Making the start files", 25);
        self.w.inside(&["mkinitcpio", "--preset", "linux"], "")?;
        self.w.stage("Making it start", 70);
        let line = fs::read_to_string(at("/etc/kernel/cmdline")).map_err(|e| format!("/etc/kernel/cmdline: {e}"))?;
        // Beside Windows, both share the start partition the PC came with.
        let esp = if fs::read_dir(at("/efi")).is_ok_and(|mut d| d.next().is_some()) { "/efi" } else { "/boot" };
        boot_loader(&mut self.w, disks::firmware(), esp, line.trim(), &self.disk, if esp == "/efi" { 5 } else { 0 })?;
        // Earlier states and signed files come from the system itself, as after every change of packages.
        self.w.inside(&["iter", "hook", "after"], "")?;
        Ok(())
    }

    /// What `iter snapshots` prints.
    pub fn states(&mut self) -> Done<String> {
        self.w.inside(&["iter", "snapshots"], "")
    }

    pub fn go_back(&mut self, to: &str) -> Done<String> {
        self.w.stage("Going back", 20);
        let args = if to.is_empty() { vec!["iter", "rollback", "--yes"] } else { vec!["iter", "rollback", to, "--yes"] };
        self.w.inside(&args, "")
    }

    /// As on the first day, with everybody's files.
    pub fn start_over(&mut self) -> Done<String> {
        self.w.stage("Starting over", 20);
        self.w.inside(&["iter", "start-over", "--yes"], "")
    }

    /// A console inside, for those who know what to do.
    pub fn console(&mut self) -> Done {
        Command::new("arch-chroot").args([TARGET, "bash", "-l"]).status().map(drop).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_ours_and_nothing_else() {
        let mut d = disks::tests::laptop();
        assert!(find(std::slice::from_ref(&d)).is_empty(), "Windows isn't ours");
        let p = |n: u32, label: &str, fs: &str, kind| Part {
            path: format!("/dev/nvme0n1p{n}"),
            number: n,
            label: label.into(),
            fs: fs.into(),
            kind,
            ..d.parts[0].clone()
        };
        let ours = [
            p(5, "ITERUMBOOT", "vfat", Kind::Other),
            p(6, "IterumOS-locked", "crypto_LUKS", Kind::Linux),
            p(7, "Fedora", "btrfs", Kind::Linux),
        ];
        d.parts.extend(ours);
        let all = find(std::slice::from_ref(&d));
        assert_eq!(all.len(), 1);
        assert!(all[0].locked && all[0].system.ends_with("p6") && all[0].boot.ends_with("p5"), "{all:?}");
        d.live = true;
        assert!(find(&[d]).is_empty(), "not the stick itself");
    }
}
