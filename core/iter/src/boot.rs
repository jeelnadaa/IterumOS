// SPDX-License-Identifier: GPL-3.0-or-later
//! The start menu of the PC.
//!
//! After every change of packages the entry of the system gets two tries
//! (`iterum+2.conf`). systemd-boot takes one away at each start, and a start that
//! works makes the entry permanent. When both are used up, systemd-boot goes to
//! the next entry by itself, which is the newest snapshot.

use std::path::Path;

use crate::secure;
use crate::snapshots::{self, Snapshot};
use crate::system::{Done, Root};

/// How many older systems keep their own kernel. Each needs about 100 MB.
pub const KEEP: usize = 3;
const ENTRIES: &str = "/boot/loader/entries";
const LIMINE: &str = "/boot/limine/limine.conf";
const TRIES: u32 = 2;

/// The words the kernel is started with, for the system or for a snapshot of it.
pub fn command_line(usual: &str, subvolume: &str) -> String {
    usual
        .split_whitespace()
        .map(|w| if w.starts_with("rootflags=") { format!("rootflags=subvol={subvolume}") } else { w.into() })
        .collect::<Vec<_>>()
        .join(" ")
}

/// systemd-boot sorts by this. The system itself comes first, then snapshots from new to old.
fn entry(title: &str, order: &str, folder: &str, options: &str) -> String {
    format!(
        "title    {title}\nsort-key iterum-{order}\nlinux    {folder}/vmlinuz-linux\ninitrd   {folder}/initramfs-linux.img\noptions  {options}\n"
    )
}

/// The same for a PC with Secure Boot, where all of it is one signed file. It has to be called `uki`: systemd-boot
/// doesn't count the tries of a plain `efi` program, and a broken update would never go back.
fn signed_entry(title: &str, order: &str, file: &str) -> String {
    format!("title    {title}\nsort-key iterum-{order}\nuki      {file}\n")
}

fn names(root: &Root) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(root.at(ENTRIES))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("iterum") && n.ends_with(".conf"))
        .collect();
    all.sort();
    all
}

fn is_system(name: &str) -> bool {
    name == "iterum.conf" || name.starts_with("iterum+")
}

pub fn is_uefi_style(root: &Root) -> bool {
    root.at(ENTRIES).is_dir()
}

/// Keeps the kernel that belongs to a snapshot before it is replaced.
pub fn keep_kernel(root: &Root, number: u32) -> Done {
    let to = root.at(&format!("/boot/iterum/{number}"));
    let bad = |e: std::io::Error| format!("The kernel couldn't be kept: {e}");
    std::fs::create_dir_all(&to).map_err(bad)?;
    for f in ["vmlinuz-linux", "initramfs-linux.img"] {
        std::fs::copy(root.at(&format!("/boot/{f}")), to.join(f)).map_err(|e| {
            // Half a kernel is worse than none.
            let _ = std::fs::remove_dir_all(&to);
            bad(e)
        })?;
    }
    Ok(())
}

