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
        ("privacy", []) => {
            let all = iterum_system::privacy::read(&iterum_system::privacy::file());
            if as_json {
                println!("{}", serde_json::json!(all));
                return Some(Ok(()));
            }
            if all.is_empty() {
                println!("No program used the camera, the microphone or the screen.");
            }
            for u in all {
                let date = |t: u64| {
                    let out = std::process::Command::new("date").args(["-d", &format!("@{t}"), "+%Y-%m-%d %H:%M"]).output();
                    out.map_or_else(|_| t.to_string(), |o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                };
                let end = u.until.map_or_else(|| "now".to_string(), |t| format!("{} min", t.saturating_sub(u.from).div_ceil(60)));
                println!("{}  {:<11} {end:<8} {}", date(u.from), format!("{:?}", u.what).to_lowercase(), u.who);
            }
            Ok(())
        }
        ("privacy", ["forget"]) => iterum_system::privacy::forget(&iterum_system::privacy::file()).map_err(|e| e.to_string()),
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
        ("backup", args) => backup(args, as_json)?,
        ("network", args) => network(args, as_json)?,
        ("camera", args) => camera(args, as_json)?,
        ("addons", args) => addons(args, as_json)?,
        ("power", args) => power(args, as_json)?,
        ("turn", args) => turn(args, as_json)?,
        ("gallery", args) => gallery(args, as_json)?,
        ("shortcuts", args) => shortcuts(args, as_json)?,
        #[cfg(target_os = "linux")]
        ("remote", []) => {
            use iterum_system::remote;
            let on = iterum_components::load().get::<iterum_components::Remote>().enabled;
            println!("{}, {}", if on { "on" } else { "off" }, if remote::has_password() { "with a password" } else { "no password yet" });
            remote::addresses().iter().for_each(|a| println!("  {a}:{}", remote::PORT));
            println!("Switch it with: iterumctl set remote.enabled true, and open the door with: iter firewall allow screen");
            Ok(())
        }
        #[cfg(target_os = "linux")]
        ("remote", ["password"]) => {
            eprintln!("A password. Who knows it can use this PC as you do:");
            let mut line = String::new();
            std::io::stdin()
                .read_line(&mut line)
                .map_err(|e| e.to_string())
                .and_then(|_| iterum_system::remote::set_password(line.trim_end_matches(['\n', '\r'])))
        }
        ("drives", args) => drives(args, as_json)?,
        ("move-in", args) => move_in(args, as_json)?,
        ("printers", args) => printers(args, as_json)?,
        ("standard", args) => standard(args, as_json),
        ("startup", [id, "on" | "off"]) => Startup::of_this_user().set(id, args[1] == "on"),
        _ => return None,
    })
}

/// Copies of the user's files. `None` when the words mean nothing.
fn backup(args: &[&str], as_json: bool) -> Option<Result> {
    use iterum_system::backup::{self as store, Plan};
    let set = iterum_components::load().get::<iterum_components::Backup>();
    let plan = Plan { to: set.to.clone(), folders: set.folders.clone(), leave_out: set.leave_out.clone() };
    let ready =
        || if plan.to.is_empty() { Err("There is no backup yet. Set it up with: iterumctl backup to FOLDER".to_string()) } else { Ok(()) };
    let work = || -> Result {
        match args {
            [] => {
                let last = store::last().filter(|l| l.to == plan.to);
                if as_json {
                    return show(&serde_json::json!({ "to": plan.to, "folders": plan.folders, "last": last }));
                }
                ready()?;
                println!("{}\n  {}", plan.to, plan.folders.join(", "));
                match last {
                    None => println!("  nothing is stored yet"),
                    Some(l) if l.error.is_empty() => {
                        println!("  last time: {} hours ago, {} were new", (store::now() - l.at) / 3600, load::size(l.new_bytes))
                    }
                    Some(l) => println!("  last time: {}", l.error),
                }
            }
            ["to", place] => {
                eprintln!("A password for the backup. Without it nobody can open it, not even you:");
                let mut line = String::new();
                std::io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
                let place = if place.starts_with('/') || place.contains(':') {
                    (*place).to_string()
                } else {
                    std::env::current_dir().map_err(|e| e.to_string())?.join(place).to_string_lossy().into_owned()
                };
                store::begin(&place, line.trim_end_matches(['\n', '\r']))?;
                iterum_components::load().set("backup", "to", Some(iterum_schema::Value::Text(place))).map_err(|e| e.to_string())?;
                println!("Ready. Store your files with: iterumctl backup now");
            }
            ["now"] => {
                ready()?;
                let l = store::back_up(&plan, |_| {})?;
                println!("{} files, {} were new.", l.files, load::size(l.new_bytes));
                if !l.error.is_empty() {
                    return Err(l.error);
                }
            }
            ["list"] => {
                ready()?;
                let all = store::list(&plan.to)?;
                if as_json {
                    return show(&all);
                }
                all.iter().for_each(|k| println!("{}  {}", k.id, k.time.get(..16).unwrap_or(&k.time).replace('T', " ")));
            }
            ["restore", which, into, only @ ..] => {
                ready()?;
                store::restore(
                    &plan.to,
                    which,
                    only.first().map(|p| std::path::absolute(p).unwrap_or_else(|_| (*p).into())).as_deref(),
                    into.as_ref(),
                )?;
                println!("{into}");
            }
            _ => {}
        }
        Ok(())
    };
    matches!(args, [] | ["now" | "list"] | ["to", _] | ["restore", _, _] | ["restore", _, _, _]).then(work)
}

