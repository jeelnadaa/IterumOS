// SPDX-License-Identifier: GPL-3.0-or-later
//! What an add-on says about itself, in its `addon.kdl`.

use std::path::{Path, PathBuf};

use kdl::KdlDocument;
use serde::Serialize;

/// One thing an add-on may do. It starts without any.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case", tag = "kind", content = "what")]
pub enum Right {
    /// Ask one web server, by its name.
    Network(String),
    /// Read what is in a folder.
    Files(String),
    /// Read and change what is in a folder.
    Change(String),
    /// Start one program.
    Run(String),
    Clipboard,
    Notifications,
}

impl Right {
    pub fn parse(kind: &str, what: &str) -> Result<Self, String> {
        let need =
            |ok: bool, m: &str| if ok { Ok(what.to_string()) } else { Err(format!("\"{kind}\" needs {m}, but it says \"{what}\".")) };
        let host = !what.is_empty() && what.contains('.') && what.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
        // Never everything at once, and nothing hidden: keys and passwords of other programs are there.
        let folder =
            what.strip_prefix("~/").is_some_and(|f| !f.is_empty() && !f.starts_with('.') && !f.contains("/.") && !f.contains(".."));
        Ok(match kind {
            "network" => Self::Network(need(host, "the name of a server, such as api.example.org")?.to_lowercase()),
            "files" => Self::Files(need(folder, "a folder such as ~/Music")?),
            "change" => Self::Change(need(folder, "a folder such as ~/Notes")?),
            "run" => Self::Run(need(!what.is_empty() && !what.contains(['/', ' ']), "the name of one program")?),
            "clipboard" => Self::Clipboard,
            "notifications" => Self::Notifications,
            _ => return Err(format!("\"{kind}\" isn't something an add-on can ask for.")),
        })
    }

    /// As it is written in files: a word, and what it is for.
    pub fn words(&self) -> (&'static str, &str) {
        match self {
            Self::Network(w) => ("network", w),
            Self::Files(w) => ("files", w),
            Self::Change(w) => ("change", w),
            Self::Run(w) => ("run", w),
            Self::Clipboard => ("clipboard", ""),
            Self::Notifications => ("notifications", ""),
        }
    }

    /// What it means, for somebody who has to decide.
    pub fn plain(&self) -> String {
        match self {
            Self::Network(w) => format!("Send to and get from {w} on the internet"),
            Self::Files(w) => format!("Read your files in {w}"),
            Self::Change(w) => format!("Read, change and delete your files in {w}"),
            Self::Run(w) => format!("Start the program {w}, which can do everything you can"),
            Self::Clipboard => "Read and change what you copied".into(),
            Self::Notifications => "Show messages".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Manifest {
    /// Its folder has the same name.
    pub name: String,
    pub title: String,
    pub about: String,
    pub version: String,
    pub author: String,
    pub license: String,
    pub wants: Vec<Right>,
    #[serde(skip)]
    pub folder: PathBuf,
}

/// The largest program an add-on may be. Ours have about 100 KB.
const LARGEST: u64 = 8 << 20;

impl Manifest {
    pub fn read(folder: &Path) -> Result<Self, String> {
        let file = folder.join("addon.kdl");
        let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let m = Self::parse(&text, folder)?;
        let wasm = std::fs::metadata(m.program()).map_err(|_| format!("{} has no addon.wasm.", m.name))?;
        if wasm.len() > LARGEST { Err(format!("{} is too large.", m.name)) } else { Ok(m) }
    }

    /// `folder` is where it lies, and has the same name.
    pub fn parse(text: &str, folder: &Path) -> Result<Self, String> {
        let d: KdlDocument = text.parse().map_err(|e: kdl::KdlError| format!("addon.kdl can't be read: {e}"))?;
        let node = d.get("addon").ok_or("addon.kdl has no \"addon\".")?;
        let name = node.get(0).and_then(|v| v.as_string()).unwrap_or_default().to_string();
        if name.is_empty() || name.len() > 40 || !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
            return Err("The name of an add-on has only small letters, digits and \"-\".".into());
        }
        if folder.file_name().is_none_or(|f| f.to_string_lossy() != name) {
            return Err(format!("The folder has to be called \"{name}\", like the add-on."));
        }
        let inside = node.children().ok_or("addon.kdl says nothing about it.")?;
        let text = |k: &str| {
            inside.get(k).and_then(|n| n.get(0)).and_then(|v| v.as_string()).unwrap_or_default().chars().take(300).collect::<String>()
        };
        let mut wants = Vec::new();
        for n in inside.nodes().iter().filter(|n| n.name().value() == "wants") {
            let word = |i: usize| n.get(i).and_then(|v| v.as_string()).unwrap_or_default();
            let r = Right::parse(word(0), word(1))?;
            if !wants.contains(&r) {
                wants.push(r);
            }
        }
        let title = Some(text("title")).filter(|t| !t.is_empty()).unwrap_or_else(|| name.clone());
        Ok(Self {
            title,
            about: text("about"),
            version: text("version"),
            author: text("author"),
            license: text("license"),
            wants,
            folder: folder.into(),
            name,
        })
    }

    pub fn program(&self) -> PathBuf {
        self.folder.join("addon.wasm")
    }
}

/// Where add-ons are: first those of the user, then those that come with the system.
pub fn folders() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()));
    let own = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    let mut all = vec![own.unwrap_or_else(|| home.join(".local/share"))];
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    all.extend(system.split(':').map(PathBuf::from));
    all.into_iter().map(|d| d.join("iterum/addons")).collect()
}

