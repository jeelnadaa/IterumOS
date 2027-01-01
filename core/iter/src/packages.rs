// SPDX-License-Identifier: GPL-3.0-or-later
//! Programs from the Arch packages and from Flathub.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::system::{Done, as_root, run, show};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    /// Tested by Arch and by us. Has the same rights as the user.
    Arch,
    /// Runs in a sandbox.
    Flathub,
    /// Built on this PC with changes.
    Own,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Package {
    /// The name to install it with.
    pub id: String,
    pub name: String,
    pub version: String,
    pub about: String,
    pub source: Option<Source>,
    pub installed: bool,
}

/// Reads `pacman -Ss`: a line with the name, then a line with what it is.
fn arch_list(text: &str) -> Vec<Package> {
    let mut all = Vec::new();
    let mut lines = text.lines();
    while let Some(head) = lines.next() {
        let about = lines.next().unwrap_or("").trim().to_string();
        let mut w = head.split_whitespace();
        let (Some(place), Some(version)) = (w.next(), w.next()) else { continue };
        let Some((repository, name)) = place.split_once('/') else { continue };
        all.push(Package {
            id: name.into(),
            name: name.into(),
            version: version.into(),
            about,
            source: Some(if repository == "iterum-own" { Source::Own } else { Source::Arch }),
            installed: head.contains("[installed"),
        });
    }
    all
}

/// Reads `flatpak search --columns=application,name,version,description`.
fn flat_list(text: &str, installed: &[String]) -> Vec<Package> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            // An id has dots. "No matches found" doesn't.
            let id = f.first().filter(|i| i.matches('.').count() >= 2)?;
            Some(Package {
                id: (*id).into(),
                name: f.get(1)?.to_string(),
                version: f.get(2).unwrap_or(&"").to_string(),
                about: f.get(3).unwrap_or(&"").to_string(),
                source: Some(Source::Flathub),
                installed: installed.iter().any(|i| i == id),
            })
        })
        .collect()
}

pub fn has_flatpak() -> bool {
    std::path::Path::new("/usr/bin/flatpak").exists()
}

fn flat_installed() -> Vec<String> {
    if !has_flatpak() {
        return vec![];
    }
    run("flatpak", &["list", "--app", "--columns=application"])
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| l.contains('.'))
        .collect()
}

pub fn search(words: &[&str]) -> Vec<Package> {
    let mut args = vec!["--sync", "--search"];
    args.extend(words);
    // pacman reports "nothing found" as an error.
    let mut all = arch_list(&run("pacman", &args).unwrap_or_default());
    if has_flatpak() {
        let text = run("flatpak", &["search", "--columns=application,name,version,description", &words.join(" ")]).unwrap_or_default();
        all.extend(flat_list(&text, &flat_installed()));
    }
    let wanted = words.join(" ").to_lowercase();
    // The exact name first, then names that start with it. The rest keeps its order.
    all.sort_by_key(|p| {
        let n = p.name.to_lowercase();
        if n == wanted {
            0
        } else if n.starts_with(&wanted) {
            1
        } else if n.contains(&wanted) {
            2
        } else {
            3
        }
    });
    all
}

/// The names of everything on this PC, also of what came along with something else.
pub fn present() -> HashSet<String> {
    let mut all: HashSet<String> =
        run("pacman", &["--query", "--quiet"]).unwrap_or_default().lines().map(|l| l.trim().to_string()).collect();
    all.extend(flat_installed());
    all
}

/// What the user installed, not what came along with it.
pub fn installed() -> Vec<Package> {
    let own: Vec<String> = crate::custom::names();
    let mut all: Vec<Package> = run("pacman", &["--query", "--explicit"])
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let (n, v) = l.split_once(' ')?;
            Some(Package {
                id: n.into(),
                name: n.into(),
                version: v.into(),
                about: String::new(),
                source: Some(if own.iter().any(|o| o == n) { Source::Own } else { Source::Arch }),
                installed: true,
            })
        })
        .collect();
    if has_flatpak() {
        let text = run("flatpak", &["list", "--app", "--columns=application,name,version,description"]).unwrap_or_default();
        all.extend(flat_list(&text, &flat_installed()));
    }
    all
}

