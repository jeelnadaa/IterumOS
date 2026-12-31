// SPDX-License-Identifier: GPL-3.0-or-later
//! What an add-on can ask the desktop for. Each question is looked at here, and nothing else leads out of the
//! sandbox.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::manifest::Right;

/// The most one answer brings into an add-on.
const MOST: usize = 1 << 20;
/// What an add-on can keep for itself.
const KEEPS: usize = 64 << 10;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
enum Ask {
    /// The time, in a format like `%H:%M`, here or in another place such as `Asia/Tokyo`.
    Time {
        format: String,
        #[serde(default)]
        zone: String,
    },
    /// Something of its own, from the last time.
    Kept {
        key: String,
    },
    Keep {
        key: String,
        value: String,
    },
    Fetch {
        url: String,
    },
    Read {
        path: String,
    },
    List {
        path: String,
    },
    Write {
        path: String,
        text: String,
    },
    Delete {
        path: String,
    },
    Run {
        program: String,
        #[serde(default)]
        args: Vec<String>,
    },
    Copy {
        text: String,
    },
    Paste {},
    Tell {
        title: String,
        #[serde(default)]
        text: String,
    },
}

/// Shows a message with a title.
type Tell = Box<dyn Fn(&str, &str) + Send>;

pub struct Host {
    pub name: String,
    rights: Vec<Right>,
    home: PathBuf,
    /// Where it keeps what is its own.
    store: PathBuf,
    /// Shows a message. The desktop does it, so the user sees whose it is.
    tell: Tell,
    told: Option<Instant>,
}

type Answer = Result<Value, String>;

impl Host {
    pub fn new(name: &str, rights: Vec<Right>, home: PathBuf, state: &Path, tell: impl Fn(&str, &str) + Send + 'static) -> Self {
        Self { name: name.into(), rights, home, store: state.join("addons").join(format!("{name}.json")), tell: Box::new(tell), told: None }
    }

    /// Answers one question. Whatever is wrong with it becomes an answer too.
    pub fn answer(&mut self, question: &str) -> String {
        let r = serde_json::from_str::<Ask>(question).map_err(|e| format!("That can't be asked: {e}")).and_then(|a| self.does(a));
        match r {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({ "no": e }),
        }
        .to_string()
    }

    fn needs(&self, right: &Right) -> Result<(), String> {
        if self.rights.contains(right) {
            return Ok(());
        }
        let (kind, what) = right.words();
        Err(format!("not allowed: {kind} {what}").trim_end().into())
    }