/// Speed or a longer battery. `None` when the words mean nothing.
/// Small extras for the bar, and what each may do.
fn addons(args: &[&str], as_json: bool) -> Option<Result> {
    use iterum_components::Addons;
    use iterum_runtime::{Manifest, Right, manage, manifest};
    use iterum_schema::Value;
    let all = manifest::all(&manifest::folders());
    let mut config = iterum_components::load();
    let set: Addons = config.get();
    let find = |n: &str| all.iter().find(|m| m.name == n).ok_or_else(|| format!("There is no add-on \"{n}\". See: iterumctl addons"));
    let mut put = |new: Addons| -> Result {
        config.set("addons", "allow", Some(Value::List(new.allowed))).map_err(|e| e.to_string())?;
        config.set("addons", "desktop", Some(Value::List(new.desktop))).map_err(|e| e.to_string())?;
        config.set("addons", "use", Some(Value::List(new.used))).map_err(|e| e.to_string())
    };
    let wants = |m: &Manifest| m.wants.iter().for_each(|r| println!("  - {}", r.plain()));
    Some(match args {
        [] if as_json => show(&all.iter().map(|m| serde_json::json!({ "addon": m, "on": set.is_on(&m.name) })).collect::<Vec<_>>()),
        [] => {
            for m in &all {
                println!("{:<4} {:<18} {}. {}", if set.is_on(&m.name) { "on" } else { "off" }, m.name, m.title, m.about);
                for r in &m.wants {
                    println!("       {} {}", if set.allows(&m.name, r.words()) { "may: " } else { "asks:" }, r.plain());
                }
            }
            Ok(())
        }
        ["on", name, rest @ ..] if matches!(rest, [] | ["--yes"]) => find(name).and_then(|m| {
            if !m.wants.is_empty() && rest.is_empty() {
                println!("{} wants to:", m.title);
                wants(m);
                print!("Allow this? [y/N] ");
                let _ = std::io::Write::flush(&mut std::io::stdout());
                let mut answer = String::new();
                std::io::stdin().read_line(&mut answer).map_err(|e| e.to_string())?;
                if !answer.trim().eq_ignore_ascii_case("y") {
                    return Err("It stays off.".into());
                }
            }
            put(manage::switched(&set, m, true))
        }),
        ["off", name] => find(name).and_then(|m| put(manage::switched(&set, m, false))),
        ["place", name, "bar"] => find(name).and_then(|m| put(set.placed(&m.name, None))),
        ["place", name, "desktop", rest @ ..] if matches!(rest.len(), 0 | 2) => find(name).and_then(|m| {
            let n =
                |i: usize| rest.get(i).map_or(Ok(50.0), |t| t.parse::<f64>().map_err(|_| format!("\"{t}\" is no number from 0 to 100.")));
            put(set.placed(&m.name, Some((n(0)? / 100.0, n(1)? / 100.0))))
        }),
        [how @ ("allow" | "deny"), name, kind, rest @ ..] if rest.len() < 2 => find(name).and_then(|m| {
            let r = Right::parse(kind, rest.first().copied().unwrap_or_default())?;
            if !m.wants.contains(&r) {
                return Err(format!("{} doesn't ask for that.", m.title));
            }
            put(manage::allowed(&set, m, &r, *how == "allow"))
        }),
        ["add", folder] => manage::add(std::path::Path::new(folder)).map(|m| {
            println!("{} is there now, and still off. Switch it on with: iterumctl addons on {}", m.title, m.name);
            if !m.wants.is_empty() {
                println!("It wants to:");
                wants(&m);
            }
        }),
        ["remove", name] => find(name).and_then(|m| {
            manage::remove(m)?;
            put(manage::switched(&set, m, false))
        }),
        _ => return None,
    })
}

