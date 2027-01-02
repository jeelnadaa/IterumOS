// SPDX-License-Identifier: GPL-3.0-or-later
//! Drives, USB sticks and what takes space on them.
//!
//! `lsblk` tells what is there, and UDisks connects and disconnects it. A user may do that with a stick
//! without a password, and is asked for the administrator's for a drive built into the PC.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

pub type Done<T = ()> = Result<T, String>;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Drive {
    /// Such as `/dev/sdb1`.
    pub device: String,
    pub name: String,
    /// Such as `ext4` or `ntfs`.
    pub format: String,
    pub size: u64,
    /// Only known while it is connected.
    pub free: Option<u64>,
    /// The folder it is in, empty while it isn't connected.
    pub folder: String,
    /// The system runs from it.
    pub system: bool,
    /// A stick, a card, or a disk on a cable.
    pub removable: bool,
    /// Encrypted, and its password wasn't given yet.
    pub locked: bool,
    /// The whole disk it is a part of, such as `/dev/sdb`.
    pub disk: String,
    /// The encrypted one it was opened from, which has to be locked again.
    #[serde(skip)]
    pub outer: Option<String>,
}

#[derive(Deserialize)]
struct Listing {
    blockdevices: Vec<Block>,
}

/// What `lsblk` says about one disk or a part of it. Everything but the name can be missing.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct Block {
    name: String,
    path: String,
    label: Option<String>,
    size: Option<u64>,
    fstype: Option<String>,
    mountpoints: Vec<Option<String>>,
    fsavail: Option<u64>,
    rm: bool,
    hotplug: bool,
    tran: Option<String>,
    model: Option<String>,
    parttypename: Option<String>,
    r#type: String,
    pkname: Option<String>,
}

fn tool(program: &str, args: &[&str]) -> Done<String> {
    let out = Command::new(program).args(args).env("LC_ALL", "C").stdin(Stdio::null()).output().map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(reason(&why))
}

/// "Error unmounting /dev/sdb1: GDBus.Error:org.x.DeviceBusy: … target is busy" in words.
pub(crate) fn reason(text: &str) -> String {
    let small = text.to_lowercase();
    let known = [
        ("busy", "A program still uses it. Close the files on it and try again."),
        ("notauthorized", "That needs the administrator's password."),
        ("not authorized", "That needs the administrator's password."),
        ("no key available", "That isn't the password of this drive."),
        ("operation not permitted", "That isn't the password of this drive."),
        ("unclean", "Windows still has it in use. Start Windows and shut it down completely."),
        ("hibernat", "Windows still has it in use. Start Windows and shut it down completely."),
        ("wrong fs type", "It is damaged or has a format this PC can't read."),
        ("bad superblock", "It is damaged or has a format this PC can't read."),
    ];
    if let Some((_, words)) = known.iter().find(|(k, _)| small.contains(k)) {
        return (*words).into();
    }
    text.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("The drive doesn't answer.").trim().to_string()
}

