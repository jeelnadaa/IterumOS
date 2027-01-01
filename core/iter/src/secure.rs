// SPDX-License-Identifier: GPL-3.0-or-later
//! Secure Boot with a key of this PC's own (SPEC section 10).
//!
//! The firmware then starts only what is signed. Kernel, start words and the first files become one signed
//! file for each entry of the start menu, so none of them can be changed on the disk. The keys of Microsoft
//! are accepted too, because Windows and many graphics cards don't start without them.

use std::path::Path;

use crate::boot;
use crate::snapshots;
use crate::system::{Done, Root, run, show};

/// While this file is there, everything the PC starts from is signed.
const MARK: &str = "/etc/iterum/secure-boot";
/// The signed files, one for each entry.
const FOLDER: &str = "/boot/iterum-signed";
const LOADER: &str = "/usr/lib/systemd/boot/efi/systemd-bootx64.efi";
const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct State {
    /// This PC has a firmware that knows Secure Boot, and our start menu for it.
    pub possible: bool,
    /// The firmware checks signatures now.
    pub on: bool,
    /// The firmware takes new keys.
    pub takes_keys: bool,
    /// What IterumOS starts from is signed.
    pub signed: bool,
}

/// A switch of the firmware. The first four bytes say how it is kept, the fifth is the value.
fn switch(root: &Root, name: &str) -> Option<bool> {
    let all = std::fs::read(root.at(&format!("/sys/firmware/efi/efivars/{name}-{GLOBAL}"))).ok()?;
    all.get(4).map(|b| *b == 1)
}

pub fn state(root: &Root) -> State {
    State {
        possible: switch(root, "SecureBoot").is_some() && boot::is_uefi_style(root),
        on: switch(root, "SecureBoot") == Some(true),
        takes_keys: switch(root, "SetupMode") == Some(true),
        signed: is_signed(root),
    }
}

pub fn is_signed(root: &Root) -> bool {
    root.at(MARK).exists()
}

/// Where the signed file of an entry is, as the start menu names it.
pub fn file_of(name: &str) -> String {
    format!("{}/{name}.efi", FOLDER.trim_start_matches("/boot"))
}

/// Makes the one signed file of an entry. `folder` has its kernel, such as `/iterum/7`.
pub fn unify(root: &Root, name: &str, folder: &str, options: &str) -> Done {
    std::fs::create_dir_all(root.at(FOLDER)).map_err(|e| format!("{FOLDER}: {e}"))?;
    let to = root.at(&format!("{FOLDER}/{name}.efi"));
    let new = root.at(&format!("{FOLDER}/{name}.new"));
    let path = |p: &Path| p.to_string_lossy().into_owned();
    let made = run(
        "ukify",
        &[
            "build",
            &format!("--linux={}", path(&root.at(&format!("/boot{folder}/vmlinuz-linux")))),
            &format!("--initrd={}", path(&root.at(&format!("/boot{folder}/initramfs-linux.img")))),
            &format!("--cmdline={options}"),
            &format!("--os-release=@{}", path(&root.at("/etc/os-release"))),
            &format!("--output={}", path(&new)),
        ],
    )
    .and_then(|_| run("sbctl", &["sign", &path(&new)]))
    // Only a complete and signed file takes the place of the old one.
    .and_then(|_| std::fs::rename(&new, &to).map_err(|e| format!("{}: {e}", to.display())));
    if made.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    made
}

