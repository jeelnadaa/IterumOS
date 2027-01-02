// SPDX-License-Identifier: GPL-3.0-or-later
//! Running other programs, and where things are.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub type Done<T = ()> = Result<T, String>;

/// Everything is looked up below this folder, so tests can use one of their own.
#[derive(Clone, Debug)]
pub struct Root(pub PathBuf);

impl Default for Root {
    fn default() -> Self {
        Self(PathBuf::from("/"))
    }
}

impl Root {
    /// For windows, which only read. A test can show them another system.
    pub fn to_read() -> Self {
        std::env::var_os("ITERUM_ROOT").map_or_else(Self::default, |r| Self(r.into()))
    }

    pub fn at(&self, path: &str) -> PathBuf {
        self.0.join(path.trim_start_matches('/'))
    }

    pub fn read(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.at(path)).ok()
    }

    /// Writes a file so that it is always either the old or the new one, also when the power goes.
    pub fn write(&self, path: &str, text: &str) -> Done {
        let to = self.at(path);
        let bad = |e: std::io::Error| format!("{path}: {e}");
        std::fs::create_dir_all(to.parent().unwrap_or(Path::new("/"))).map_err(bad)?;
        let new = to.with_extension("new");
        let mut f = std::fs::File::create(&new).map_err(bad)?;
        f.write_all(text.as_bytes()).and_then(|()| f.sync_all()).map_err(bad)?;
        std::fs::rename(&new, &to).map_err(bad)
    }
}

/// Runs a program and gives back what it printed.
/// What logind says about a session: whether it is one of a person, in use, and locked. Each has to be asked for by itself:
/// `loginctl` gives nothing at all for a list with commas, and calls that a success.
pub fn session(id: &str) -> Option<(bool, bool, bool)> {
    let t = run("loginctl", &["show-session", id, "--property=Class", "--property=Active", "--property=LockedHint"]).ok()?;
    let value = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('='));
    // Without an answer nobody knows anything, and that isn't the same as "no".
    Some((value("Class")? == "user", value("Active")? == "yes", value("LockedHint")? == "yes"))
}

pub fn run(program: &str, args: &[&str]) -> Done<String> {
    let out = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{program} didn't start: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let why = String::from_utf8_lossy(&out.stderr).into_owned();
    let last = why.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("it gave no reason");
    Err(format!("{program}: {last}"))
}

/// Runs a program that the user talks to or watches.
pub fn show(program: &str, args: &[&str]) -> Done {
    let ok = Command::new(program).args(args).status().map_err(|e| format!("{program} didn't start: {e}"))?;
    if ok.success() { Ok(()) } else { Err(format!("{program} didn't finish.")) }
}

pub fn is_root() -> bool {
    #[cfg(unix)]
    return rustix::process::geteuid().is_root();
    #[cfg(not(unix))]
    false
}

/// Keeps the PC from being switched off or sleeping until this program ends, however it ends: what holds it reads from
/// here, and that ends too. Without systemd around, as in a test, nothing is held.
pub fn stay_on() {
    static HOLDS: std::sync::Mutex<Option<std::process::Child>> = std::sync::Mutex::new(None);
    let Ok(mut holds) = HOLDS.lock() else { return };
    if holds.is_none() {
        *holds = Command::new("systemd-inhibit")
            .args(["--what=shutdown:sleep:handle-lid-switch", "--mode=block", "--who=IterumOS", "--why=Programs are being changed"])
            .arg("cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok();
    }
}

/// Right after the login the network is often still on its way. Without one that is coming, this goes on at once.
fn wait_online() {
    let _ = Command::new("nm-online").args(["--quiet", "--exit", "--timeout", "20"]).status();
}

/// A fresh system has no list of packages yet, and nothing could be installed by name. They are fetched from the
/// same dated place as the system itself, so this never mixes old and new packages.
pub fn package_lists() -> Done {
    wait_online();
    let there =
        std::fs::read_dir("/var/lib/pacman/sync").is_ok_and(|d| d.flatten().any(|f| f.path().extension().is_some_and(|e| e == "db")));
    if there { Ok(()) } else { patiently(|| as_root("pacman", &["--sync", "--refresh"])) }
}

/// For fetching the list of packages. Its server on the internet doesn't always answer at once, and a look for updates
/// that fails would only come again the next day. Without a network there is nothing to wait for.
pub fn patiently<T>(fetch: impl FnMut() -> Done<T>) -> Done<T> {
    let online = || Command::new("nm-online").args(["--quiet", "--exit", "--timeout", "1"]).status().is_ok_and(|s| s.success());
    again(fetch, &[3, 10], online)
}

/// Tries once more after each of these pauses in seconds, as long as it is `worth` it.
fn again<T>(mut f: impl FnMut() -> Done<T>, pauses: &[u64], worth: impl Fn() -> bool) -> Done<T> {
    let mut last = f();
    for p in pauses {
        if last.is_ok() || !worth() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(*p));
        last = f();
    }
    last
}

/// Does one step as administrator. It asks for the password if it has to.
pub fn as_root(program: &str, args: &[&str]) -> Done {
    if is_root() {
        return show(program, args);
    }
    // sudo takes the user's environment away, and with it the way to the internet where there is a proxy.
    let proxy: Vec<String> =
        iterum_components::PROXY_WORDS.iter().filter_map(|w| Some(format!("{w}={}", std::env::var(w).ok()?))).collect();
    let mut all: Vec<&str> = Vec::new();
    if !proxy.is_empty() {
        all.push("env");
        all.extend(proxy.iter().map(String::as_str));
    }
    all.push(program);
    all.extend(args);
    show("sudo", &all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_gets_three_chances_but_only_with_a_network() {
        let count = |works_at: u32, online: bool| {
            let mut n = 0;
            let r = again(
                || {
                    n += 1;
                    if n >= works_at { Ok(n) } else { Err("no answer".into()) }
                },
                &[0, 0],
                || online,
            );
            (r.is_ok(), n)
        };
        assert_eq!(count(1, true), (true, 1));
        assert_eq!(count(3, true), (true, 3));
        assert_eq!(count(9, true), (false, 3), "then it says so");
        assert_eq!(count(3, false), (false, 1), "without a network at once");
    }
}
