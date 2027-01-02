// SPDX-License-Identifier: GPL-3.0-or-later
//! How a drive is doing, and making it empty with another format. Both through UDisks, which knows all kinds of drives
//! and asks for the administrator's password where it has to.
//!
//! Over D-Bus and not with a program, because the password of an encrypted drive would stand in the list of processes.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gio::glib::{Variant, variant::ToVariant};
use serde::Serialize;

use crate::drives::{Done, Drive, reason};

const NAME: &str = "org.freedesktop.UDisks2";
const TOP: &str = "/org/freedesktop/UDisks2";
/// Making a large drive empty takes a while, and so does a person who looks for the password.
const PATIENCE: i32 = 30 * 60 * 1000;

type Things = HashMap<String, HashMap<String, HashMap<String, Variant>>>;

/// What a whole disk says about itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Health {
    /// Such as `/dev/nvme0n1`.
    pub disk: String,
    pub name: String,
    /// Nothing when it doesn't say, as most sticks.
    pub fine: Option<bool>,
    /// What is wrong, in words.
    pub warnings: Vec<String>,
    /// In degrees Celsius.
    pub temperature: Option<i32>,
    pub hours: Option<u64>,
    /// How much of its life is used, in percent. Only newer ones know.
    pub used: Option<u32>,
}

fn bus() -> Done<gio::DBusConnection> {
    gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).map_err(|e| e.message().to_string())
}

fn call(bus: &gio::DBusConnection, path: &str, interface: &str, method: &str, args: Option<&Variant>) -> Done<Variant> {
    let flags = gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION;
    bus.call_sync(Some(NAME), path, interface, method, args, None, flags, PATIENCE, gio::Cancellable::NONE)
        .map_err(|e| reason(&format!("{} {}", gio::DBusError::remote_error(&e).unwrap_or_default(), e.message())))
}

fn things(bus: &gio::DBusConnection) -> Done<Things> {
    call(bus, TOP, "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", None)?
        .child_value(0)
        .get()
        .ok_or_else(|| "The service for drives gave an unexpected answer.".into())
}

/// A name of a file, which UDisks sends as bytes with a zero at the end.
fn file(v: &Variant) -> String {
    let bytes: Vec<u8> = v.get().unwrap_or_default();
    String::from_utf8_lossy(&bytes).trim_end_matches('\0').to_string()
}

fn text(v: Option<&Variant>) -> String {
    v.and_then(|v| v.get::<String>().or_else(|| v.str().map(Into::into))).unwrap_or_default()
}

/// The path of a block device such as `/dev/sda1`.
fn block<'a>(all: &'a Things, device: &str) -> Option<&'a String> {
    all.iter()
        .find(|(_, i)| i.get("org.freedesktop.UDisks2.Block").and_then(|b| b.get("Device")).is_some_and(|d| file(d) == device))
        .map(|t| t.0)
}

fn read(all: &Things, wear: &dyn Fn(&str) -> Option<u32>) -> Vec<Health> {
    let mut out = vec![];
    for (path, i) in all {
        let Some(d) = i.get("org.freedesktop.UDisks2.Drive") else { continue };
        // The disk itself, not its parts.
        let disk = all
            .values()
            .filter(|i| !i.contains_key("org.freedesktop.UDisks2.Partition"))
            .filter_map(|i| i.get("org.freedesktop.UDisks2.Block"))
            .find(|b| text(b.get("Drive")) == *path)
            .and_then(|b| b.get("Device"))
            .map(file);
        let Some(disk) = disk else { continue };
        let name = format!("{} {}", text(d.get("Vendor")), text(d.get("Model"))).trim().to_string();
        let mut h = Health { disk, name, ..Health::default() };
        let kelvin = |k: f64| (k > 200.0).then(|| (k - 273.15).round() as i32);
        if let Some(a) =
            i.get("org.freedesktop.UDisks2.Drive.Ata").filter(|a| a.get("SmartUpdated").and_then(Variant::get::<u64>) > Some(0))
        {
            let failing = a.get("SmartFailing").and_then(Variant::get) == Some(true);
            let bad = a.get("SmartNumBadSectors").and_then(Variant::get::<i64>).unwrap_or(0);
            h.fine = Some(!failing);
            if failing {
                h.warnings.push("It expects to fail soon. Copy your files to another drive.".into());
            }
            if bad > 0 {
                h.warnings.push("Some places on it can't be used any more.".into());
            }
            h.temperature = a.get("SmartTemperature").and_then(Variant::get).and_then(kelvin);
            h.hours = a.get("SmartPowerOnSeconds").and_then(Variant::get::<u64>).filter(|s| *s > 0).map(|s| s / 3600);
        }
        if let Some(n) =
            i.get("org.freedesktop.UDisks2.NVMe.Controller").filter(|n| n.get("SmartUpdated").and_then(Variant::get::<u64>) > Some(0))
        {
            let all: Vec<String> = n.get("SmartCriticalWarning").and_then(Variant::get).unwrap_or_default();
            h.fine = Some(all.is_empty());
            h.warnings = all
                .iter()
                .map(|w| {
                    match w.as_str() {
                        "spare" => "Almost all of its spare places are used. Copy your files to another drive.",
                        "temperature" => "It is too hot.",
                        "degraded" => "It makes many mistakes. Copy your files to another drive.",
                        "readonly" => "It can only be read any more. Copy your files to another drive.",
                        _ => "It reports a problem.",
                    }
                    .to_string()
                })
                .collect();
            h.temperature = n.get("SmartTemperature").and_then(Variant::get::<u16>).and_then(|k| kelvin(k.into()));
            h.hours = n.get("SmartPowerOnHours").and_then(Variant::get).filter(|s: &u64| *s > 0);
            h.used = wear(path);
        }
        out.push(h);
    }
    out.sort_by(|a, b| a.disk.cmp(&b.disk));
    out
}

