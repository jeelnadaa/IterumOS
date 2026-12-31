// SPDX-License-Identifier: GPL-3.0-or-later
//! Backups of the user's files to a drive, a folder or a server (SPEC section 12).
//!
//! `restic` does the work. Only what is new is stored, everything is encrypted, and it takes any place that
//! holds files. The password stays on this PC, readable only for the user, so that a backup can run by itself.
//! On another PC the backup opens with that password.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub type Done<T = ()> = Result<T, String>;

/// Never of use to anybody later, and large.
const LEAVE_OUT: [&str; 7] = [".cache", ".local/share/Trash", ".thumbnails", "node_modules", "*.iterum-new", ".*.part", "*.crdownload"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// A folder such as `/run/media/ada/Drive/Backup`, or an address `restic` knows, such as `sftp:me@server:/backup`.
    pub to: String,
    /// What is kept. Relative ones are in the home folder.
    pub folders: Vec<String>,
    pub leave_out: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(rename = "short_id")]
    pub id: String,
    /// `2027-01-01T12:00:00.1+01:00`
    pub time: String,
    pub paths: Vec<String>,
}

/// What happened last, to say when it was and whether it went well.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Last {
    /// Seconds since 1970.
    pub at: u64,
    pub new_bytes: u64,
    pub files: u64,
    /// Empty when it went well.
    pub error: String,
    pub to: String,
}

fn state() -> Done<PathBuf> {
    let d = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).or_else(|| Some(std::env::home_dir()?.join(".local/state")));
    Ok(d.ok_or("There is no home folder.")?.join("iterum"))
}

fn key_file() -> Done<PathBuf> {
    Ok(state()?.join("backup-key"))
}

pub fn has_key() -> bool {
    key_file().is_ok_and(|f| f.exists())
}

/// Writes a file only the user can read.
fn write_secret(f: &Path, text: &str) -> Done {
    use std::io::Write;
    let bad = |e: std::io::Error| format!("{}: {e}", f.display());
    fs::create_dir_all(f.parent().unwrap_or(f)).map_err(bad)?;
    let _ = fs::remove_file(f);
    let mut o = fs::File::options();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(f).and_then(|mut x| x.write_all(text.as_bytes())).map_err(bad)
}

pub fn last() -> Option<Last> {
    serde_json::from_str(&fs::read_to_string(state().ok()?.join("backup")).ok()?).ok()
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether the place is there. A drive that isn't plugged in is no error, it is only not the time.
pub fn reachable(to: &str) -> bool {
    // An address has a colon after its first word. A path begins with a stroke.
    !to.starts_with('/') || Path::new(to).parent().is_some_and(Path::is_dir) || Path::new(to).is_dir()
}

/// Whether the next one should run. `every` is in days.
pub fn is_due(last: Option<&Last>, every: u64, to: &str, at: u64) -> bool {
    let Some(l) = last.filter(|l| l.to == to) else { return true };
    // After one that failed it is tried again in an hour.
    let wait = if l.error.is_empty() { every * 86_400 } else { 3600 };
    // An hour earlier is fine, so that "daily" doesn't move to a later time each day.
    at + 3600 >= l.at + wait.max(3600)
}

fn restic(to: &str) -> Done<Command> {
    let mut c = Command::new("restic");
    c.args(["--repo", to, "--password-file"]).arg(key_file()?).arg("--json");
    // Its own notes about the storage belong with the other caches.
    c.stdin(Stdio::null());
    Ok(c)
}

fn why(text: &str) -> String {
    let small = text.to_lowercase();
    let known = [
        ("wrong password", "That isn't the password of this backup."),
        ("no key found", "That isn't the password of this backup."),
        ("no space left", "There is no space left on the drive with the backup."),
        ("does not exist", "There is no backup at this place."),
        ("is there a repository", "There is no backup at this place."),
        ("already locked", "Another backup is still running."),
        ("permission denied", "This place can't be written to."),
        ("connection refused", "The server doesn't answer."),
        ("could not resolve", "The server isn't known."),
    ];
    if let Some((_, w)) = known.iter().find(|(k, _)| small.contains(k)) {
        return (*w).into();
    }
    // The last thing it said, which can be in JSON.
    let line = text.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("The backup gave no reason.");
    let json: Option<serde_json::Value> = serde_json::from_str(line).ok();
    json.and_then(|v| v["message"].as_str().map(String::from)).unwrap_or_else(|| line.to_string())
}

fn run(mut c: Command) -> Done<String> {
    let out = c.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound { "restic isn't installed.".to_string() } else { format!("restic: {e}") }
    })?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(why(&String::from_utf8_lossy(&out.stderr)))
    }
}

