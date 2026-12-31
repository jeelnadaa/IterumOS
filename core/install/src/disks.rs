// SPDX-License-Identifier: GPL-3.0-or-later
//! What disks there are and what is on them. Only looks, never writes.

use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::MIB;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Table {
    Gpt,
    /// The old kind, with at most four partitions.
    Mbr,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// Where a PC looks for systems to start.
    Efi,
    Windows,
    /// Files, without a system.
    Data,
    /// Repair tools of Windows or the maker.
    Recovery,
    /// Encrypted by Windows.
    BitLocker,
    Linux,
    Other,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub path: String,
    pub number: u32,
    /// In bytes.
    pub start: u64,
    pub size: u64,
    pub fs: String,
    pub label: String,
    pub kind: Kind,
    pub mounted: bool,
    /// The identity in the partition table, to be sure it is still the same later.
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Disk {
    pub path: String,
    pub name: String,
    pub serial: String,
    pub size: u64,
    pub sector: u64,
    pub table: Table,
    pub removable: bool,
    /// The live system runs from it, so it can't be changed.
    pub live: bool,
    pub parts: Vec<Part>,
}

/// Free space between partitions.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gap {
    pub start: u64,
    pub size: u64,
}

#[derive(Deserialize)]
struct Lsblk {
    blockdevices: Vec<Device>,
}

/// lsblk leaves out what it doesn't know, or says `null`.
#[derive(Deserialize)]
struct Device {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    size: Option<u64>,
    fstype: Option<String>,
    label: Option<String>,
    partlabel: Option<String>,
    parttype: Option<String>,
    partuuid: Option<String>,
    #[serde(default)]
    mountpoints: Vec<Option<String>>,
    model: Option<String>,
    serial: Option<String>,
    rm: Option<bool>,
    ro: Option<bool>,
    pttype: Option<String>,
    partn: Option<u32>,
    start: Option<u64>,
    #[serde(rename = "log-sec")]
    sector: Option<u64>,
    #[serde(default)]
    children: Vec<Device>,
}

const COLUMNS: &str = "PATH,TYPE,SIZE,FSTYPE,LABEL,PARTLABEL,PARTTYPE,PARTUUID,MOUNTPOINTS,MODEL,SERIAL,RM,RO,PTTYPE,PARTN,START,LOG-SEC";

const EFI: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
const RECOVERY: &str = "de94bba4-06d1-4d40-a16a-bfd50179d6ac";

fn used(d: &Device) -> bool {
    d.mountpoints.iter().flatten().any(|m| !m.is_empty()) || d.children.iter().any(used)
}

fn kind(d: &Device) -> Kind {
    let t = d.parttype.as_deref().unwrap_or("").to_lowercase();
    let fs = d.fstype.as_deref().unwrap_or("");
    match (t.as_str(), fs) {
        (EFI | "0xef", _) => Kind::Efi,
        (RECOVERY | "0x27", _) => Kind::Recovery,
        (_, "BitLocker") => Kind::BitLocker,
        // Whether Windows is on it is only known after looking inside.
        (_, "ntfs" | "vfat" | "exfat") => Kind::Data,
        (_, "ext4" | "ext3" | "ext2" | "btrfs" | "xfs" | "f2fs" | "crypto_LUKS" | "LVM2_member" | "swap" | "bcachefs") => Kind::Linux,
        _ => Kind::Other,
    }
}