/// Writes the menu again from what there is.
///
/// `unproven` means that the system changed and still has to show that it starts.
pub fn write_menu(root: &Root, all: &[Snapshot], unproven: bool) -> Done {
    let usual = root.read("/etc/kernel/cmdline").ok_or("/etc/kernel/cmdline is missing, so the start menu can't be written.")?;
    let usual = usual.trim();
    // Only those whose kernel is still there can start.
    let mut old: Vec<&Snapshot> = all.iter().filter(|s| root.at(&format!("/boot/iterum/{}/vmlinuz-linux", s.number)).exists()).collect();
    old.sort_by_key(|s| std::cmp::Reverse(s.number));
    for s in old.split_off(old.len().min(KEEP)) {
        let _ = std::fs::remove_dir_all(root.at(&format!("/boot/iterum/{}", s.number)));
    }
    // Kernels of snapshots that were deleted.
    for e in std::fs::read_dir(root.at("/boot/iterum")).into_iter().flatten().filter_map(Result::ok) {
        let n = e.file_name().into_string().ok().and_then(|n| n.parse::<u32>().ok());
        if !old.iter().any(|s| Some(s.number) == n) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    let title = |s: &Snapshot| format!("IterumOS as it was {} ({})", s.when_text(), s.why);
    if root.at(LIMINE).exists() {
        return limine(root, usual, &old, title);
    }
    let before = names(root);
    let counted = before.iter().find(|n| n.starts_with("iterum+")).cloned();
    let mine = match (unproven, counted) {
        (true, _) => format!("iterum+{TRIES}.conf"),
        // Still being tried: keep what is left of the tries.
        (false, Some(n)) => n,
        (false, None) => "iterum.conf".into(),
    };
    // With Secure Boot each entry is one signed file. Those of older states never change once they are made.
    let signed = secure::is_signed(root);
    let mut files = vec!["iterum".to_string()];
    if signed {
        secure::unify(root, "iterum", "", usual)?;
    }
    let text = if signed { signed_entry("IterumOS", "0", &secure::file_of("iterum")) } else { entry("IterumOS", "0", "", usual) };
    root.write(&format!("{ENTRIES}/{mine}"), &text)?;
    let mut kept = vec![mine];
    for (i, s) in old.iter().enumerate() {
        let name = format!("iterum-{:06}.conf", s.number);
        let options = command_line(usual, &format!("@snapshots/{}", s.number));
        let (folder, file) = (format!("/iterum/{}", s.number), format!("iterum-{:06}", s.number));
        let text = if signed {
            if !root.at(&format!("/boot{}", secure::file_of(&file))).exists() {
                secure::unify(root, &file, &folder, &options)?;
            }
            signed_entry(&title(s), &format!("{}", i + 1), &secure::file_of(&file))
        } else {
            entry(&title(s), &format!("{}", i + 1), &folder, &options)
        };
        root.write(&format!("{ENTRIES}/{name}"), &text)?;
        files.push(file);
        kept.push(name);
    }
    for n in before.iter().filter(|n| !kept.contains(n)) {
        std::fs::remove_file(root.at(&format!("{ENTRIES}/{n}"))).map_err(|e| format!("{n}: {e}"))?;
    }
    if signed {
        secure::tidy(root, &files);
    }
    Ok(())
}

fn limine(root: &Root, usual: &str, old: &[&Snapshot], title: impl Fn(&Snapshot) -> String) -> Done {
    let one = |title: &str, folder: &str, options: &str| {
        format!(
            "/{title}\n    protocol: linux\n    kernel_path: boot():{folder}/vmlinuz-linux\n    module_path: boot():{folder}/initramfs-linux.img\n    cmdline: {options}\n\n"
        )
    };
    let mut t = String::from("# Written by iter after every change of packages.\ntimeout: 2\nquiet: yes\n\n");
    t += &one("IterumOS", "", usual);
    for s in old {
        t += &one(&title(s), &format!("/iterum/{}", s.number), &command_line(usual, &format!("@snapshots/{}", s.number)));
    }
    root.write(LIMINE, &t)
}

/// What the PC started this time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Started {
    System,
    /// An older state, by choice or because the newer one failed.
    Snapshot(u32),
}

pub fn started(kernel: &str) -> Started {
    let flags = kernel.split_whitespace().find_map(|w| w.strip_prefix("rootflags="));
    match flags
        .and_then(|f| f.split(',').find_map(|o| o.strip_prefix("subvol=")))
        .and_then(|s| s.trim_start_matches('/').strip_prefix("@snapshots/"))
        .and_then(|n| n.parse().ok())
    {
        Some(n) => Started::Snapshot(n),
        None => Started::System,
    }
}

/// Whether the newest system used up its tries.
pub fn failed(root: &Root) -> bool {
    names(root).iter().any(|n| is_system(n) && n.contains("+0"))
}

/// Called before packages change: a snapshot with its kernel.
pub fn before_change(root: &Root, why: &str) -> Done<u32> {
    let n = snapshots::create(root, why)?;
    if let Err(e) = keep_kernel(root, n) {
        // Without room for the kernel the snapshot can still be used with `iter rollback`.
        eprintln!("{e}");
    }
    write_menu(root, &snapshots::list(root), false)?;
    Ok(n)
}

