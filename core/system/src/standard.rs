// SPDX-License-Identifier: GPL-3.0-or-later
//! Which program opens web pages, music, pictures and so on.
//!
//! The choice is in `mimeapps.list`, where every program looks: first the one of the user, then those
//! of the desktop and the system.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Kinds of things people open, with their types. The first type decides who can do it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kind {
    pub id: &'static str,
    pub name: &'static str,
    pub types: &'static [&'static str],
}

pub const KINDS: [Kind; 9] = [
    Kind { id: "web", name: "Web", types: &["x-scheme-handler/https", "x-scheme-handler/http", "text/html", "application/xhtml+xml"] },
    Kind { id: "mail", name: "Mail", types: &["x-scheme-handler/mailto", "message/rfc822"] },
    Kind {
        id: "music",
        name: "Music",
        types: &[
            "audio/mpeg",
            "audio/flac",
            "audio/ogg",
            "audio/x-vorbis+ogg",
            "audio/x-opus+ogg",
            "audio/x-wav",
            "audio/mp4",
            "audio/aac",
        ],
    },
    Kind {
        id: "video",
        name: "Video",
        types: &["video/mp4", "video/x-matroska", "video/webm", "video/quicktime", "video/x-msvideo", "video/mpeg", "video/ogg"],
    },
    Kind {
        id: "pictures",
        name: "Pictures",
        types: &[
            "image/jpeg",
            "image/png",
            "image/gif",
            "image/webp",
            "image/avif",
            "image/heic",
            "image/bmp",
            "image/tiff",
            "image/svg+xml",
        ],
    },
    Kind { id: "text", name: "Text", types: &["text/plain", "text/markdown", "text/x-log"] },
    Kind { id: "pdf", name: "PDF", types: &["application/pdf"] },
    Kind { id: "folders", name: "Folders", types: &["inode/directory"] },
    Kind {
        id: "archives",
        name: "Packed files",
        types: &[
            "application/zip",
            "application/x-tar",
            "application/x-compressed-tar",
            "application/x-7z-compressed",
            "application/vnd.rar",
        ],
    },
];

impl Kind {
    pub fn find(id: &str) -> Option<Self> {
        KINDS.into_iter().find(|k| k.id == id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Program {
    /// Without `.desktop`.
    pub id: String,
    pub name: String,
    #[serde(skip)]
    types: Vec<String>,
}

/// Where programs and choices are, the most important first.
#[derive(Clone, Debug)]
pub struct Places {
    config: PathBuf,
    /// Also what the system and the desktop suggest.
    lists: Vec<PathBuf>,
    programs: Vec<PathBuf>,
}

impl Default for Places {
    fn default() -> Self {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
        let one = |var: &str, usual: &str| {
            std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(usual))
        };
        let more = |var: &str, usual: &str| -> Vec<PathBuf> {
            std::env::var(var).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| usual.into()).split(':').map(PathBuf::from).collect()
        };
        let config = one("XDG_CONFIG_HOME", ".config");
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
        let data: Vec<PathBuf> =
            std::iter::once(one("XDG_DATA_HOME", ".local/share")).chain(more("XDG_DATA_DIRS", "/usr/local/share:/usr/share")).collect();
        let folders: Vec<PathBuf> = std::iter::once(config.clone())
            .chain(more("XDG_CONFIG_DIRS", "/etc/xdg"))
            .chain(data.iter().map(|d| d.join("applications")))
            .collect();
        let lists = folders
            .iter()
            .flat_map(|f| {
                let own = desktop.split(':').filter(|d| !d.is_empty()).map(|d| f.join(format!("{d}-mimeapps.list"))).collect::<Vec<_>>();
                own.into_iter().chain([f.join("mimeapps.list")])
            })
            .collect();
        Self { config, lists, programs: data.iter().map(|d| d.join("applications")).collect() }
    }
}

/// `[Section]` and `key=value` lines. Only the first value for a key counts.
fn section(text: &str, name: &str) -> BTreeMap<String, String> {
    let mut inside = false;
    let mut out = BTreeMap::new();
    for l in text.lines().map(str::trim) {
        if let Some(s) = l.strip_prefix('[') {
            inside = s.trim_end_matches(']') == name;
        } else if let Some((k, v)) = l.split_once('=').filter(|_| inside && !l.starts_with('#')) {
            out.entry(k.trim().to_string()).or_insert_with(|| v.trim().to_string());
        }
    }
    out
}

/// Every program that can open something, by name. One in the folder of the user hides the same one of the system.
fn programs(places: &Places) -> Vec<Program> {
    let lang = std::env::var("LC_MESSAGES").or_else(|_| std::env::var("LANG")).unwrap_or_default();
    let lang = lang.split(['.', '@']).next().unwrap_or("").to_string();
    let mut all: BTreeMap<String, Option<Program>> = BTreeMap::new();
    for folder in &places.programs {
        for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            let Some(id) = file.strip_suffix(".desktop") else { continue };
            if all.contains_key(id) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
            all.insert(id.to_string(), program(id, &text, &lang));
        }
    }
    let mut all: Vec<Program> = all.into_values().flatten().collect();
    all.sort_by_key(|p| p.name.to_lowercase());
    all
}

