// SPDX-License-Identifier: GPL-3.0-or-later
//! Decides what happens to the disk. Only thinks, never writes.
//!
//! The rules:
//!
//! * Only what the user chose is erased. Everything else keeps its place and size.
//! * A partition is only made smaller if its file system says it can be.
//! * When something isn't clear, there is no plan but an explanation.

use serde::{Deserialize, Serialize};

use crate::answers::{Install, Where};
use crate::disks::{Disk, Firmware, Kind, Part, Table};
use crate::{GIB, MIB, parse_size, size};

/// What the system needs at least, with some room for updates.
pub const NEEDED: u64 = 24 * GIB;
/// Kernels and start files, for the current system and older ones to go back to.
pub const BOOT: u64 = 2 * GIB;
/// The boot loader of old PCs keeps a part of itself here.
const BIOS: u64 = MIB;
/// Windows needs free space to go on working and to update.
const LEAVE_WINDOWS: u64 = 20 * GIB;

/// What a new partition is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    /// Kernels, and on a new disk also the place the PC looks for systems.
    Boot,
    Bios,
    System,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Step {
    /// A new, empty partition table. Everything on the disk is gone.
    Wipe,
    /// Makes a file system and its partition smaller.
    Shrink {
        number: u32,
        fs: String,
        to: u64,
    },
    Delete {
        number: u32,
    },
    Create {
        role: Role,
        start: u64,
        size: u64,
    },
}

/// A piece of the disk, to draw it before and after.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub name: String,
    pub size: u64,
    pub new: bool,
    pub free: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub disk: String,
    pub disk_name: String,
    /// The disk as it was when this was planned.
    pub fingerprint: String,
    pub firmware: Firmware,
    pub steps: Vec<Step>,
    /// A start partition that is already there and is used too. It isn't erased.
    pub efi: Option<u32>,
    /// What happens, in words.
    pub words: Vec<String>,
    pub warnings: Vec<String>,
    /// Whether anything is lost.
    pub erases: Vec<String>,
    pub before: Vec<Piece>,
    pub after: Vec<Piece>,
}

/// How far a file system can shrink. Asked from the file system itself, in `run`.
pub type Limits<'a> = &'a dyn Fn(&Part) -> Result<u64, String>;

fn name(p: &Part) -> String {
    let what = match p.kind {
        Kind::Efi => "Start files",
        Kind::Windows => "Windows",
        Kind::Recovery => "Repair tools",
        Kind::BitLocker => "Windows (encrypted)",
        Kind::Linux => "Linux",
        Kind::Data | Kind::Other => "",
    };
    match (what, p.label.as_str()) {
        ("", "") if p.fs.is_empty() => "Reserved".into(),
        ("", "") => format!("Files ({})", p.fs),
        ("", l) => l.into(),
        (w, l) if l.is_empty() || l.eq_ignore_ascii_case(w) || p.kind == Kind::Efi || p.kind == Kind::Recovery => w.into(),
        (w, l) => format!("{w} ({l})"),
    }
}

fn picture(d: &Disk) -> Vec<Piece> {
    let mut all: Vec<(u64, Piece)> =
        d.parts.iter().map(|p| (p.start, Piece { name: name(p), size: p.size, new: false, free: false })).collect();
    all.extend(d.gaps().iter().map(|g| (g.start, Piece { name: "Free".into(), size: g.size, new: false, free: true })));
    all.sort_by_key(|(at, _)| *at);
    all.into_iter().map(|(_, p)| p).collect()
}