/// Asks every disk anew how it is doing.
pub fn health() -> Done<Vec<Health>> {
    let bus = bus()?;
    let no: HashMap<String, Variant> = [("nowakeup".to_string(), true.to_variant())].into();
    let args = (no.clone(),).to_variant();
    for (path, i) in things(&bus)? {
        for kind in ["Drive.Ata", "NVMe.Controller"].map(|k| format!("{NAME}.{k}")) {
            if i.contains_key(&kind) {
                // A disk that sleeps, or can't tell, keeps what it said before.
                let _ = call(&bus, &path, &kind, "SmartUpdate", Some(&args));
            }
        }
    }
    let wear = |path: &str| {
        let empty: HashMap<String, Variant> = HashMap::new();
        let a = call(&bus, path, "org.freedesktop.UDisks2.NVMe.Controller", "SmartGetAttributes", Some(&(empty,).to_variant())).ok()?;
        let all: HashMap<String, Variant> = a.child_value(0).get()?;
        let v = all.get("percent_used")?;
        v.get::<u8>().map(u32::from).or_else(|| v.get::<u32>())
    };
    Ok(read(&things(&bus)?, &wear))
}

/// What a drive can become, and who can read it then.
pub const FORMATS: [(&str, &str); 3] = [
    ("exfat", "For every PC: Windows, Mac, Linux, and most TVs and cameras"),
    ("ext4", "For this PC and others with Linux"),
    ("ntfs", "For Windows. A Mac can only read it"),
];