fn program(id: &str, text: &str, lang: &str) -> Option<Program> {
    let s = section(text, "Desktop Entry");
    if s.get("Hidden").is_some_and(|h| h == "true") || s.get("Type").is_some_and(|t| t != "Application") {
        return None;
    }
    let short = lang.split('_').next().unwrap_or("");
    let name = s.get(&format!("Name[{lang}]")).or_else(|| s.get(&format!("Name[{short}]"))).or_else(|| s.get("Name"))?;
    let types: Vec<String> = s.get("MimeType")?.split(';').filter(|t| !t.is_empty()).map(String::from).collect();
    Some(Program { id: id.into(), name: name.clone(), types })
}

pub struct Choice {
    /// What opens it now.
    pub now: Option<Program>,
    /// Everything that can.
    pub all: Vec<Program>,
}

pub fn read(places: &Places, kind: Kind) -> Choice {
    let all: Vec<Program> = programs(places).into_iter().filter(|p| p.types.iter().any(|t| t == kind.types[0])).collect();
    let chosen = places.lists.iter().find_map(|f| {
        let s = section(&std::fs::read_to_string(f).ok()?, "Default Applications");
        // Several can stand there, for when the first isn't installed.
        s.get(kind.types[0])?.split(';').find_map(|d| all.iter().find(|p| p.id == d.trim().trim_end_matches(".desktop")))
    });
    // Nobody chose: whoever can do it, does.
    Choice { now: chosen.or(all.first()).cloned(), all }
}

/// `program` opens everything of this kind from now on that it can open.
pub fn choose(places: &Places, kind: Kind, program: &str) -> Result<Program, String> {
    let all = read(places, kind).all;
    let wanted = program.trim_end_matches(".desktop").to_lowercase();
    let p = all.iter().find(|p| p.id.to_lowercase() == wanted).or_else(|| all.iter().find(|p| p.name.to_lowercase() == wanted));
    let Some(p) = p else {
        let names: Vec<&str> = all.iter().map(|p| p.id.as_str()).collect();
        let can = if names.is_empty() { "No program here can.".to_string() } else { format!("These can: {}", names.join(", ")) };
        return Err(format!("\"{program}\" doesn't open this kind. {can}"));
    };
    let file = places.config.join("mimeapps.list");
    let old = std::fs::read_to_string(&file).unwrap_or_default();
    let types: Vec<&str> = kind.types.iter().copied().filter(|t| p.types.iter().any(|q| q == t)).collect();
    write(&file, &with(&old, &types, &format!("{}.desktop", p.id))).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(p.clone())
}

/// The list with these types changed and everything else as it was.
fn with(old: &str, types: &[&str], program: &str) -> String {
    const HEAD: &str = "[Default Applications]";
    let mut out = String::new();
    let mut inside = false;
    let mut done = false;
    let lines: String = types.iter().map(|t| format!("{t}={program}\n")).collect();
    for l in old.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            inside = t == HEAD;
        }
        if inside && l.split_once('=').is_some_and(|(k, _)| types.contains(&k.trim())) {
            continue;
        }
        out.push_str(l);
        out.push('\n');
        if t == HEAD && !done {
            out.push_str(&lines);
            done = true;
        }
    }
    if !done {
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str(&format!("{HEAD}\n{lines}"));
    }
    out
}

