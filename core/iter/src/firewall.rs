// SPDX-License-Identifier: GPL-3.0-or-later
//! The firewall: nothing from outside gets in, unless the user opens a door for it (SPEC section 10).
//!
//! It is a table of its own for the kernel, so it never gets in the way of others, such as those of
//! containers. What the PC itself asks for is always answered.

use std::fmt::Write as _;
use std::io::Write as _;
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::system::{Done, Root, run};

const SERVICE: &str = "iterum-firewall.service";
const OPEN: &str = "/etc/iterum/firewall";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Tcp,
    Udp,
}

/// A door: one port or several beside each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Door {
    pub kind: Kind,
    pub from: u16,
    pub to: u16,
}

/// First and last port of one door.
pub type Ports = (Kind, u16, u16);

/// What people know by name.
pub const KNOWN: [(&str, &str, &[Ports]); 9] = [
    ("ssh", "Log in from another PC", &[(Kind::Tcp, 22, 22)]),
    ("web", "A web server on this PC", &[(Kind::Tcp, 80, 80), (Kind::Tcp, 443, 443)]),
    ("files", "Shared folders for other PCs", &[(Kind::Tcp, 445, 445)]),
    ("find-me", "Windows finds the shared folders", &[(Kind::Udp, 3702, 3702), (Kind::Tcp, 5357, 5357)]),
    ("printers", "Shared printers for other PCs", &[(Kind::Tcp, 631, 631)]),
    ("screen", "Seeing and using this PC from another one", &[(Kind::Tcp, 5900, 5900)]),
    ("phone", "KDE Connect: files and messages with a phone", &[(Kind::Tcp, 1714, 1764), (Kind::Udp, 1714, 1764)]),
    ("send", "LocalSend: files to devices nearby", &[(Kind::Tcp, 53317, 53317), (Kind::Udp, 53317, 53317)]),
    ("steam", "Steam: games between PCs at home", &[(Kind::Tcp, 27036, 27037), (Kind::Udp, 27031, 27036)]),
];

impl std::fmt::Display for Door {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = if self.kind == Kind::Tcp { "tcp" } else { "udp" };
        if self.from == self.to { write!(f, "{}/{kind}", self.from) } else { write!(f, "{}-{}/{kind}", self.from, self.to) }
    }
}

/// `22/tcp`, `1714-1764/udp`, `8080` for both kinds, or a name from [`KNOWN`].
pub fn doors(text: &str) -> Done<Vec<Door>> {
    let text = text.trim().to_lowercase();
    if let Some((_, _, d)) = KNOWN.iter().find(|k| k.0 == text) {
        return Ok(d.iter().map(|(kind, from, to)| Door { kind: *kind, from: *from, to: *to }).collect());
    }
    let bad = || format!("\"{text}\" isn't a port such as 22/tcp or 5000-5010/udp, and none of: {}", KNOWN.map(|k| k.0).join(", "));
    let (ports, kinds) = match text.split_once('/') {
        Some((p, "tcp")) => (p, vec![Kind::Tcp]),
        Some((p, "udp")) => (p, vec![Kind::Udp]),
        Some(_) => return Err(bad()),
        None => (text.as_str(), vec![Kind::Tcp, Kind::Udp]),
    };
    let (from, to) = ports.split_once('-').unwrap_or((ports, ports));
    let port = |p: &str| p.trim().parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(bad);
    let (from, to) = (port(from)?, port(to)?);
    if from > to {
        return Err(bad());
    }
    Ok(kinds.into_iter().map(|kind| Door { kind, from, to }).collect())
}

/// The doors that are open now. Lines that aren't understood are left out, which keeps them closed.
pub fn open(root: &Root) -> Vec<Door> {
    let text = root.read(OPEN).unwrap_or_default();
    let mut all: Vec<Door> =
        text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(|l| doors(l).ok()).flatten().collect();
    all.sort();
    all.dedup();
    all
}

fn write(root: &Root, all: &[Door]) -> Done {
    let mut text = String::from("# Doors of the firewall, one in each line. Change them with: iter firewall allow | forbid\n");
    for d in all {
        let _ = writeln!(text, "{d}");
    }
    root.write(OPEN, &text)
}