    fn does(&mut self, ask: Ask) -> Answer {
        match ask {
            Ask::Time { format, zone } => time(&format, &zone),
            Ask::Kept { key } => Ok(self.kept().remove(&key).map_or(Value::Null, Value::String)),
            Ask::Keep { key, value } => self.keep(key, value),
            Ask::Fetch { url } => self.fetch(&url),
            Ask::Read { path } => {
                let p = self.file(&path, false)?;
                let mut text = Vec::new();
                let f = std::fs::File::open(&p).map_err(|e| e.to_string())?;
                // A pipe or a device would never end.
                if !f.metadata().is_ok_and(|m| m.is_file()) {
                    return Err("That isn't a file.".into());
                }
                f.take(MOST as u64 + 1).read_to_end(&mut text).map_err(|e| e.to_string())?;
                if text.len() > MOST { Err("The file is too large.".into()) } else { Ok(String::from_utf8_lossy(&text).into()) }
            }
            Ask::List { path } => {
                let p = self.file(&path, false)?;
                let mut all: Vec<Value> = std::fs::read_dir(p)
                    .map_err(|e| e.to_string())?
                    .flatten()
                    .take(5000)
                    .map(|f| json!({ "name": f.file_name().to_string_lossy(), "folder": f.file_type().is_ok_and(|t| t.is_dir()) }))
                    .collect();
                all.sort_by_key(|v| v["name"].as_str().unwrap_or_default().to_lowercase());
                Ok(all.into())
            }
            Ask::Write { path, text } => {
                let p = self.file(&path, true)?;
                std::fs::write(p, text).map(|()| Value::Null).map_err(|e| e.to_string())
            }
            Ask::Delete { path } => {
                let p = self.file(&path, true)?;
                std::fs::remove_file(p).map(|()| Value::Null).map_err(|e| e.to_string())
            }
            Ask::Run { program, args } => {
                self.needs(&Right::Run(program.clone()))?;
                let out = finish(Command::new(program).args(args), None)?;
                Ok(out.into())
            }
            Ask::Copy { text } => {
                self.needs(&Right::Clipboard)?;
                // It stays in the background until something else is copied, so nobody waits for its end.
                let mut c = Command::new("wl-copy")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|e| e.to_string())?;
                if let Some(mut i) = c.stdin.take() {
                    i.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
                }
                std::thread::spawn(move || c.wait());
                Ok(Value::Null)
            }
            Ask::Paste {} => {
                self.needs(&Right::Clipboard)?;
                Ok(finish(Command::new("wl-paste").arg("--no-newline"), None)?.into())
            }
            Ask::Tell { title, text } => {
                self.needs(&Right::Notifications)?;
                if self.told.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
                    return Err("One message every ten seconds is enough.".into());
                }
                self.told = Some(Instant::now());
                let short = |t: &str| t.chars().take(300).collect::<String>();
                (self.tell)(&short(&title), &short(&text));
                Ok(Value::Null)
            }
        }
    }

    // -- its own things

    fn kept(&self) -> BTreeMap<String, String> {
        std::fs::read_to_string(&self.store).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn keep(&self, key: String, value: String) -> Answer {
        let mut all = self.kept();
        all.insert(key, value);
        let text = serde_json::to_string(&all).map_err(|e| e.to_string())?;
        if text.len() > KEEPS {
            return Err("It keeps too much.".into());
        }
        let bad = |e: std::io::Error| e.to_string();
        std::fs::create_dir_all(self.store.parent().unwrap_or(Path::new("/"))).map_err(bad)?;
        let new = self.store.with_extension("new");
        std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, &self.store)).map_err(bad)?;
        Ok(Value::Null)
    }

    // -- the internet

    fn fetch(&self, url: &str) -> Answer {
        let host = host_of(url).ok_or("Only addresses that begin with https:// can be asked.")?;
        self.needs(&Right::Network(host))?;
        // It doesn't follow to another server, because that one wasn't allowed.
        let args = [
            "--silent",
            "--show-error",
            "--fail",
            "--proto",
            "=https",
            "--max-redirs",
            "0",
            "--max-time",
            "15",
            "--max-filesize",
            "1048576",
            "--",
            url,
        ];
        Ok(finish(Command::new("curl").args(args), None)?.into())
    }

    // -- files

    /// The real place of a path, if the add-on may use it. Links count for where they lead.
    fn file(&self, path: &str, change: bool) -> Result<PathBuf, String> {
        let no = || format!("not allowed: {} {path}", if change { "change" } else { "files" });
        let rest = path.strip_prefix("~/").ok_or_else(no)?;
        if Path::new(rest).components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
            return Err(no());
        }
        let wanted = self.home.join(rest);
        let real = match wanted.canonicalize() {
            Ok(p) => p,
            // A new file has no place yet, but its folder has.
            Err(_) if change => {
                // A link that leads nowhere would be followed when writing.
                if wanted.is_symlink() {
                    return Err(no());
                }
                wanted.parent().and_then(|p| p.canonicalize().ok()).zip(wanted.file_name()).map(|(p, n)| p.join(n)).ok_or_else(no)?
            }
            // Whether something is there is nobody's business outside its folders.
            Err(_) => return Err(if self.inside(&wanted, change) { "There is no such file.".into() } else { no() }),
        };
        if self.inside(&real, change) { Ok(real) } else { Err(no()) }
    }

    fn inside(&self, real: &Path, change: bool) -> bool {
        self.rights.iter().any(|r| {
            let folder = match r {
                Right::Change(f) => f,
                Right::Files(f) if !change => f,
                _ => return false,
            };
            let f = self.home.join(folder.trim_start_matches("~/"));
            f.canonicalize().is_ok_and(|f| real.starts_with(f))
        })
    }
}

