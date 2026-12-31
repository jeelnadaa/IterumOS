// SPDX-License-Identifier: GPL-3.0-or-later
//! Getting a newer system.
//!
//! A channel is a file in the IterumOS repository. It names a date, and the
//! packages of that date were tested together. `pacman` checks the signature of
//! every one of them, as always.

use serde::{Deserialize, Serialize};

use crate::system::{Done, Root, run, show};

const PLACE: &str = "https://raw.githubusercontent.com/jeelnadaa/IterumOS/main/channels";
const SETTINGS: &str = "/etc/iterum/updates.json";
const MIRRORS: &str = "/etc/pacman.d/mirrorlist";
const STATE: &str = "/var/lib/iterum/updates.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// stable, fast, dev or arch.
    pub channel: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { channel: "stable".into() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    /// A date such as 2026/12/29.
    pub snapshot: String,
    #[serde(default)]
    pub iterum: Option<Release>,
    #[serde(default)]
    pub notes: String,
}

/// A version of IterumOS itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub sha256: String,
}

/// What an update would change.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct News {
    pub checked: u64,
    /// Name, version now, version then.
    pub packages: Vec<(String, String, String)>,
    pub flatpaks: Vec<String>,
    pub notes: String,
}

pub const CHANNELS: [(&str, &str); 4] = [
    ("stable", "Tested, about every two weeks. For most people."),
    ("fast", "Tested by programs only, daily."),
    ("dev", "Straight away. For people who work on IterumOS."),
    ("arch", "Directly from the Arch mirrors, as in Arch Linux."),
];

