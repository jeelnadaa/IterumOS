// SPDX-License-Identifier: GPL-3.0-or-later
//! New USB devices wait while the screen is locked (SPEC section 11): one that somebody plugs in while the owner is away
//! can't act as a keyboard, a network card or a drive.
//!
//! The kernel doesn't use a new device outside of the PC by itself (`authorized_default` is 2). Udev starts this for each
//! of them, and it says yes at once, unless the screen is locked. Then it waits until somebody unlocks it. Nothing runs
//! while nothing is plugged in.

use std::path::Path;

use crate::system::{Done, Root, run};

const DEVICES: &str = "/sys/bus/usb/devices";
/// The devices that were let in since the PC started. One that comes back, as after sleep or in a dock, needn't wait.
const KNOWN: &str = "/run/iterum/usb-known";
/// A folder with an empty file for each that waits now. The lock screen says so.
pub const WAITING: &str = "/run/iterum/usb-waiting";
/// When this file is there, everything may be used at once, as on other systems.
const OFF: &str = "/etc/iterum/usb-always";

/// What the kernel knows about a device before anybody uses it.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// Where it is plugged in, such as `1-2.4`.
    pub name: String,
    pub vendor: String,
    pub product: String,
    /// What makes this one different from all others of its kind. Many cheap ones have none.
    pub serial: String,
    /// It is also, or only, a keyboard.
    pub keyboard: bool,
}

/// Names of devices come from udev. Anything else isn't one.
fn is_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() < 40
        && n.starts_with(|c: char| c.is_ascii_digit())
        && n.chars().all(|c| c.is_ascii_digit() || "-.".contains(c))
}

/// Whether a list of descriptors has an interface of a keyboard. Each begins with its length and its kind, 4 for an
/// interface. Class 3 is for what people touch, and protocol 1 is a keyboard.
fn has_keyboard(bytes: &[u8]) -> bool {
    let mut at = 0;
    while let (Some(&length), Some(&kind)) = (bytes.get(at), bytes.get(at + 1)) {
        if length < 2 {
            return false;
        }
        if kind == 4 && bytes.get(at + 5) == Some(&3) && bytes.get(at + 7) == Some(&1) {
            return true;
        }
        at += usize::from(length);
    }
    false
}

pub fn device(root: &Root, name: &str) -> Done<Device> {
    if !is_name(name) {
        return Err(format!("\"{name}\" is no USB device."));
    }
    let folder = format!("{DEVICES}/{name}");
    let read = |f: &str| root.read(&format!("{folder}/{f}")).map(|t| t.trim().to_string()).ok_or(format!("{name} is gone again."));
    let keyboard = has_keyboard(&std::fs::read(root.at(&format!("{folder}/descriptors"))).unwrap_or_default());
    // It comes from the device and could be anything, so only letters that can't break a line.
    let serial = read("serial").unwrap_or_default().chars().filter(char::is_ascii_alphanumeric).take(64).collect();
    Ok(Device { name: name.into(), vendor: read("idVendor")?, product: read("idProduct")?, serial, keyboard })
}

/// Whether anybody can type at all without the new one. Then a new keyboard has to work at once, or nobody gets in.
fn is_there_a_keyboard(root: &Root) -> bool {
    let all = root.read("/proc/bus/input/devices").unwrap_or_default();
    // A real keyboard has letters: the keys from Q to P are the bits 16 to 25.
    all.split("\n\n").filter(|d| d.lines().any(|l| l.starts_with("H:") && l.contains("kbd"))).any(|d| {
        let Some(last) = d.lines().find_map(|l| l.strip_prefix("B: KEY=")?.split_whitespace().last()) else { return false };
        u64::from_str_radix(last, 16).is_ok_and(|bits| bits >> 16 & 0x3FF == 0x3FF)
    })
}

/// With its serial number: another stick of the same make in the same socket is another stick.
fn mark(d: &Device) -> String {
    format!("{}:{} {} {}", d.vendor, d.product, d.name, d.serial)
}