/// The server of an address. Nothing that could be read in two ways is taken.
fn host_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let plain = !host.is_empty() && host.contains('.') && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    let clean = url.bytes().all(|b| b.is_ascii_graphic()) && !url.contains(['\\', '{', '}', '[', ']']);
    (plain && clean).then(|| host.to_lowercase())
}

fn time(format: &str, zone: &str) -> Answer {
    let good = |t: &str| t.split('/').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"_+-".contains(&b)));
    if !zone.is_empty() && !(good(zone) && Path::new("/usr/share/zoneinfo").join(zone).is_file()) {
        return Err(format!("There is no place called \"{zone}\"."));
    }
    let mut c = Command::new("date");
    c.arg(format!("+{}", format.chars().filter(|c| !c.is_control()).take(100).collect::<String>()));
    if !zone.is_empty() {
        c.env("TZ", zone);
    }
    Ok(finish(&mut c, None)?.into())
}

/// Runs a program to its end, for 20 seconds at most, and gives back what it wrote.
fn finish(c: &mut Command, longest: Option<Duration>) -> Result<String, String> {
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    let read = |s: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            if let Some(s) = s {
                let _ = s.take(MOST as u64).read_to_end(&mut text);
            }
            String::from_utf8_lossy(&text).trim_end().to_string()
        })
    };
    let out = read(child.stdout.take().map(|s| Box::new(s) as _));
    let said = read(child.stderr.take().map(|s| Box::new(s) as _));
    let end = Instant::now() + longest.unwrap_or(Duration::from_secs(20));
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break s,
            None if Instant::now() > end => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("It took too long.".into());
            }
            None => std::thread::sleep(Duration::from_millis(10)),
        }
    };
    let (out, said) = (out.join().unwrap_or_default(), said.join().unwrap_or_default());
    if status.success() { Ok(out) } else { Err(if said.is_empty() { status.to_string() } else { said }) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct Home(PathBuf);

    impl Home {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("iterum-host-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            for f in ["Music", "Private", "Notes"] {
                std::fs::create_dir_all(d.join(f)).unwrap();
            }
            std::fs::write(d.join("Music/song.txt"), "la la").unwrap();
            std::fs::write(d.join("Private/secret"), "1234").unwrap();
            Self(d)
        }

        fn host(&self, rights: &[Right]) -> Host {
            Host::new("test", rights.to_vec(), self.0.clone(), &self.0.join("state"), |_, _| {})
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn ok(h: &mut Host, q: Value) -> Value {
        let a: Value = serde_json::from_str(&h.answer(&q.to_string())).unwrap();
        assert!(a.get("ok").is_some(), "{q}: {a}");
        a["ok"].clone()
    }

    fn no(h: &mut Host, q: Value) -> String {
        let a: Value = serde_json::from_str(&h.answer(&q.to_string())).unwrap();
        a["no"].as_str().unwrap_or_else(|| panic!("{q} was allowed: {a}")).to_string()
    }

    #[test]
    fn without_rights_nothing_works() {
        let home = Home::new("none");
        let mut h = home.host(&[]);
        for q in [
            json!({"fetch": {"url": "https://example.org/"}}),
            json!({"read": {"path": "~/Music/song.txt"}}),
            json!({"list": {"path": "~/Music"}}),
            json!({"write": {"path": "~/Music/x", "text": "x"}}),
            json!({"delete": {"path": "~/Music/song.txt"}}),
            json!({"run": {"program": "true"}}),
            json!({"copy": {"text": "x"}}),
            json!({"paste": {}}),
            json!({"tell": {"title": "x"}}),
        ] {
            assert!(no(&mut h, q).starts_with("not allowed"));
        }
        no(&mut h, json!({"format-the-disk": {}}));
        no(&mut h, json!("nonsense"));
        assert!(home.0.join("Music/song.txt").exists() && !home.0.join("Music/x").exists());
    }

    #[test]
    fn a_folder_is_no_way_out() {
        let home = Home::new("folder");
        let mut h = home.host(&[Right::Files("~/Music".into())]);
        assert_eq!(ok(&mut h, json!({"read": {"path": "~/Music/song.txt"}})), "la la");
        assert_eq!(ok(&mut h, json!({"list": {"path": "~/Music"}}))[0]["name"], "song.txt");
        for p in [
            "~/Private/secret",
            "~/Music/../Private/secret",
            "/etc/passwd",
            "~/Music/../../x",
            "~",
            "Music/song.txt",
            "~/MusicOther/x",
            "~//etc/passwd",
        ] {
            assert!(no(&mut h, json!({"read": {"path": p}})).starts_with("not allowed"), "{p}");
        }
        assert!(no(&mut h, json!({"write": {"path": "~/Music/new", "text": "x"}})).starts_with("not allowed"), "reading isn't changing");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_leads_nowhere_else() {
        let home = Home::new("link");
        std::os::unix::fs::symlink(home.0.join("Private"), home.0.join("Notes/way")).unwrap();
        std::os::unix::fs::symlink(home.0.join("Private/new"), home.0.join("Notes/later")).unwrap();
        let mut h = home.host(&[Right::Change("~/Notes".into())]);
        ok(&mut h, json!({"write": {"path": "~/Notes/a.txt", "text": "hello"}}));
        assert_eq!(ok(&mut h, json!({"read": {"path": "~/Notes/a.txt"}})), "hello");
        no(&mut h, json!({"read": {"path": "~/Notes/way/secret"}}));
        no(&mut h, json!({"write": {"path": "~/Notes/way/x", "text": "x"}}));
        no(&mut h, json!({"write": {"path": "~/Notes/later", "text": "x"}}));
        assert!(!home.0.join("Private/new").exists() && !home.0.join("Private/x").exists());
        ok(&mut h, json!({"delete": {"path": "~/Notes/a.txt"}}));
    }

    #[test]
    fn addresses_that_try_to_look_like_another() {
        assert_eq!(host_of("https://API.example.org/v1?x=1").as_deref(), Some("api.example.org"));
        for bad in [
            "http://example.org",
            "https://example.org@evil.org/",
            "https://example.org:8443/",
            "https://evil.org\\@example.org",
            "https://{example.org,evil.org}/",
            "https:///x",
            "https://localhost/",
            "file:///etc/passwd",
            "https://example.org/ --output /tmp/x",
        ] {
            assert_eq!(host_of(bad), None, "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn programs_by_name_only() {
        let home = Home::new("run");
        let mut h = home.host(&[Right::Run("echo".into())]);
        assert_eq!(ok(&mut h, json!({"run": {"program": "echo", "args": ["a; b", "$HOME"]}})), "a; b $HOME", "no shell in between");
        no(&mut h, json!({"run": {"program": "sh", "args": ["-c", "true"]}}));
        no(&mut h, json!({"run": {"program": "/usr/bin/echo"}}));
        assert_eq!(finish(Command::new("sleep").arg("5"), Some(Duration::from_millis(100))).unwrap_err(), "It took too long.");
    }

    #[test]
    fn it_keeps_a_little_for_itself() {
        let home = Home::new("keep");
        let mut h = home.host(&[]);
        assert_eq!(ok(&mut h, json!({"kept": {"key": "count"}})), Value::Null);
        ok(&mut h, json!({"keep": {"key": "count", "value": "3"}}));
        assert_eq!(ok(&mut home.host(&[]), json!({"kept": {"key": "count"}})), "3");
        assert!(no(&mut h, json!({"keep": {"key": "x", "value": "y".repeat(KEEPS)}})).contains("too much"));
        let mut other = Host::new("other", vec![], home.0.clone(), &home.0.join("state"), |_, _| {});
        assert_eq!(ok(&mut other, json!({"kept": {"key": "count"}})), Value::Null, "each has its own");
    }

    #[test]
    fn messages_come_slowly() {
        let home = Home::new("tell");
        let told = Arc::new(Mutex::new(vec![]));
        let t = told.clone();
        let mut h =
            Host::new("test", vec![Right::Notifications], home.0.clone(), &home.0, move |a, b| t.lock().unwrap().push(format!("{a}/{b}")));
        ok(&mut h, json!({"tell": {"title": "Tea", "text": "is ready"}}));
        no(&mut h, json!({"tell": {"title": "Tea"}}));
        assert_eq!(*told.lock().unwrap(), ["Tea/is ready"]);
    }
}