/// Applies the steps to a description of the disk, to show it and to check the plan against itself.
pub fn imagine(d: &Disk, steps: &[Step]) -> Result<Disk, String> {
    let mut d = d.clone();
    for s in steps {
        match s {
            Step::Wipe => {
                d.parts.clear();
                d.table = Table::Gpt;
            }
            Step::Shrink { number, to, .. } => {
                let p = d.parts.iter_mut().find(|p| p.number == *number).ok_or("The plan shrinks a partition that isn't there.")?;
                if *to >= p.size {
                    return Err("The plan would make a partition larger.".into());
                }
                p.size = *to;
            }
            Step::Delete { number } => {
                if d.part(*number).is_none() {
                    return Err("The plan deletes a partition that isn't there.".into());
                }
                d.parts.retain(|p| p.number != *number);
            }
            Step::Create { role, start, size } => {
                let end = start + size;
                if start % MIB != 0 || *start < MIB || end + MIB > d.size {
                    return Err("The plan leaves the disk.".into());
                }
                if d.parts.iter().any(|p| *start < p.start + p.size && p.start < end) {
                    return Err("The plan would overwrite another partition.".into());
                }
                let number = (1..).find(|n| d.part(*n).is_none()).expect("there are endless numbers");
                let label = match role {
                    Role::Boot => "IterumOS start files",
                    Role::Bios => "IterumOS starter",
                    Role::System => "IterumOS",
                };
                d.parts.push(Part {
                    path: String::new(),
                    number,
                    start: *start,
                    size: *size,
                    fs: "new".into(),
                    label: label.into(),
                    kind: Kind::Other,
                    mounted: false,
                    id: "new".into(),
                });
                d.parts.sort_by_key(|p| p.start);
            }
        }
    }
    Ok(d)
}

/// Splits a free place into what the system needs.
fn fill(start: u64, room: u64, firmware: Firmware, needs_boot: bool, whole: bool) -> Vec<Step> {
    let mut at = start;
    let mut steps = Vec::new();
    let mut add = |role, size| {
        steps.push(Step::Create { role, start: at, size });
        at += size;
    };
    if firmware == Firmware::Bios && whole {
        add(Role::Bios, BIOS);
    }
    if needs_boot {
        add(Role::Boot, BOOT);
    }
    let left = (start + room - at) / MIB * MIB;
    steps.push(Step::Create { role: Role::System, start: at, size: left });
    steps
}

pub fn make(a: &Install, disks: &[Disk], firmware: Firmware, limits: Limits) -> Result<Plan, String> {
    if a.disk.is_empty() {
        return Err("Choose a disk first.".into());
    }
    let d = disks.iter().find(|d| d.path == a.disk).ok_or_else(|| format!("There is no disk {}.", a.disk))?;
    if d.live {
        return Err("The system you are using now runs from this disk. Choose another one.".into());
    }
    let (steps, warnings) = match a.place {
        Where::WholeDisk => whole(d, firmware)?,
        Where::Partition => one(a, d, firmware)?,
        Where::NextTo => next_to(a, d, firmware, limits)?,
    };
    let after = imagine(d, &steps)?;
    // The promise, checked: whatever isn't named as erased or shrunk is untouched.
    for p in &d.parts {
        let touched = steps.iter().any(|s| match s {
            Step::Wipe => true,
            Step::Shrink { number, .. } | Step::Delete { number } => *number == p.number,
            Step::Create { .. } => false,
        });
        if !touched && !after.parts.contains(p) {
            return Err("The plan would change something it shouldn't. Nothing was done.".into());
        }
    }
    let mut words = Vec::new();
    let mut erases = Vec::new();
    for s in &steps {
        match s {
            Step::Wipe => {
                words.push(format!("Erase the whole disk {} ({})", d.name, size(d.size)));
                erases.extend(d.parts.iter().filter(|p| !p.fs.is_empty()).map(|p| format!("{}, {}", name(p), size(p.size))));
            }
            Step::Shrink { number, to, .. } => {
                let p = d.part(*number).expect("checked above");
                words.push(format!("Make {} smaller: from {} to {}. Its files stay.", name(p), size(p.size), size(*to)));
            }
            Step::Delete { number } => {
                let p = d.part(*number).expect("checked above");
                words.push(format!("Erase the partition {} ({})", name(p), size(p.size)));
                erases.push(format!("{}, {}", name(p), size(p.size)));
            }
            Step::Create { role: Role::System, size: s, .. } => {
                words.push(format!("Install IterumOS on {}{}", size(*s), if a.encrypt { ", encrypted" } else { "" }))
            }
            Step::Create { role: Role::Boot, size: s, .. } => words.push(format!("Make a small partition for starting ({})", size(*s))),
            Step::Create { .. } => {}
        }
    }
    let efi = if firmware == Firmware::Uefi && a.place != Where::WholeDisk {
        d.parts.iter().find(|p| p.kind == Kind::Efi).map(|p| p.number)
    } else {
        None
    };
    if efi.is_some() {
        words.push("Add IterumOS to the start menu of this PC, next to what is there".into());
    }
    let mut after = picture(&after);
    after.iter_mut().filter(|p| p.name.starts_with("IterumOS")).for_each(|p| p.new = true);
    Ok(Plan {
        disk: d.path.clone(),
        disk_name: d.name.clone(),
        fingerprint: d.fingerprint(),
        firmware,
        steps,
        efi,
        words,
        warnings,
        erases,
        before: picture(d),
        after,
    })
}