fn read_json(text: &str) -> Result<Vec<Disk>, String> {
    let all: Lsblk = serde_json::from_str(text).map_err(|e| format!("The list of disks can't be read: {e}"))?;
    // Without "--tree" lsblk lists partitions beside their disk. Every disk would then look empty,
    // and someone could erase Windows without a warning. So stop if that ever happens again.
    if all.blockdevices.iter().any(|d| d.kind == "part") {
        return Err("lsblk didn't say which disk a partition belongs to.".into());
    }
    let text = |t: &Option<String>| t.as_deref().unwrap_or("").trim().to_string();
    let disk = |d: Device| {
        let sector = d.sector.unwrap_or(512);
        let part = |p: &Device| {
            Some(Part {
                path: p.path.clone(),
                number: p.partn?,
                // lsblk counts the start in units of 512, whatever the disk uses.
                start: p.start? * 512,
                size: p.size?,
                fs: text(&p.fstype),
                label: [text(&p.label), text(&p.partlabel)].into_iter().find(|l| !l.is_empty()).unwrap_or_default(),
                kind: kind(p),
                mounted: used(p),
                id: text(&p.partuuid),
            })
        };
        let mut parts: Vec<Part> = d.children.iter().filter(|c| c.kind == "part").filter_map(part).collect();
        parts.sort_by_key(|p| p.start);
        let live = |d: &Device| d.mountpoints.iter().flatten().any(|m| m.starts_with("/run/archiso"));
        Disk {
            live: live(&d) || d.children.iter().any(live) || d.fstype.as_deref() == Some("iso9660"),
            name: Some(text(&d.model)).filter(|m| !m.is_empty()).unwrap_or_else(|| "Disk".into()),
            serial: text(&d.serial),
            size: d.size.unwrap_or(0),
            sector,
            table: match d.pttype.as_deref() {
                Some("gpt") => Table::Gpt,
                Some("dos") => Table::Mbr,
                _ => Table::None,
            },
            removable: d.rm.unwrap_or(false),
            path: d.path,
            parts,
        }
    };
    let fits = |d: &Device| {
        d.kind == "disk"
            && !d.ro.unwrap_or(false)
            && d.size.unwrap_or(0) > 0
            && !d.path.starts_with("/dev/zram")
            && !d.path.starts_with("/dev/fd")
    };
    Ok(all.blockdevices.into_iter().filter(fits).map(disk).collect())
}

/// All disks of this PC. As root it also looks inside to find Windows.
pub fn read() -> Result<Vec<Disk>, String> {
    let _ = Command::new("udevadm").args(["settle", "--timeout=10"]).status();
    let out =
        Command::new("lsblk").args(["--json", "--bytes", "--tree", "--output", COLUMNS]).output().map_err(|e| format!("lsblk: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into());
    }
    let mut disks = read_json(&String::from_utf8_lossy(&out.stdout))?;
    for p in disks.iter_mut().flat_map(|d| d.parts.iter_mut()).filter(|p| p.fs == "ntfs" && p.kind == Kind::Data) {
        if has_windows(&p.path) {
            p.kind = Kind::Windows;
        }
    }
    Ok(disks)
}

fn has_windows(path: &str) -> bool {
    // Reads the folder without mounting, so nothing on the disk changes.
    let out = Command::new("ntfsls").args(["--force", "--path", "/Windows/System32", path]).output();
    out.is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).lines().any(|l| l.trim().eq_ignore_ascii_case("config")))
}

impl Disk {
    /// Free space, on whole megabytes. Small leftovers are left out.
    pub fn gaps(&self) -> Vec<Gap> {
        let up = |n: u64| n.div_ceil(MIB) * MIB;
        // A second copy of the table is at the end of a GPT disk.
        let end = (self.size.saturating_sub(MIB)) / MIB * MIB;
        let mut at = MIB;
        let mut gaps = Vec::new();
        for (start, stop) in self.parts.iter().map(|p| (p.start, p.start + p.size)).chain([(end, end)]) {
            let to = start / MIB * MIB;
            if to > at && to - at >= 8 * MIB {
                gaps.push(Gap { start: at, size: to - at });
            }
            at = at.max(up(stop));
        }
        gaps
    }

    pub fn part(&self, number: u32) -> Option<&Part> {
        self.parts.iter().find(|p| p.number == number)
    }

    /// Something that changes whenever the partitions do.
    pub fn fingerprint(&self) -> String {
        let parts: Vec<String> = self.parts.iter().map(|p| format!("{}:{}:{}:{}:{}", p.number, p.start, p.size, p.id, p.fs)).collect();
        format!("{} {} {:?} {}", self.serial, self.size, self.table, parts.join(" "))
    }
}

/// How this PC starts systems.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Firmware {
    Uefi,
    Bios,
}

