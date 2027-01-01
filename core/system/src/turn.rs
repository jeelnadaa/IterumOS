// SPDX-License-Identifier: GPL-3.0-or-later
//! Switches the PC off, restarts it or lets it sleep, unless something is going on that must not be cut short, such as
//! an update. Programs tell systemd about that, and it is asked here with `busctl` before anything happens.

use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Serialize;

pub type Done<T = ()> = Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Off,
    Restart,
    Sleep,
}

/// Something that wants the PC to stay on, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Busy {
    pub who: String,
    pub why: String,
}

impl Turn {
    pub fn parse(t: &str) -> Option<Self> {
        Some(match t {
            "off" => Self::Off,
            "restart" => Self::Restart,
            "sleep" => Self::Sleep,
            _ => return None,
        })
    }

    fn word(self) -> &'static str {
        match self {
            Self::Off => "poweroff",
            Self::Restart => "reboot",
            Self::Sleep => "suspend",
        }
    }

    /// What it is called where programs say that they don't want it.
    fn held_as(self) -> &'static str {
        if self == Self::Sleep { "sleep" } else { "shutdown" }
    }
}

/// Who wants the PC to stay as it is. When nobody can be asked, nobody does.
pub fn busy(turn: Turn) -> Vec<Busy> {
    const AT: [&str; 4] = ["org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager", "ListInhibitors"];
    let out = Command::new("busctl").args(["--system", "--json=short", "call"]).args(AT).stdin(Stdio::null()).output();
    out.ok().filter(|o| o.status.success()).map(|o| read(&String::from_utf8_lossy(&o.stdout), turn)).unwrap_or_default()
}

/// `{"type":"a(ssssuu)","data":[[["shutdown:sleep","iter","why","block",0,42]]]}`
fn read(text: &str, turn: Turn) -> Vec<Busy> {
    let all: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let list = all["data"][0].as_array().cloned().unwrap_or_default();
    list.iter()
        .filter(|i| i[0].as_str().unwrap_or_default().split(':').any(|w| w == turn.held_as()))
        // "delay" only asks for a few seconds, which systemd gives by itself.
        .filter(|i| i[3].as_str().is_some_and(|m| m.starts_with("block")))
        .map(|i| Busy { who: i[1].as_str().unwrap_or_default().into(), why: i[2].as_str().unwrap_or_default().into() })
        .collect()
}

/// Does it. `anyway` also when something is going on.
pub fn now(turn: Turn, anyway: bool) -> Done {
    if !anyway && let Some(b) = busy(turn).first() {
        return Err(format!("{}: {}", b.who, b.why));
    }
    let mut c = Command::new("systemctl");
    if anyway {
        c.arg("--ignore-inhibitors");
    }
    let out = c.arg(turn.word()).stdin(Stdio::null()).output().map_err(|e| format!("systemctl: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&out.stderr).lines().next_back().unwrap_or("It didn't work.").trim().to_string())
}

/// Waits until nothing holds it up any more, and then does it.
pub fn when_done(turn: Turn) -> Done {
    while !busy(turn).is_empty() {
        std::thread::sleep(Duration::from_secs(1));
    }
    now(turn, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_really_wants_it_counts() {
        let t = r#"{"type":"a(ssssuu)","data":[[
            ["handle-power-key:handle-lid-switch","IterumOS","The desktop handles these","block",1000,5],
            ["shutdown:sleep","iter","Programs are being changed","block",0,42],
            ["sleep","NetworkManager","turns off networks","delay",0,7],
            ["sleep","Music","plays","block-weak",1000,9]]]}"#;
        let who = |turn| read(t, turn).into_iter().map(|b| b.who).collect::<Vec<_>>();
        assert_eq!(who(Turn::Off), ["iter"]);
        assert_eq!(who(Turn::Restart), ["iter"]);
        assert_eq!(who(Turn::Sleep), ["iter", "Music"]);
        assert!(read("", Turn::Off).is_empty() && read("{}", Turn::Off).is_empty());
    }
}
