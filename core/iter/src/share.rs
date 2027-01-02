// SPDX-License-Identifier: GPL-3.0-or-later
//! Folders and printers for other PCs in the same network (SPEC section 4, "Sharing"). Nothing is shared, and nothing
//! of it even installed, until somebody asks for it.
//!
//! Samba does the work, because Windows, Macs and phones all speak its language. Each folder belongs to one person here,
//! and who wants in needs their name and a password that is only for this. Guests and the old, unsafe kinds of it are off.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

use crate::people::person;
use crate::system::{Done, Root, run};
use crate::{firewall, packages};

const LIST: &str = "/etc/iterum/shares.json";
const CONFIG: &str = "/etc/samba/smb.conf";
const OURS: &str = "# Written by IterumOS. Folders are added with: iter share add";
/// Lets Avahi tell others about this PC. It says nothing otherwise.
const TELL: &str = "/etc/systemd/system/avahi-daemon.service.d/share.conf";
const TOLD: &str = "/etc/avahi/services/iterum-files.service";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    /// What others see.
    pub name: String,
    pub folder: PathBuf,
    /// Others may change and delete.
    pub write: bool,
    /// The login of who shares it.
    pub who: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shared {
    pub folders: Vec<Share>,
    pub printers: bool,
}

pub fn now(root: &Root) -> Shared {
    root.read(LIST).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// The whole configuration of Samba.
pub fn config(s: &Shared) -> String {
    use std::fmt::Write as _;
    let mut t = format!(
        "{OURS}\n[global]\n\
         server string = %h\nworkgroup = WORKGROUP\nserver role = standalone server\n\
         # Without these a PC from before 2012 could come in, and so could whoever listens.\n\
         server min protocol = SMB3\nclient min protocol = SMB3\nserver smb encrypt = desired\nrestrict anonymous = 2\n\
         map to guest = never\ndisable netbios = yes\nsmb ports = 445\n\
         load printers = no\nprinting = bsd\nprintcap name = /dev/null\ndisable spoolss = yes\n\
         # Links that lead out of the folder aren't followed.\n\
         wide links = no\nallow insecure wide links = no\n\
         # What a Mac wants to keep with a file.\n\
         vfs objects = catia fruit streams_xattr\nfruit:metadata = stream\nfruit:model = MacSamba\n\
         logging = systemd\n"
    );
    for f in &s.folders {
        let _ = write!(
            t,
            "\n[{}]\npath = {}\nvalid users = {}\nread only = {}\ncreate mask = 0640\ndirectory mask = 0750\n",
            f.name,
            f.folder.display(),
            f.who,
            if f.write { "no" } else { "yes" }
        );
    }
    t
}

/// These end up in the file of Samba, where a line break would start another setting and `%` stands for something else.
fn fine(s: &Share) -> Done {
    let name = s.name.trim();
    let taken = ["global", "homes", "printers", "print$", "ipc$"];
    if name.is_empty() || name.len() > 60 || !name.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c)) {
        return Err("The name of a shared folder has only letters, numbers, spaces, - and _.".into());
    }
    if taken.contains(&name.to_lowercase().as_str()) {
        return Err("The system uses this name itself.".into());
    }
    let path = s.folder.to_string_lossy();
    if path.chars().any(|c| c.is_control() || "%;#\"$".contains(c)) {
        return Err("The name of this folder has a sign that can't be shared. Rename it first.".into());
    }
    if [Path::new("/"), Path::new("/etc"), Path::new("/usr"), Path::new("/var"), Path::new("/boot"), Path::new("/root"), Path::new("/home")]
        .contains(&s.folder.as_path())
    {
        return Err("A folder of the system can't be shared.".into());
    }
    Ok(())
}

