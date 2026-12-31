// SPDX-License-Identifier: GPL-3.0-or-later
//! How fast the PC works, and how full its battery gets. UPower and power-profiles-daemon do the work.
//!
//! They are asked with `busctl`, which every system with systemd has.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Serialize;

pub type Done<T = ()> = Result<T, String>;

const PROFILES: [&str; 3] =
    ["org.freedesktop.UPower.PowerProfiles", "/org/freedesktop/UPower/PowerProfiles", "org.freedesktop.UPower.PowerProfiles"];
const DEVICE: &str = "org.freedesktop.UPower.Device";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Saver,
    Balanced,
    Fast,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::Saver, Self::Balanced, Self::Fast];

    fn word(self) -> &'static str {
        match self {
            Self::Saver => "power-saver",
            Self::Balanced => "balanced",
            Self::Fast => "performance",
        }
    }

    pub fn parse(t: &str) -> Option<Self> {
        match t {
            "saver" => Some(Self::Saver),
            "fast" => Some(Self::Fast),
            _ => Self::ALL.into_iter().find(|m| m.word() == t),
        }
    }
}

fn busctl(args: &[&str]) -> Done<String> {
    let out = Command::new("busctl")
        .arg("--system")
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("busctl: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(why.lines().next_back().unwrap_or("The power service doesn't answer.").trim().to_string())
}

/// `s "balanced"` or `b true` without the kind in front.
fn value(said: &str) -> &str {
    said.split_once(' ').map_or("", |(_, v)| v).trim_matches('"')
}

/// Nothing when this PC has only one speed.
pub fn mode() -> Option<Mode> {
    let [name, path, interface] = PROFILES;
    Mode::parse(value(&busctl(&["get-property", name, path, interface, "ActiveProfile"]).ok()?))
}

/// The speeds this PC has. Not every one can be made faster.
pub fn modes() -> Vec<Mode> {
    let [name, path, interface] = PROFILES;
    let said = busctl(&["get-property", name, path, interface, "Profiles"]).unwrap_or_default();
    Mode::ALL.into_iter().filter(|m| said.contains(&format!("\"{}\"", m.word()))).collect()
}

pub fn set_mode(m: Mode) -> Done {
    let [name, path, interface] = PROFILES;
    busctl(&["set-property", name, path, interface, "ActiveProfile", "s", m.word()]).map(drop)
}

/// The battery of the PC itself, not of a mouse.
pub fn battery() -> Option<PathBuf> {
    let root = std::env::var_os("ITERUM_ROOT").map_or_else(|| PathBuf::from("/"), PathBuf::from);
    let mut all: Vec<_> = std::fs::read_dir(root.join("sys/class/power_supply")).ok()?.flatten().map(|e| e.path()).collect();
    all.sort();
    let read = |p: &Path, n: &str| std::fs::read_to_string(p.join(n)).unwrap_or_default().trim().to_string();
    all.into_iter().find(|p| read(p, "type") == "Battery" && read(p, "scope") != "Device")
}

fn device() -> Option<String> {
    let b = battery()?;
    // Only some can stop charging early.
    if !b.join("charge_control_end_threshold").exists() {
        return None;
    }
    Some(format!("/org/freedesktop/UPower/devices/battery_{}", b.file_name()?.to_string_lossy()))
}

/// Whether charging stops at about 80 %, which makes a battery last for more years. Nothing when it can't.
pub fn limit() -> Option<bool> {
    let d = device()?;
    Some(value(&busctl(&["get-property", "org.freedesktop.UPower", &d, DEVICE, "ChargeThresholdEnabled"]).ok()?) == "true")
}

pub fn set_limit(on: bool) -> Done {
    let d = device().ok_or("The battery of this PC can't stop charging early.")?;
    busctl(&["call", "org.freedesktop.UPower", &d, DEVICE, "EnableChargeThreshold", "b", if on { "true" } else { "false" }]).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_busctl_says() {
        assert_eq!(value("s \"power-saver\""), "power-saver");
        assert_eq!(value("b true"), "true");
        assert_eq!(value(""), "");
        assert_eq!(Mode::parse("performance"), Some(Mode::Fast));
        assert_eq!(Mode::parse("saver"), Some(Mode::Saver));
        assert_eq!(Mode::parse("turbo"), None);
    }
}
