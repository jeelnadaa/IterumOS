// SPDX-License-Identifier: GPL-3.0-or-later
//! The network of this PC, through NetworkManager: Wi-Fi, a hotspot, VPNs, name servers and metered connections.

use std::io::Write;
use std::process::{Command, Stdio};

use serde::Serialize;

type Done<T = ()> = Result<T, String>;

/// The name NetworkManager keeps our hotspot under. The one people see is the name of the PC.
const HOTSPOT: &str = "Iterum Hotspot";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Network {
    pub running: bool,
    /// `None` without a Wi-Fi device.
    pub wifi: Option<bool>,
    /// The connection the internet comes from, by the name NetworkManager has for it.
    pub name: String,
    pub wireless: bool,
    pub wired: bool,
    /// It shows an address of its own to this network.
    pub hidden: bool,
    /// Downloads wait, because each one costs.
    pub metered: bool,
    /// Name servers of the user's own. Empty for those of the network.
    pub dns: Vec<String>,
    pub vpns: Vec<Vpn>,
    pub hotspot: Option<Hotspot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Vpn {
    pub name: String,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hotspot {
    pub name: String,
    pub password: String,
}

/// One line of `nmcli -t`, where `\:` is a colon inside a name.
pub fn fields(line: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut c = line.chars();
    while let Some(x) = c.next() {
        match x {
            '\\' => all.last_mut().map_or((), |l| l.extend(c.next())),
            ':' => all.push(String::new()),
            x => all.last_mut().map_or((), |l| l.push(x)),
        }
    }
    all
}

/// Runs `nmcli`. Anything secret goes in through standard input: the list of programs, with their arguments, can
/// be read by every user of this PC.
fn nmcli(args: &[&str], secret: Option<&str>) -> Done<String> {
    let mut c = Command::new("nmcli");
    c.env("LC_ALL", "C").args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    c.stdin(if secret.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = c.spawn().map_err(|_| "NetworkManager isn't installed.")?;
    if let (Some(s), Some(mut i)) = (secret, child.stdin.take()) {
        let _ = writeln!(i, "{s}");
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string());
    }
    let e = String::from_utf8_lossy(&out.stderr).trim().trim_start_matches("Error: ").to_string();
    Err(if e.to_lowercase().contains("secrets") { "The password isn't right.".into() } else { e })
}

fn ask(args: &[&str]) -> String {
    nmcli(args, None).unwrap_or_default()
}

pub fn read() -> Network {
    let Ok(devices) = nmcli(&["-t", "-f", "TYPE,STATE,CONNECTION", "device"], None) else { return Network::default() };
    let devices: Vec<Vec<String>> = devices.lines().map(fields).filter(|f| f.len() == 3).collect();
    let on = |kind: &str| devices.iter().find(|d| d[0] == kind && d[1] == "connected" && d[2] != HOTSPOT);
    let (wired, wireless) = (on("ethernet"), on("wifi"));
    let mut n = Network { running: true, wired: wired.is_some(), wireless: wired.is_none() && wireless.is_some(), ..Network::default() };
    if devices.iter().any(|d| d[0] == "wifi") {
        n.wifi = Some(ask(&["-t", "radio", "wifi"]) == "enabled");
    }
    if let Some(d) = wired.or(wireless) {
        n.name.clone_from(&d[2]);
        let get = |what| ask(&["-g", what, "connection", "show", "id", &n.name]);
        n.dns = get("ipv4.dns").split([',', ' ', '|']).filter(|s| !s.is_empty()).map(String::from).collect();
        n.metered = get("connection.metered") == "yes";
        n.hidden = n.wireless && ["random", "stable"].contains(&get("802-11-wireless.cloned-mac-address").as_str());
    }
    for f in ask(&["-t", "-f", "NAME,TYPE,ACTIVE", "connection", "show"]).lines().map(fields).filter(|f| f.len() == 3) {
        if f[1] == "vpn" || f[1] == "wireguard" {
            n.vpns.push(Vpn { name: f[0].clone(), on: f[2] == "yes" });
        } else if f[0] == HOTSPOT && f[2] == "yes" {
            let secret = ["-s", "-g", "802-11-wireless.ssid,802-11-wireless-security.psk", "connection", "show", "id", HOTSPOT];
            let all = ask(&secret);
            let mut l = all.lines();
            n.hotspot = Some(Hotspot { name: l.next().unwrap_or_default().into(), password: l.next().unwrap_or_default().into() });
        }
    }
    n
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Wifi {
    pub name: String,
    /// 0 to 100.
    pub strength: u32,
    pub locked: bool,
    pub active: bool,
}

/// The Wi-Fi card that is free, when another one serves our hotspot. Joining with that one would close it.
fn free_card() -> Option<String> {
    let all = ask(&["-t", "-f", "DEVICE,TYPE,CONNECTION", "device"]);
    let cards: Vec<Vec<String>> = all.lines().map(fields).filter(|f| f.len() == 3 && f[1] == "wifi").collect();
    let serves = cards.iter().any(|c| c[2] == HOTSPOT);
    cards.into_iter().find(|c| c[2] != HOTSPOT).map(|c| c[0].clone()).filter(|_| serves)
}

fn parse_wifi(line: &str) -> Option<Wifi> {
    let f = fields(line);
    let [active, strength, security, name] = f.as_slice() else { return None };
    (!name.is_empty()).then(|| Wifi {
        name: name.clone(),
        strength: strength.parse().unwrap_or(0),
        locked: !security.is_empty() && security != "--",
        active: active == "*",
    })
}

/// The Wi-Fi networks around, the one in use first, then the strongest.
pub fn scan() -> Vec<Wifi> {
    let mut all: Vec<Wifi> = Vec::new();
    let mut args = vec!["-t", "-f", "IN-USE,SIGNAL,SECURITY,SSID", "device", "wifi", "list", "--rescan", "auto"];
    // The card of our own hotspot only sees itself.
    let card = free_card();
    if let Some(c) = &card {
        args.extend(["ifname", c]);
    }
    let list = ask(&args);
    for w in list.lines().filter_map(parse_wifi) {
        // One network often has several transmitters.
        match all.iter_mut().find(|a| a.name == w.name) {
            Some(a) => {
                a.strength = a.strength.max(w.strength);
                a.active |= w.active;
            }
            None => all.push(w),
        }
    }
    all.sort_by_key(|w| (!w.active, std::cmp::Reverse(w.strength)));
    all
}

/// Joins a network. `hidden` is for one that doesn't tell its name.
pub fn join(name: &str, password: &str, hidden: bool) -> Done {
    let mut args = vec!["--wait", "25", "--ask", "device", "wifi", "connect", name];
    if hidden {
        args.extend(["hidden", "yes"]);
    }
    let card = free_card();
    if let Some(c) = &card {
        args.extend(["ifname", c]);
    }
    let known = || ask(&["-t", "-f", "NAME", "connection", "show"]).lines().any(|l| fields(l)[0] == name);
    let before = known();
    nmcli(&args, Some(password)).map(drop).map_err(|e| {
        // It would be tried again and again with what was just wrong.
        if !before && known() {
            let _ = nmcli(&["connection", "delete", "id", name], None);
        }
        // With a wrong password most networks just don't answer, and NetworkManager only says that time is up.
        if e.contains("Timeout") && !password.is_empty() { "The password isn't right, or the network is too far away.".into() } else { e }
    })
}

pub fn leave(name: &str) -> Done {
    nmcli(&["connection", "down", "id", name], None).map(drop)
}

pub fn forget(name: &str) -> Done {
    nmcli(&["connection", "delete", "id", name], None).map(drop)
}

pub fn set_wifi(on: bool) -> Done {
    nmcli(&["radio", "wifi", if on { "on" } else { "off" }], None).map(drop)
}

/// The connection that settings belong to when nobody names one.
fn current() -> Done<String> {
    let n = read();
    if n.name.is_empty() { Err("This PC isn't connected to a network.".into()) } else { Ok(n.name) }
}

fn change(settings: &[&str], at_once: bool) -> Done {
    let name = current()?;
    nmcli(&[&["connection", "modify", "id", &name], settings].concat(), None)?;
    if at_once {
        nmcli(&["--wait", "25", "connection", "up", "id", &name], None)?;
    }
    Ok(())
}

/// Shows this network an address of its own, from the next connection on.
pub fn hide(on: bool) -> Done {
    change(&["802-11-wireless.cloned-mac-address", if on { "stable" } else { "permanent" }], false)
}

pub fn set_metered(on: bool) -> Done {
    change(&["connection.metered", if on { "yes" } else { "no" }], false)
}

/// Name servers people know by name. Each has a second one for when the first is away.
pub const SERVERS: [(&str, &str); 3] =
    [("cloudflare", "1.1.1.1 1.0.0.1"), ("quad9", "9.9.9.9 149.112.112.112"), ("google", "8.8.8.8 8.8.4.4")];

/// `auto` for those of the network, one of the names above, or addresses.
pub fn set_dns(words: &[&str]) -> Done {
    let text = match words {
        ["auto"] => String::new(),
        [one] if SERVERS.iter().any(|s| s.0 == *one) => SERVERS.iter().find(|s| s.0 == *one).map(|s| s.1.to_string()).unwrap_or_default(),
        all => {
            for a in all {
                a.parse::<std::net::IpAddr>().map_err(|_| format!("\"{a}\" isn't an address, such as 9.9.9.9."))?;
            }
            all.join(" ")
        }
    };
    let of = |six: bool| text.split(' ').filter(|a| a.contains(':') == six).collect::<Vec<_>>().join(" ");
    let ignore = if text.is_empty() { "no" } else { "yes" };
    change(&["ipv4.dns", &of(false), "ipv4.ignore-auto-dns", ignore, "ipv6.dns", &of(true), "ipv6.ignore-auto-dns", ignore], true)
}

pub fn set_vpn(name: &str, on: bool) -> Done {
    nmcli(&["connection", if on { "up" } else { "down" }, "id", name], None).map(drop)
}

/// Takes over a file of a provider: OpenVPN's end with `.ovpn`, WireGuard's with `.conf`.
pub fn add_vpn(file: &std::path::Path) -> Done {
    let kind = if file.extension().is_some_and(|e| e == "ovpn") { "openvpn" } else { "wireguard" };
    nmcli(&["connection", "import", "type", kind, "file", &file.to_string_lossy()], None).map(drop)
}

/// The black and white squares of a code that a phone reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub size: usize,
    pub black: Vec<bool>,
}

impl Code {
    fn of(text: &str) -> Done<Self> {
        let q = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).map_err(|_| "That is too long for a code.")?;
        let size = q.size();
        let black = (0..size * size).map(|i| q.get_module(i % size, i / size)).collect();
        Ok(Self { size: size.unsigned_abs() as usize, black })
    }

    fn at(&self, x: usize, y: usize) -> bool {
        x < self.size && y < self.size && self.black[y * self.size + x]
    }

    /// For a terminal, two rows in each line, with the white edge that phones need.
    pub fn to_text(&self) -> String {
        const EDGE: usize = 2;
        let mut out = String::new();
        for y in (0..self.size + 2 * EDGE).step_by(2) {
            for x in 0..self.size + 2 * EDGE {
                let black = |y: usize| x >= EDGE && y >= EDGE && self.at(x - EDGE, y - EDGE);
                // Drawn light on dark, because most terminals are dark.
                out.push(match (black(y), black(y + 1)) {
                    (true, true) => ' ',
                    (true, false) => '▄',
                    (false, true) => '▀',
                    (false, false) => '█',
                });
            }
            out.push('\n');
        }
        out
    }
}

/// What phones understand as a Wi-Fi network. Some signs mean something in it.
fn wifi_text(name: &str, password: &str) -> String {
    let safe = |t: &str| t.chars().flat_map(|c| if "\\;,:\"".contains(c) { vec!['\\', c] } else { vec![c] }).collect::<String>();
    if password.is_empty() {
        format!("WIFI:T:nopass;S:{};;", safe(name))
    } else {
        format!("WIFI:T:WPA;S:{};P:{};;", safe(name), safe(password))
    }
}

/// A code with name and password of a Wi-Fi network, for a guest's phone. Without a name it is the hotspot of
/// this PC, or the network in use.
pub fn share(name: Option<&str>) -> Done<Code> {
    let n = read();
    if let (None, Some(h)) = (name, &n.hotspot) {
        return Code::of(&wifi_text(&h.name, &h.password));
    }
    let id = match name {
        Some(n) => n,
        None if n.wireless => &n.name,
        None => return Err("This PC isn't in a Wi-Fi network.".into()),
    };
    let all = nmcli(&["-s", "-g", "802-11-wireless.ssid,802-11-wireless-security.psk", "connection", "show", "id", id], None)?;
    let mut l = all.lines();
    let ssid = l.next().filter(|s| !s.is_empty()).ok_or_else(|| format!("\"{id}\" isn't a Wi-Fi network."))?;
    Code::of(&wifi_text(&fields(ssid).join(":"), &fields(l.next().unwrap_or_default()).join(":")))
}

/// Letters and digits that can't be taken for each other.
fn new_password() -> Done<String> {
    const SIGNS: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz23456789A";
    let mut raw = [0u8; 12];
    rustix::rand::getrandom(&mut raw, rustix::rand::GetRandomFlags::empty()).map_err(|e| e.to_string())?;
    Ok(raw.iter().map(|b| char::from(SIGNS[usize::from(*b) % SIGNS.len()])).collect())
}

/// Gives the network of this PC to others over Wi-Fi. The password stays the same from one time to the next.
pub fn set_hotspot(on: bool) -> Done<Option<Hotspot>> {
    if !on {
        nmcli(&["connection", "down", "id", HOTSPOT], None)?;
        return Ok(None);
    }
    if read().wifi.is_none() {
        return Err("This PC has no Wi-Fi to open a hotspot with.".into());
    }
    let there = ask(&["-t", "-f", "NAME", "connection", "show"]).lines().any(|l| fields(l)[0] == HOTSPOT);
    if !there {
        let host = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
        let name = if host.trim().is_empty() { "IterumOS" } else { host.trim() };
        nmcli(
            &[
                "connection",
                "add",
                "type",
                "wifi",
                "con-name",
                HOTSPOT,
                "autoconnect",
                "no",
                "ssid",
                name,
                "802-11-wireless.mode",
                "ap",
                "802-11-wireless-security.key-mgmt",
                "wpa-psk",
                "802-11-wireless-security.proto",
                "rsn",
                "802-11-wireless-security.pairwise",
                "ccmp",
                "ipv4.method",
                "shared",
                "ipv6.method",
                "ignore",
            ],
            None,
        )?;
        // Through standard input, for the reason above.
        let set = format!("set 802-11-wireless-security.psk {}\nsave persistent\nquit", new_password()?);
        nmcli(&["connection", "edit", "id", HOTSPOT], Some(&set))?;
    }
    nmcli(&["--wait", "25", "connection", "up", "id", HOTSPOT], None)?;
    Ok(read().hotspot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_with_colons() {
        assert_eq!(fields(r"wifi:connected:Café\: free"), ["wifi", "connected", "Café: free"]);
        assert_eq!(
            parse_wifi(r"*:82:WPA2:My \\ net").unwrap(),
            Wifi { name: r"My \ net".into(), strength: 82, locked: true, active: true }
        );
        assert!(parse_wifi(":40::").is_none(), "one that hides its name");
        assert!(!parse_wifi(" :40:--:Café").unwrap().locked);
    }

    #[test]
    fn networks_with_strange_names() {
        assert_eq!(parse_wifi("*:82:WPA2:Home"), Some(Wifi { name: "Home".into(), strength: 82, locked: true, active: true }));
        assert_eq!(parse_wifi(r" :40::Caf\: free\\open").unwrap().name, r"Caf: free\open");
        assert!(!parse_wifi(" :40::Open").unwrap().locked);
        assert_eq!(parse_wifi(" :40:WPA2:"), None, "hidden networks have no name");
        assert_eq!(parse_wifi("rubbish"), None);
    }

    #[test]
    fn names_with_colons_are_read() {
        assert_eq!(fields(r"wifi:connected:Caf\:e \\ 2"), ["wifi", "connected", r"Caf:e \ 2"]);
        assert_eq!(fields("wifi::"), ["wifi", "", ""]);
    }

    #[test]
    fn codes_for_phones() {
        assert_eq!(wifi_text("Café; free", r"a:b\c"), r"WIFI:T:WPA;S:Café\; free;P:a\:b\\c;;");
        assert_eq!(wifi_text("Open", ""), "WIFI:T:nopass;S:Open;;");
        let c = Code::of("WIFI:T:WPA;S:Home;P:12345678;;").unwrap();
        // 30 letters need the third size of these codes, which has 29 squares on a side.
        assert!(c.size == 29 && c.at(0, 0) && !c.at(1, 1) && c.at(3, 3), "the square in the corner");
        assert_eq!(c.to_text().lines().count(), 17);
    }

    #[test]
    fn passwords_of_the_hotspot() {
        let (a, b) = (new_password().unwrap(), new_password().unwrap());
        assert!(a.len() == 12 && a != b && !a.contains(['0', 'O', '1', 'l', 'i', 'o', 'I']), "{a}");
    }

    #[test]
    fn a_wrong_server_changes_nothing() {
        assert!(set_dns(&["9.9.9"]).unwrap_err().contains("isn't an address"));
    }
}