fn camera(args: &[&str], as_json: bool) -> Option<Result> {
    use iterum_system::camera as cam;
    let all = cam::list();
    let get = |n: &str| n.parse::<usize>().ok().and_then(|n| all.get(n.wrapping_sub(1))).ok_or_else(|| format!("There is no camera {n}."));
    Some(match args {
        [] if as_json => show(&all),
        [] => {
            for (n, c) in all.iter().enumerate() {
                println!("{}  {}  {}", n + 1, c.name, c.device);
                c.dials.iter().for_each(|d| println!("   {:<14} {} ({} to {}, usually {})", d.id, d.now, d.min, d.max, d.usual));
            }
            if all.is_empty() {
                println!("There is no camera, or they are switched off. See: iter camera");
            }
            Ok(())
        }
        ["see", n] => get(n).and_then(|c| {
            let r = cam::picture(&c.device).status().map_err(|_| "gst-launch-1.0 isn't installed.".to_string())?;
            if r.success() { Ok(()) } else { Err("The camera shows no picture. Another program may be using it.".into()) }
        }),
        [n, dial, to] => get(n).and_then(|c| cam::turn(&c.device, dial, to.parse().map_err(|_| format!("\"{to}\" isn't a number."))?)),
        _ => return None,
    })
}

fn network(args: &[&str], as_json: bool) -> Option<Result> {
    use iterum_system::network as net;
    let is_on = |w: &str| match w {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    };
    let word = |on: bool| if on { "on" } else { "off" };
    Some(match args {
        [] => {
            let n = net::read();
            if as_json {
                return Some(show(&n));
            }
            if !n.running {
                return Some(Err("The network service isn't running.".into()));
            }
            println!(
                "{}",
                if n.name.is_empty() {
                    "not connected".into()
                } else {
                    format!("{} ({})", n.name, if n.wired { "cable" } else { "Wi-Fi" })
                }
            );
            if let Some(on) = n.wifi {
                println!("wifi     {}", word(on));
            }
            if !n.name.is_empty() {
                println!("dns      {}", if n.dns.is_empty() { "auto".into() } else { n.dns.join(" ") });
                println!("metered  {}\nhide     {}", word(n.metered), word(n.hidden));
            }
            for v in &n.vpns {
                println!("vpn      {}  {}", v.name, word(v.on));
            }
            println!("hotspot  {}", n.hotspot.map_or("off".into(), |h| format!("{}, password {}", h.name, h.password)));
            Ok(())
        }
        ["wifi"] => {
            let all = net::scan();
            if as_json {
                return Some(show(&all));
            }
            for w in all {
                println!(
                    "{} {:>3} % {} {}",
                    if w.active { "*" } else { " " },
                    w.strength,
                    if w.locked { "locked" } else { "open  " },
                    w.name
                );
            }
            Ok(())
        }
        ["wifi", on] => net::set_wifi(is_on(on)?),
        ["join", name, rest @ ..] if matches!(rest, [] | ["--hidden"]) => {
            use std::io::IsTerminal;
            if std::io::stdin().is_terminal() {
                eprint!("Password of {name}, or nothing: ");
            }
            let mut password = String::new();
            std::io::stdin()
                .read_line(&mut password)
                .map_err(|e| e.to_string())
                .and_then(|_| net::join(name, password.trim_end_matches(['\r', '\n']), !rest.is_empty()))
        }
        ["share", rest @ ..] if rest.len() < 2 => net::share(rest.first().copied()).map(|c| print!("{}", c.to_text())),
        ["leave", name] => net::leave(name),
        ["forget", name] => net::forget(name),
        ["hotspot", on] => net::set_hotspot(is_on(on)?).map(|h| {
            if let Some(h) = h {
                println!("{}, password {}", h.name, h.password);
            }
        }),
        ["dns", words @ ..] if !words.is_empty() => net::set_dns(words),
        ["metered", on] => net::set_metered(is_on(on)?),
        ["hide", on] => net::hide(is_on(on)?),
        ["vpn", "add", file] => net::add_vpn(std::path::Path::new(file)),
        ["vpn", name, on] => net::set_vpn(name, is_on(on)?),
        _ => return None,
    })
}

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