/// Splits names into Arch packages and Flatpaks. A Flatpak name looks like `org.mozilla.firefox`.
fn split<'a>(names: &[&'a str]) -> (Vec<&'a str>, Vec<&'a str>) {
    names.iter().partition(|n| n.matches('.').count() < 2 || n.contains('/'))
}

fn check_names(names: &[&str]) -> Done {
    // A name that starts with "-" would be an option for pacman.
    match names.iter().find(|n| n.is_empty() || n.starts_with('-') || !n.chars().all(|c| c.is_ascii_alphanumeric() || "@._+-/".contains(c)))
    {
        Some(n) => Err(format!("\"{n}\" can't be the name of a package.")),
        None => Ok(()),
    }
}

pub fn install(names: &[&str], ask: bool) -> Done {
    check_names(names)?;
    crate::system::stay_on();
    let (arch, flat) = split(names);
    if !arch.is_empty() {
        crate::system::package_lists()?;
        let mut args = vec!["--sync", "--needed"];
        if !ask {
            args.push("--noconfirm");
        }
        args.extend(arch);
        as_root("pacman", &args)?;
    }
    if !flat.is_empty() {
        prepare_flathub()?;
        let mut args = vec!["install", "--or-update", "flathub"];
        if !ask {
            args.push("--noninteractive");
        }
        args.extend(flat);
        show("flatpak", &args)?;
    }
    Ok(())
}

pub fn prepare_flathub() -> Done {
    if !has_flatpak() {
        return Err("Flatpak isn't installed. Add it with: iter install flatpak".into());
    }
    as_root("flatpak", &["remote-add", "--if-not-exists", "flathub", "https://dl.flathub.org/repo/flathub.flatpakrepo"])
}

pub fn remove(names: &[&str], ask: bool) -> Done {
    crate::system::stay_on();
    check_names(names)?;
    let needed = ["iterum", "linux", "systemd", "pacman", "glibc", "bash", "base"];
    if let Some(n) = names.iter().find(|n| needed.contains(n)) {
        return Err(format!("Without {n} this PC wouldn't start or work any more, so it stays."));
    }
    let (arch, flat) = split(names);
    if !arch.is_empty() {
        // Also what was only there because of it, but never something the user installed.
        let mut args = vec!["--remove", "--recursive"];
        if !ask {
            args.push("--noconfirm");
        }
        args.extend(arch);
        as_root("pacman", &args)?;
    }
    if !flat.is_empty() {
        let mut args = vec!["uninstall"];
        if !ask {
            args.push("--noninteractive");
        }
        args.extend(flat);
        show("flatpak", &args)?;
    }
    Ok(())
}

/// The facts about one package, in the order they are read.
pub fn about(name: &str) -> Done<Vec<(String, String)>> {
    check_names(&[name])?;
    if name.matches('.').count() >= 2 {
        let t = run("flatpak", &["remote-info", "flathub", name]).or_else(|_| run("flatpak", &["info", name]))?;
        return Ok(facts(&t));
    }
    let t = run("pacman", &["--query", "--info", name]).or_else(|_| run("pacman", &["--sync", "--info", name]))?;
    Ok(facts(&t))
}

fn facts(text: &str) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = Vec::new();
    for l in text.lines() {
        match l.split_once(':') {
            Some((k, v)) if !l.starts_with("                  ") => all.push((k.trim().into(), v.trim().into())),
            // Goes on from the line before.
            _ => {
                if let Some(last) = all.last_mut().filter(|_| !l.trim().is_empty()) {
                    last.1 += &format!(" {}", l.trim());
                }
            }
        }
    }
    all.retain(|(k, v)| !k.is_empty() && !v.is_empty());
    all
}