pub fn firmware() -> Firmware {
    if std::path::Path::new("/sys/firmware/efi").exists() { Firmware::Uefi } else { Firmware::Bios }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::GIB;

    /// A usual laptop with Windows: start partition, reserved, Windows, repair tools.
    pub fn laptop() -> Disk {
        let p = |number, start, size, fs: &str, kind, label: &str| Part {
            path: format!("/dev/nvme0n1p{number}"),
            number,
            start,
            size,
            fs: fs.into(),
            label: label.into(),
            kind,
            mounted: false,
            id: format!("id-{number}"),
        };
        Disk {
            path: "/dev/nvme0n1".into(),
            name: "Fast 512".into(),
            serial: "S1".into(),
            size: 512_110_190_592,
            sector: 512,
            table: Table::Gpt,
            removable: false,
            live: false,
            parts: vec![
                p(1, MIB, 100 * MIB, "vfat", Kind::Efi, "SYSTEM"),
                p(2, 101 * MIB, 16 * MIB, "", Kind::Other, ""),
                p(3, 117 * MIB, 475 * GIB, "ntfs", Kind::Windows, "Windows"),
                p(4, 117 * MIB + 475 * GIB, 900 * MIB, "ntfs", Kind::Recovery, "WinRE"),
            ],
        }
    }

    #[test]
    fn reads_lsblk() {
        let text = r#"{"blockdevices":[
          {"path":"/dev/loop0","type":"loop","size":1000000,"mountpoints":["/run/archiso/airootfs"]},
          {"path":"/dev/sda","type":"disk","size":16000000000,"model":"USB Stick ","rm":true,"pttype":"dos","log-sec":512,"fstype":"iso9660","mountpoints":[null],
            "children":[{"path":"/dev/sda1","type":"part","size":2000000000,"partn":1,"start":64,"fstype":"iso9660","mountpoints":["/run/archiso/bootmnt"]}]},
          {"path":"/dev/sr0","type":"rom","size":1000,"mountpoints":[]},
          {"path":"/dev/nvme0n1","type":"disk","size":512110190592,"model":"SSD","serial":"X","rm":false,"ro":false,"pttype":"gpt","log-sec":512,"mountpoints":[],
            "children":[
              {"path":"/dev/nvme0n1p3","type":"part","size":400000000000,"partn":3,"start":239616,"fstype":"BitLocker","parttype":"ebd0a0a2-b9e5-4433-87c0-68b6b72699c7","partuuid":"u3","mountpoints":[null]},
              {"path":"/dev/nvme0n1p1","type":"part","size":104857600,"partn":1,"start":2048,"fstype":"vfat","parttype":"C12A7328-F81F-11D2-BA4B-00A0C93EC93B","label":"SYSTEM","partlabel":"EFI","partuuid":"u1","mountpoints":[]},
              {"path":"/dev/nvme0n1p5","type":"part","size":50000000000,"partn":5,"start":800000000,"fstype":"crypto_LUKS","mountpoints":[],"children":[{"path":"/dev/mapper/x","type":"crypt","size":1,"mountpoints":["/mnt"]}]}
            ]}]}"#;
        let d = read_json(text).unwrap();
        assert_eq!(d.len(), 2);
        assert!(d[0].live && d[0].name == "USB Stick");
        assert!(!d[1].live);
        let kinds: Vec<_> = d[1].parts.iter().map(|p| (p.number, p.kind, p.mounted)).collect();
        assert_eq!(kinds, [(1, Kind::Efi, false), (3, Kind::BitLocker, false), (5, Kind::Linux, true)]);
        assert_eq!(d[1].parts[0].start, MIB);
        assert!(read_json("nonsense").is_err());
    }

    /// What lsblk 2.42 really prints without "--tree".
    #[test]
    fn never_takes_a_full_disk_for_an_empty_one() {
        let flat = r#"{"blockdevices":[{"path":"/dev/vda","type":"disk","start":null,"size":209715200},{"path":"/dev/vda1","type":"part","start":2048,"size":33554432}]}"#;
        assert!(read_json(flat).is_err());
    }

    #[test]
    fn free_space() {
        let d = laptop();
        let g = d.gaps();
        assert_eq!(g.len(), 1);
        let end = 117 * MIB + 475 * GIB + 900 * MIB;
        assert_eq!(g[0].start, end);
        assert!(g[0].start + g[0].size <= d.size - MIB, "room for the second table");
        let empty = Disk { parts: vec![], ..d };
        assert_eq!(empty.gaps()[0].start, MIB);
        let tiny = Disk { size: 0, parts: vec![], ..empty };
        assert!(tiny.gaps().is_empty());
    }
}
