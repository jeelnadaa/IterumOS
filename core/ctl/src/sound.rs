// SPDX-License-Identifier: GPL-3.0-or-later
//! Speakers, microphones and what uses them, as commands.

use iterum_system::sound::{self, Device, Sound, Way};

type Result = std::result::Result<(), String>;

fn percent(t: &str) -> std::result::Result<u32, String> {
    t.trim_end_matches('%').parse().map_err(|_| format!("\"{t}\" isn't a volume. Use a number from 0 to {}.", sound::LOUDEST))
}

fn on_off(t: &str) -> std::result::Result<Option<bool>, String> {
    match t {
        "on" => Ok(Some(true)),
        "off" => Ok(Some(false)),
        "toggle" => Ok(None),
        _ => Err(format!("\"{t}\" should be on, off or toggle.")),
    }
}

/// A device of either kind. Outputs first, because they are meant more often.
fn any<'a>(s: &'a Sound, what: &str) -> std::result::Result<&'a Device, String> {
    let out = s.find(Way::Output, what);
    if out.is_err()
        && let Ok(d) = s.find(Way::Input, what)
    {
        Ok(d)
    } else {
        out
    }
}

/// `None` when there is no such command.
pub fn run(args: &[&str], as_json: bool) -> Option<Result> {
    let read = Sound::read;
    Some(match args {
        [] => read().and_then(|s| if as_json { crate::system::show(&s) } else { list(&s) }),
        [way @ ("output" | "input"), name] => {
            let way = if *way == "output" { Way::Output } else { Way::Input };
            read().and_then(|s| s.find(way, name)?.choose())
        }
        ["volume", name, v] => percent(v).and_then(|v| any(&read()?, name)?.set_volume(v)),
        ["mute", name, v] => on_off(v).and_then(|v| any(&read()?, name)?.mute(v)),
        ["balance", name, v] => {
            v.parse().map_err(|_| format!("\"{v}\" isn't a number from -100 to 100.")).and_then(|v| any(&read()?, name)?.set_balance(v))
        }
        ["port", name, port] => read().and_then(|s| any(&s, name)?.set_port(port)),
        ["test", name] => read().and_then(|s| s.find(Way::Output, name)?.test()),
        ["together", "off"] => sound::together(&[]),
        ["together", names @ ..] if names.len() > 1 => read().and_then(|s| {
            let all: std::result::Result<Vec<_>, _> = names.iter().map(|n| s.find(Way::Output, n)).collect();
            sound::together(&all?)
        }),
        ["noise", "off"] => sound::clean(None),
        ["noise", "on"] => read().and_then(|s| {
            let m = s.of(Way::Input).find(|d| d.standard && !sound::is_clean(d));
            m.map_or_else(
                || if s.of(Way::Input).any(sound::is_clean) { Ok(()) } else { Err("There is no microphone.".into()) },
                |m| sound::clean(Some(m)),
            )
        }),
        ["noise", "on", name] => read().and_then(|s| sound::clean(Some(s.find(Way::Input, name)?))),
        ["program", id, what, v] => program(id, what, v)?,
        _ => return None,
    })
}

fn program(id: &str, what: &str, v: &str) -> Option<Result> {
    if !matches!(what, "device" | "volume" | "mute") {
        return None;
    }
    let work = || {
        let s = Sound::read()?;
        let p = s.stream(id.parse().map_err(|_| format!("\"{id}\" isn't a number. See: iterumctl sound"))?)?;
        match what {
            "device" if v == "standard" => p.send(None),
            "device" => p.send(Some(s.find(p.way, v)?)),
            "volume" => p.set_volume(percent(v)?),
            _ => p.mute(on_off(v)?),
        }
    };
    Some(work())
}

fn list(s: &Sound) -> Result {
    for (way, title) in [(Way::Output, "Speakers and headphones"), (Way::Input, "Microphones")] {
        println!("{title}");
        for (i, d) in s.of(way).enumerate() {
            let mark = if d.standard { '*' } else { ' ' };
            println!("{mark} {:>2}  {:>4} %{}  {}", i + 1, d.volume, if d.muted { " off" } else { "    " }, d.label);
            for p in d.ports.iter().filter(|_| d.ports.len() > 1) {
                println!(
                    "{:16}{} {}{}",
                    "",
                    if p.name == d.port { '>' } else { ' ' },
                    p.name,
                    if p.plugged { "" } else { " (nothing plugged in)" }
                );
            }
        }
    }
    if !s.streams.is_empty() {
        println!("Programs");
        for p in &s.streams {
            let to = s.devices.iter().find(|d| d.name == p.device && d.way == p.way).map_or("", |d| d.label.as_str());
            let way = if p.way == Way::Output { "plays on" } else { "records from" };
            println!(
                "  {:>5}  {:>4} %{}  {} {way} {to}{}",
                p.id,
                p.volume,
                if p.muted { " off" } else { "    " },
                p.program,
                if p.own_device { " (own device)" } else { "" }
            );
        }
    }
    println!("\n* is the standard device. Change it with: iterumctl sound output NAME");
    Ok(())
}
