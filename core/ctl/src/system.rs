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
        ("power", args) => power(args, as_json)?,
        ("drives", args) => drives(args, as_json)?,
        ("move-in", args) => move_in(args, as_json)?,
        ("printers", args) => printers(args, as_json)?,
        ("standard", args) => standard(args, as_json),
        ("startup", [id, "on" | "off"]) => Startup::of_this_user().set(id, args[1] == "on"),
        _ => return None,
    })
}

/// Speed or a longer battery. `None` when the words mean nothing.
fn power(args: &[&str], as_json: bool) -> Option<Result> {
    use iterum_system::power::{Mode, limit, mode, set_limit, set_mode};
    Some(match args {
        [] if as_json => show(&serde_json::json!({ "mode": mode(), "limit": limit() })),
        [] => {
            println!("{}", mode().map_or("This PC has only one speed.".into(), |m| format!("{m:?}").to_lowercase()));
            if let Some(l) = limit() {
                println!("charging stops at 80 %: {}", if l { "on" } else { "off" });
            }
            Ok(())
        }
        ["limit", on @ ("on" | "off")] => set_limit(*on == "on"),
        [m] => set_mode(Mode::parse(m)?),
        _ => return None,
    })
}

/// Files, bookmarks and the wallpaper of the system used before. `None` when the words mean nothing.
fn move_in(args: &[&str], as_json: bool) -> Option<Result> {
    use iterum_system::{drives, move_in as old};
    let work = || -> Result {
        // A folder can be named too, such as that of a backup.
        let folders: Vec<std::path::PathBuf> = match args {
            [_, _, folder] => vec![folder.into()],
            _ => drives::read()?.into_iter().filter(|d| !d.folder.is_empty() && !d.system).map(|d| d.folder.into()).collect(),
        };
        let all: Vec<old::Person> = folders.iter().flat_map(|f| old::people(f)).collect();
        let [what, name, ..] = args else {
            if as_json {
                return show(&all);
            }
            for p in &all {
                let folders: Vec<&str> = p.folders.iter().map(|f| f.0.as_str()).collect();
                println!("{:<16} {:?}, {}\n  {}", p.name, p.from, p.home.display(), folders.join(", "));
                p.bookmarks.iter().for_each(|b| println!("  bookmarks of {}", b.0));
            }
            if all.is_empty() {
                println!("Nobody found. Connect the drive of the other system first: iterumctl drives");
            }
            return Ok(());
        };
        let p = all
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("There is nobody called \"{name}\". See: iterumctl move-in"))?;
        let home = std::env::home_dir().ok_or("There is no home folder.")?;
        match *what {
            "files" => {
                let r = old::files(p, |n| home.join(n), &mut |_, f| {
                    println!("{}", f.display());
                    true
                })?;
                println!("{} files copied, {}. {} were here already.", r.copied, load::size(r.bytes), r.same);
                r.failed.iter().for_each(|f| eprintln!("Not copied: {f}"));
            }
            "bookmarks" => {
                for (f, n) in old::bookmarks(p, &home.join("Documents"))? {
                    println!("{n} bookmarks in {}. Import them in your browser.", f.display());
                }
            }
            _ => {
                let f = old::wallpaper(p, &home.join("Pictures"))?;
                iterum_components::load()
                    .set("wallpaper", "picture", Some(iterum_schema::Value::Text(f.to_string_lossy().into_owned())))
                    .map_err(|e| e.to_string())?;
                println!("{}", f.display());
            }
        }
        Ok(())
    };
    matches!(args, [] | ["files" | "bookmarks" | "wallpaper", _] | ["files" | "bookmarks" | "wallpaper", _, _]).then(work)
}