/// Every shortcut, moving one, and choosing another set. `None` when the words mean nothing.
fn shortcuts(args: &[&str], as_json: bool) -> Option<Result> {
    use iterum_components::keys::{
        GROUPS, Replace, change, choose, for_typing, group, in_use, moved, of_set, own, reset, set_in_use, taken,
    };
    use iterum_components::{Action, Bind, Shortcuts, Theme};
    use iterum_schema::{Choice, Component};
    let mut c = iterum_components::load();
    let set = of_set(&c, set_in_use(&c.get::<Theme>())).unwrap_or_default();
    let now = c.get::<Shortcuts>().binds;
    let title = |b: &Bind| {
        if !b.name.is_empty() {
            return b.name.clone();
        }
        let rest = [&b.app, &b.run, &b.to].into_iter().find(|t| !t.is_empty());
        let action = Action::OPTIONS.iter().find(|o| o.value == b.action.as_str()).map_or("", |o| o.title);
        rest.map_or_else(|| action.to_string(), |r| format!("{action}: {r}"))
    };
    let find = |name: &str| {
        let is = |b: &&Bind| title(b).eq_ignore_ascii_case(name) || b.keys.eq_ignore_ascii_case(name);
        now.iter()
            .chain(&set)
            .find(|b| b.action != Action::None && is(b))
            .cloned()
            .ok_or_else(|| format!("There is no shortcut \"{name}\". See: iterumctl shortcuts"))
    };
    let save = |c: &mut iterum_config::Config, all: &[Bind]| c.apply("Shortcuts", &[change(all)]).map_err(|e| e.to_string());
    Some(match args {
        [] if as_json => show(
            &now.iter()
                .filter(|b| b.action != Action::None)
                .map(|b| serde_json::json!({ "keys": b.keys, "title": title(b), "group": group(b), "own": !set.contains(b), "bind": b.values() }))
                .collect::<Vec<_>>(),
        ),
        [] => {
            println!("The set \"{}\". * is yours.", set_in_use(&c.get::<Theme>()));
            for g in GROUPS {
                println!("\n{g}");
                for b in now.iter().filter(|b| b.action != Action::None && group(b) == g) {
                    println!("{} {:<24} {}", if set.contains(b) { " " } else { "*" }, b.keys, title(b));
                }
            }
            for b in taken(&set, &now) {
                println!("  {:<24} {} (has no keys)", "", title(b));
            }
            Ok(())
        }
        ["set", name, keys, rest @ ..] if matches!(rest, [] | ["--yes"]) => find(name).and_then(|b| {
            let new = Bind { keys: iterum_schema::keys::normalize(keys).map_err(|e| e.to_string())?, ..b.clone() };
            if for_typing(&new.keys) {
                return Err(format!("{} is needed for typing. Add Super, Ctrl or Alt to it.", new.keys));
            }
            if let Some(other) = in_use(&now, &new, Some(&b)).filter(|_| rest.is_empty()) {
                return Err(format!("{} already does: {}. Take it away from that with --yes", new.keys, title(other)));
            }
            // One that has no keys now gets them, too.
            let all = if now.contains(&b) { now.clone() } else { now.iter().cloned().chain([b.clone()]).collect() };
            save(&mut c, &moved(&all, &b, &new.keys))
        }),
        ["reset"] => {
            let n = own(&set, &now).count() + taken(&set, &now).count();
            println!("{n} changed back.");
            save(&mut c, &set)
        }
        ["reset", name] => find(name).and_then(|b| save(&mut c, &reset(&set, &now, &b))),
        ["preset"] => {
            iterum_components::keys::SETS.iter().for_each(|s| println!("{:<9} {}", s.0, s.1));
            Ok(())
        }
        ["preset", name, rest @ ..] if rest.len() < 2 => {
            let mine = own(&set, &now).count() + taken(&set, &now).count();
            let what = match rest {
                ["--all"] => Replace::All,
                ["--unchanged"] => Replace::Unchanged,
                [] if mine == 0 => Replace::Unchanged,
                [] => {
                    return Some(Err(format!(
                        "{mine} shortcuts are your own. Add --unchanged to keep them, or --all to replace all of them."
                    )));
                }
                _ => return None,
            };
            choose(&mut c, name, what)
        }
        _ => return None,
    })
}