/// Begins a backup at this place, or goes on with one that is there, for which the password has to be right.
pub fn begin(to: &str, password: &str) -> Done {
    if to.trim().is_empty() {
        return Err("Say where the backup goes.".into());
    }
    if password.chars().count() < 8 {
        return Err("The password needs at least 8 letters. Without it nobody can open the backup, so it may be long.".into());
    }
    let (key, before) = (key_file()?, key_file().ok().and_then(|f| fs::read_to_string(f).ok()));
    write_secret(&key, password)?;
    let there = {
        let mut c = restic(to)?;
        c.args(["cat", "config"]);
        run(c)
    };
    let r = match there {
        Ok(_) => Ok(()),
        Err(e) if e.starts_with("There is no backup") => {
            let mut c = restic(to)?;
            c.arg("init");
            run(c).map(drop)
        }
        Err(e) => Err(e),
    };
    if r.is_err() {
        // The password that worked before still does.
        match before {
            Some(p) => write_secret(&key, &p)?,
            None => drop(fs::remove_file(&key)),
        }
    }
    r
}

fn arguments(p: &Plan, home: &Path) -> Vec<String> {
    let mut a: Vec<String> = vec!["backup".into(), "--one-file-system".into(), "--exclude-caches".into()];
    for l in LEAVE_OUT.iter().map(ToString::to_string).chain(p.leave_out.iter().cloned()) {
        // A folder of the home, or a name anywhere.
        let l = if l.starts_with('.') && l.contains('/') || l == ".cache" { home.join(&l).to_string_lossy().into_owned() } else { l };
        a.extend(["--exclude".into(), l]);
    }
    a.push("--".into());
    a.extend(p.folders.iter().map(|f| home.join(f)).filter(|f| f.exists()).map(|f| f.to_string_lossy().into_owned()));
    a
}

/// Stores what is new. `tell` hears how far it is, from 0 to 1.
pub fn back_up(p: &Plan, mut tell: impl FnMut(f64)) -> Done<Last> {
    use std::io::{BufRead, BufReader, Read};
    if !has_key() {
        return Err("The backup isn't set up yet.".into());
    }
    if !reachable(&p.to) {
        return Err("The drive with the backup isn't connected.".into());
    }
    let home = std::env::home_dir().ok_or("There is no home folder.")?;
    let arguments = arguments(p, &home);
    if arguments.last().is_some_and(|a| a == "--") {
        return Err("None of the folders to keep is there.".into());
    }
    let mut work = || -> Done<Last> {
        let mut c = restic(&p.to)?;
        c.args(&arguments).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| format!("restic: {e}"))?;
        let mut l = Last::default();
        let mut errors = child.stderr.take().ok_or("restic says nothing")?;
        let said = std::thread::spawn(move || {
            let mut t = String::new();
            let _ = errors.read_to_string(&mut t);
            t
        });
        for line in BufReader::new(child.stdout.take().ok_or("restic says nothing")?).lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            match v["message_type"].as_str() {
                Some("status") => tell(v["percent_done"].as_f64().unwrap_or(0.0)),
                Some("summary") => {
                    l.new_bytes = v["data_added"].as_u64().unwrap_or(0);
                    l.files = v["total_files_processed"].as_u64().unwrap_or(0);
                }
                _ => {}
            }
        }
        let code = child.wait().map_err(|e| e.to_string())?.code();
        let said = said.join().unwrap_or_default();
        match code {
            Some(0) => {}
            // Some files couldn't be read, and all others are safe.
            Some(3) => l.error = format!("Some files couldn't be read. {}", why(&said)),
            _ => return Err(why(&said)),
        }
        // Old states go, so that the drive doesn't fill up. The last ones stay, also when they are of one day:
        // somebody who makes one before trying something wants to find it again.
        let mut c = restic(&p.to)?;
        c.args([
            "forget",
            "--prune",
            "--keep-last",
            "10",
            "--keep-daily",
            "14",
            "--keep-weekly",
            "8",
            "--keep-monthly",
            "12",
            "--keep-yearly",
            "5",
        ]);
        run(c)?;
        Ok(l)
    };
    let r = work();
    let mut l = r.clone().unwrap_or_else(|e| Last { error: e, ..Last::default() });
    (l.at, l.to) = (now(), p.to.clone());
    let f = state()?.join("backup");
    let _ = fs::create_dir_all(f.parent().unwrap_or(&f));
    fs::write(&f, serde_json::to_string(&l).map_err(|e| e.to_string())?).map_err(|e| format!("{}: {e}", f.display()))?;
    r.map(|_| l)
}

