// SPDX-License-Identifier: GPL-3.0-or-later
//! Somebody who only needs the PC for an hour. The guest has no password, starts with an empty folder each time, and
//! nothing is left afterwards, also when the power goes: the folder is only in the memory.

use crate::people::{all, person};
use crate::system::{Done, Root, run};

pub const GUEST: &str = "guest";
const HOME: &str = "/home/guest";

fn number(root: &Root) -> Option<String> {
    let text = root.read("/etc/passwd")?;
    text.lines().find(|l| l.split(':').next() == Some(GUEST))?.split(':').nth(2).map(String::from)
}

fn unit(number: &str) -> String {
    format!("/etc/systemd/system/user@{number}.service.d/iterum-guest.conf")
}

/// Whether guests may use this PC.
pub fn is_on(root: &Root) -> bool {
    number(root).is_some_and(|n| root.read(&unit(&n)).is_some())
}

/// Needs to be root.
pub fn set(root: &Root, on: bool) -> Done {
    if on == is_on(root) {
        return Ok(());
    }
    if !on {
        if run("pgrep", &["--uid", GUEST]).is_ok() {
            return Err("The guest is still logged in. They have to log out first.".into());
        }
        if let Some(n) = number(root) {
            let _ = std::fs::remove_file(root.at(&unit(&n)));
            run("systemctl", &["daemon-reload"])?;
        }
        return run("userdel", &["--remove", GUEST]).map(drop);
    }
    // Somebody may really be called that.
    if all(root).iter().any(|p| p.id == GUEST) {
        return Err("Somebody on this PC is called \"guest\" already.".into());
    }
    run("useradd", &["--create-home", "--shell", "/usr/bin/bash", "--comment", "Guest", GUEST])?;
    let rest = || -> Done {
        run("passwd", &["--delete", GUEST])?;
        let n = number(root).ok_or("The guest wasn't made.")?;
        root.write(
            &unit(&n),
            "# From `iter people guest on`. An empty folder in the memory for each visit.\n[Service]\nExecStartPre=+/usr/bin/iter people guest fresh\nExecStopPost=+/usr/bin/iter people guest gone\n",
        )?;
        run("systemctl", &["daemon-reload"]).map(drop)
    };
    // Without the empty folder, everybody could see what the one before did.
    rest().inspect_err(|_| drop(run("userdel", &["--remove", GUEST])))
}

/// Called by systemd before the guest's desktop starts.
pub fn fresh(root: &Root) -> Done {
    person(root, GUEST)?;
    gone()?;
    let n = number(root).ok_or("There is no guest.")?;
    run("mount", &["-t", "tmpfs", "-o", &format!("size=40%,mode=700,uid={n},gid={n},nosuid,nodev"), "guest", HOME])?;
    run("cp", &["--recursive", "--no-target-directory", "/etc/skel", HOME])?;
    // Nobody wants to answer how the desktop should feel each time.
    let told = format!("{HOME}/.local/state/iterum");
    std::fs::create_dir_all(&told).and_then(|()| std::fs::write(format!("{told}/welcomed"), "guest")).map_err(|e| e.to_string())?;
    run("chown", &["--recursive", &format!("{n}:{n}"), HOME]).map(drop)
}

/// And after it ended.
pub fn gone() -> Done {
    while std::fs::read_to_string("/proc/self/mounts").unwrap_or_default().lines().any(|l| l.split(' ').nth(1) == Some(HOME)) {
        run("umount", &["--lazy", HOME])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guest_is_only_who_was_made_as_one() {
        let r = Root(std::env::temp_dir().join(format!("iter-guest-{}", std::process::id())));
        r.write("/etc/passwd", "ada:x:1000:1000:Ada:/home/ada:/usr/bin/bash\nguest:x:1005:1005:Guy Est:/home/guest:/usr/bin/bash\n")
            .unwrap();
        r.write("/etc/group", "").unwrap();
        assert!(!is_on(&r), "a person with this name is no guest");
        assert!(set(&r, true).unwrap_err().contains("already"));
        assert!(set(&r, false).is_ok(), "and stays");
        r.write(&unit("1005"), "").unwrap();
        assert!(is_on(&r));
        std::fs::remove_dir_all(r.0).unwrap();
    }
}