fn parse(text: &str) -> Done<Vec<Drive>> {
    let all = serde_json::from_str::<Listing>(text).map_err(|e| format!("lsblk: {e}"))?.blockdevices;
    let above = |b: &Block| b.pkname.as_ref().and_then(|p| all.iter().find(|x| x.name == *p));
    let disk_of = |b: &Block| {
        let mut at = b.clone();
        // A few steps are enough, and a list that goes in circles can't stop it.
        for _ in 0..6 {
            match above(&at) {
                Some(p) => at = p.clone(),
                None => break,
            }
        }
        at
    };
    let mut out: Vec<Drive> = Vec::new();
    for b in &all {
        let format = b.fstype.clone().unwrap_or_default();
        let kind = b.parttypename.clone().unwrap_or_default().to_lowercase();
        // What a PC needs to start, and what others keep for themselves, isn't for people.
        let inner = ["efi", "reserved", "recovery", "bios boot"].iter().any(|k| kind.contains(k));
        let open = all.iter().any(|x| x.pkname.as_ref() == Some(&b.name) && x.r#type != "part");
        // A stick nobody gave a format yet, or whose list of parts is broken.
        let blank = format.is_empty()
            && b.r#type == "disk"
            && (b.rm || b.hotplug || b.tran.as_deref() == Some("usb"))
            && b.size > Some(0)
            && !all.iter().any(|x| x.pkname.as_ref() == Some(&b.name));
        if !blank && ["", "swap", "squashfs", "LVM2_member", "linux_raid_member"].contains(&format.as_str())
            || b.r#type == "loop"
            || inner
            || open
        {
            continue;
        }
        // One drive can be in several folders, and then the shortest says it best.
        let folders: Vec<&String> = b.mountpoints.iter().flatten().collect();
        let folder = folders.iter().min_by_key(|m| m.len()).map_or(String::new(), |m| m.to_string());
        if out.iter().any(|d| d.device == b.path) {
            continue;
        }
        let disk = disk_of(b);
        let size = b.size.unwrap_or(0);
        let system = folders.iter().any(|m| ["/", "/boot", "/efi", "/usr", "/run/archiso/bootmnt"].contains(&m.as_str()));
        let tidy = |t: &Option<String>| t.as_ref().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        let name = match () {
            () if folder == "/" => "IterumOS".into(),
            () => tidy(&b.label).or_else(|| tidy(&disk.model)).unwrap_or_else(|| crate::load::size(size)),
        };
        out.push(Drive {
            device: b.path.clone(),
            name,
            locked: ["crypto_LUKS", "BitLocker"].contains(&format.as_str()),
            format,
            size,
            free: b.fsavail.filter(|_| !folder.is_empty()),
            folder,
            system,
            removable: b.rm || b.hotplug || disk.rm || disk.hotplug || disk.tran.as_deref() == Some("usb"),
            disk: disk.path,
            outer: above(b).filter(|_| b.r#type == "crypt").map(|o| o.path.clone()),
        });
    }
    // The system first, then what is built in, then what was plugged in.
    out.sort_by_key(|d| (!d.system, d.removable, d.device.clone()));
    Ok(out)
}

pub fn read() -> Done<Vec<Drive>> {
    parse(&tool(
        "lsblk",
        &["-J", "-l", "-b", "-o", "NAME,PATH,LABEL,SIZE,FSTYPE,MOUNTPOINTS,FSAVAIL,RM,HOTPLUG,TRAN,MODEL,PARTTYPENAME,TYPE,PKNAME"],
    )?)
}

/// A drive by its device, its name or a part of it.
pub fn find<'a>(all: &'a [Drive], what: &str) -> Done<&'a Drive> {
    let small = what.to_lowercase();
    if let Some(d) = all.iter().find(|d| d.device == what || d.device.trim_start_matches("/dev/") == what || d.name.to_lowercase() == small)
    {
        return Ok(d);
    }
    let hits: Vec<&Drive> = all.iter().filter(|d| d.name.to_lowercase().contains(&small)).collect();
    match hits.as_slice() {
        [one] => Ok(one),
        [] => Err(format!("There is no drive \"{what}\". See: iterumctl drives")),
        many => Err(format!(
            "\"{what}\" could be: {}",
            many.iter().map(|d| format!("{} ({})", d.name, d.device)).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// Connects a drive and returns its folder.
pub fn connect(d: &Drive) -> Done<PathBuf> {
    if !d.folder.is_empty() {
        return Ok(PathBuf::from(&d.folder));
    }
    if d.format.is_empty() {
        return Err("It has no format yet. Give it one first, which makes it empty.".into());
    }
    let mut device = d.device.clone();
    if d.locked {
        // It asks for the password itself, in the terminal it was started in.
        let r = Command::new("udisksctl").args(["unlock", "-b", &d.device]).env("LC_ALL", "C").stdout(Stdio::piped()).output();
        let out = r.map_err(|e| format!("udisksctl: {e}"))?;
        if !out.status.success() {
            return Err(reason(&String::from_utf8_lossy(&out.stderr)));
        }
        device = last_path(&String::from_utf8_lossy(&out.stdout)).ok_or("The drive didn't open.")?;
    }
    let said = tool("udisksctl", &["mount", "-b", &device])?;
    last_path(&said).map(PathBuf::from).ok_or_else(|| said.trim().to_string())
}

/// "Mounted /dev/sdb1 at /run/media/ada/My stick." or "Unlocked /dev/sdb1 as /dev/dm-0."
fn last_path(text: &str) -> Option<String> {
    let line = text.lines().rfind(|l| !l.trim().is_empty())?.trim().trim_end_matches('.');
    let at = [" at ", " as "].iter().filter_map(|w| line.find(w).map(|i| i + w.len())).min()?;
    Some(line[at..].to_string()).filter(|p| p.starts_with('/'))
}

/// Writes everything to the drive and lets go of it. Then it can be pulled out.
pub fn disconnect(d: &Drive) -> Done {
    release(d)?;
    if d.removable {
        // Some card readers can't be switched off. What was on the way is written all the same.
        let _ = tool("udisksctl", &["power-off", "-b", &d.disk]);
    }
    Ok(())
}

/// Nothing uses it any more, but it is still there. Of a stick that is every part.
pub fn release(d: &Drive) -> Done {
    if d.system {
        return Err("The system runs from this drive.".into());
    }
    let all = read()?;
    let mine: Vec<&Drive> = if d.removable { all.iter().filter(|x| x.disk == d.disk).collect() } else { vec![d] };
    for x in mine.iter().filter(|x| !x.folder.is_empty()) {
        tool("udisksctl", &["unmount", "-b", &x.device])?;
    }
    for outer in mine.iter().filter_map(|x| x.outer.as_ref()) {
        tool("udisksctl", &["lock", "-b", outer])?;
    }
    Ok(())
}

/// How many bytes a folder takes, without following links or going to other drives.
pub fn taken(folder: &Path) -> u64 {
    // It counts a file with several names once, and what belongs to others is left out silently.
    let out = Command::new("du").args(["-sxB1", "--"]).arg(folder).stdin(Stdio::null()).stderr(Stdio::null()).output();
    out.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next()?.parse().ok()).unwrap_or(0)
}

/// What takes space, as an identifier, a name for people and a folder. The first ones can be cleaned.
pub fn kinds(home: &Path) -> Vec<(&'static str, &'static str, Vec<PathBuf>)> {
    let own = |names: &[&str]| names.iter().map(|n| home.join(n)).collect::<Vec<_>>();
    vec![
        ("trash", "Trash", own(&[".local/share/Trash"])),
        ("installed-packages", "Packages that are installed already", vec!["/var/cache/pacman/pkg".into()]),
        ("previews", "Small pictures of your files", own(&[".cache/thumbnails"])),
        ("programs", "Programs", vec!["/usr".into(), "/opt".into(), "/var/lib/flatpak".into(), home.join(".local/share/flatpak")]),
        ("downloads", "Downloads", own(&["Downloads"])),
        ("documents", "Documents", own(&["Documents"])),
        ("pictures", "Pictures", own(&["Pictures"])),
        ("music", "Music", own(&["Music"])),
        ("videos", "Videos", own(&["Videos"])),
    ]
}

/// Whether a drive with this much free space should be warned about.
pub fn is_low(size: u64, free: u64) -> bool {
    const GB: u64 = 1_000_000_000;
    size > 4 * GB && free < (size / 20).min(5 * GB)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PC: &str = r#"{"blockdevices": [
 {"name":"nvme0n1","path":"/dev/nvme0n1","label":null,"size":512110190592,"fstype":null,"mountpoints":[null],"fsavail":null,"rm":false,"hotplug":false,"tran":"nvme","model":"Fast 512 ","parttypename":null,"type":"disk","pkname":null},
 {"name":"nvme0n1p1","path":"/dev/nvme0n1p1","label":"SYSTEM","size":104857600,"fstype":"vfat","mountpoints":["/efi"],"fsavail":5,"rm":false,"hotplug":false,"tran":"nvme","model":null,"parttypename":"EFI System","type":"part","pkname":"nvme0n1"},
 {"name":"nvme0n1p2","path":"/dev/nvme0n1p2","label":null,"size":16777216,"fstype":null,"mountpoints":[null],"fsavail":null,"rm":false,"hotplug":false,"tran":"nvme","model":null,"parttypename":"Microsoft reserved","type":"part","pkname":"nvme0n1"},
 {"name":"nvme0n1p3","path":"/dev/nvme0n1p3","label":"Windows","size":200000000000,"fstype":"ntfs","mountpoints":[null],"fsavail":null,"rm":false,"hotplug":false,"tran":"nvme","model":null,"parttypename":"Microsoft basic data","type":"part","pkname":"nvme0n1"},
 {"name":"nvme0n1p4","path":"/dev/nvme0n1p4","label":null,"size":300000000000,"fstype":"crypto_LUKS","mountpoints":[null],"fsavail":null,"rm":false,"hotplug":false,"tran":"nvme","model":null,"parttypename":"Linux root (x86-64)","type":"part","pkname":"nvme0n1"},
 {"name":"root","path":"/dev/mapper/root","label":"iterum","size":299983222784,"fstype":"btrfs","mountpoints":["/home","/var/log","/"],"fsavail":250000000000,"rm":false,"hotplug":false,"tran":null,"model":null,"parttypename":null,"type":"crypt","pkname":"nvme0n1p4"},
 {"name":"sda","path":"/dev/sda","label":null,"size":31000000000,"fstype":null,"mountpoints":[null],"fsavail":null,"rm":true,"hotplug":true,"tran":"usb","model":"Stick 3.0","parttypename":null,"type":"disk","pkname":null},
 {"name":"sda1","path":"/dev/sda1","label":null,"size":30999000000,"fstype":"exfat","mountpoints":["/run/media/ada/1234-ABCD"],"fsavail":1000,"rm":true,"hotplug":true,"tran":null,"model":null,"parttypename":"Microsoft basic data","type":"part","pkname":"sda"},
 {"name":"sdb","path":"/dev/sdb","label":"Safe","size":8000000000,"fstype":"crypto_LUKS","mountpoints":[null],"fsavail":null,"rm":true,"hotplug":true,"tran":"usb","model":"Other","parttypename":null,"type":"disk","pkname":null},
 {"name":"loop0","path":"/dev/loop0","label":null,"size":5,"fstype":"ext4","mountpoints":["/x"],"fsavail":null,"rm":false,"hotplug":false,"tran":null,"model":null,"parttypename":null,"type":"loop","pkname":null},
 {"name":"zram0","path":"/dev/zram0","label":"zram0","size":8000000000,"fstype":"swap","mountpoints":["[SWAP]"],"fsavail":null,"rm":false,"hotplug":false,"tran":null,"model":null,"parttypename":null,"type":"disk","pkname":null}
]}"#;

    #[test]
    fn shows_only_what_people_use() {
        let all = parse(PC).unwrap();
        let names: Vec<_> = all.iter().map(|d| (d.name.as_str(), d.device.as_str())).collect();
        assert_eq!(
            names,
            [("IterumOS", "/dev/mapper/root"), ("Windows", "/dev/nvme0n1p3"), ("Stick 3.0", "/dev/sda1"), ("Safe", "/dev/sdb")]
        );
        let [root, windows, stick, safe] = all.as_slice() else { panic!() };
        assert!(
            root.system
                && !root.locked
                && root.folder == "/"
                && root.outer.as_deref() == Some("/dev/nvme0n1p4")
                && root.free == Some(250_000_000_000)
        );
        assert!(!windows.removable && windows.folder.is_empty() && windows.free.is_none());
        assert!(stick.removable && stick.disk == "/dev/sda" && !stick.system);
        assert!(safe.locked && safe.disk == "/dev/sdb");
    }

    #[test]
    fn a_stick_without_a_format_is_there_too() {
        let t = |rm: bool, size: u64| {
            format!(
                r#"{{"blockdevices": [{{"name":"sdc","path":"/dev/sdc","size":{size},"rm":{rm},"tran":null,"model":"New","type":"disk"}}]}}"#
            )
        };
        let all = parse(&t(true, 8_000_000_000)).unwrap();
        assert!(matches!(all.as_slice(), [d] if d.format.is_empty() && d.removable && d.disk == "/dev/sdc" && d.name == "New"));
        assert!(parse(&t(true, 0)).unwrap().is_empty(), "an empty card reader");
        assert!(parse(&t(false, 8_000_000_000)).unwrap().is_empty(), "a new disk in the PC belongs to who built it in");
        assert!(connect(&all[0]).unwrap_err().contains("no format"));
    }

    #[test]
    fn finds_a_drive_as_people_name_it() {
        let all = parse(PC).unwrap();
        let name = |w: &str| find(&all, w).map(|d| d.device.as_str());
        assert_eq!(name("windows"), Ok("/dev/nvme0n1p3"));
        assert_eq!(name("sda1"), Ok("/dev/sda1"));
        assert_eq!(name("stick"), Ok("/dev/sda1"));
        assert!(name("s").unwrap_err().contains("could be"));
        assert!(name("floppy").unwrap_err().contains("no drive"));
        assert!(disconnect(&all[0]).unwrap_err().contains("system runs"));
    }

    #[test]
    fn reads_what_udisks_says() {
        assert_eq!(
            last_path("Mounted /dev/sda1 at /run/media/ada/At home as a stick.\n").as_deref(),
            Some("/run/media/ada/At home as a stick")
        );
        assert_eq!(last_path("Unlocked /dev/sdb as /dev/dm-1.\n").as_deref(), Some("/dev/dm-1"));
        assert_eq!(last_path("nothing"), None);
        assert!(
            reason("Error unmounting /dev/sda1: GDBus.Error:org.freedesktop.UDisks2.Error.DeviceBusy: target is busy")
                .contains("still uses it")
        );
        assert_eq!(reason("Something new\n\n"), "Something new");
    }

    #[test]
    fn warns_in_time_but_not_for_small_sticks() {
        const GB: u64 = 1_000_000_000;
        assert!(is_low(500 * GB, 4 * GB) && !is_low(500 * GB, 6 * GB));
        assert!(is_low(30 * GB, GB) && !is_low(30 * GB, 2 * GB));
        assert!(!is_low(2 * GB, 0));
    }

    #[cfg(unix)]
    #[test]
    fn measures_a_folder() {
        let d = std::env::temp_dir().join(format!("iterum-taken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let before = taken(&d);
        std::fs::write(d.join("a"), vec![1u8; 3_000_000]).unwrap();
        std::fs::hard_link(d.join("a"), d.join("b")).unwrap();
        let more = taken(&d) - before;
        assert!((3_000_000..3_200_000).contains(&more), "{more}");
        assert_eq!(taken(&d.join("missing")), 0);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
