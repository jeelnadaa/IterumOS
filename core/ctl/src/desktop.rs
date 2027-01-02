// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands that talk to the running desktop.

use iterum_components::Action;
use iterum_ipc::{Do, Reply, Request, Target};
use iterum_schema::Choice;
use serde_json::json;

type Result = std::result::Result<(), String>;

#[cfg(unix)]
fn ask(request: &Request) -> std::result::Result<Reply, String> {
    let mut client = iterum_ipc::Client::connect().map_err(|e| format!("The desktop isn't running here: {e}"))?;
    match client.ask(request).map_err(|e| e.to_string())? {
        Reply::Error(e) => Err(e),
        r => Ok(r),
    }
}

#[cfg(not(unix))]
fn ask(_: &Request) -> std::result::Result<Reply, String> {
    Err("This only works inside IterumOS.".into())
}

fn state() -> std::result::Result<iterum_ipc::State, String> {
    match ask(&Request::State)? {
        Reply::State(s) => Ok(s),
        _ => Err("The desktop gave an unexpected answer.".into()),
    }
}

fn show(value: &impl serde::Serialize) -> Result {
    println!("{}", serde_json::to_string_pretty(value).map_err(|e| e.to_string())?);
    Ok(())
}

/// `None` when there is no such command.
pub fn run(command: &str, args: &[&str], as_json: bool) -> Option<Result> {
    Some(match (command, args) {
        ("windows", []) => state().and_then(|s| {
            if as_json {
                return show(&s.windows);
            }
            for w in &s.windows {
                let mark = if s.focused == Some(w.id) { "*" } else { " " };
                let place = w.hidden_desktop.clone().unwrap_or_else(|| w.desktop.to_string());
                println!("{mark} {:<4} desktop {place:<8} {:<28} {}", w.id, w.app, w.title);
            }
            Ok(())
        }),
        ("desktops", []) => state().and_then(|s| {
            if as_json {
                return show(&s.desktops);
            }
            for d in &s.desktops {
                let on = if d.shown_on.is_empty() { String::new() } else { format!("  on {}", d.shown_on.join(", ")) };
                println!("{:<4} {:<16} {:<10} {} windows{on}", d.number, d.name, d.layout, d.windows);
            }
            Ok(())
        }),
        ("record", args) => record(args)?,
        ("screens", [what, name, rest @ ..]) => screen(what, name, rest)?,
        ("screens", []) => state().and_then(|s| {
            if as_json {
                return show(&s.screens);
            }
            for d in &s.screens {
                println!(
                    "{}  {}\n  {}x{} at {},{}  {:.0} Hz  scale {}",
                    d.name, d.description, d.width, d.height, d.x, d.y, d.refresh, d.scale
                );
                println!("  can do: {}", d.modes.join(", "));
            }
            for d in &s.screens_off {
                println!("{}  {}\n  off", d.name, d.description);
            }
            Ok(())
        }),
        ("state", []) => state().and_then(|s| show(&s)),
        ("devices", []) => match ask(&Request::Devices) {
            Ok(Reply::Devices(d)) if as_json => show(&d),
            Ok(Reply::Devices(d)) => {
                d.iter().for_each(|d| println!("{:<44} {}", d.name, d.kinds.join(", ")));
                Ok(())
            }
            r => r.map(drop),
        },
        ("devices", ["test"]) => crate::pads::test(),
        ("devices", ["hold"]) => crate::pads::hold(),
        ("speed", ["measure"]) => measure(as_json),
        ("speed", []) => match ask(&Request::Speed) {
            Ok(Reply::Speed(s)) if as_json => show(&s),
            Ok(Reply::Speed(s)) => {
                println!("Since the last time you asked:");
                println!("{} pictures drawn, {} of them late", s.frames, s.late);
                println!("{} ms for one, {} ms at worst", s.draw_ms, s.worst_ms);
                if let (Some(m), Some(t)) = (s.menu, s.menu_ms) {
                    println!("{m} was on the screen after {t} ms");
                }
                println!("decoration: {}", s.effects);
                Ok(())
            }
            Ok(_) => Err("The desktop gave an unexpected answer.".into()),
            Err(e) => Err(e),
        },
        ("panels", []) => match ask(&Request::Panels) {
            Ok(Reply::Panels(p)) if as_json => show(&p),
            Ok(Reply::Panels(p)) => {
                p.iter()
                    .for_each(|p| println!("{:<28} {:<11} {:<8} {}x{} at {},{}", p.name, p.layer, p.screen, p.width, p.height, p.x, p.y));
                Ok(())
            }
            r => r.map(drop),
        },
        ("actions", []) => {
            if as_json {
                let all: Vec<_> = Action::ALL
                    .iter()
                    .zip(Action::OPTIONS)
                    .map(|(a, o)| json!({ "name": o.value, "help": o.help, "to": a.to() }))
                    .collect();
                return Some(show(&all));
            }
            for (a, o) in Action::ALL.iter().zip(Action::OPTIONS) {
                println!("{:<26} {}", o.value, o.help);
                if !a.to().is_empty() {
                    println!("{:<26}   TO: {}", "", a.to());
                }
            }
            Ok(())
        }
        ("do", [action, rest @ ..]) => act(action, rest),
        ("events", []) => events(as_json),
        ("screenshot", [file, rest @ ..]) => screenshot(file, rest),
        ("raw", [message]) => serde_json::from_str(message).map_err(|e| e.to_string()).and_then(|r: Request| {
            println!("{}", serde_json::to_string(&ask(&r)?).map_err(|e| e.to_string())?);
            Ok(())
        }),
        _ => return None,
    })
}