/// Looks and add-ons of others. `None` when the words mean nothing.
fn gallery(args: &[&str], as_json: bool) -> Option<Result> {
    use iterum_runtime::gallery::{Entry, Kind, get, installed, list, remove};
    let find = |name: &str| {
        list()?.into_iter().find(|e| e.name == name).ok_or_else(|| format!("There is no \"{name}\" in the gallery. See: iterumctl gallery"))
    };
    let show_all = |all: Vec<Entry>| {
        if as_json {
            return show(&all.iter().map(|e| serde_json::json!({ "entry": e, "installed": installed(e) })).collect::<Vec<_>>());
        }
        for e in &all {
            let here = installed(e).map_or("", |v| if v == e.version { "here" } else { "old" });
            let kind = if e.kind == Kind::Look { "look" } else { "add-on" };
            println!("{here:<5} {kind:<7} {:<18} {}. {}", e.name, e.title, e.about);
        }
        Ok(())
    };
    Some(match args {
        [] => list().and_then(show_all),
        ["find", words @ ..] if !words.is_empty() => list().and_then(|all| {
            let words = words.join(" ").to_lowercase();
            let fits = |e: &Entry| [&e.name, &e.title, &e.about, &e.author].iter().any(|t| t.to_lowercase().contains(&words));
            show_all(all.into_iter().filter(fits).collect())
        }),
        ["get", name] => find(name).and_then(|e| {
            get(&e)?;
            match e.kind {
                Kind::Look => println!("Use it with: iterumctl set theme.look {name}"),
                Kind::Addon => println!("It is switched off. Switch it on with: iterumctl addons on {name}"),
            }
            Ok(())
        }),
        ["remove", name] => find(name).and_then(|e| {
            // What is in use goes back to how it was first.
            let mut c = iterum_components::load();
            if e.kind == Kind::Look && c.get::<iterum_components::Theme>().look == e.name {
                c.set("theme", "look", None).map_err(|e| e.to_string())?;
            }
            remove(&e)
        }),
        _ => return None,
    })
}

fn turn(args: &[&str], as_json: bool) -> Option<Result> {
    use iterum_system::turn::{Turn, busy, now, when_done};
    let (what, how) = args.split_first()?;
    let what = Turn::parse(what)?;
    Some(match how {
        // Only looks, and changes nothing.
        ["busy"] => {
            let all = busy(what);
            if as_json {
                return Some(show(&all));
            }
            all.iter().for_each(|b| println!("{}: {}", b.who, b.why));
            Ok(())
        }
        [] => now(what, false).map_err(|e| format!("Not now. {e}\nAlso: --when-done, or --anyway")),
        ["--anyway"] => now(what, true),
        ["--when-done"] => when_done(what),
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
            #[cfg(target_os = "linux")]
            ["health"] => {
                let all = iterum_system::udisks::health()?;
                if as_json {
                    return show(&all);
                }
                for h in &all {
                    let word = match h.fine {
                        Some(true) => "fine",
                        Some(false) => "NOT FINE",
                        None => "doesn't say",
                    };
                    let more = [
                        h.temperature.map(|t| format!("{t} °C")),
                        h.used.map(|u| format!("{u} % of its life used")),
                        h.hours.map(|n| format!("{n} hours on")),
                    ];
                    println!("{:<14} {:<28} {word}  {}", h.disk, h.name, more.into_iter().flatten().collect::<Vec<_>>().join(", "));
                    h.warnings.iter().for_each(|w| println!("               {w}"));
                }
                Ok(())
            }
            #[cfg(target_os = "linux")]
            ["format", name, kind, rest @ ..] => {
                use std::io::BufRead;
                let (encrypted, sure) = (rest.contains(&"--encrypted"), rest.contains(&"--yes"));
                let label = rest.iter().find(|r| !r.starts_with("--")).copied().unwrap_or("");
                let all = d::read()?;
                let x = d::find(&all, name)?;
                let mut input = std::io::stdin().lock();
                let mut line = |what: &str| -> std::result::Result<String, String> {
                    eprintln!("{what}");
                    let mut t = String::new();
                    input.read_line(&mut t).map_err(|e| e.to_string())?;
                    Ok(t.trim_end_matches(['\n', '\r']).to_string())
                };
                if !sure {
                    let parts = if x.removable { "everything on it, with all its parts," } else { "everything in this part" };
                    let said = line(&format!(
                        "{} ({}, {}): {parts} will be gone for good. To go on, write its name:",
                        x.name,
                        x.device,
                        load::size(x.size)
                    ))?;
                    if said != x.name {
                        return Err("Nothing was changed.".into());
                    }
                }
                let password =
                    if encrypted { Some(line("A password for it. Without it nobody can open it, not even you:")?) } else { None };
                if password.as_ref().is_some_and(String::is_empty) {
                    return Err("A password is needed. Nothing was changed.".into());
                }
                iterum_system::udisks::format(x, kind, label, password.as_deref())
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
    matches!(args, [] | ["connect" | "remove", _] | ["space" | "health"] | ["clean", "previews"] | ["format", _, _, ..]).then(work)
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