/// Removes signed files whose entry is gone.
pub fn tidy(root: &Root, keep: &[String]) {
    for f in std::fs::read_dir(root.at(FOLDER)).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if !keep.iter().any(|k| name == format!("{k}.efi")) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// The program that shows the start menu. Beside Windows it lies on the partition both share.
fn sign_loader(root: &Root) -> Done {
    // New versions are taken from here, so they are signed at the source.
    let (from, signed) = (root.at(LOADER), root.at(&format!("{LOADER}.signed")));
    run("sbctl", &["sign", "--save", "--output", &signed.to_string_lossy(), &from.to_string_lossy()])?;
    let mut found = false;
    for esp in ["/efi", "/boot"] {
        for f in ["EFI/systemd/systemd-bootx64.efi", "EFI/BOOT/BOOTX64.EFI"] {
            let p = root.at(&format!("{esp}/{f}"));
            // The second one can be of another system, and that is not ours to change.
            let ours = std::fs::read(&p).is_ok_and(|b| b.windows(12).any(|w| w == b"systemd-boot"));
            if ours {
                run("sbctl", &["sign", "--save", &p.to_string_lossy()])?;
                found = true;
            }
        }
    }
    if found { Ok(()) } else { Err("The program that starts this PC wasn't found.".into()) }
}

/// Signs everything, and gives the firmware the key if it takes one. Returns what is left to do.
pub fn turn_on(root: &Root, ask: bool) -> Done<String> {
    crate::system::stay_on();
    let s = state(root);
    if !s.possible {
        return Err("This PC starts the old way, without Secure Boot.".into());
    }
    let mut args = vec!["--sync", "--needed"];
    if !ask {
        args.push("--noconfirm");
    }
    args.extend(["sbctl", "systemd-ukify"]);
    // Both come with the image. Asking for them without need would fail on a PC without a network.
    if ["/usr/bin/ukify", "/usr/bin/sbctl"].iter().any(|p| !root.at(p).exists()) {
        crate::system::package_lists()?;
        show("pacman", &args)?;
    }
    if !root.at("/var/lib/sbctl/keys/db/db.key").exists() {
        run("sbctl", &["create-keys"])?;
    }
    sign_loader(root)?;
    root.write(MARK, "Everything this PC starts from is signed. Written by: iter secure-boot on\n")?;
    if let Err(e) = boot::write_menu(root, &snapshots::list(root), false) {
        // The menu from before still stands there and works.
        let _ = std::fs::remove_file(root.at(MARK));
        return Err(e);
    }
    if s.on {
        return Ok("Everything is signed, and Secure Boot is on.".into());
    }
    if !s.takes_keys {
        return Ok("Everything is signed. Now the firmware has to take the key of this PC:\n  1. Restart into its settings: systemctl reboot --firmware-setup\n  2. Under Secure Boot, delete the keys or choose \"Setup Mode\". Save.\n  3. Back here, do this once more: iter secure-boot on".into());
    }
    run("sbctl", &["enroll-keys", "--microsoft"])?;
    Ok("Done. The firmware knows the key now. Restart, and if Secure Boot isn't on by itself, switch it on there: systemctl reboot --firmware-setup".into())
}

pub fn turn_off(root: &Root) -> Done {
    if state(root).on {
        return Err(
            "First switch Secure Boot off in the firmware, or this PC wouldn't start any more: systemctl reboot --firmware-setup".into()
        );
    }
    let _ = std::fs::remove_file(root.at(MARK));
    boot::write_menu(root, &snapshots::list(root), false)?;
    tidy(root, &[]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(name: &str) -> Root {
        let r = Root(std::env::temp_dir().join(format!("iter-secure-{name}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&r.0);
        r
    }

    #[test]
    fn asks_the_firmware() {
        let r = pc("state");
        assert_eq!(state(&r), State { possible: false, on: false, takes_keys: false, signed: false }, "an old PC");
        assert!(turn_on(&r, false).unwrap_err().contains("old way"));
        let put = |n: &str, v: u8| {
            let p = r.at(&format!("/sys/firmware/efi/efivars/{n}-{GLOBAL}"));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, [6, 0, 0, 0, v]).unwrap();
        };
        put("SecureBoot", 0);
        put("SetupMode", 1);
        r.write("/boot/loader/entries/iterum.conf", "x").unwrap();
        r.write(MARK, "").unwrap();
        assert_eq!(state(&r), State { possible: true, on: false, takes_keys: true, signed: true });
        put("SecureBoot", 1);
        assert!(turn_off(&r).unwrap_err().contains("wouldn't start"), "never locks somebody out");
        std::fs::remove_dir_all(&r.0).unwrap();
    }

    #[test]
    fn only_files_with_an_entry_stay() {
        let r = pc("tidy");
        for n in ["iterum", "iterum-000004", "iterum-000001"] {
            r.write(&format!("{FOLDER}/{n}.efi"), "x").unwrap();
        }
        tidy(&r, &["iterum".into(), "iterum-000004".into()]);
        let mut left: Vec<_> = std::fs::read_dir(r.at(FOLDER)).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["iterum-000004.efi", "iterum.efi"]);
        assert_eq!(file_of("iterum"), "/iterum-signed/iterum.efi");
        std::fs::remove_dir_all(&r.0).unwrap();
    }
}