pub fn settings(root: &Root) -> Settings {
    root.read(SETTINGS).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn choose_channel(root: &Root, name: &str) -> Done {
    if !CHANNELS.iter().any(|(n, _)| *n == name) {
        return Err(format!("There is no channel \"{name}\". There are: {}.", CHANNELS.map(|(n, _)| n).join(", ")));
    }
    root.write(SETTINGS, &(serde_json::to_string_pretty(&Settings { channel: name.into() }).map_err(|e| e.to_string())? + "\n"))
}

fn is_date(t: &str) -> bool {
    let p: Vec<&str> = t.split('/').collect();
    p.len() == 3 && p[0].len() == 4 && p[1].len() == 2 && p[2].len() == 2 && t.bytes().all(|b| b.is_ascii_digit() || b == b'/')
}

fn read_channel(text: &str) -> Done<Channel> {
    let c: Channel = serde_json::from_str(text).map_err(|e| format!("The list of updates can't be read: {e}"))?;
    // It ends up in the settings of pacman, so it has to be exactly a date.
    if !is_date(&c.snapshot) {
        return Err("The list of updates has no valid date.".into());
    }
    if let Some(r) = &c.iterum
        && (!r.url.starts_with("https://") || r.sha256.len() != 64 || !r.sha256.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("The list of updates names a version of IterumOS that can't be checked.".into());
    }
    Ok(c)
}

fn mirrors(date: &str) -> String {
    format!(
        "# Written by iter: the packages of {date}, which were tested together.\n\
         # The channel is chosen with: iter channel\n\
         # CacheServer is only a faster source for the same signed files.\n\
         CacheServer = https://fastly.mirror.pkgbuild.com/$repo/os/$arch\n\
         CacheServer = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n\
         Server = https://archive.archlinux.org/repos/{date}/$repo/os/$arch\n"
    )
}

const ARCH: &str = "# Written by iter: directly from Arch.\nServer = https://fastly.mirror.pkgbuild.com/$repo/os/$arch\nServer = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n";

fn date_now(root: &Root) -> String {
    root.read(MIRRORS)
        .and_then(|t| {
            t.lines()
                .find_map(|l| Some(l.strip_prefix("Server = https://archive.archlinux.org/repos/")?.split("/$repo").next()?.to_string()))
        })
        .unwrap_or_default()
}

fn download(url: &str) -> Done<String> {
    run("curl", &["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--max-time", "30", "--retry", "3", url])
        .map_err(|_| "The list of updates can't be reached. Is this PC online?".into())
}

fn fetch(root: &Root) -> Done<Option<Channel>> {
    let s = settings(root);
    if s.channel == "arch" {
        return Ok(None);
    }
    read_channel(&download(&format!("{PLACE}/{}.json", s.channel))?).map(Some)
}

/// Points pacman to the date of the channel. Never to an older one, which would mix versions.
fn follow(root: &Root, c: Option<&Channel>) -> Done {
    let new = match c {
        Some(c) if c.snapshot.as_str() >= date_now(root).as_str() => mirrors(&c.snapshot),
        Some(_) => return Ok(()),
        None => ARCH.into(),
    };
    if root.read(MIRRORS).as_deref() == Some(&new) { Ok(()) } else { root.write(MIRRORS, &new) }
}

/// Looks for updates without installing anything. Needs to be root.
pub fn check(root: &Root) -> Done<News> {
    let c = fetch(root)?;
    // A list of its own, so an unfinished update can't mix with installing something.
    let lists = root.at("/var/lib/iterum/check");
    std::fs::create_dir_all(&lists).map_err(|e| e.to_string())?;
    let local = lists.join("local");
    if !local.exists() {
        #[cfg(unix)]
        std::os::unix::fs::symlink("/var/lib/pacman/local", &local).map_err(|e| e.to_string())?;
    }
    follow(root, c.as_ref())?;
    let path = lists.to_string_lossy().into_owned();
    run("pacman", &["--sync", "--refresh", "--dbpath", &path, "--logfile", "/dev/null"])?;
    // "Nothing to do" is an error for pacman.
    let text = run("pacman", &["--query", "--upgrades", "--dbpath", &path]).unwrap_or_default();
    let mut news = News {
        checked: now(),
        packages: upgrades(&text),
        flatpaks: vec![],
        notes: c.as_ref().map(|c| c.notes.clone()).unwrap_or_default(),
    };
    if let Some(r) = c.and_then(|c| c.iterum) {
        let have = run("pacman", &["--query", "iterum"]).unwrap_or_default();
        let have = have.split_whitespace().nth(1).unwrap_or("").to_string();
        if run("vercmp", &[&r.version, &have]).is_ok_and(|t| t.trim() == "1") {
            news.packages.push(("iterum".into(), have, r.version));
        }
    }
    if crate::packages::has_flatpak() {
        // Also the names and pictures for the Store. Without Flathub everything else still works.
        if crate::packages::prepare_flathub().is_ok() {
            let _ = run("flatpak", &["update", "--appstream", "--noninteractive"]);
        }
        news.flatpaks = run("flatpak", &["remote-ls", "--updates", "--app", "--columns=name"])
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(Into::into)
            .collect();
    }
    root.write(STATE, &serde_json::to_string(&news).map_err(|e| e.to_string())?)?;
    Ok(news)
}

/// What the last look found. Anyone may ask this.
pub fn known(root: &Root) -> News {
    root.read(STATE).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Reads `pacman -Qu`: "bash 5.3-1 -> 5.3-2".
fn upgrades(text: &str) -> Vec<(String, String, String)> {
    text.lines()
        .filter(|l| !l.contains("[ignored]"))
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            matches!(w.as_slice(), [_, _, "->", _]).then(|| (w[0].into(), w[1].into(), w[3].into()))
        })
        .collect()
}

/// Whether the change is only complete after a restart.
pub fn wants_restart(names: &[&str]) -> bool {
    names.iter().any(|n| {
        matches!(
            *n,
            "linux" | "systemd" | "glibc" | "mesa" | "iterum" | "dbus" | "dbus-broker" | "linux-firmware" | "nvidia-open" | "nvidia-utils"
        )
    })
}

/// Updates everything. The snapshot is made by the hook of pacman, so no way around it exists.
pub fn update(root: &Root, ask: bool) -> Done<bool> {
    let c = fetch(root)?;
    follow(root, c.as_ref())?;
    let before = run("pacman", &["--query"])?;
    // Signatures of new packagers first, or nothing they signed could be checked.
    let quiet: &[&str] = if ask { &[] } else { &["--noconfirm"] };
    show("pacman", &[&["--sync", "--refresh", "--needed", "archlinux-keyring"], quiet].concat())?;
    show("pacman", &[&["--sync", "--sysupgrade"], quiet].concat())?;
    if let Some(r) = c.and_then(|c| c.iterum) {
        own(root, &r, quiet)?;
    }
    crate::custom::after_update(root)?;
    if crate::packages::has_flatpak() {
        // A sandboxed program that can't be updated is no reason to stop.
        let _ = show("flatpak", &["update", "--noninteractive"]);
    }
    let after = run("pacman", &["--query"])?;
    let changed: Vec<&str> =
        after.lines().filter(|l| !before.lines().any(|b| b == *l)).filter_map(|l| l.split_whitespace().next()).collect();
    root.write(STATE, &serde_json::to_string(&News { checked: now(), ..News::default() }).map_err(|e| e.to_string())?)?;
    Ok(wants_restart(&changed))
}

