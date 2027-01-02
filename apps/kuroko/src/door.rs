// SPDX-License-Identifier: GPL-3.0-or-later
//! "Only on this PC" (SPEC section 14), so that it needn't be believed: the service runs in a place without any network.
//!
//! The kernel gives it only an empty one of its own. What it may still reach is behind a door: models that run on this PC,
//! by the ports in the settings, and nothing else. The door is a second small process that stays outside. It also opens
//! programs, which would have no network either if they were started from inside.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use iterum_components::Kuroko;

/// Set for the service when it is inside.
const INSIDE: &str = "ITERUM_KUROKO_INSIDE";

pub fn is_inside() -> bool {
    std::env::var_os(INSIDE).is_some()
}

fn path() -> PathBuf {
    iterum_kuroko::talk::socket().with_file_name("iterum.kuroko.door")
}

/// The ports of models on this PC that the settings name.
fn ports(k: &Kuroko) -> Vec<u16> {
    let port = |a: &str| {
        let rest = ["http://127.0.0.1:", "http://localhost:"].iter().find_map(|h| a.strip_prefix(h))?;
        rest.split('/').next()?.parse().ok()
    };
    k.services.iter().map(|s| s.address.trim()).chain(k.tools.iter().map(|t| t.from.trim())).filter_map(port).collect()
}

/// Goes inside, if the settings want that and it isn't there yet. Returns only if it stays where it is.
pub fn shut(k: &Kuroko) -> Result<(), String> {
    if !k.only_here || is_inside() {
        return Ok(());
    }
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    Command::new(&me).arg("door").stdin(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    // It may not begin before the door is there.
    for _ in 0..100 {
        if UnixStream::connect(path()).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let e = Command::new("/usr/bin/bwrap")
        .args(["--dev-bind", "/", "/", "--unshare-net", "--die-with-parent", "--"])
        .arg(me)
        .env(INSIDE, "1")
        .exec();
    // Without this it must not go on as if nothing was.
    Err(format!("It can't be shut in, so it doesn't start: {e}"))
}

/// The door itself. Ends with who opened it.
pub fn stand() -> Result<(), String> {
    let _ = std::fs::remove_file(path());
    let l = UnixListener::bind(path()).map_err(|e| format!("{}: {e}", path().display()))?;
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path(), std::fs::Permissions::from_mode(0o600));
    }
    let parent = std::os::unix::process::parent_id();
    std::thread::spawn(move || {
        while std::os::unix::process::parent_id() == parent {
            std::thread::sleep(Duration::from_secs(1));
        }
        let _ = std::fs::remove_file(path());
        std::process::exit(0);
    });
    for c in l.incoming().flatten() {
        std::thread::spawn(move || through(c));
    }
    Ok(())
}

/// One who wants something outside: `port 8080`, or `open org.example.Program [PAGE]`, or `page https://…`.
fn through(c: UnixStream) {
    let Ok(read) = c.try_clone() else { return };
    let mut read = BufReader::new(read);
    let mut line = String::new();
    if read.read_line(&mut line).is_err() {
        return;
    }
    let words: Vec<&str> = line.trim().splitn(3, ' ').collect();
    let mut answer = c;
    match words.as_slice() {
        ["port", n] => {
            let k: Kuroko = iterum_components::load().get();
            let Some(port) = n.parse().ok().filter(|p| ports(&k).contains(p)) else { return };
            let Ok(out) = TcpStream::connect((Ipv4Addr::LOCALHOST, port)) else { return };
            // What was read ahead with the line belongs to the talk, too.
            let ahead = read.buffer().to_vec();
            if (&out).write_all(&ahead).is_ok() {
                both(answer, out);
            }
        }
        ["open", id] => drop(writeln!(answer, "{}", crate::hands::launch(id, None).err().unwrap_or_default())),
        ["open", id, page] => drop(writeln!(answer, "{}", crate::hands::launch(id, Some(page)).err().unwrap_or_default())),
        ["page", ..] => {
            let page = line.trim().trim_start_matches("page ");
            let r = gio::AppInfo::launch_default_for_uri(page, gio::AppLaunchContext::NONE);
            let _ = writeln!(answer, "{}", r.err().map(|e| e.to_string()).unwrap_or_default());
        }
        _ => {}
    }
}

/// Lets everything through in both directions until both are done.
fn both(a: UnixStream, b: TcpStream) {
    let (Ok(a2), Ok(b2)) = (a.try_clone(), b.try_clone()) else { return };
    let up = std::thread::spawn(move || {
        let _ = std::io::copy(&mut &a2, &mut &b2);
        let _ = b2.shutdown(Shutdown::Write);
    });
    let _ = std::io::copy(&mut &b, &mut &a);
    let _ = a.shutdown(Shutdown::Write);
    let _ = up.join();
}

/// Inside, the models of this PC have to be where they are outside. Done once for each port.
pub fn reach(k: &Kuroko) {
    static DONE: Mutex<Vec<u16>> = Mutex::new(Vec::new());
    if !is_inside() {
        return;
    }
    let mut done = DONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for port in ports(k) {
        if done.contains(&port) {
            continue;
        }
        let Ok(l) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)) else { continue };
        done.push(port);
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                std::thread::spawn(move || {
                    let Ok(mut d) = UnixStream::connect(path()) else { return };
                    if writeln!(d, "port {port}").is_ok() {
                        both(d, c);
                    }
                });
            }
        });
    }
}

/// Asks the door to open something outside.
pub fn open(what: &str) -> Result<(), String> {
    // A line is an order. Nobody may put a second one into it.
    if what.contains(['\n', '\r']) {
        return Err("That isn't the address of a page.".into());
    }
    let mut d = UnixStream::connect(path()).map_err(|e| e.to_string())?;
    writeln!(d, "{what}").map_err(|e| e.to_string())?;
    let mut answer = String::new();
    BufReader::new(d).read_line(&mut answer).map_err(|e| e.to_string())?;
    if answer.trim().is_empty() { Ok(()) } else { Err(answer.trim().into()) }
}

#[cfg(test)]
mod tests {
    use iterum_components::{ModelService, ToolService};
    use iterum_schema::{Component, Values};

    use super::*;

    #[test]
    fn only_models_of_this_pc_are_behind_the_door() {
        let mut k = Kuroko::from_values(&Values::default());
        for a in [
            "http://127.0.0.1:11434/v1",
            "http://localhost:8080",
            "https://api.example.org/v1",
            "http://127.0.0.1.evil.org:99/v1",
            "http://localhost/v1",
            "http://127.0.0.1:nine",
        ] {
            k.services.push(ModelService { address: a.into(), ..ModelService::from_values(&Values::default()) });
        }
        k.tools.push(ToolService { name: "t".into(), from: "http://127.0.0.1:7000/mcp".into(), allow: String::new() });
        assert_eq!(ports(&k), [11434, 8080, 7000]);
    }
}