/// Every state that is kept, the newest first.
pub fn list(to: &str) -> Done<Vec<Kept>> {
    let mut c = restic(to)?;
    c.arg("snapshots");
    let mut all: Vec<Kept> = serde_json::from_str(&run(c)?).map_err(|e| format!("restic: {e}"))?;
    all.sort_by(|a, b| b.time.cmp(&a.time));
    Ok(all)
}

/// Gets files back into a new folder, so that nothing that is there now is ever replaced. `which` is one of
/// [`list`], or "latest". `only` is a file or folder, or everything.
pub fn restore(to: &str, which: &str, only: Option<&Path>, into: &Path) -> Done {
    if fs::read_dir(into).is_ok_and(|mut d| d.next().is_some()) {
        return Err(format!("{} isn't empty. Files that are there are never replaced.", into.display()));
    }
    let mut c = restic(to)?;
    c.args(["restore", which, "--target"]).arg(into);
    if let Some(p) = only {
        c.arg("--include").arg(p);
    }
    run(c)?;
    if fs::read_dir(into).map_or(true, |mut d| d.next().is_none()) {
        return Err("That isn't in the backup.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_when_it_is_time() {
        let day = 86_400;
        let l = Last { at: 10 * day, to: "/a".into(), ..Last::default() };
        assert!(is_due(None, 1, "/a", 0), "the first one at once");
        assert!(!is_due(Some(&l), 1, "/a", 10 * day + 7200));
        assert!(is_due(Some(&l), 1, "/a", 11 * day - 1800), "about a day later");
        assert!(!is_due(Some(&l), 7, "/a", 12 * day) && is_due(Some(&l), 7, "/a", 17 * day));
        assert!(is_due(Some(&l), 7, "/other", 10 * day), "a new place gets one at once");
        let bad = Last { error: "x".into(), ..l };
        assert!(is_due(Some(&bad), 7, "/a", 10 * day + 3700), "after a failure soon again");
    }

    #[test]
    fn keeps_what_is_there_and_leaves_out_the_rest() {
        let home = std::env::temp_dir().join(format!("iterum-backup-{}", std::process::id()));
        fs::create_dir_all(home.join("Documents")).unwrap();
        let p = Plan { to: "/x".into(), folders: vec!["Documents".into(), "Missing".into()], leave_out: vec!["*.iso".into()] };
        let a = arguments(&p, &home);
        let line = a.join(" ");
        assert!(
            line.contains(&format!("--exclude {}", home.join(".cache").display()))
                && line.contains("--exclude node_modules")
                && line.contains("--exclude *.iso")
        );
        assert_eq!(a.last().unwrap(), &home.join("Documents").to_string_lossy(), "a folder that isn't there is no reason to stop");
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn says_why_in_words() {
        assert_eq!(why("Fatal: wrong password or no key found"), "That isn't the password of this backup.");
        assert_eq!(why("{\"message_type\":\"exit_error\",\"code\":1,\"message\":\"Fatal: something new\"}"), "Fatal: something new");
        assert!(reachable("sftp:me@server:/b") && !reachable("/no/such/drive/Backup") && reachable("/tmp/new-one"));
    }
}
