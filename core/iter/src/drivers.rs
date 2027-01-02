// SPDX-License-Identifier: GPL-3.0-or-later
//! What is built into this PC, which driver each part uses, and whether there is a better one (SPEC section 11).
//!
//! Almost every driver is in the kernel and needs nobody's help. The exception is NVIDIA: its own driver is
//! needed for games, and is too large and not free enough for the install image, so it is offered here.

use std::path::Path;

use serde::Serialize;

use crate::system::{Done, Root, run, show};

const OPTIONS: &str = "/etc/modprobe.d/iterum-nvidia.conf";
const SLEEPS: &str = "/etc/udev/rules.d/80-iterum-nvidia.rules";
const NVIDIA: &str = "0x10de";
/// `nvidia-utils` comes with the first.
const PACKAGES: [&str; 2] = ["nvidia-open", "libva-nvidia-driver"];

/// NVIDIA's last driver for the GTX 900 and 10 series. Arch has it only as a recipe, so it is built here, from exactly this
/// state of it. Whoever moves it on has to build and start it first.
const OLDER: (&str, &str) = ("https://aur.archlinux.org/nvidia-580xx-utils.git", "444a1747c95f22195d5932f9a7515cfbe3e84671");
/// What the recipe makes and is wanted. Its part for the kernel is made on this PC, and again with each new kernel.
const OLDER_PACKAGES: [&str; 2] = ["nvidia-580xx-utils", "nvidia-580xx-dkms"];
const OLDER_NEEDS: [&str; 4] = ["base-devel", "dkms", "linux-headers", "libva-nvidia-driver"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Graphics,
    Network,
    Sound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Advice {
    /// It works as well as it can.
    Fine,
    /// NVIDIA's own driver is faster.
    Better,
    /// NVIDIA's own driver is faster, and it is the last one for this card. It is built on this PC.
    Older,
    /// NVIDIA doesn't make drivers for this card any more.
    Old,
    /// Nothing drives it.
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Device {
    pub kind: Kind,
    pub name: String,
    /// The part of the kernel that drives it, empty when nothing does.
    pub driver: String,
    pub advice: Advice,
}

fn text(p: &Path) -> String {
    std::fs::read_to_string(p).map(|t| t.trim().to_lowercase()).unwrap_or_default()
}

/// Everything on the main bus that people would miss.
pub fn all(root: &Root) -> Vec<Device> {
    let mut slots: Vec<_> =
        std::fs::read_dir(root.at("/sys/bus/pci/devices")).map(|d| d.flatten().map(|f| f.path()).collect()).unwrap_or_default();
    slots.sort();
    let names = root.read("/usr/share/hwdata/pci.ids").unwrap_or_default();
    slots
        .iter()
        .filter_map(|p| {
            let class = text(&p.join("class"));
            let kind = match class.get(2..6)? {
                "0300" | "0302" | "0380" => Kind::Graphics,
                "0200" | "0280" => Kind::Network,
                "0401" | "0403" => Kind::Sound,
                _ => return None,
            };
            let (maker, model) = (text(&p.join("vendor")), text(&p.join("device")));
            let driver = std::fs::read_link(p.join("driver")).ok().and_then(|d| Some(d.file_name()?.to_string_lossy().into_owned()));
            let driver = driver.unwrap_or_default();
            let advice = advice(kind, &maker, &model, &driver);
            Some(Device { kind, name: name(&names, &maker, &model), driver, advice })
        })
        .collect()
}

fn advice(kind: Kind, maker: &str, model: &str, driver: &str) -> Advice {
    if kind == Kind::Graphics && maker == NVIDIA && driver != "nvidia" {
        let number = u32::from_str_radix(model.trim_start_matches("0x"), 16).unwrap_or(0);
        // The numbers rise with each generation. Those from the GTX 16 and RTX 20 on have the small processor
        // that NVIDIA's open kernel driver needs, and everything older was dropped from the current driver.
        // The 580 driver still has those from the GTX 750 and 900 on, up to the GTX 10 and the Titan V.
        return match number {
            0x1e00.. => Advice::Better,
            0x1340.. => Advice::Older,
            _ => Advice::Old,
        };
    }
    if driver.is_empty() { Advice::Missing } else { Advice::Fine }
}

/// The name from the list every Linux has: makers at the start of a line, their devices behind one tab.
fn name(list: &str, maker: &str, model: &str) -> String {
    let (maker, model) = (maker.trim_start_matches("0x"), model.trim_start_matches("0x"));
    let mut lines = list.lines().skip_while(|l| !(l.starts_with(maker) && l[maker.len()..].starts_with("  ")));
    let Some(brand) = lines.next().map(|l| l[maker.len()..].trim()) else { return format!("{maker}:{model}") };
    // "NVIDIA Corporation" is a long word for a list.
    let brand = ["Corporation", "Technologies", "Semiconductor", "Communications"].iter().fold(brand.to_string(), |b, w| b.replace(w, ""));
    let brand = brand.split([',', '[']).next().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    let device = lines.take_while(|l| l.starts_with('\t') || l.starts_with('#')).find_map(|l| {
        l.strip_prefix('\t').filter(|l| l.starts_with(model) && l[model.len()..].starts_with("  ")).map(|l| l[model.len()..].trim())
    });
    // "GA104 [Geforce RTX 3070 Ti Laptop GPU]": what is written on the box is in the brackets.
    let device = device.map(|d| d.split_once('[').map_or(d, |(_, n)| n.trim_end_matches(']')));
    format!("{brand} {}", device.unwrap_or(model))
}

/// Whether there is something to install.
pub fn wanted(all: &[Device]) -> bool {
    all.iter().any(|d| matches!(d.advice, Advice::Better | Advice::Older))
}

/// The settings that belong to the driver, as a file and its text.
fn settings(all: &[Device]) -> Vec<(&'static str, String)> {
    // Beside another card, as in most laptops, it sleeps until a program wants it. Else it empties the battery.
    if all.iter().filter(|d| d.kind == Kind::Graphics).count() < 2 {
        return vec![];
    }
    vec![
        (OPTIONS, "# Written by: iter drivers install\noptions nvidia NVreg_DynamicPowerManagement=0x02\n".into()),
        (
            SLEEPS,
            "# Written by: iter drivers install\nACTION==\"add|bind\", SUBSYSTEM==\"pci\", ATTR{vendor}==\"0x10de\", ATTR{class}==\"0x03[0-9]*\", TEST==\"power/control\", ATTR{power/control}=\"auto\"\n".into(),
        ),
    ]
}

/// Installs NVIDIA's driver. The one from the kernel is kept, and used again after [`remove`].
pub fn install(root: &Root, ask: bool) -> Done {
    crate::system::stay_on();
    let all = all(root);
    if !wanted(&all) {
        return Err(if all.iter().any(|d| d.advice == Advice::Old) {
            "NVIDIA doesn't make drivers for this card any more. The one that is in use is the best there is.".into()
        } else {
            "Every part of this PC has the right driver already.".into()
        });
    }
    crate::system::package_lists()?;
    // With one of each, the newer one decides. Both drivers can't be there at once.
    if all.iter().any(|d| d.advice == Advice::Better) {
        pacman("--sync", &PACKAGES, ask)?;
    } else {
        install_older(ask)?;
    }
    for (file, text) in settings(&all) {
        root.write(file, &text)?;
    }
    start_files()
}

fn pacman(what: &str, names: &[&str], ask: bool) -> Done {
    let mut args = vec![what];
    if what == "--sync" {
        args.push("--needed");
    }
    if !ask {
        args.push("--noconfirm");
    }
    args.extend(names);
    show("pacman", &args)
}

fn install_older(ask: bool) -> Done {
    pacman("--sync", &OLDER_NEEDS, ask)?;
    let files = older_packages()?;
    let files: Vec<&str> = files.iter().filter_map(|f| f.to_str()).collect();
    pacman("--upgrade", &files, ask)?;
    // The part for the kernel is made while it is installed, and a mistake there is only a line among many.
    let made = run("dkms", &["status"]).unwrap_or_default();
    if !made.lines().any(|l| l.starts_with("nvidia/580") && l.contains("installed")) {
        let _ = pacman("--remove", &OLDER_PACKAGES, false);
        return Err(
            "The driver doesn't fit the kernel of this PC, so it was taken out again. An update of IterumOS brings one that does.".into()
        );
    }
    Ok(())
}

/// Builds the packages of the older driver. Also by itself, for a test.
pub fn older_packages() -> Done<Vec<std::path::PathBuf>> {
    let all = crate::custom::build_fixed(OLDER.0, OLDER.1)?;
    let wanted: Vec<_> = all
        .into_iter()
        .filter(|f| f.file_name().is_some_and(|n| OLDER_PACKAGES.iter().any(|p| n.to_string_lossy().starts_with(&format!("{p}-580")))))
        .collect();
    if wanted.len() == OLDER_PACKAGES.len() { Ok(wanted) } else { Err("The build didn't give both packages.".into()) }
}

/// Back to the driver of the kernel.
pub fn remove(root: &Root, ask: bool) -> Done {
    crate::system::stay_on();
    let there = |n: &str| run("pacman", &["--query", n]).is_ok();
    let names: Vec<&str> = if there(PACKAGES[0]) {
        PACKAGES.to_vec()
    } else if there(OLDER_PACKAGES[1]) {
        [OLDER_PACKAGES[1], OLDER_PACKAGES[0], PACKAGES[1]].into_iter().filter(|n| there(n)).collect()
    } else {
        return Err("NVIDIA's driver isn't installed.".into());
    };
    let mut args = vec!["--recursive"];
    args.extend(names);
    pacman("--remove", &args, ask)?;
    for file in [OPTIONS, SLEEPS] {
        let _ = std::fs::remove_file(root.at(file));
    }
    start_files()
}

/// The files the PC starts from say which driver isn't to be used. With the old ones, the driver of the
/// kernel would take the card first, and NVIDIA's couldn't start.
fn start_files() -> Done {
    show("mkinitcpio", &["--preset", "linux"])
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "# a list\n1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\t73df  Navi 22 [Radeon RX 6700]\n10de  NVIDIA Corporation\n\t24a0  GA104 [Geforce RTX 3070 Ti Laptop GPU]\n\t\t1043 16dd  a subsystem\n\t13c0  GM204 [GeForce GTX 980]\n8086  Intel Corporation\n\t46a3  Alder Lake-P GT1 [UHD Graphics]\n\t51f0  Alder Lake-P PCH CNVi WiFi\n";

    #[cfg(unix)]
    fn pc(name: &str, devices: &[(&str, &str, &str, &str, &str)]) -> Root {
        let r = Root(std::env::temp_dir().join(format!("iter-drivers-{name}-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&r.0);
        for (slot, class, maker, model, driver) in devices {
            let d = format!("/sys/bus/pci/devices/{slot}");
            for (f, t) in [("class", class), ("vendor", maker), ("device", model)] {
                r.write(&format!("{d}/{f}"), &format!("{t}\n")).unwrap();
            }
            if !driver.is_empty() {
                std::os::unix::fs::symlink(format!("../../../../bus/pci/drivers/{driver}"), r.at(&format!("{d}/driver"))).unwrap();
            }
        }
        r.write("/usr/share/hwdata/pci.ids", LIST).unwrap();
        r
    }

    #[cfg(unix)]
    #[test]
    fn a_laptop_with_two_cards_gets_the_better_driver() {
        let r = pc(
            "laptop",
            &[
                ("0000:00:02.0", "0x030000", "0x8086", "0x46a3", "i915"),
                ("0000:00:14.3", "0x028000", "0x8086", "0x51f0", "iwlwifi"),
                ("0000:01:00.0", "0x030000", "0x10de", "0x24a0", "nouveau"),
                ("0000:00:1f.4", "0x0c0500", "0x8086", "0x51a3", ""),
            ],
        );
        let all = all(&r);
        let got: Vec<_> = all.iter().map(|d| (d.name.as_str(), d.driver.as_str(), d.advice)).collect();
        assert_eq!(
            got,
            [
                ("Intel UHD Graphics", "i915", Advice::Fine),
                ("Intel Alder Lake-P PCH CNVi WiFi", "iwlwifi", Advice::Fine),
                ("NVIDIA Geforce RTX 3070 Ti Laptop GPU", "nouveau", Advice::Better),
            ]
        );
        assert!(wanted(&all));
        let s = settings(&all);
        assert_eq!(s.len(), 2, "the second card may sleep");
        assert!(s[0].1.contains("NVreg_DynamicPowerManagement=0x02") && s[1].1.contains("power/control"));
        std::fs::remove_dir_all(&r.0).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn with_its_driver_nothing_is_wanted() {
        let r = pc(
            "desktop",
            &[("0000:01:00.0", "0x030000", "0x10de", "0x24a0", "nvidia"), ("0000:03:00.0", "0x020000", "0x10ec", "0x8168", "")],
        );
        let all = all(&r);
        assert_eq!((all[0].advice, all[1].advice), (Advice::Fine, Advice::Missing));
        assert_eq!(all[1].name, "10ec:8168", "a device nobody knows has its number");
        assert!(!wanted(&all) && settings(&all).is_empty());
        assert!(install(&r, false).unwrap_err().contains("right driver already"));
        std::fs::remove_dir_all(&r.0).unwrap();
    }

    #[test]
    fn only_cards_nvidia_still_cares_for() {
        let a = |model| advice(Kind::Graphics, NVIDIA, model, "nouveau");
        // GTX 980, GTX 1080, Titan V, then RTX 2080, GTX 1660 and RTX 5090.
        assert!(["0x13c0", "0x1380", "0x1b80", "0x1d81"].map(a).iter().all(|x| *x == Advice::Older));
        // GTX 780 and GT 710.
        assert!(["0x1004", "0x128b"].map(a).iter().all(|x| *x == Advice::Old));
        assert!(["0x1e87", "0x2184", "0x2b85"].map(a).iter().all(|x| *x == Advice::Better));
        assert_eq!(advice(Kind::Graphics, "0x1002", "0x73df", "amdgpu"), Advice::Fine);
        assert_eq!(advice(Kind::Sound, NVIDIA, "0x228b", "snd_hda_intel"), Advice::Fine, "its sound part is no graphics card");
    }

    #[test]
    fn names_from_the_list() {
        assert_eq!(name(LIST, "0x1002", "0x73df"), "Advanced Micro Devices Radeon RX 6700");
        assert_eq!(name(LIST, "0x10de", "0xffff"), "NVIDIA ffff");
        assert_eq!(name(LIST, "0x10de", "0x1043"), "NVIDIA 1043", "a subsystem is no device");
        assert_eq!(name("", "0x10de", "0x24a0"), "10de:24a0");
    }
}