/// Adds a folder, or changes one with the same name. Needs to be root.
pub fn add(root: &Root, mut new: Share) -> Done {
    new.name = new.name.trim().to_string();
    fine(&new)?;
    person(root, &new.who)?;
    let mut all = now(root);
    if all.folders.iter().any(|f| f.name.to_lowercase() == new.name.to_lowercase() && f.who != new.who) {
        return Err("Somebody else shares a folder with this name.".into());
    }
    if root.0 == Path::new("/") {
        // Only what they can open themselves. Else one could share the letters of another.
        let path = new.folder.to_string_lossy();
        for what in if new.write { vec!["-r", "-x", "-w"] } else { vec!["-r", "-x"] } {
            run("runuser", &["-u", &new.who, "--", "test", what, &path])
                .map_err(|_| "That folder can't be opened by who wants to share it.")?;
        }
        let missing: Vec<&str> =
            [("samba", "/usr/bin/smbd"), ("wsdd", "/usr/bin/wsdd")].iter().filter(|p| !Path::new(p.1).exists()).map(|p| p.0).collect();
        if !missing.is_empty() {
            packages::install(&missing, false)?;
        }
    }
    all.folders.retain(|f| f.name.to_lowercase() != new.name.to_lowercase());
    all.folders.push(new);
    all.folders.sort_by(|a, b| a.name.cmp(&b.name));
    keep(root, &all)
}

pub fn remove(root: &Root, name: &str) -> Done {
    let mut all = now(root);
    let before = all.folders.len();
    all.folders.retain(|f| f.name.to_lowercase() != name.trim().to_lowercase());
    if all.folders.len() == before {
        return Err(format!("No folder is shared as \"{name}\". See: iter share"));
    }
    keep(root, &all)
}

pub fn printers(root: &Root, on: bool) -> Done {
    let mut all = now(root);
    all.printers = on;
    keep(root, &all)
}