/// Why a device can be used right now, or `None` when it has to wait.
pub fn may_start(root: &Root, d: &Device, locked: bool) -> Option<&'static str> {
    if root.at(OFF).exists() {
        return Some("new devices never wait");
    }
    if !locked {
        return Some("somebody is here");
    }
    if root.read(KNOWN).unwrap_or_default().lines().any(|l| l == mark(d)) {
        return Some("it was here before");
    }
    (d.keyboard && !is_there_a_keyboard(root)).then_some("it is the only keyboard")
}

/// Lets a device in, and remembers it until the PC is switched off.
pub fn start(root: &Root, d: &Device) -> Done {
    std::fs::write(root.at(&format!("{DEVICES}/{}/authorized", d.name)), "1").map_err(|e| format!("{}: {e}", d.name))?;
    if root.read(KNOWN).unwrap_or_default().lines().any(|l| l == mark(d)) {
        return Ok(());
    }
    // A dock brings many at once, and each is added at the end, so that none is lost.
    let file = root.at(KNOWN);
    let bad = |e: std::io::Error| format!("{KNOWN}: {e}");
    std::fs::create_dir_all(file.parent().unwrap_or(Path::new("/"))).map_err(bad)?;
    let mut f = std::fs::File::options().create(true).append(true).open(file).map_err(bad)?;
    std::io::Write::write_all(&mut f, format!("{}\n", mark(d)).as_bytes()).map_err(bad)
}

/// Whether the screen of somebody who sits here is locked.
pub fn is_locked() -> bool {
    let list = run("loginctl", &["list-sessions", "--no-legend", "--no-pager"]).unwrap_or_default();
    let sessions = list.lines().filter_map(|l| l.split_whitespace().next());
    sessions.filter_map(crate::system::session).any(|(person, active, locked)| person && active && locked)
}

/// What udev asks for each new device. Ends when it is in use or gone.
pub fn arrived(root: &Root, name: &str) -> Done {
    let d = device(root, name)?;
    let folder = root.at(&format!("{DEVICES}/{name}"));
    if root.read(&format!("{DEVICES}/{name}/authorized")).is_some_and(|t| t.trim() == "1") {
        // One inside the PC, or one from before this was switched on.
        return start(root, &d);
    }
    if may_start(root, &d, is_locked()).is_some() {
        return start(root, &d);
    }
    println!("{} ({}:{}) waits until the screen is unlocked.", d.name, d.vendor, d.product);
    let sign = format!("{WAITING}/{name}");
    root.write(&sign, "")?;
    let r = wait(root, &folder, &d, is_locked, std::time::Duration::from_millis(700));
    let _ = std::fs::remove_file(root.at(&sign));
    r
}

fn wait(root: &Root, folder: &Path, d: &Device, locked: impl Fn() -> bool, each: std::time::Duration) -> Done {
    loop {
        std::thread::sleep(each);
        // Pulled out again. Another one in the same place has a start of its own.
        if !folder.exists() || device(root, &d.name).is_ok_and(|now| now != *d) {
            return Ok(());
        }
        if may_start(root, d, locked()).is_some() {
            return start(root, d);
        }
    }
}

/// Whether new devices wait while the screen is locked.
pub fn is_on(root: &Root) -> bool {
    !root.at(OFF).exists()
}