type Found = Result<(Vec<Step>, Vec<String>), String>;

fn whole(d: &Disk, firmware: Firmware) -> Found {
    if d.parts.iter().any(|p| p.mounted) {
        return Err("This disk is in use. Close what uses it, or remove it safely in Files.".into());
    }
    let room = (d.size.saturating_sub(MIB) / MIB * MIB).saturating_sub(MIB);
    if room < NEEDED {
        return Err(format!("This disk is too small. IterumOS needs {}.", size(NEEDED)));
    }
    let mut steps = vec![Step::Wipe];
    steps.extend(fill(MIB, room, firmware, true, true));
    let warnings = if d.removable { vec!["This is a removable disk. IterumOS only starts while it is plugged in.".into()] } else { vec![] };
    Ok((steps, warnings))
}

/// Whether the disk and the PC fit together, for installing beside something else.
fn can_share(d: &Disk, firmware: Firmware, more: usize) -> Result<(), String> {
    match (d.table, firmware) {
        (Table::None, _) => Err("This disk has no partitions. Choose to use the whole disk.".into()),
        (Table::Gpt, Firmware::Uefi) => {
            if d.parts.iter().any(|p| p.kind == Kind::Efi) {
                Ok(())
            } else {
                Err("This disk has no start partition, so the PC can't start from it. Choose to use the whole disk, or another one.".into())
            }
        }
        // Old PCs start from the first sector, which belongs to the other system.
        (_, Firmware::Bios) => Err("This PC starts in the old way (BIOS), where two systems on one disk get in each other's way. Use a whole disk, or switch the PC to UEFI.".into()),
        (Table::Mbr, Firmware::Uefi) => {
            let _ = more;
            Err("This disk is divided in the old way (MBR), and this PC doesn't start systems from it. Use a whole disk.".into())
        }
    }
}

fn one(a: &Install, d: &Disk, firmware: Firmware) -> Found {
    can_share(d, firmware, 1)?;
    if a.partition == 0 {
        return Err("Choose a partition.".into());
    }
    let p = d.part(a.partition).ok_or_else(|| format!("There is no partition {} on this disk.", a.partition))?;
    if p.mounted {
        return Err("This partition is in use. Close what uses it, or remove it safely in Files.".into());
    }
    if p.kind == Kind::Efi {
        return Err("Every system on this PC needs this partition to start. Choose another one.".into());
    }
    // Free space next to it isn't used, because nobody asked for that.
    let start = p.start.div_ceil(MIB) * MIB;
    let room = (p.start + p.size).saturating_sub(start) / MIB * MIB;
    if room < NEEDED {
        return Err(format!("This partition is too small. IterumOS needs {}.", size(NEEDED)));
    }
    let mut steps = vec![Step::Delete { number: p.number }];
    steps.extend(fill(start, room, firmware, true, false));
    let warnings = match p.kind {
        Kind::Windows | Kind::BitLocker => vec!["Windows is on this partition, and it will be gone.".into()],
        Kind::Recovery => vec!["This partition holds the repair tools of this PC.".into()],
        _ => vec![],
    };
    Ok((steps, warnings))
}

