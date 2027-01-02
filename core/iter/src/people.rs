// SPDX-License-Identifier: GPL-3.0-or-later
//! The people who can use this PC. Each has their own files, look and password.

use std::io::{BufRead, Write};
use std::process::{Command, Stdio};

use serde::Serialize;

use crate::system::{Done, Root, run};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Person {
    /// The name to log in with.
    pub id: String,
    pub name: String,
    /// May install programs and change the system, with their password.
    pub admin: bool,
}

/// Everyone who can log in, in the order they were added.
pub fn all(root: &Root) -> Vec<Person> {
    let groups = root.read("/etc/group").unwrap_or_default();
    let wheel = groups.lines().find_map(|l| l.strip_prefix("wheel:")).and_then(|l| l.split(':').nth(2)).unwrap_or("").to_string();
    root.read("/etc/passwd")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            let [id, _, number, _, full, _, shell] = f.as_slice() else { return None };
            let person = number.parse::<u32>().is_ok_and(|i| (1000..60_000).contains(&i));
            if !person || shell.ends_with("nologin") || shell.ends_with("false") {
                return None;
            }
            let name = full.split(',').next().filter(|n| !n.is_empty()).unwrap_or(id);
            Some(Person { id: (*id).into(), name: name.into(), admin: wheel.split(',').any(|w| w == *id) })
        })
        .collect()
}

/// The folders of everyone who can log in.
pub fn homes(root: &Root) -> Vec<std::path::PathBuf> {
    let passwd = root.read("/etc/passwd").unwrap_or_default();
    let home = |id: &str| passwd.lines().find(|l| l.split(':').next() == Some(id)).and_then(|l| l.split(':').nth(5).map(String::from));
    all(root).iter().filter_map(|p| home(&p.id)).filter(|h| h.len() > 1).map(|h| root.at(&h)).collect()
}

/// Makes a login name from a full name: "Ada Löf" is `ada`.
pub fn suggest(name: &str) -> String {
    let first = name.split_whitespace().next().unwrap_or("").to_lowercase();
    let plain = |c: char| match c {
        'ä' | 'à' | 'á' | 'â' | 'ã' | 'å' => 'a',
        'ö' | 'ò' | 'ó' | 'ô' | 'õ' | 'ø' => 'o',
        'ü' | 'ù' | 'ú' | 'û' => 'u',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ç' => 'c',
        'ñ' => 'n',
        c => c,
    };
    first
        .chars()
        .map(plain)
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        .collect::<String>()
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .to_string()
}

/// These end up in system files, where a colon or a line break would start a new field.
fn fine(root: &Root, id: &str, name: &str) -> Done {
    let ok = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
    if !id.starts_with(|c: char| c.is_ascii_lowercase()) || !id.chars().all(ok) || id.len() > 31 {
        return Err("The name to log in with starts with a small letter and has only small letters, numbers, - and _.".into());
    }
    let taken = |file: &str| root.read(file).unwrap_or_default().lines().any(|l| l.split(':').next() == Some(id));
    if taken("/etc/passwd") || taken("/etc/group") {
        return Err(format!("\"{id}\" is already used on this PC."));
    }
    if name.contains([':', ',', '\n']) {
        return Err("A name can't contain \":\", \",\" or a line break.".into());
    }
    Ok(())
}

pub fn person(root: &Root, id: &str) -> Done<Person> {
    all(root).into_iter().find(|p| p.id == id).ok_or_else(|| format!("There is nobody called \"{id}\". See: iter people"))
}

/// Reads one line, which is the password. It never is a part of the command, where others could see it.
pub fn password_from(mut input: impl BufRead) -> Done<String> {
    let mut line = String::new();
    input.read_line(&mut line).map_err(|e| e.to_string())?;
    let p = line.trim_end_matches(['\n', '\r']).to_string();
    if p.is_empty() || p.contains('\0') {
        return Err("A password is needed.".into());
    }
    Ok(p)
}