pub fn set(root: &Root, on: bool) -> Done {
    if on {
        match std::fs::remove_file(root.at(OFF)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{OFF}: {e}")),
            _ => Ok(()),
        }
    } else {
        root.write(OFF, "# new USB devices can be used at once, also while the screen is locked: iter usb on\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(name: &str) -> Root {
        let t = std::env::temp_dir().join(format!("iter-usb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        Root(t)
    }

    fn plug(r: &Root, name: &str, interface: [u8; 3]) -> Device {
        r.write(&format!("{DEVICES}/{name}/idVendor"), "1234\n").unwrap();
        r.write(&format!("{DEVICES}/{name}/idProduct"), "00ab\n").unwrap();
        r.write(&format!("{DEVICES}/{name}/authorized"), "0\n").unwrap();
        let mut d = vec![18u8, 1];
        d.extend([0; 16]);
        d.extend([9, 2, 0, 0, 1, 1, 0, 0x80, 50, 9, 4, 0, 0, 1, interface[0], interface[1], interface[2], 0]);
        std::fs::write(r.at(&format!("{DEVICES}/{name}/descriptors")), d).unwrap();
        device(r, name).unwrap()
    }

    /// What the kernel says about the keyboard of a laptop, and about a button for the volume that has no letters.
    const KEYBOARD: &str = "N: Name=\"AT Translated Set 2 keyboard\"\nH: Handlers=sysrq kbd event3 leds\nB: KEY=402000000 3803078f800d001 feffffdfffefffff fffffffffffffffe\n\n";
    const BUTTON: &str = "N: Name=\"Power Button\"\nH: Handlers=kbd event0\nB: KEY=10000000000000 0\n\n";

    #[test]
    fn a_new_one_waits_and_one_from_before_does_not() {
        let r = pc("waits");
        r.write("/proc/bus/input/devices", KEYBOARD).unwrap();
        let stick = plug(&r, "1-2", [8, 6, 80]);
        let fake = plug(&r, "1-3", [3, 1, 1]);
        assert!(!stick.keyboard && fake.keyboard);
        assert!(may_start(&r, &stick, false).is_some() && may_start(&r, &stick, true).is_none());
        assert!(may_start(&r, &fake, true).is_none(), "a second keyboard is just what a bad stick pretends to be");
        start(&r, &stick).unwrap();
        assert_eq!(r.read(&format!("{DEVICES}/1-2/authorized")).unwrap(), "1");
        assert!(may_start(&r, &stick, true).is_some(), "it only slept");
        r.write(&format!("{DEVICES}/1-2/serial"), "4C53-0001 \n1234:00ab 1-2\n").unwrap();
        let other = device(&r, "1-2").unwrap();
        assert_eq!(other.serial, "4C530001123400ab12", "nothing in it can look like a line of its own");
        assert!(may_start(&r, &other, true).is_none(), "another one of the same make in the same socket");
        set(&r, false).unwrap();
        assert!(may_start(&r, &fake, true).is_some() && !is_on(&r));
        set(&r, true).unwrap();
        set(&r, true).unwrap();
        assert!(may_start(&r, &fake, true).is_none() && is_on(&r));
        std::fs::remove_dir_all(&r.0).unwrap();
    }

    #[test]
    fn nobody_is_locked_out_without_a_keyboard() {
        let r = pc("only");
        r.write("/proc/bus/input/devices", BUTTON).unwrap();
        let new = plug(&r, "1-3", [3, 1, 1]);
        assert_eq!(may_start(&r, &new, true), Some("it is the only keyboard"));
        assert!(may_start(&r, &plug(&r, "1-4", [3, 1, 2]), true).is_none(), "a mouse can wait");
        r.write("/proc/bus/input/devices", &format!("{BUTTON}{KEYBOARD}")).unwrap();
        assert!(may_start(&r, &new, true).is_none());
        std::fs::remove_dir_all(&r.0).unwrap();
    }

    #[test]
    fn it_is_let_in_when_somebody_comes_back() {
        let r = pc("back");
        let stick = plug(&r, "1-2", [8, 6, 80]);
        let (asked, each) = (std::cell::Cell::new(0), std::time::Duration::from_millis(1));
        let folder = r.at(&format!("{DEVICES}/1-2"));
        let locked = || {
            asked.set(asked.get() + 1);
            asked.get() < 5
        };
        wait(&r, &folder, &stick, locked, each).unwrap();
        assert_eq!((asked.get(), r.read(&format!("{DEVICES}/1-2/authorized")).unwrap().as_str()), (5, "1"));
        // Pulled out while it waits.
        let other = plug(&r, "1-5", [8, 6, 80]);
        std::fs::remove_dir_all(r.at(&format!("{DEVICES}/1-5"))).unwrap();
        wait(&r, &r.at(&format!("{DEVICES}/1-5")), &other, || true, each).unwrap();
        std::fs::remove_dir_all(&r.0).unwrap();
    }

    #[test]
    fn only_names_of_devices_are_taken() {
        for bad in ["", "../x", "usb1", "1-2/../../x", "1 2", "a-b"] {
            assert!(device(&Root::default(), bad).is_err(), "{bad}");
        }
        assert!(is_name("1-2.4") && !has_keyboard(&[9, 4, 0]) && !has_keyboard(&[0, 0, 0, 0]));
    }
}