/// The whole table, in the words of nftables. It takes the place of the one before in one step, so the
/// PC is never open in between.
pub fn table(open: &[Door]) -> String {
    let list = |k: Kind| {
        open.iter()
            .filter(|d| d.kind == k)
            .map(|d| if d.from == d.to { d.from.to_string() } else { format!("{}-{}", d.from, d.to) })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut doors = String::new();
    for (kind, word) in [(Kind::Tcp, "tcp"), (Kind::Udp, "udp")] {
        let l = list(kind);
        if !l.is_empty() {
            let _ = writeln!(doors, "        {word} dport {{ {l} }} accept");
        }
    }
    // Those who use the hotspot of this PC ask it for an address and for names. Nothing listens there otherwise.
    format!(
        "table inet iterum\ndelete table inet iterum\ntable inet iterum {{\n    chain input {{\n        type filter hook input priority filter; policy drop;\n\
         \x20       ct state established,related accept\n        ct state invalid drop\n        iif lo accept\n\
         \x20       ip protocol icmp icmp type {{ echo-request, destination-unreachable, time-exceeded, parameter-problem }} limit rate 20/second accept\n\
         \x20       ip6 nexthdr ipv6-icmp icmpv6 type {{ echo-request, destination-unreachable, packet-too-big, time-exceeded, parameter-problem, nd-router-advert, nd-neighbor-solicit, nd-neighbor-advert, mld-listener-query }} limit rate 50/second accept\n\
         \x20       udp sport 67 udp dport 68 accept\n        ip6 saddr fe80::/10 udp sport 547 udp dport 546 accept\n\
         \x20       ip daddr 224.0.0.251 udp dport 5353 accept\n        ip6 daddr ff02::fb udp dport 5353 accept\n\
         \x20       iifname \"wl*\" udp dport 53 accept\n        iifname \"wl*\" tcp dport 53 accept\n        iifname \"wl*\" udp dport 67 accept\n{doors}    }}\n}}\n"
    )
}

/// Gives the table to the kernel. Called when the PC starts and after each change.
pub fn load(root: &Root) -> Done {
    let mut c =
        Command::new("nft").args(["--file", "-"]).stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("nft: {e}"))?;
    if let Some(mut i) = c.stdin.take() {
        i.write_all(table(&open(root)).as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = c.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

/// Whether it is on, as the system says.
pub fn is_on() -> bool {
    run("systemctl", &["is-active", SERVICE]).is_ok()
}

pub fn switch(on: bool) -> Done {
    run("systemctl", &[if on { "enable" } else { "disable" }, "--now", SERVICE]).map(|_| ())
}

fn again() -> Done {
    if is_on() { run("systemctl", &["reload", SERVICE]).map(|_| ()) } else { Ok(()) }
}

pub fn allow(root: &Root, what: &[&str]) -> Done {
    let mut all = open(root);
    for w in what {
        all.extend(doors(w)?);
    }
    all.sort();
    all.dedup();
    write(root, &all)?;
    again()
}

pub fn forbid(root: &Root, what: &[&str]) -> Done {
    let mut all = open(root);
    for w in what {
        let gone = doors(w)?;
        if !all.iter().any(|d| gone.contains(d)) {
            return Err(format!("{w} isn't open. See: iter firewall"));
        }
        all.retain(|d| !gone.contains(d));
    }
    write(root, &all)?;
    again()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doors_are_understood() {
        let d = |t: &str| doors(t).map(|d| d.iter().map(ToString::to_string).collect::<Vec<_>>());
        assert_eq!(d("22/tcp").unwrap(), ["22/tcp"]);
        assert_eq!(d(" 5000-5010/UDP ").unwrap(), ["5000-5010/udp"]);
        assert_eq!(d("8080").unwrap(), ["8080/tcp", "8080/udp"]);
        assert_eq!(d("ssh").unwrap(), ["22/tcp"]);
        for bad in ["", "0", "70000", "22/icmp", "9-3", "22; accept", "22/tcp }", "all", "-1", "1-"] {
            assert!(d(bad).is_err(), "{bad:?}");
        }
        for (name, ..) in KNOWN {
            assert!(!doors(name).unwrap().is_empty());
        }
    }

    #[test]
    fn closed_unless_opened() {
        let t = table(&[]);
        assert!(t.contains("policy drop;") && !t.contains("dport {"));
        let t = table(&[doors("ssh").unwrap(), doors("phone").unwrap()].concat());
        assert!(t.contains("tcp dport { 22, 1714-1764 } accept") && t.contains("udp dport { 1714-1764 } accept"), "{t}");
        assert!(t.starts_with("table inet iterum\ndelete table inet iterum\n"), "never open in between");
    }

    #[test]
    fn the_list_is_kept_and_nonsense_in_it_opens_nothing() {
        let r = Root(std::env::temp_dir().join(format!("iter-firewall-{}", std::process::id())));
        assert!(open(&r).is_empty());
        write(&r, &doors("8080").unwrap()).unwrap();
        assert_eq!(open(&r).len(), 2);
        r.write(OPEN, "# x\n22/tcp\nanything } accept\n22/tcp\n").unwrap();
        assert_eq!(open(&r).iter().map(ToString::to_string).collect::<Vec<_>>(), ["22/tcp"]);
        std::fs::remove_dir_all(r.0).unwrap();
    }
}