/// Needs to be root, as all below.
pub fn set_password(root: &Root, id: &str, password: &str) -> Done {
    person(root, id)?;
    let mut c = Command::new("chpasswd").stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("chpasswd: {e}"))?;
    if let Some(mut i) = c.stdin.take() {
        i.write_all(format!("{id}:{password}\n").as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = c.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

pub fn add(root: &Root, id: &str, name: &str, admin: bool, password: &str) -> Done {
    fine(root, id, name)?;
    let mut args = vec!["--create-home", "--shell", "/usr/bin/bash", "--comment", name];
    if admin {
        args.extend(["--groups", "wheel"]);
    }
    args.push(id);
    run("useradd", &args)?;
    // Nobody is left behind half done, who could be logged in to without a password.
    set_password(root, id, password).inspect_err(|_| drop(run("userdel", &["--remove", id])))
}

pub fn set_admin(root: &Root, id: &str, admin: bool) -> Done {
    let p = person(root, id)?;
    if p.admin == admin {
        return Ok(());
    }
    if !admin {
        another_admin(root, id)?;
    }
    run("gpasswd", &[if admin { "--add" } else { "--delete" }, id, "wheel"]).map(|_| ())
}

/// With their files, or without: then these stay in `/home`, and only an administrator can read them.
pub fn remove(root: &Root, id: &str, files: bool) -> Done {
    let p = person(root, id)?;
    if p.admin {
        another_admin(root, id)?;
    }
    if run("pgrep", &["--uid", id]).is_ok() {
        return Err(format!("{} is still logged in. They have to log out first.", p.name));
    }
    // The next one with this name would have them.
    crate::limits::set(root, id, &crate::limits::Limits::default())?;
    let args = if files { vec!["--remove", id] } else { vec![id] };
    run("userdel", &args).map(|_| ())
}

/// Without any administrator nobody could ever change this PC again.
fn another_admin(root: &Root, but: &str) -> Done {
    if all(root).iter().any(|p| p.admin && p.id != but) {
        return Ok(());
    }
    Err("This is the only administrator. Make somebody else one first.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str) -> Root {
        let r = Root(std::env::temp_dir().join(format!("iter-people-{name}-{}", std::process::id())));
        r.write("/etc/passwd", "root:x:0:0::/root:/usr/bin/bash\nada:x:1000:1000:Ada L,,,:/home/ada:/usr/bin/bash\nbob:x:1001:1001::/home/bob:/bin/zsh\nweb:x:1002:1002::/:/usr/bin/nologin\nbroken\n").unwrap();
        r.write("/etc/group", "root:x:0:\nwheel:x:998:ada\nada:x:1000:\nold:x:1005:\n").unwrap();
        r
    }

    #[test]
    fn people_and_their_rights_are_read() {
        let r = root("read");
        let p = all(&r);
        assert_eq!(
            p.iter().map(|p| (p.id.as_str(), p.name.as_str(), p.admin)).collect::<Vec<_>>(),
            [("ada", "Ada L", true), ("bob", "bob", false)]
        );
        std::fs::remove_dir_all(r.0).unwrap();
    }

    #[test]
    fn names_can_not_break_the_system_files() {
        let r = root("names");
        assert!(fine(&r, "eve", "Eve Example").is_ok());
        for (id, name) in [
            ("", "x"),
            ("Eve", "x"),
            ("1eve", "x"),
            ("-eve", "x"),
            ("eve:0", "x"),
            ("e\nve", "x"),
            ("ada", "x"),
            ("wheel", "x"),
            ("old", "x"),
            ("eve", "a:0:0"),
            ("eve", "a\nroot::0"),
        ] {
            assert!(fine(&r, id, name).is_err(), "{id:?} {name:?}");
        }
        assert_eq!(
            (suggest("Ada Löf"), suggest("Émile Z"), suggest("2pac"), suggest("  ")),
            ("ada".into(), "emile".into(), "pac".into(), String::new())
        );
        std::fs::remove_dir_all(r.0).unwrap();
    }

    #[test]
    fn there_is_always_an_administrator() {
        let r = root("admin");
        assert!(set_admin(&r, "ada", false).unwrap_err().contains("only administrator"));
        assert!(remove(&r, "ada", true).unwrap_err().contains("only administrator"));
        assert!(set_admin(&r, "ada", true).is_ok(), "nothing to do");
        assert!(remove(&r, "root", true).is_err() && remove(&r, "web", true).is_err(), "only people");
        std::fs::remove_dir_all(r.0).unwrap();
    }

    #[test]
    fn a_password_is_one_line() {
        assert_eq!(password_from(&b"two words\nnext\n"[..]).unwrap(), "two words");
        assert!(password_from(&b"\n"[..]).is_err() && password_from(&b""[..]).is_err());
    }
}