fn next_to(a: &Install, d: &Disk, firmware: Firmware, limits: Limits) -> Found {
    can_share(d, firmware, 2)?;
    let wanted = if a.size.is_empty() { None } else { Some(parse_size(&a.size).ok_or("This isn't a size. Write it like 200GB.")?) };
    if wanted.is_some_and(|w| w < NEEDED) {
        return Err(format!("IterumOS needs at least {}.", size(NEEDED)));
    }
    // Free space first: then nothing has to move.
    if a.partition == 0
        && let Some(g) = d.gaps().into_iter().max_by_key(|g| g.size).filter(|g| g.size >= wanted.unwrap_or(NEEDED).max(NEEDED))
    {
        let room = wanted.map_or(g.size, |w| w.div_ceil(MIB) * MIB).min(g.size);
        return Ok((fill(g.start, room, firmware, true, false), vec![]));
    }
    let can = |p: &&Part| matches!(p.kind, Kind::Windows | Kind::Data | Kind::Linux) && matches!(p.fs.as_str(), "ntfs" | "ext4");
    let p = if a.partition > 0 {
        d.part(a.partition).ok_or_else(|| format!("There is no partition {} on this disk.", a.partition))?
    } else {
        if let Some(b) = d.parts.iter().find(|p| p.kind == Kind::BitLocker) {
            return Err(bitlocker(b));
        }
        d.parts
            .iter()
            .filter(can)
            .max_by_key(|p| p.size)
            .ok_or("There is nothing on this disk that can be made smaller, and no free space.")?
    };
    if p.kind == Kind::BitLocker {
        return Err(bitlocker(p));
    }
    if !can(&p) {
        return Err(format!("{} can't be made smaller. Only Windows (NTFS) and ext4 partitions can.", name(p)));
    }
    if p.mounted {
        return Err("This partition is in use. Close what uses it, or remove it safely in Files.".into());
    }
    let least = limits(p)?;
    let keep = if p.kind == Kind::Windows { least.saturating_add(LEAVE_WINDOWS) } else { least.saturating_add(GIB) };
    let most = p.size.saturating_sub(keep);
    if most < NEEDED {
        return Err(format!(
            "{} is too full. IterumOS needs {}, and only {} can be freed. Delete something large there first.",
            name(p),
            size(NEEDED),
            size(most)
        ));
    }
    let take = match wanted {
        Some(w) if w > most => return Err(format!("Only {} can be freed on {}.", size(most), name(p))),
        Some(w) => w,
        None => (most / 2).max(NEEDED),
    };
    // The new end of the partition is on a whole megabyte, and the free space starts there.
    let end = (p.start + p.size - take) / MIB * MIB;
    let to = end - p.start;
    // Up to the old end only: what follows may be another partition.
    let room = (p.start + p.size) / MIB * MIB - end;
    let mut steps = vec![Step::Shrink { number: p.number, fs: p.fs.clone(), to }];
    steps.extend(fill(end, room, firmware, true, false));
    Ok((steps, vec!["Making a partition smaller is safe if the power stays on. A backup of important files is still a good idea.".into()]))
}