/// Makes a drive empty. With a password it is encrypted, which only Linux can open.
pub fn format(d: &Drive, kind: &str, name: &str, password: Option<&str>) -> Done {
    if d.system {
        return Err("The system runs from this drive.".into());
    }
    if !FORMATS.iter().any(|f| f.0 == kind) {
        return Err(format!("There is no format \"{kind}\". There are: {}", FORMATS.map(|f| f.0).join(", ")));
    }
    if password.is_some() && kind != "ext4" {
        return Err("Only ext4 can be encrypted.".into());
    }
    let most = if kind == "exfat" { 15 } else { 16 };
    if name.chars().count() > most || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) || name.chars().any(char::is_control) {
        return Err(format!("A name has at most {most} letters and none of / \\ : * ? \" < > |"));
    }
    let bus = bus()?;
    // A stick becomes one large part. Of a disk in the PC only this part is touched: another may have Windows on it.
    let whole = d.removable;
    if whole && crate::drives::read()?.iter().any(|x| x.disk == d.disk && x.system) {
        return Err("The system runs from this drive.".into());
    }
    let mut options: HashMap<&str, Variant> = HashMap::new();
    options.insert("label", name.to_variant());
    options.insert("update-partition-type", true.to_variant());
    if kind == "ext4" {
        options.insert("take-ownership", true.to_variant());
    }
    if let Some(p) = password {
        options.insert("encrypt.passphrase", p.to_variant());
        options.insert("encrypt.type", "luks2".to_variant());
    }
    let all = things(&bus)?;
    let missing = || "The drive isn't there any more.".to_string();
    if !whole {
        let path = block(&all, d.outer.as_ref().unwrap_or(&d.device)).ok_or_else(missing)?;
        // It may stand in the settings of the system, and has to go from there as well.
        options.insert("tear-down", true.to_variant());
        call(&bus, path, "org.freedesktop.UDisks2.Block", "Format", Some(&(kind, options).to_variant()))?;
        return Ok(());
    }
    let path = block(&all, &d.disk).ok_or_else(missing)?;
    // Done by ourselves. UDisks could do it too ("tear-down"), but asks for the password of an administrator then, and a
    // stick belongs to whoever has it in their hand.
    crate::drives::release(d)?;
    let empty: HashMap<&str, Variant> = HashMap::new();
    // Older TVs and cameras know only this kind of table, which has room for 2 TB.
    let table = if d.size < 2_000_000_000_000 { "dos" } else { "gpt" };
    call(&bus, path, "org.freedesktop.UDisks2.Block", "Format", Some(&(table, empty).to_variant()))?;
    let end = Instant::now() + Duration::from_secs(10);
    while !things(&bus)?.get(path).is_some_and(|i| i.contains_key("org.freedesktop.UDisks2.PartitionTable")) {
        if Instant::now() > end {
            return Err(missing());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let nothing: HashMap<&str, Variant> = HashMap::new();
    let part = (1_048_576u64, 0u64, "", "", nothing, kind, options).to_variant();
    call(&bus, path, "org.freedesktop.UDisks2.PartitionTable", "CreatePartitionAndFormat", Some(&part))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use gio::glib;

    use super::*;

    fn part(all: &[(&str, Variant)]) -> HashMap<String, Variant> {
        all.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()
    }

    fn path(p: &str) -> Variant {
        glib::variant::ObjectPath::try_from(p.to_string()).unwrap().to_variant()
    }

    #[test]
    fn disks_say_how_they_are() {
        let b = |device: &[u8], drive: &str| part(&[("Device", device.to_vec().to_variant()), ("Drive", path(drive))]);
        let block = "org.freedesktop.UDisks2.Block".to_string();
        let drive = "org.freedesktop.UDisks2.Drive".to_string();
        let about = |m: &str| part(&[("Vendor", "".to_variant()), ("Model", m.to_variant())]);
        let mut all = Things::new();
        all.insert("/b/sda".into(), [(block.clone(), b(b"/dev/sda\0", "/d/old"))].into());
        all.insert(
            "/b/sda1".into(),
            [(block.clone(), b(b"/dev/sda1\0", "/d/old")), ("org.freedesktop.UDisks2.Partition".into(), part(&[]))].into(),
        );
        all.insert("/b/n".into(), [(block.clone(), b(b"/dev/nvme0n1\0", "/d/new"))].into());
        all.insert("/b/s".into(), [(block, b(b"/dev/sdb\0", "/d/stick"))].into());
        all.insert(
            "/d/old".into(),
            [
                (drive.clone(), about("Old Disk")),
                (
                    "org.freedesktop.UDisks2.Drive.Ata".into(),
                    part(&[
                        ("SmartUpdated", 1u64.to_variant()),
                        ("SmartFailing", true.to_variant()),
                        ("SmartNumBadSectors", 3i64.to_variant()),
                        ("SmartTemperature", 313.15f64.to_variant()),
                        ("SmartPowerOnSeconds", 7200u64.to_variant()),
                    ]),
                ),
            ]
            .into(),
        );
        all.insert(
            "/d/new".into(),
            [
                (drive.clone(), about("New Disk")),
                (
                    "org.freedesktop.UDisks2.NVMe.Controller".into(),
                    part(&[
                        ("SmartUpdated", 1u64.to_variant()),
                        ("SmartCriticalWarning", Vec::<String>::new().to_variant()),
                        ("SmartTemperature", 308u16.to_variant()),
                        ("SmartPowerOnHours", 10u64.to_variant()),
                    ]),
                ),
            ]
            .into(),
        );
        all.insert("/d/stick".into(), [(drive, about("Stick"))].into());
        let h = read(&all, &|p| (p == "/d/new").then_some(4));
        let [new, old, stick] = h.as_slice() else { panic!("{h:?}") };
        assert_eq!((old.disk.as_str(), old.name.as_str(), old.fine, old.warnings.len()), ("/dev/sda", "Old Disk", Some(false), 2));
        assert_eq!((old.temperature, old.hours), (Some(40), Some(2)));
        assert_eq!((new.fine, new.temperature, new.hours, new.used), (Some(true), Some(35), Some(10), Some(4)));
        assert_eq!((stick.fine, stick.temperature), (None, None), "a stick doesn't tell, and we don't guess");
    }

    #[test]
    fn the_system_is_never_formatted_and_mistakes_are_said() {
        let d = Drive { system: true, ..Drive::default() };
        assert!(format(&d, "exfat", "", None).unwrap_err().contains("system runs"));
        let d = Drive::default();
        for (kind, name, password, why) in [
            ("fat99", "", None, "no format"),
            ("exfat", "", Some("x"), "Only ext4"),
            ("exfat", "a/b", None, "none of"),
            ("ntfs", "12345678901234567", None, "at most 16"),
        ] {
            assert!(format(&d, kind, name, password).unwrap_err().contains(why), "{kind} {name}");
        }
    }
}