/// Drives, how full they are, and what takes space. `None` when the words mean nothing.
fn drives(args: &[&str], as_json: bool) -> Option<Result> {
    use iterum_system::drives as d;
    let home = || std::env::home_dir().ok_or("There is no home folder.");
    let work = || -> Result {
        match args {
            [] => {
                let all = d::read()?;
                if as_json {
                    return show(&all);
                }
                for x in &all {
                    let place = if x.folder.is_empty() { if x.locked { "locked" } else { "not connected" } } else { &x.folder };
                    let free = x.free.map_or(String::new(), |f| format!("{} free of ", load::size(f)));
                    println!("{:<16} {:<24} {free}{} {}  {place}", x.device, x.name, load::size(x.size), x.format);
                }
                Ok(())
            }
            ["connect", name] => {
                println!("{}", d::connect(d::find(&d::read()?, name)?)?.display());
                Ok(())
            }
            ["remove", name] => d::disconnect(d::find(&d::read()?, name)?),
            ["space"] => {
                let all: Vec<_> =
                    d::kinds(&home()?).into_iter().map(|(id, name, f)| (id, name, f.iter().map(|f| d::taken(f)).sum::<u64>())).collect();
                if as_json {
                    return show(&all.iter().map(|(id, _, n)| (*id, *n)).collect::<std::collections::BTreeMap<_, _>>());
                }
                for (_, name, n) in all {
                    println!("{:>9}  {name}", load::size(n));
                }
                println!("\nClean up with: iterumctl drives clean previews, gio trash --empty, iter clean");
                Ok(())
            }
            _ => {
                let folder = home()?.join(".cache/thumbnails");
                match std::fs::remove_dir_all(&folder) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", folder.display())),
                    _ => Ok(()),
                }
            }
        }
    };
    matches!(args, [] | ["connect" | "remove", _] | ["space"] | ["clean", "previews"]).then(work)
}

/// Printers and what waits for them. `None` when the words mean nothing.
fn printers(args: &[&str], as_json: bool) -> Option<Result> {
    use iterum_system::printers::{self as p, State};
    if !matches!(args, [] | ["standard" | "test" | "resume" | "remove" | "cancel", _] | ["print", _, _] | ["add", _, _]) {
        return None;
    }
    if let ["cancel", job] = args {
        return Some(p::cancel(job));
    }
    if let ["add", name, address] = args {
        return Some(p::add(name, address));
    }
    let all = match p::read() {
        Ok(a) => a,
        Err(e) => return Some(Err(e)),
    };
    Some(match args {
        [] if as_json => show(&all),
        [] => {
            for r in &all.printers {
                let state = match r.state {
                    State::Ready => "ready",
                    State::Printing => "printing",
                    State::Stopped => "stopped",
                };
                let problem = if r.problem.is_empty() { String::new() } else { format!("  ({})", r.problem) };
                println!("{} {:<9} {:<28} {}{problem}", if r.standard { "*" } else { " " }, state, r.name, r.model);
            }
            if all.printers.is_empty() {
                println!("There is no printer. One that is switched on in the same network shows up by itself.");
            }
            for j in &all.jobs {
                println!("  waiting   {:<28} {} from {}", j.id, load::size(j.bytes), j.who);
            }
            Ok(())
        }
        ["standard", name] => all.find(name).and_then(p::choose),
        ["test", name] => all.find(name).and_then(p::test_page).map(|j| println!("{j}")),
        ["print", name, file] => all.find(name).and_then(|r| p::print(r, file)).map(|j| println!("{j}")),
        ["resume", name] => all.find(name).and_then(p::resume),
        ["remove", name] => all.find(name).and_then(p::remove),
        _ => return None,
    })
}

/// Which program opens what.
fn standard(args: &[&str], as_json: bool) -> Result {
    use iterum_system::standard::{KINDS, Kind, Places, choose, read};
    let places = Places::default();
    let find = |id: &str| Kind::find(id).ok_or_else(|| format!("There is no kind \"{id}\". There are: {}", KINDS.map(|k| k.id).join(", ")));
    match args {
        [] => {
            let all: Vec<_> = KINDS.iter().map(|k| (k.id, read(&places, *k).now)).collect();
            if as_json {
                return show(&all.iter().cloned().collect::<std::collections::BTreeMap<_, _>>());
            }
            for (id, now) in all {
                println!("{id:<10} {}", now.map_or_else(|| "nothing".into(), |p| format!("{} ({})", p.name, p.id)));
            }
            Ok(())
        }
        [id] => {
            let c = read(&places, find(id)?);
            if as_json {
                return show(&c.all);
            }
            for p in &c.all {
                println!("{} {:<40} {}", if c.now.as_ref() == Some(p) { "*" } else { " " }, p.id, p.name);
            }
            Ok(())
        }
        [id, program @ ..] => {
            let p = choose(&places, find(id)?, &program.join(" "))?;
            println!("{} opens this from now on.", p.name);
            Ok(())
        }
    }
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