/// What one picture costs with everything that is on the screen now.
fn measure(as_json: bool) -> Result {
    const MS: u32 = 600;
    ask(&Request::Measure { ms: MS })?;
    std::thread::sleep(std::time::Duration::from_millis(u64::from(MS) + 80));
    let Reply::Speed(s) = ask(&Request::Speed)? else { return Err("The desktop gave an unexpected answer.".into()) };
    if as_json {
        return show(&s);
    }
    println!("{} ms for one picture, {} ms at worst", s.draw_ms, s.worst_ms);
    println!("decoration: {}", s.effects);
    Ok(())
}

fn act(action: &str, rest: &[&str]) -> Result {
    let mut d = Do { action: action.into(), ..Do::default() };
    for a in rest {
        match a.split_once('=') {
            Some(("app", v)) => d.app = v.into(),
            Some(("run", v)) => d.run = v.into(),
            Some(("to", v)) => d.to = v.into(),
            Some(("amount", v)) => d.amount = v.parse().map_err(|_| format!("\"{v}\" isn't a number."))?,
            Some(("window", v)) => {
                d.window = Some(v.parse().map_err(|_| format!("\"{v}\" isn't a window number. See: iterumctl windows"))?)
            }
            Some((k, _)) if !k.contains(' ') => return Err(format!("\"{k}\" isn't known. Use to, app, run, amount or window.")),
            _ if d.to.is_empty() => d.to = (*a).into(),
            _ => return Err(format!("\"{a}\" is one word too many.")),
        }
    }
    ask(&Request::Do(d)).map(drop)
}