/// Every add-on of this PC. One of the user hides one of the system with the same name.
pub fn all(folders: &[PathBuf]) -> Vec<Manifest> {
    let mut out: Vec<Manifest> = Vec::new();
    for f in folders.iter().filter_map(|f| std::fs::read_dir(f).ok()).flatten().flatten() {
        match Manifest::read(&f.path()) {
            Ok(m) if out.iter().all(|o| o.name != m.name) => out.push(m),
            Ok(_) => {}
            Err(e) => eprintln!("{}: {e}", f.path().display()),
        }
    }
    out.sort_by_key(|m| m.title.to_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(inside: &str) -> Result<Manifest, String> {
        Manifest::parse(&format!("addon \"clock\" {{\n{inside}\n}}\n"), Path::new("/x/clock"))
    }

    #[test]
    fn what_it_wants_is_read_and_said_plainly() {
        let m =
            parse("title \"A clock\"\nwants \"network\" \"API.example.org\"\nwants \"files\" \"~/Music\"\nwants \"clipboard\"").unwrap();
        assert_eq!(m.wants, [Right::Network("api.example.org".into()), Right::Files("~/Music".into()), Right::Clipboard]);
        assert!(m.wants[0].plain().contains("api.example.org"));
        for r in &m.wants {
            let (kind, what) = r.words();
            assert_eq!(&Right::parse(kind, what).unwrap(), r);
        }
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        for bad in [
            "wants \"everything\"",
            "wants \"network\" \"*\"",
            "wants \"network\" \"a.b/c\"",
            "wants \"network\"",
            "wants \"files\" \"/etc\"",
            "wants \"files\" \"~/../other\"",
            "wants \"change\" \"~/\"",
            "wants \"files\" \"~/\"",
            "wants \"files\" \"~/.ssh\"",
            "wants \"files\" \"~/Music/.secret\"",
            "wants \"run\" \"/tmp/x\"",
            "wants \"run\" \"sh -c x\"",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(Manifest::parse("addon \"../x\" { }", Path::new("/x/x")).is_err());
        assert!(Manifest::parse("addon \"other\" { title \"x\"; }", Path::new("/x/clock")).unwrap_err().contains("has to be called"));
    }
}