fn bitlocker(p: &Part) -> String {
    format!(
        "{} is encrypted with BitLocker, so it can't be made smaller from here. In Windows, open \"Manage BitLocker\", turn it off, wait until it is done, shut Windows down and come back.",
        name(p)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disks::tests::laptop;

    fn answers(place: Where) -> Install {
        Install { place, disk: "/dev/nvme0n1".into(), ..Install::default() }
    }
    fn full(gib: u64) -> impl Fn(&Part) -> Result<u64, String> {
        move |_| Ok(gib * GIB)
    }

    #[test]
    fn a_whole_disk() {
        let p = make(&answers(Where::WholeDisk), &[laptop()], Firmware::Uefi, &full(0)).unwrap();
        assert!(
            matches!(p.steps[..], [Step::Wipe, Step::Create { role: Role::Boot, start: MIB, .. }, Step::Create { role: Role::System, .. }]),
            "{:?}",
            p.steps
        );
        assert_eq!(p.efi, None);
        assert_eq!(p.erases.len(), 3, "names what is lost: {:?}", p.erases);
        let b = make(&answers(Where::WholeDisk), &[laptop()], Firmware::Bios, &full(0)).unwrap();
        assert!(matches!(b.steps[1], Step::Create { role: Role::Bios, start: MIB, size: MIB }));
        let Step::Create { start, size, .. } = p.steps[2] else { panic!() };
        assert!(start + size <= laptop().size - MIB && start + size > laptop().size - 3 * MIB, "uses all of it");
    }

    #[test]
    fn next_to_windows() {
        let d = laptop();
        let p = make(&answers(Where::NextTo), std::slice::from_ref(&d), Firmware::Uefi, &full(100)).unwrap();
        let Step::Shrink { number: 3, to, .. } = p.steps[0] else { panic!("{:?}", p.steps) };
        assert!(to >= 120 * GIB && to < d.parts[2].size);
        assert!(p.erases.is_empty(), "nothing is lost");
        assert_eq!(p.efi, Some(1));
        let after = imagine(&d, &p.steps).unwrap();
        for n in [1, 2, 4] {
            assert_eq!(after.part(n), d.part(n), "partition {n} is untouched");
        }
        let p = make(&Install { size: "200GB".into(), ..answers(Where::NextTo) }, std::slice::from_ref(&d), Firmware::Uefi, &full(100))
            .unwrap();
        let sum: u64 = p.steps.iter().map(|s| if let Step::Create { size, .. } = s { *size } else { 0 }).sum();
        assert!((200_000_000_000..200_000_000_000 + 2 * MIB).contains(&sum), "{sum}");
    }

    #[test]
    fn free_space_is_used_before_anything_shrinks() {
        let mut d = laptop();
        d.parts[2].size = 200 * GIB;
        let p = make(&answers(Where::NextTo), &[d], Firmware::Uefi, &|_| panic!("nobody has to ask")).unwrap();
        assert!(p.steps.iter().all(|s| matches!(s, Step::Create { .. })), "{:?}", p.steps);
    }

    #[test]
    fn one_partition() {
        let d = laptop();
        let p = make(&Install { partition: 3, ..answers(Where::Partition) }, std::slice::from_ref(&d), Firmware::Uefi, &full(0)).unwrap();
        assert_eq!(p.steps[0], Step::Delete { number: 3 });
        let after = imagine(&d, &p.steps).unwrap();
        for n in [1, 2, 4] {
            assert_eq!(after.part(n), d.part(n));
        }
        assert!(!p.warnings.is_empty() && p.erases.len() == 1);
    }

    #[test]
    fn what_is_refused() {
        let ask = |a: Install, d: Disk, f| make(&a, &[d], f, &full(100)).unwrap_err();
        let d = laptop();
        assert!(ask(Install { disk: String::new(), ..answers(Where::WholeDisk) }, d.clone(), Firmware::Uefi).contains("Choose a disk"));
        assert!(ask(answers(Where::WholeDisk), Disk { live: true, ..d.clone() }, Firmware::Uefi).contains("runs from this disk"));
        assert!(ask(answers(Where::WholeDisk), Disk { size: 8 * GIB, parts: vec![], ..d.clone() }, Firmware::Uefi).contains("too small"));
        assert!(ask(Install { partition: 1, ..answers(Where::Partition) }, d.clone(), Firmware::Uefi).contains("needs this partition"));
        assert!(ask(Install { partition: 2, ..answers(Where::Partition) }, d.clone(), Firmware::Uefi).contains("too small"));
        assert!(ask(Install { partition: 9, ..answers(Where::Partition) }, d.clone(), Firmware::Uefi).contains("no partition 9"));
        assert!(ask(answers(Where::NextTo), d.clone(), Firmware::Bios).contains("BIOS"));
        assert!(ask(answers(Where::NextTo), Disk { table: Table::Mbr, ..d.clone() }, Firmware::Uefi).contains("MBR"));
        assert!(ask(Install { size: "470GB".into(), ..answers(Where::NextTo) }, d.clone(), Firmware::Uefi).contains("can be freed"));
        assert!(ask(Install { size: "5GB".into(), ..answers(Where::NextTo) }, d.clone(), Firmware::Uefi).contains("at least"));
        let mut b = d.clone();
        (b.parts[2].kind, b.parts[2].fs) = (Kind::BitLocker, "BitLocker".into());
        assert!(ask(answers(Where::NextTo), b, Firmware::Uefi).contains("BitLocker"));
        let mut m = d.clone();
        m.parts[2].mounted = true;
        assert!(ask(answers(Where::WholeDisk), m.clone(), Firmware::Uefi).contains("in use"));
        assert!(ask(answers(Where::NextTo), m, Firmware::Uefi).contains("in use"));
        let e = make(&answers(Where::NextTo), &[d], Firmware::Uefi, &full(460)).unwrap_err();
        assert!(e.contains("too full"), "{e}");
    }

    /// Thousands of odd disks: every plan stays inside the disk and touches only what it says.
    #[test]
    fn random_disks() {
        let mut seed = 7u64;
        let mut roll = |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % n.max(1)
        };
        let mut made = 0;
        for _ in 0..20_000 {
            let mut d = Disk { size: roll(900) * GIB / 2 + roll(5000) * 512, parts: vec![], ..laptop() };
            let mut at = 34 * 512 + roll(5000) * 512;
            for n in 1..=roll(7) as u32 {
                at += roll(3) * roll(80) * GIB / 3 + roll(300) * 512;
                let size = (1 + roll(4) * roll(200) * MIB * 300 + roll(9000) * 512).div_ceil(512) * 512;
                if at + size + MIB > d.size {
                    break;
                }
                let (kind, fs) = [
                    (Kind::Efi, "vfat"),
                    (Kind::Windows, "ntfs"),
                    (Kind::Data, "ntfs"),
                    (Kind::Linux, "ext4"),
                    (Kind::Recovery, "ntfs"),
                    (Kind::BitLocker, "BitLocker"),
                    (Kind::Other, ""),
                ][roll(7) as usize];
                d.parts.push(Part {
                    path: format!("/dev/x{n}"),
                    number: n,
                    start: at,
                    size,
                    fs: fs.into(),
                    label: String::new(),
                    kind,
                    mounted: roll(20) == 0,
                    id: n.to_string(),
                });
                at += size;
            }
            let place = [Where::WholeDisk, Where::Partition, Where::NextTo][roll(3) as usize];
            let a = Install {
                place,
                partition: roll(8) as u32,
                size: if roll(2) == 0 { String::new() } else { format!("{}GB", roll(300) + 1) },
                ..answers(place)
            };
            let used = roll(200) * GIB / 4;
            let firmware = if roll(3) == 0 { Firmware::Bios } else { Firmware::Uefi };
            let Ok(p) = make(&a, std::slice::from_ref(&d), firmware, &|p| Ok(used.min(p.size))) else { continue };
            made += 1;
            let after = imagine(&d, &p.steps).unwrap();
            let system = p
                .steps
                .iter()
                .filter_map(|s| if let Step::Create { role: Role::System, size, .. } = s { Some(*size) } else { None })
                .sum::<u64>();
            assert!(system >= NEEDED - BOOT - 2 * MIB, "enough room: {p:?}");
            for (x, y) in after.parts.iter().zip(after.parts.iter().skip(1)) {
                assert!(x.start + x.size <= y.start, "nothing overlaps: {p:?}");
            }
            for s in &p.steps {
                match s {
                    Step::Shrink { number, to, .. } => {
                        assert_eq!(place, Where::NextTo);
                        assert!(*to >= used.min(d.part(*number).unwrap().size), "files still fit: {p:?}");
                    }
                    Step::Delete { number } => assert!(place == Where::Partition && *number == a.partition),
                    Step::Wipe => assert_eq!(place, Where::WholeDisk),
                    Step::Create { .. } => {}
                }
            }
        }
        assert!(made > 1500, "the test must not only see refusals: {made}");
    }
}