/// Records the screen until "record stop". `None` when the words mean nothing.
fn record(args: &[&str]) -> Option<Result> {
    use iterum_system::record::{Sound, Wish, new_file, record, running, stop};
    match args {
        ["stop"] => return Some(stop().map(|f| println!("{}", f.display()))),
        ["status"] => {
            println!("{}", running().map_or("Nothing is being recorded.".into(), |r| format!("Recording to {}", r.file.display())));
            return Some(Ok(()));
        }
        _ => {}
    }
    let mut w = Wish::default();
    let mut sound = Sound::default();
    let mut window = None;
    for a in args {
        match a.split_once('=') {
            None if *a == "--sound" => sound.system = true,
            None if *a == "--microphone" => sound.microphone = true,
            Some(("screen", n)) => w.screen = n.into(),
            Some(("window", n)) => window = Some(n.parse::<u64>().ok()?),
            Some(("area", n)) => {
                let v: Vec<i32> = n.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                let [x, y, width, height] = v[..] else { return None };
                w.area = Some((x, y, width, height));
            }
            None if !a.starts_with('-') && w.file.as_os_str().is_empty() => w.file = a.into(),
            _ => return None,
        }
    }
    w.sound = sound;
    let mut work = || {
        let s = state()?;
        if let Some(id) = window {
            let v = s.windows.iter().find(|v| v.id == id).ok_or_else(|| format!("There is no window {id}. See: iterumctl windows"))?;
            w.area = Some((v.x, v.y, v.width, v.height));
        }
        if w.area.is_none() && w.screen.is_empty() {
            w.screen = s.screens.iter().find(|x| x.focused).or(s.screens.first()).map(|x| x.name.clone()).unwrap_or_default();
        }
        if w.file.as_os_str().is_empty() {
            let videos = std::process::Command::new("xdg-user-dir").arg("VIDEOS").output().ok();
            let videos = videos.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|t| !t.is_empty());
            let home = std::env::home_dir().ok_or("There is no home folder.")?;
            // Where it is missing, the home folder is named instead.
            let videos = videos.map(std::path::PathBuf::from).filter(|v| *v != home).unwrap_or_else(|| home.join("Videos"));
            w.file = new_file(&videos);
        }
        println!("Recording. End it with: iterumctl record stop");
        record(&w).map(|f| println!("{}", f.display()))
    };
    Some(work())
}

/// Changes one screen. `None` when the words mean nothing.
fn screen(what: &str, name: &str, rest: &[&str]) -> Option<Result> {
    use iterum_components::screens::{Side, change, put_beside};
    use iterum_schema::Value;
    let text = |t: &str| Value::Text(t.into());
    let fine =
        matches!((what, rest), ("on" | "off" | "main", []) | ("mode" | "scale" | "turn" | "mirror" | "place", [_]) | ("place", [_, _]));
    let work = || {
        let s = state()?;
        let find = |n: &str| {
            let small = n.to_lowercase();
            let all = || s.screens.iter().chain(&s.screens_off);
            let is = |x: &&iterum_ipc::Screen| x.name.to_lowercase() == small;
            let part = |x: &&iterum_ipc::Screen| x.description.to_lowercase().contains(&small);
            all().find(is).or_else(|| all().find(part)).ok_or_else(|| {
                format!("There is no screen \"{n}\". There are: {}", all().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", "))
            })
        };
        let me = find(name)?;
        let mut config = iterum_components::load();
        let known = config.values("screens").and_then(|v| v.get("screen")).cloned().unwrap_or(Value::Records(vec![]));
        let Value::Records(mut all) = known else { return Err("The list of screens can't be read.".into()) };
        match (what, rest) {
            ("on" | "off", _) => change(&mut all, &me.name, "enabled", Value::Bool(what == "on")),
            ("main", _) => {
                for x in s.screens.iter().chain(&s.screens_off) {
                    change(&mut all, &x.name, "main", Value::Bool(x.name == me.name));
                }
            }
            ("mode", [m]) => change(&mut all, &me.name, "mode", text(m)),
            ("scale", [n]) => {
                let n: f64 = n.parse().map_err(|_| format!("\"{n}\" isn't a size such as 1.25. 0 chooses for you."))?;
                change(&mut all, &me.name, "scale", Value::Float(n));
            }
            ("turn", [t]) => change(&mut all, &me.name, "rotation", text(t)),
            ("mirror", ["off"]) => change(&mut all, &me.name, "mirror", text("")),
            ("mirror", [other]) => change(&mut all, &me.name, "mirror", text(&find(other)?.name)),
            ("place", [side, other]) => {
                let side = Side::parse(side).ok_or_else(|| format!("\"{side}\" should be left-of, right-of, above or below."))?;
                let other = find(other)?;
                if other.name == me.name {
                    return Err("A screen can't be beside itself.".into());
                }
                let r = |x: &iterum_ipc::Screen| (x.x, x.y, x.width, x.height);
                let others: Vec<_> = s.screens.iter().filter(|x| x.name != me.name).map(r).collect();
                let p = put_beside(r(me), r(other), side, &others);
                change(&mut all, &me.name, "position", text(&format!("{},{}", p.0, p.1)));
                // The others stay where they are now, also those that were placed by themselves.
                for x in s.screens.iter().filter(|x| x.name != me.name) {
                    change(&mut all, &x.name, "position", text(&format!("{},{}", x.x, x.y)));
                }
            }
            (_, at) => change(&mut all, &me.name, "position", text(at.first().unwrap_or(&"auto"))),
        }
        config.set("screens", "screen", Some(Value::Records(all))).map_err(|e| e.to_string())
    };
    fine.then(work)
}