/// The password others need, for the person with this login. It isn't the one of the PC.
pub fn set_password(root: &Root, id: &str, password: &str) -> Done {
    person(root, id)?;
    if password.chars().count() < 6 {
        return Err("The password needs at least 6 letters.".into());
    }
    let mut c = Command::new("/usr/bin/smbpasswd")
        .args(["-s", "-a", id])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "Share a folder first. Then it can have a password.")?;
    if let Some(mut i) = c.stdin.take() {
        i.write_all(format!("{password}\n{password}\n").as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = c.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

/// Everybody who can come in with a password.
pub fn with_password() -> Vec<String> {
    run("pdbedit", &["--list"]).unwrap_or_default().lines().filter_map(|l| l.split_once(':')).map(|(n, _)| n.to_string()).collect()
}

fn keep(root: &Root, s: &Shared) -> Done {
    // Who has set up Samba themselves keeps what they have.
    if root.read(CONFIG).is_some_and(|t| !t.starts_with(OURS) && !t.trim().is_empty()) && !s.folders.is_empty() {
        let old = format!("{CONFIG}.before-iterum");
        if root.read(&old).is_none() {
            root.write(&old, &root.read(CONFIG).unwrap_or_default())?;
        }
    }
    root.write(LIST, &serde_json::to_string_pretty(s).map_err(|e| e.to_string())?)?;
    if !s.folders.is_empty() || root.read(CONFIG).is_some_and(|t| t.starts_with(OURS)) {
        root.write(CONFIG, &config(s))?;
    }
    if root.0 == Path::new("/") { put_in_place(root, s) } else { Ok(()) }
}

fn put_in_place(root: &Root, s: &Shared) -> Done {
    let (files, any) = (!s.folders.is_empty(), s.printers || !s.folders.is_empty());
    let unit = |name: &str, on: bool| run("systemctl", &[if on { "enable" } else { "disable" }, "--now", name]).map(drop);
    let gone = |path: &str| match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{path}: {e}")),
        _ => Ok(()),
    };
    if Path::new("/usr/bin/smbd").exists() {
        unit("smb.service", files)?;
        unit("wsdd.service", files)?;
        if files {
            run("smbcontrol", &["smbd", "reload-config"])?;
        }
    }
    if s.printers || Path::new("/usr/bin/cupsctl").exists() {
        // Printers of other PCs are never passed on, or they would go around in circles.
        run("cupsctl", &[if s.printers { "--share-printers" } else { "--no-share-printers" }])?;
        for l in run("lpstat", &["-e"]).unwrap_or_default().lines() {
            let _ = run("lpadmin", &["-p", l.trim(), "-o", &format!("printer-is-shared={}", s.printers)]);
        }
        // It usually ends when nobody prints, and then nobody could find it.
        unit("cups.service", s.printers)?;
    }
    if any {
        root.write(
            TELL,
            "# From `iter share`.\n[Service]\nExecStart=\nExecStart=/usr/bin/avahi-daemon -s --file /usr/share/iterum/avahi-share.conf\n",
        )?;
    } else {
        gone(TELL)?;
    }
    if files {
        root.write(TOLD, "<?xml version=\"1.0\" standalone=\"no\"?>\n<!DOCTYPE service-group SYSTEM \"avahi-service.dtd\">\n<service-group><name replace-wildcards=\"yes\">%h</name><service><type>_smb._tcp</type><port>445</port></service></service-group>\n")?;
    } else {
        gone(TOLD)?;
    }
    run("systemctl", &["daemon-reload"])?;
    run("systemctl", &["restart", "avahi-daemon.service"])?;
    for (door, on) in [("files", files), ("find-me", files), ("printers", s.printers)] {
        let there = firewall::open(root);
        if on {
            firewall::allow(root, &[door])?;
        } else if firewall::doors(door)?.iter().any(|d| there.contains(d)) {
            firewall::forbid(root, &[door])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn share(name: &str, folder: &str, who: &str) -> Share {
        Share { name: name.into(), folder: folder.into(), write: false, who: who.into() }
    }

    #[test]
    fn folders_are_listed_and_nothing_else_gets_into_the_file() {
        let r = Root(std::env::temp_dir().join(format!("iter-share-{}", std::process::id())));
        r.write("/etc/passwd", "ada:x:1000:1000:Ada:/home/ada:/usr/bin/bash\nbob:x:1001:1001:Bob:/home/bob:/usr/bin/bash\n").unwrap();
        r.write("/etc/group", "").unwrap();
        r.write(CONFIG, "[global]\nmine = yes\n").unwrap();
        add(&r, share("Pictures", "/home/ada/Pictures", "ada")).unwrap();
        add(&r, Share { write: true, ..share("For all", "/home/ada/For all", "ada") }).unwrap();
        let t = r.read(CONFIG).unwrap();
        assert!(t.contains("[Pictures]\npath = /home/ada/Pictures\nvalid users = ada\nread only = yes\n"), "{t}");
        assert!(t.contains("[For all]\npath = /home/ada/For all\nvalid users = ada\nread only = no\n"), "{t}");
        assert_eq!(r.read(&format!("{CONFIG}.before-iterum")).as_deref(), Some("[global]\nmine = yes\n"), "what was there is kept");
        for (name, folder, who) in [
            ("a]\nguest ok = yes", "/home/ada/x", "ada"),
            ("global", "/home/ada/x", "ada"),
            ("", "/home/ada/x", "ada"),
            ("x", "/home/ada/a\nb", "ada"),
            ("x", "/home/ada/%H", "ada"),
            ("x", "/etc", "ada"),
            ("x", "/home/x", "nobody"),
            ("pictures", "/home/bob/x", "bob"),
        ] {
            assert!(add(&r, share(name, folder, who)).is_err(), "{name} {folder} {who}");
        }
        assert_eq!(now(&r).folders.len(), 2);
        remove(&r, "PICTURES").unwrap();
        assert!(remove(&r, "Pictures").is_err() && !r.read(CONFIG).unwrap().contains("Pictures"));
        std::fs::remove_dir_all(r.0).unwrap();
    }
}