pub fn can_start(root: &Root) -> bool {
    ["vmlinuz-linux", "initramfs-linux.img"].iter().all(|f| root.at("/boot").join(f).metadata().is_ok_and(|m| m.len() > 1000))
        && Path::new(&root.at("/etc/kernel/cmdline")).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc() -> (Root, impl Drop) {
        struct Gone(std::path::PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let p =
            std::env::temp_dir().join(format!("iter-boot-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let r = Root(p.clone());
        r.write("/etc/kernel/cmdline", "root=UUID=R rootflags=subvol=@ rw quiet\n").unwrap();
        r.write("/boot/vmlinuz-linux", "K1").unwrap();
        r.write("/boot/initramfs-linux.img", "I1").unwrap();
        r.write("/boot/loader/entries/iterum.conf", "old").unwrap();
        (r, Gone(p))
    }
    fn snap(number: u32) -> Snapshot {
        Snapshot { number, time: 1_800_000_000 + u64::from(number), why: format!("before change {number}") }
    }

    #[test]
    fn tries_are_counted_with_secure_boot_too() {
        let e = signed_entry("IterumOS", "0", "/iterum-signed/iterum.efi");
        assert!(e.contains("\nuki      /iterum-signed/iterum.efi\n") && !e.contains("\nefi "), "{e}");
    }

    #[test]
    fn an_update_gets_two_tries_and_the_old_system_comes_next() {
        let (r, _gone) = pc();
        keep_kernel(&r, 7).unwrap();
        r.write("/boot/vmlinuz-linux", "K2").unwrap();
        write_menu(&r, &[snap(7)], true).unwrap();
        assert_eq!(names(&r), ["iterum+2.conf", "iterum-000007.conf"], "the old entry without tries is gone");
        let old = r.read("/boot/loader/entries/iterum-000007.conf").unwrap();
        assert!(old.contains("linux    /iterum/7/vmlinuz-linux") && old.contains("rootflags=subvol=@snapshots/7 rw"), "{old}");
        assert_eq!(r.read("/boot/iterum/7/vmlinuz-linux").unwrap(), "K1", "its own kernel");
        // systemd-boot used one try. Writing the menu again must not give it back.
        std::fs::rename(r.at("/boot/loader/entries/iterum+2.conf"), r.at("/boot/loader/entries/iterum+1-1.conf")).unwrap();
        write_menu(&r, &[snap(7)], false).unwrap();
        assert_eq!(names(&r), ["iterum+1-1.conf", "iterum-000007.conf"]);
        assert!(!failed(&r));
        std::fs::rename(r.at("/boot/loader/entries/iterum+1-1.conf"), r.at("/boot/loader/entries/iterum+0-2.conf")).unwrap();
        assert!(failed(&r));
    }

    #[test]
    fn only_a_few_kernels_are_kept() {
        let (r, _gone) = pc();
        let all: Vec<Snapshot> = (1..=6).map(snap).collect();
        for s in &all {
            keep_kernel(&r, s.number).unwrap();
        }
        keep_kernel(&r, 99).unwrap();
        write_menu(&r, &all, false).unwrap();
        assert_eq!(names(&r), ["iterum-000004.conf", "iterum-000005.conf", "iterum-000006.conf", "iterum.conf"]);
        assert!(!r.at("/boot/iterum/99").exists() && !r.at("/boot/iterum/1").exists());
        assert!(r.read("/boot/loader/entries/iterum-000006.conf").unwrap().contains("sort-key iterum-1"), "the newest is next in line");
    }

    #[test]
    fn a_full_start_partition_leaves_no_half_kernel() {
        let (r, _gone) = pc();
        std::fs::remove_file(r.at("/boot/initramfs-linux.img")).unwrap();
        assert!(keep_kernel(&r, 3).is_err());
        assert!(!r.at("/boot/iterum/3").exists());
        assert!(!can_start(&r));
    }

    #[test]
    fn old_pcs() {
        let (r, _gone) = pc();
        std::fs::remove_dir_all(r.at("/boot/loader")).unwrap();
        r.write(LIMINE, "x").unwrap();
        keep_kernel(&r, 2).unwrap();
        write_menu(&r, &[snap(2)], true).unwrap();
        let t = r.read(LIMINE).unwrap();
        assert!(t.contains("/IterumOS\n") && t.contains("boot():/iterum/2/vmlinuz-linux") && t.contains("@snapshots/2"), "{t}");
    }

    #[test]
    fn what_was_started() {
        assert_eq!(started("root=UUID=x rootflags=subvol=@ rw"), Started::System);
        assert_eq!(started("root=UUID=x rootflags=noatime,subvol=@snapshots/12 rw"), Started::Snapshot(12));
        assert_eq!(started(""), Started::System);
    }
}
