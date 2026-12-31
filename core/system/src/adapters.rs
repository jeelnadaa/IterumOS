// SPDX-License-Identifier: GPL-3.0-or-later
//! Sets up programs that aren't ours, in their own files (SPEC section 6.3).
//!
//! Before anything is changed, the file as the user had it is kept beside it. Switched off again, our values
//! give way to those. A file that can't be understood is left alone.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const BEGIN: &str = "// IterumOS: begin. Change this in Settings, or in ~/.config/iterum/adapters.kdl.";
const END: &str = "// IterumOS: end";
const IMPORT: &str = "@import url(\"iterum.css\");";
const BEFORE: &str = "before-iterum";

/// A value in the words of the program, such as `true` or `"left"`.
pub type Pair = (&'static str, String);

/// Text with the quotes around it, as in JSON.
pub fn quoted(t: &str) -> String {
    serde_json::Value::String(t.into()).to_string()
}

fn beside(p: &Path) -> PathBuf {
    let mut n = p.file_name().unwrap_or_default().to_os_string();
    n.push(".");
    n.push(BEFORE);
    p.with_file_name(n)
}

/// Writes only what is different, and never leaves half a file. A link stays a link.
fn write(p: &Path, text: &str) -> io::Result<()> {
    if fs::read_to_string(p).is_ok_and(|t| t == text) {
        return Ok(());
    }
    let p = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    let mut n = p.file_name().unwrap_or_default().to_os_string();
    n.push(".iterum-new");
    let new = p.with_file_name(n);
    fs::write(&new, text)?;
    fs::rename(&new, &p)
}

/// Keeps the file as the user had it, once.
fn keep(p: &Path) -> io::Result<()> {
    let k = beside(p);
    if k.exists() { Ok(()) } else { fs::write(k, fs::read_to_string(p).unwrap_or_default()) }
}

// -- Firefox

/// Its profiles. There are two places, because newer versions keep them where the other settings are.
pub fn firefox_profiles(home: &Path, config: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for root in [config.join("mozilla/firefox"), home.join(".mozilla/firefox")] {
        let Ok(text) = fs::read_to_string(root.join("profiles.ini")) else { continue };
        let (mut path, mut relative) = (None::<String>, true);
        let mut take = |path: &mut Option<String>, relative: &mut bool| {
            if let Some(p) = path.take() {
                let p = if *relative { root.join(p) } else { PathBuf::from(p) };
                if p.is_dir() {
                    out.push(p);
                }
            }
            *relative = true;
        };
        for l in text.lines().map(str::trim) {
            if l.starts_with('[') {
                take(&mut path, &mut relative);
            } else if let Some(p) = l.strip_prefix("Path=") {
                path = Some(p.into());
            } else if let Some(r) = l.strip_prefix("IsRelative=") {
                relative = r != "0";
            }
        }
        take(&mut path, &mut relative);
    }
    out
}

fn without_block(text: &str) -> String {
    let mut inside = false;
    let mut out = String::new();
    for l in text.lines() {
        if l == BEGIN {
            inside = true;
        } else if l == END {
            inside = false;
        } else if !inside {
            out += l;
            out.push('\n');
        }
    }
    out
}

fn block(text: &str, prefs: &[Pair]) -> String {
    let mut out = without_block(text);
    out += BEGIN;
    out.push('\n');
    for (k, v) in prefs {
        out += &format!("user_pref({}, {v});\n", quoted(k));
    }
    out += END;
    out.push('\n');
    out
}

fn with_import(text: &str, on: bool) -> String {
    let rest: String = text.lines().filter(|l| l.trim() != IMPORT).map(|l| format!("{l}\n")).collect();
    if on { format!("{IMPORT}\n{rest}") } else { rest }
}

/// `user_pref("a.b", true);`
fn pref_of(line: &str) -> Option<&str> {
    line.trim().strip_prefix("user_pref(\"")?.split('"').next()
}

/// The values from before for our settings, in what Firefox remembers now.
fn put_back(now: &str, before: &str, ours: &[&str]) -> String {
    let is_ours = |l: &str| pref_of(l).is_some_and(|k| ours.contains(&k));
    let mut out: String = now.lines().filter(|l| !is_ours(l)).map(|l| format!("{l}\n")).collect();
    before.lines().filter(|l| is_ours(l)).for_each(|l| {
        out += l;
        out.push('\n');
    });
    out
}

pub fn firefox_on(profile: &Path, prefs: &[Pair], css: Option<&str>) -> io::Result<()> {
    let user = profile.join("user.js");
    let remembered = profile.join("prefs.js");
    if remembered.exists() {
        keep(&remembered)?;
    }
    write(&user, &block(&fs::read_to_string(&user).unwrap_or_default(), prefs))?;
    let chrome = profile.join("chrome/userChrome.css");
    if let Some(css) = css {
        write(&profile.join("chrome/iterum.css"), css)?;
    }
    let now = fs::read_to_string(&chrome).unwrap_or_default();
    if css.is_some() || now.contains(IMPORT) {
        write(&chrome, &with_import(&now, css.is_some()))?;
    }
    Ok(())
}

/// `ours` are all settings we may ever have written.
pub fn firefox_off(profile: &Path, ours: &[&str]) -> io::Result<()> {
    let user = profile.join("user.js");
    let kept = beside(&profile.join("prefs.js"));
    let now = fs::read_to_string(&user).unwrap_or_default();
    if !now.contains(BEGIN) && !kept.exists() {
        return Ok(());
    }
    let rest = without_block(&now);
    if rest.trim().is_empty() {
        let _ = fs::remove_file(&user);
    } else {
        write(&user, &rest)?;
    }
    let chrome = profile.join("chrome/userChrome.css");
    if let Ok(t) = fs::read_to_string(&chrome) {
        let rest = with_import(&t, false);
        if rest.trim().is_empty() { fs::remove_file(&chrome)? } else { write(&chrome, &rest)? }
    }
    let _ = fs::remove_file(profile.join("chrome/iterum.css"));
    // While it runs, it writes this file itself when it ends. The next time we look it is closed.
    if fs::symlink_metadata(profile.join("lock")).is_ok_and(|_| running(profile)) {
        return Ok(());
    }
    let remembered = profile.join("prefs.js");
    if let (Ok(now), Ok(before)) = (fs::read_to_string(&remembered), fs::read_to_string(&kept)) {
        write(&remembered, &put_back(&now, &before, ours))?;
    }
    let _ = fs::remove_file(&kept);
    Ok(())
}

/// The lock is a link to "127.0.0.1:+4711", with the number of the process.
fn running(profile: &Path) -> bool {
    let Ok(to) = fs::read_link(profile.join("lock")) else { return false };
    let pid = to.to_string_lossy().rsplit('+').next().and_then(|n| n.parse::<u32>().ok());
    pid.is_some_and(|p| Path::new(&format!("/proc/{p}")).exists())
}

// -- JSON with comments, as VS Code writes it

/// Where the value of a key in the outermost object begins and ends, and where the object itself begins.
struct Found {
    open: usize,
    value: Option<(usize, usize)>,
    /// From the key to the comma after its value.
    whole: Option<(usize, usize)>,
    empty: bool,
}

/// Skips spaces and comments.
fn skip(t: &[u8], mut i: usize) -> usize {
    loop {
        while t.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        match (t.get(i), t.get(i + 1)) {
            (Some(b'/'), Some(b'/')) => i += t[i..].iter().position(|c| *c == b'\n').unwrap_or(t.len() - i),
            (Some(b'/'), Some(b'*')) => i += t[i..].windows(2).position(|w| w == b"*/").map_or(t.len() - i, |n| n + 2),
            _ => return i,
        }
    }
}

/// The end of a string, a number, a word, or everything between brackets.
fn end_of(t: &[u8], i: usize) -> Option<usize> {
    let text = |mut i: usize| {
        i += 1;
        while let Some(c) = t.get(i) {
            match c {
                b'\\' => i += 2,
                b'"' => return Some(i + 1),
                _ => i += 1,
            }
        }
        None
    };
    match t.get(i)? {
        b'"' => text(i),
        b'{' | b'[' => {
            let (mut depth, mut i) = (0, i);
            loop {
                i = skip(t, i);
                match t.get(i)? {
                    b'"' => i = text(i)?,
                    b'{' | b'[' => (depth, i) = (depth + 1, i + 1),
                    b'}' | b']' => {
                        (depth, i) = (depth - 1, i + 1);
                        if depth == 0 {
                            return Some(i);
                        }
                    }
                    _ => i += 1,
                }
            }
        }
        _ => Some(i + t[i..].iter().position(|c| b",}] \t\r\n/".contains(c)).unwrap_or(t.len() - i)),
    }
}

fn find(text: &str, key: &str) -> Option<Found> {
    let t = text.as_bytes();
    let open = skip(t, 0);
    if t.get(open) != Some(&b'{') {
        return None;
    }
    let mut i = skip(t, open + 1);
    let mut found = Found { open, value: None, whole: None, empty: t.get(i) == Some(&b'}') };
    while t.get(i)? != &b'}' {
        if t[i] != b'"' {
            return None;
        }
        let from = i;
        let after = end_of(t, i)?;
        let name: String = serde_json::from_str(&text[from..after]).ok()?;
        i = skip(t, after);
        if t.get(i) != Some(&b':') {
            return None;
        }
        i = skip(t, i + 1);
        let end = end_of(t, i)?;
        let value = (i, end);
        i = skip(t, end);
        let mut to = end;
        if t.get(i) == Some(&b',') {
            to = i + 1;
            i = skip(t, i + 1);
        } else if t.get(i) != Some(&b'}') {
            return None;
        }
        if name == key {
            (found.value, found.whole) = (Some(value), Some((from, to)));
        }
    }
    Some(found)
}

pub fn get_json(text: &str, key: &str) -> Option<String> {
    find(text, key)?.value.map(|(a, b)| text[a..b].to_string())
}

/// Sets one value, or takes it away. Comments, order and everything else stay. `None` when it isn't such a file.
pub fn set_json(text: &str, key: &str, value: Option<&str>) -> Option<String> {
    let text = if text.trim().is_empty() { "{\n}\n" } else { text };
    let f = find(text, key)?;
    Some(match (f.value, f.whole, value) {
        (Some((a, b)), _, Some(v)) => format!("{}{v}{}", &text[..a], &text[b..]),
        (_, Some((a, b)), None) => {
            // With the line it stands on, if nothing else is on it.
            let line = text[..a].rfind('\n').map_or(0, |n| n + 1);
            let alone = text[line..a].trim().is_empty();
            let rest = &text[b..];
            let rest = if alone { rest.strip_prefix("\r\n").or(rest.strip_prefix('\n')).unwrap_or(rest) } else { rest };
            format!("{}{rest}", &text[..if alone { line } else { a }])
        }
        (None, _, Some(v)) => {
            let comma = if f.empty { "" } else { "," };
            format!("{}\n    {}: {v}{comma}{}", &text[..=f.open], quoted(key), &text[f.open + 1..])
        }
        (_, None, None) => text.to_string(),
    })
}

pub fn code_folders(config: &Path) -> Vec<PathBuf> {
    ["Code", "Code - OSS", "VSCodium"].iter().map(|n| config.join(n)).filter(|p| p.is_dir()).map(|p| p.join("User/settings.json")).collect()
}

pub fn code_on(file: &Path, values: &[Pair]) -> io::Result<()> {
    let mut text = fs::read_to_string(file).unwrap_or_default();
    for (k, v) in values {
        text = set_json(&text, k, Some(v))
            .ok_or_else(|| io::Error::other(format!("{} can't be understood, so it stays as it is", file.display())))?;
    }
    if let Some(d) = file.parent() {
        fs::create_dir_all(d)?;
    }
    keep(file)?;
    write(file, &text)
}

pub fn code_off(file: &Path, ours: &[&str]) -> io::Result<()> {
    let kept = beside(file);
    let Ok(before) = fs::read_to_string(&kept) else { return Ok(()) };
    let mut text = fs::read_to_string(file).unwrap_or_default();
    for k in ours {
        let old = get_json(&before, k);
        text = set_json(&text, k, old.as_deref()).ok_or_else(|| io::Error::other(format!("{} can't be understood", file.display())))?;
    }
    write(file, &text)?;
    fs::remove_file(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = "// mine\n{\n    \"editor.fontSize\": 12, // small\n    /* \"window.zoomLevel\": 9, */\n    \"files.exclude\": { \"a}b\": true, \"**/.git\": [1, 2] },\n    \"last\": \"x \\\" y\"\n}\n";

    #[test]
    fn json_keeps_comments_and_order() {
        assert_eq!(get_json(JSON, "editor.fontSize").as_deref(), Some("12"));
        assert_eq!(get_json(JSON, "last").as_deref(), Some("\"x \\\" y\""));
        assert_eq!(get_json(JSON, "window.zoomLevel"), None, "a comment is no setting");
        let t = set_json(JSON, "editor.fontSize", Some("16")).unwrap();
        assert_eq!(t, JSON.replace("12", "16"));
        let t = set_json(JSON, "new.one", Some("true")).unwrap();
        assert!(t.starts_with("// mine\n{\n    \"new.one\": true,\n    \"editor.fontSize\""), "{t}");
        assert_eq!(set_json(&t, "new.one", None).unwrap(), JSON, "taken away without a trace");
        let t = set_json(JSON, "files.exclude", None).unwrap();
        assert!(!t.contains("exclude") && t.contains("last"));
        assert_eq!(set_json("", "a", Some("1")).unwrap(), "{\n    \"a\": 1\n}\n");
        assert_eq!(set_json("{}", "a", Some("1")).unwrap(), "{\n    \"a\": 1}");
        for bad in ["[1]", "{ a: 1 }", "{\"a\": 1", "{\"a\" 1}", "{\"a\": 1 \"b\": 2}"] {
            assert!(set_json(bad, "a", Some("2")).is_none(), "{bad}");
        }
    }

    #[test]
    fn random_json_stays_the_same_json() {
        // The result must always mean the same as before, with the one change.
        let mut seed = 7u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % n
        };
        for _ in 0..500 {
            let mut m = serde_json::Map::new();
            for i in 0..next(6) {
                let v = match next(4) {
                    0 => serde_json::json!({"x": [1, "}", {"y": null}]}),
                    1 => serde_json::json!("te\"xt // no comment"),
                    2 => serde_json::json!(-1.5),
                    _ => serde_json::json!(true),
                };
                m.insert(format!("k{i}"), v);
            }
            let v = serde_json::Value::Object(m.clone());
            let text = if next(2) == 0 { v.to_string() } else { serde_json::to_string_pretty(&v).unwrap() };
            let key = format!("k{}", next(8));
            let new: serde_json::Value = serde_json::from_str(&set_json(&text, &key, Some("[\"new\"]")).unwrap()).unwrap();
            m.insert(key.clone(), serde_json::json!(["new"]));
            assert_eq!(new, serde_json::Value::Object(m), "{text}");
        }
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iterum-adapters-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn firefox_there_and_back() {
        let d = folder("fox");
        let profile = d.join(".mozilla/firefox/abc.default");
        fs::create_dir_all(profile.join("chrome")).unwrap();
        fs::write(
            d.join(".mozilla/firefox/profiles.ini"),
            "[Install1]\nDefault=abc.default\n\n[Profile0]\nName=default\nIsRelative=1\nPath=abc.default\n\n[Profile1]\nPath=gone\n",
        )
        .unwrap();
        assert_eq!(firefox_profiles(&d, &d.join("none")), std::slice::from_ref(&profile));
        let old = "// Mozilla\nuser_pref(\"browser.uidensity\", 2);\nuser_pref(\"other\", 1);\n";
        fs::write(profile.join("prefs.js"), old).unwrap();
        fs::write(profile.join("user.js"), "user_pref(\"mine\", true);\n").unwrap();
        fs::write(profile.join("chrome/userChrome.css"), "#x {}\n").unwrap();
        let read = |n: &str| fs::read_to_string(profile.join(n)).unwrap();
        firefox_on(&profile, &[("browser.uidensity", "1".into()), ("a", quoted("b\"c"))], Some("css")).unwrap();
        firefox_on(&profile, &[("browser.uidensity", "1".into())], Some("css")).unwrap();
        assert_eq!(read("user.js").matches(BEGIN).count(), 1);
        assert!(read("user.js").starts_with("user_pref(\"mine\", true);\n") && !read("user.js").contains("\"a\""));
        assert!(read("chrome/userChrome.css").starts_with(IMPORT) && read("chrome/userChrome.css").contains("#x {}"));
        // Firefox takes our values over into its own file.
        fs::write(
            profile.join("prefs.js"),
            "// Mozilla\nuser_pref(\"browser.uidensity\", 1);\nuser_pref(\"other\", 5);\nuser_pref(\"a\", \"b\");\n",
        )
        .unwrap();
        firefox_off(&profile, &["browser.uidensity", "a"]).unwrap();
        assert_eq!(read("user.js"), "user_pref(\"mine\", true);\n");
        assert_eq!(read("chrome/userChrome.css"), "#x {}\n");
        assert_eq!(
            read("prefs.js"),
            "// Mozilla\nuser_pref(\"other\", 5);\nuser_pref(\"browser.uidensity\", 2);\n",
            "ours gave way, and what changed since stays"
        );
        assert!(!beside(&profile.join("prefs.js")).exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn code_there_and_back() {
        let d = folder("code");
        let f = d.join("Code/User/settings.json");
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        assert_eq!(code_folders(&d), std::slice::from_ref(&f));
        fs::write(&f, JSON).unwrap();
        code_on(&f, &[("editor.fontSize", "20".into()), ("editor.minimap.enabled", "false".into())]).unwrap();
        code_on(&f, &[("editor.fontSize", "21".into())]).unwrap();
        assert_eq!(get_json(&fs::read_to_string(&f).unwrap(), "editor.fontSize").as_deref(), Some("21"));
        code_off(&f, &["editor.fontSize", "editor.minimap.enabled"]).unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), JSON);
        fs::write(&f, "not json").unwrap();
        assert!(code_on(&f, &[("a", "1".into())]).is_err());
        assert_eq!(fs::read_to_string(&f).unwrap(), "not json", "what can't be understood stays");
        fs::remove_dir_all(&d).unwrap();
    }
}
