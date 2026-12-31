// SPDX-License-Identifier: GPL-3.0-or-later
//! What Task Manager shows, as commands.

use std::time::Duration;

use iterum_system::load::{self, Load, Sample};
use iterum_system::startup::Startup;

type Result = std::result::Result<(), String>;

pub fn show(value: &impl serde::Serialize) -> Result {
    println!("{}", serde_json::to_string_pretty(value).map_err(|e| e.to_string())?);
    Ok(())
}

fn measure() -> Load {
    let before = Sample::take();
    std::thread::sleep(Duration::from_millis(500));
    Sample::take().since(&before)
}

/// `None` when there is no such command.
pub fn run(command: &str, args: &[&str], as_json: bool) -> Option<Result> {
    let s = load::size;
    Some(match (command, args) {
        ("load", []) => {
            let l = measure();
            if as_json {
                return Some(show(&Load { processes: vec![], ..l }));
            }
            println!("Processor  {:.0} %", l.cpu);
            println!("Memory     {} of {}", s(l.memory.used), s(l.memory.total));
            println!("Disks      {}/s read, {}/s written", s(l.disk_read), s(l.disk_write));
            println!("Network    {}/s received, {}/s sent", s(l.received), s(l.sent));
            Ok(())
        }
        ("weather", place) => {
            use iterum_system::weather;
            let set: iterum_components::Weather = iterum_components::load().get();
            let asked = if place.is_empty() { set.place } else { place.join(" ") };
            if asked.trim().is_empty() {
                return Some(Err(
                    "Say where, such as: iterumctl weather Oslo\nTo have it on the bar: iterumctl set weather.place Oslo".into()
                ));
            }
            weather::find(&asked).and_then(|p| weather::read(&p)).and_then(|w| {
                if as_json {
                    return show(&w);
                }
                println!("{}: {}, {}", w.place, w.degrees(set.unit == iterum_components::Unit::Fahrenheit), w.words());
                Ok(())
            })
        }
        ("processes", []) => {
            let mut l = measure();
            l.processes.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.memory.cmp(&a.memory)));
            if as_json {
                return Some(show(&l.processes));
            }
            println!("{:>8} {:>6} {:>9}  NAME", "NUMBER", "CPU", "MEMORY");
            for p in &l.processes {
                println!("{:>8} {:>4.1} % {:>9}  {}", p.pid, p.cpu, s(p.memory), p.name);
            }
            Ok(())
        }
        ("end", [who, rest @ ..]) if matches!(rest, [] | ["--force"]) => end(who, !rest.is_empty()),
        ("startup", []) => {
            let all = Startup::of_this_user().list();
            if as_json {
                return Some(show(&all));
            }
            for e in all {
                println!("{:<4} {:<32} {}", if e.enabled { "on" } else { "off" }, e.id, e.name);
            }
            Ok(())
        }
        ("startup", [id, "on" | "off"]) => Startup::of_this_user().set(id, args[1] == "on"),
        _ => return None,
    })
}

#[cfg(unix)]
fn end(who: &str, by_force: bool) -> Result {
    let pid = who.parse().map_err(|_| format!("\"{who}\" isn't a number. See: iterumctl processes"))?;
    load::end(pid, by_force)
}

#[cfg(not(unix))]
fn end(_: &str, _: bool) -> Result {
    Err("This only works inside IterumOS.".into())
}