fn write(file: &Path, text: &str) -> std::io::Result<()> {
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    // A link, such as into a folder of dotfiles, stays one.
    let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let new = file.with_extension("list.new");
    std::fs::write(&new, text)?;
    std::fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(name: &str) -> (PathBuf, Places) {
        let t = std::env::temp_dir().join(format!("iterum-standard-{name}-{}", std::process::id()));
        let (own, all) = (t.join("own/applications"), t.join("all/applications"));
        for d in [&own, &all, &t.join("config")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let put = |d: &Path, id: &str, text: &str| {
            std::fs::write(
                d.join(format!("{id}.desktop")),
                format!("[Desktop Entry]\nType=Application\n{text}\n[Desktop Action x]\nName=No\n"),
            )
            .unwrap()
        };
        put(&all, "firefox", "Name=Firefox\nMimeType=x-scheme-handler/https;x-scheme-handler/http;text/html;");
        put(&all, "org.web.Lynx", "Name=Lynx\nMimeType=x-scheme-handler/https;text/html;");
        put(&all, "gone", "Name=Gone\nMimeType=x-scheme-handler/https;");
        put(&own, "gone", "Name=Gone\nHidden=true\nMimeType=x-scheme-handler/https;");
        put(&all, "notes", "Name=Notes\nMimeType=text/plain;");
        std::fs::write(
            all.join("iterum-mimeapps.list"),
            "[Default Applications]\nx-scheme-handler/https=missing.desktop;org.web.Lynx.desktop\n",
        )
        .unwrap();
        let config = t.join("config");
        let lists = vec![config.join("mimeapps.list"), all.join("iterum-mimeapps.list")];
        (t, Places { config, lists, programs: vec![own, all] })
    }

    #[test]
    fn the_choice_of_the_user_counts_most() {
        let (t, p) = places("choice");
        let web = Kind::find("web").unwrap();
        let c = read(&p, web);
        assert_eq!(
            c.all.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["firefox", "org.web.Lynx"],
            "hidden ones and others aren't there"
        );
        assert_eq!(c.now.unwrap().id, "org.web.Lynx", "the desktop suggests one that is installed");
        assert_eq!(choose(&p, web, "Firefox").unwrap().id, "firefox");
        assert_eq!(read(&p, web).now.unwrap().id, "firefox");
        let e = choose(&p, web, "notes").unwrap_err();
        assert!(e.contains("firefox, org.web.Lynx"), "{e}");
        assert_eq!(read(&p, Kind::find("text").unwrap()).now.unwrap().id, "notes", "without a choice the only one does it");
        assert!(read(&p, Kind::find("mail").unwrap()).now.is_none());
        std::fs::remove_dir_all(t).unwrap();
    }

    #[test]
    fn other_lines_stay() {
        let old =
            "# mine\n[Added Associations]\ntext/html=a.desktop;\n\n[Default Applications]\ntext/html=a.desktop\nimage/png=b.desktop\n";
        assert_eq!(
            with(old, &["text/html", "x/y"], "c.desktop"),
            "# mine\n[Added Associations]\ntext/html=a.desktop;\n\n[Default Applications]\ntext/html=c.desktop\nx/y=c.desktop\nimage/png=b.desktop\n"
        );
        assert_eq!(with("", &["x/y"], "c.desktop"), "[Default Applications]\nx/y=c.desktop\n");
        assert_eq!(with("[A]\nb=c", &["x/y"], "c.desktop"), "[A]\nb=c\n\n[Default Applications]\nx/y=c.desktop\n");
        let twice = with(&with(old, &["text/html"], "c.desktop"), &["text/html"], "a.desktop");
        assert_eq!(twice.matches("text/html=").count(), 2, "never the same line twice in a section");
    }

    #[test]
    fn a_program_only_gets_what_it_can_open() {
        let (t, p) = places("types");
        choose(&p, Kind::find("web").unwrap(), "org.web.Lynx").unwrap();
        let text = std::fs::read_to_string(t.join("config/mimeapps.list")).unwrap();
        assert!(text.contains("text/html=org.web.Lynx.desktop") && !text.contains("x-scheme-handler/http="), "{text}");
        std::fs::remove_dir_all(t).unwrap();
    }
}