/// The rights a Flatpak asks for, in words.
pub fn rights(id: &str) -> Vec<String> {
    let text = run("flatpak", &["info", "--show-permissions", id])
        .or_else(|_| run("flatpak", &["remote-info", "--show-metadata", "flathub", id]))
        .unwrap_or_default();
    read_rights(&text)
}

fn read_rights(text: &str) -> Vec<String> {
    let mut all: BTreeMap<u8, String> = BTreeMap::new();
    let mut add = |n, t: &str| {
        all.insert(n, t.into());
    };
    for l in text.lines() {
        let Some((key, value)) = l.split_once('=') else { continue };
        for v in value.split(';').filter(|v| !v.is_empty() && !v.starts_with('!')) {
            match (key.trim(), v) {
                ("shared", "network") => add(1, "Uses the internet"),
                ("devices", "all") => add(2, "Uses cameras, game controllers and other devices"),
                ("sockets", "pulseaudio") => add(5, "Plays and records sound"),
                ("sockets", "x11") => add(3, "Can see what other old (X11) programs do"),
                ("sockets", "session-bus" | "system-bus") => add(4, "Controls other programs"),
                ("filesystems", f) => match f.split(':').next().unwrap_or("") {
                    "host" | "host-os" => {
                        add(0, if f.ends_with(":ro") { "Reads all your files" } else { "Reads and changes all your files" })
                    }
                    "home" => add(0, if f.ends_with(":ro") { "Reads all your own files" } else { "Reads and changes all your own files" }),
                    f if f.starts_with("xdg-") && !f.starts_with("xdg-run") && !f.starts_with("xdg-config") => {
                        add(6, "Uses some of your folders, such as Downloads or Music")
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }
    all.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_pacman_and_flatpak_say() {
        let a = arch_list(
            "extra/firefox 146.0-1 [installed: 145.0-1]\n    Fast, Private & Safe Web Browser\niterum-own/foo 1-1.1\n    Mine\nbroken\n",
        );
        assert_eq!((a.len(), a[0].id.as_str(), a[0].installed, a[1].source), (2, "firefox", true, Some(Source::Own)));
        assert_eq!(a[0].about, "Fast, Private & Safe Web Browser");
        let f = flat_list("org.gimp.GIMP\tGIMP\t3.0\tEdit images\nNo matches found\n", &["org.gimp.GIMP".into()]);
        assert_eq!((f.len(), f[0].name.as_str(), f[0].installed), (1, "GIMP", true));
        let i = facts(
            "Name            : bash\nDepends On      : glibc  readline\n                  ncurses\nURL             : https://x.org\nEmpty :\n",
        );
        assert_eq!(i[1], ("Depends On".into(), "glibc  readline ncurses".into()));
        assert_eq!((i[2].1.as_str(), i.len()), ("https://x.org", 3));
    }

    #[test]
    fn names() {
        assert_eq!(split(&["gimp", "org.gimp.GIMP", "extra/gtk4.0.x"]), (vec!["gimp", "extra/gtk4.0.x"], vec!["org.gimp.GIMP"]));
        for bad in ["--overwrite=*", "", "a b", "a;rm", "$(x)"] {
            assert!(check_names(&[bad]).is_err(), "{bad}");
        }
        assert!(check_names(&["gtk4", "lib32-x", "c++utilities", "org.gimp.GIMP", "extra/gimp"]).is_ok());
        assert!(remove(&["linux"], false).unwrap_err().contains("stays"));
    }

    #[test]
    fn rights_in_words() {
        let r = read_rights(
            "[Context]\nshared=network;ipc;\nsockets=x11;wayland;pulseaudio;\ndevices=dri;\nfilesystems=xdg-download;home:ro;xdg-run/pipewire-0;\n",
        );
        assert_eq!(
            r,
            [
                "Reads all your own files",
                "Uses the internet",
                "Can see what other old (X11) programs do",
                "Plays and records sound",
                "Uses some of your folders, such as Downloads or Music"
            ]
        );
        assert!(read_rights("[Context]\nshared=!network;\nfilesystems=!home;\n").is_empty());
    }
}