/// The newest version of IterumOS itself, if it is the one whose checksum the channel names.
fn own(root: &Root, r: &Release, quiet: &[&str]) -> Done {
    let have = run("pacman", &["--query", "iterum"]).unwrap_or_default();
    let have = have.split_whitespace().nth(1).unwrap_or("").to_string();
    if run("vercmp", &[&r.version, &have]).is_ok_and(|t| t.trim() != "1") {
        return Ok(());
    }
    let to = root.at("/var/cache/iterum");
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    let file = to.join(format!(
        "iterum-{}-x86_64.pkg.tar.zst",
        r.version.chars().filter(|c| c.is_ascii_alphanumeric() || ".-_".contains(*c)).collect::<String>()
    ));
    let path = file.to_string_lossy().into_owned();
    run("curl", &["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--retry", "3", "--output", &path, &r.url])?;
    let sum = run("sha256sum", &[&path])?;
    if sum.split_whitespace().next() != Some(&r.sha256.to_lowercase()) {
        let _ = std::fs::remove_file(&file);
        return Err("The new version of IterumOS isn't the one that was tested, so it was thrown away.".into());
    }
    show("pacman", &[&["--upgrade", &path], quiet].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_can_only_name_a_date_and_a_checked_version() {
        assert_eq!(read_channel(r#"{"snapshot":"2026/12/29"}"#).unwrap().snapshot, "2026/12/29");
        for bad in [
            r#"{"snapshot":"2026/12/29/$repo\nServer = http://evil"}"#,
            r#"{"snapshot":"last"}"#,
            r#"{"snapshot":"../../../a"}"#,
            "{}",
            "nonsense",
            r#"{"snapshot":"2026/12/29","iterum":{"version":"1","url":"http://x","sha256":"0000000000000000000000000000000000000000000000000000000000000000"}}"#,
            r#"{"snapshot":"2026/12/29","iterum":{"version":"1","url":"https://x","sha256":"short"}}"#,
        ] {
            assert!(read_channel(bad).is_err(), "{bad}");
        }
        for f in ["stable", "fast", "dev"] {
            let text = std::fs::read_to_string(format!("{}/../../channels/{f}.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
            read_channel(&text).unwrap_or_else(|e| panic!("channels/{f}.json: {e}"));
        }
    }

    #[test]
    fn never_back_to_an_older_date() {
        let p = std::env::temp_dir().join(format!("iter-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        let r = Root(p.clone());
        let c = |d: &str| Channel { snapshot: d.into(), iterum: None, notes: String::new() };
        follow(&r, Some(&c("2026/12/29"))).unwrap();
        assert_eq!(date_now(&r), "2026/12/29");
        follow(&r, Some(&c("2026/12/01"))).unwrap();
        assert_eq!(date_now(&r), "2026/12/29");
        follow(&r, Some(&c("2027/01/12"))).unwrap();
        assert_eq!(date_now(&r), "2027/01/12");
        follow(&r, None).unwrap();
        assert_eq!(date_now(&r), "");
        assert!(choose_channel(&r, "beta").is_err());
        choose_channel(&r, "fast").unwrap();
        assert_eq!(settings(&r).channel, "fast");
        std::fs::remove_dir_all(&p).unwrap();
    }

    #[test]
    fn reads_what_would_change() {
        let u = upgrades("bash 5.3-1 -> 5.3-2\nfoo 1 -> 2 [ignored]\nrubbish\n");
        assert_eq!(u, [("bash".into(), "5.3-1".into(), "5.3-2".into())]);
        assert!(wants_restart(&["bash", "linux"]) && !wants_restart(&["bash", "firefox"]));
    }
}
