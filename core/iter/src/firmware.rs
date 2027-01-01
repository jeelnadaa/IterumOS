// SPDX-License-Identifier: GPL-3.0-or-later
//! New firmware for the PC and what is connected to it, where the maker takes part (SPEC section 11).
//! `fwupd` checks the signature of every file and writes it, often while the PC starts the next time.

use serde::{Deserialize, Serialize};

use crate::system::{Done, show};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct News {
    pub device: String,
    pub now: String,
    pub new: String,
    /// What the maker says about it.
    pub about: String,
}

#[derive(Deserialize)]
struct Answer {
    #[serde(rename = "Devices", default)]
    devices: Vec<Device>,
}

#[derive(Deserialize)]
struct Device {
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "Version", default)]
    version: String,
    #[serde(rename = "Releases", default)]
    releases: Vec<Release>,
}

#[derive(Deserialize)]
struct Release {
    #[serde(rename = "Version", default)]
    version: String,
    #[serde(rename = "Summary", default)]
    summary: String,
}

fn parse(text: &str) -> Vec<News> {
    let all: Answer = serde_json::from_str(text).unwrap_or(Answer { devices: vec![] });
    all.devices
        .into_iter()
        .filter_map(|d| {
            // The newest stands first.
            let r = d.releases.into_iter().next()?;
            Some(News { device: d.name, now: d.version, new: r.version, about: r.summary })
        })
        .collect()
}

/// What could be renewed. Nothing on a PC whose maker doesn't take part.
pub fn check() -> Done<Vec<News>> {
    let ask =
        |args: &[&str]| std::process::Command::new("fwupdmgr").args(args).env("LC_ALL", "C").stdin(std::process::Stdio::null()).output();
    // Gets the list of today. Without the network the one from before is used.
    let _ = ask(&["refresh", "--json"]);
    let out = ask(&["get-updates", "--json"]).map_err(|_| "fwupd isn't installed. Get it with: iter install fwupd")?;
    // "Nothing to do" is an error for it.
    Ok(parse(&String::from_utf8_lossy(&out.stdout)))
}

pub fn update(ask: bool) -> Done {
    crate::system::stay_on();
    if check()?.is_empty() {
        return Err("There is no newer firmware for this PC.".into());
    }
    // It never restarts by itself: something may still be open.
    let mut args = vec!["update", "--no-reboot-check"];
    if !ask {
        args.push("--assume-yes");
    }
    show("fwupdmgr", &args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_fwupd_says() {
        let all = parse(
            r#"{"Devices":[{"Name":"System Firmware","Version":"1.10","Releases":[{"Version":"1.12","Summary":"BIOS"},{"Version":"1.11"}]},{"Name":"Mouse","Version":"3"}]}"#,
        );
        assert_eq!(all, [News { device: "System Firmware".into(), now: "1.10".into(), new: "1.12".into(), about: "BIOS".into() }]);
        assert!(parse("{\"Error\":{\"Message\":\"No updates\"}}").is_empty() && parse("").is_empty());
    }
}