fn screenshot(file: &str, rest: &[&str]) -> Result {
    let target = match rest {
        [] => {
            let s = state()?;
            let edge = |f: fn(&iterum_ipc::Screen) -> i32| s.screens.iter().map(f);
            let (x, y) = (edge(|s| s.x).min().unwrap_or(0), edge(|s| s.y).min().unwrap_or(0));
            Target::Area {
                x,
                y,
                width: edge(|s| s.x + s.width).max().unwrap_or(0) - x,
                height: edge(|s| s.y + s.height).max().unwrap_or(0) - y,
            }
        }
        [one] => match one.split_once('=') {
            Some(("screen", n)) => Target::Screen(n.into()),
            Some(("window", n)) => Target::Window(n.parse().map_err(|_| format!("\"{n}\" isn't a window number."))?),
            Some(("area", a)) => {
                let n: Vec<i32> = a.split(',').filter_map(|n| n.trim().parse().ok()).collect();
                let [x, y, width, height] = n[..] else { return Err("Write the area as X,Y,WIDTH,HEIGHT.".into()) };
                Target::Area { x, y, width, height }
            }
            _ => return Err("Use screen=NAME, window=NUMBER or area=X,Y,WIDTH,HEIGHT.".into()),
        },
        _ => return Err("Choose one of screen, window and area.".into()),
    };
    let raw = std::env::temp_dir().join(format!("iterum-shot-{}", std::process::id()));
    let reply = ask(&Request::Capture { target, max_width: 0, max_height: 0, path: raw.to_string_lossy().into_owned() });
    let data = std::fs::read(&raw);
    let _ = std::fs::remove_file(&raw);
    let Reply::Picture { width, height } = reply? else { return Err("The desktop gave an unexpected answer.".into()) };
    let picture = image::RgbaImage::from_raw(width, height, data.map_err(|e| e.to_string())?).ok_or("The picture is damaged.")?;
    picture.save_with_format(file, image::ImageFormat::Png).map_err(|e| format!("{file}: {e}"))
}

#[cfg(unix)]
fn events(as_json: bool) -> Result {
    use std::io::Write;
    let mut client = iterum_ipc::Client::connect().map_err(|e| format!("The desktop isn't running here: {e}"))?;
    client.send(&Request::Subscribe).map_err(|e| e.to_string())?;
    let mut out = std::io::stdout();
    while let Some(r) = client.read().map_err(|e| e.to_string())? {
        let line = match (&r, as_json) {
            (_, true) => serde_json::to_string(&r).map_err(|e| e.to_string())?,
            (Reply::Event { event, window, app, title, desktop, screen }, _) => {
                format!(
                    "{event} window={} app={app} desktop={desktop} screen={screen} title={title}",
                    window.map_or(String::new(), |w| w.to_string())
                )
            }
            _ => continue,
        };
        // Stops when the reader is gone, as with `| head`.
        if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
            break;
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn events(_: bool) -> Result {
    Err("This only works inside IterumOS.".into())
}
