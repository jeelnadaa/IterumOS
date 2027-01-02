// SPDX-License-Identifier: GPL-3.0-or-later
//! The system as it was on the first day, with the files of everybody on it (SPEC section 15, tasks 4.1 and 4.2).
//!
//! The installer keeps the state of the first day. Starting over makes that the system again, and takes along only what
//! belongs to this PC and the people on it: who they are, their networks, and what the disk needs to start. What was
//! there before stays among the older states, so even this can be taken back.

use std::path::Path;

use crate::snapshots;
use crate::system::{Done, Root, run};

/// What goes along. Everything else is as it came.
const CARRIED: &[&str] = &[
    // The people. System accounts of programs are numbers in there too, and do no harm.
    "/etc/passwd",
    "/etc/shadow",
    "/etc/group",
    "/etc/gshadow",
    "/etc/subuid",
    "/etc/subgid",
    "/var/lib/AccountsService",
    // What a child may do isn't got rid of this way.
    "/etc/iterum/limits",
    // This PC: its name, its language, and where it is.
    "/etc/hostname",
    "/etc/machine-id",
    "/etc/localtime",
    "/etc/locale.conf",
    "/etc/locale.gen",
    "/etc/vconsole.conf",
    // Networks and devices it knows.
    "/etc/NetworkManager/system-connections",
    "/var/lib/bluetooth",
    // Without these it wouldn't start.
    "/etc/fstab",
    "/etc/crypttab",
    "/etc/crypttab.initramfs",
    "/etc/kernel/cmdline",
    "/var/lib/sbctl",
];

/// Copies what belongs to this PC and its people into another state of the system.
pub fn carry(from: &Root, to: &Path) -> Done {
    for path in CARRIED {
        let (old, new) = (from.at(path), to.join(path.trim_start_matches('/')));
        // A link counts as there, also when it leads nowhere here.
        if old.symlink_metadata().is_err() {
            // What wasn't needed before isn't needed now, such as a locked disk that is none any more.
            continue;
        }
        let bad = |e: std::io::Error| format!("{path}: {e}");
        std::fs::create_dir_all(new.parent().unwrap_or(to)).map_err(bad)?;
        if new.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            std::fs::remove_dir_all(&new).map_err(bad)?;
        }
        run("cp", &["--archive", "--no-target-directory", "--remove-destination", &old.to_string_lossy(), &new.to_string_lossy()])?;
    }
    Ok(())
}

/// Puts the settings of the desktop aside, so that it asks again how it should be. They stay beside the new ones.
pub fn put_settings_aside(homes: &[std::path::PathBuf], day: &str) -> Done<usize> {
    let mut n = 0;
    for h in homes {
        let now = h.join(".config/iterum");
        if !now.is_dir() {
            continue;
        }
        let aside = (1..100)
            .map(|i| h.join(if i == 1 { format!(".config/iterum-before-{day}") } else { format!(".config/iterum-before-{day}-{i}") }))
            .find(|p| !p.exists())
            .ok_or("There are too many old settings already.")?;
        std::fs::rename(&now, aside).map_err(|e| format!("{}: {e}", now.display()))?;
        n += 1;
    }
    Ok(n)
}

/// Makes the state of the first day the system from the next start on.
pub fn start_over(root: &Root) -> Done {
    if !snapshots::list(root).iter().any(|s| s.number == snapshots::FIRST) {
        return Err(
            "This system doesn't know how it was on the first day. Start from the USB stick, and install it again beside your files."
                .into(),
        );
    }
    snapshots::go_back_with(root, snapshots::FIRST, "before starting over", &|new| carry(root, new))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn people_and_networks_go_along_and_nothing_else() {
        let t = std::env::temp_dir().join(format!("iter-over-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (now, new) = (Root(t.join("now")), Root(t.join("new")));
        for (r, who) in [(&now, "root\nada\ngreeter\n"), (&new, "root\n")] {
            r.write("/etc/passwd", who).unwrap();
            r.write("/etc/broken.conf", who).unwrap();
        }
        now.write("/etc/NetworkManager/system-connections/Home.nmconnection", "secret").unwrap();
        new.write("/etc/NetworkManager/system-connections/Old.nmconnection", "old").unwrap();
        std::os::unix::fs::symlink("/usr/share/zoneinfo/Europe/Berlin", now.at("/etc/localtime")).unwrap();
        std::os::unix::fs::symlink("/usr/share/zoneinfo/UTC", new.at("/etc/localtime")).unwrap();
        use std::os::unix::fs::PermissionsExt;
        now.write("/etc/shadow", "hash").unwrap();
        std::fs::set_permissions(now.at("/etc/shadow"), std::fs::Permissions::from_mode(0o600)).unwrap();
        carry(&now, &new.0).unwrap();
        assert!(new.read("/etc/passwd").unwrap().contains("ada"));
        assert_eq!(new.read("/etc/broken.conf").unwrap(), "root\n", "what somebody changed in the system is as it came");
        let nets: Vec<_> =
            std::fs::read_dir(new.at("/etc/NetworkManager/system-connections")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(nets, ["Home.nmconnection"]);
        assert!(std::fs::read_link(new.at("/etc/localtime")).unwrap().ends_with("Berlin"));
        assert_eq!(std::fs::metadata(new.at("/etc/shadow")).unwrap().permissions().mode() & 0o777, 0o600, "nobody else can read it");
        assert!(new.read("/etc/crypttab").is_none());
        assert!(start_over(&now).unwrap_err().contains("first day"));
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn settings_are_put_aside_and_never_lost() {
        let t = std::env::temp_dir().join(format!("iter-aside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (ada, bob) = (t.join("ada"), t.join("bob"));
        for _ in 0..2 {
            std::fs::create_dir_all(ada.join(".config/iterum")).unwrap();
            std::fs::write(ada.join(".config/iterum/theme.kdl"), "x").unwrap();
            std::fs::create_dir_all(&bob).unwrap();
            assert_eq!(put_settings_aside(&[ada.clone(), bob.clone()], "2027-01-02"), Ok(1));
        }
        assert!(!ada.join(".config/iterum").exists());
        assert!(
            ada.join(".config/iterum-before-2027-01-02/theme.kdl").exists()
                && ada.join(".config/iterum-before-2027-01-02-2/theme.kdl").exists()
        );
        std::fs::remove_dir_all(&t).unwrap();
    }
}
