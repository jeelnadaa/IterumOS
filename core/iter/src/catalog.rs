// SPDX-License-Identifier: GPL-3.0-or-later
//! The programs that can be installed, with names, pictures and descriptions people understand.
//!
//! The lists are AppStream files. Arch has them in the package `archlinux-appstream-data`, and
//! Flatpak fetches the one of Flathub. Nothing is asked over the network here.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use flate2::bufread::GzDecoder;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde::Serialize;

use crate::packages::Source;
use crate::system::Done;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Program {
    /// The name to install it with: a package, or the id of a Flatpak.
    pub install: String,
    pub id: String,
    /// The name of its file in the Start menu. Often the id, but not always.
    pub file: String,
    pub name: String,
    pub summary: String,
    pub description: String,
    pub icon: Option<PathBuf>,
    pub categories: Vec<String>,
    pub license: String,
    pub homepage: String,
    pub developer: String,
    pub source: Option<Source>,
}

/// The sections of the Store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Section {
    Create,
    Work,
    Play,
    Build,
    Tools,
}

impl Section {
    pub const ALL: [Self; 5] = [Self::Create, Self::Work, Self::Play, Self::Build, Self::Tools];

    pub fn name(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Work => "work",
            Self::Play => "play",
            Self::Build => "build",
            Self::Tools => "tools",
        }
    }

    pub fn find(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Whether a program belongs here. The first section that fits has it.
    pub fn of(p: &Program) -> Self {
        let has = |all: &[&str]| p.categories.iter().any(|c| all.contains(&c.as_str()));
        if has(&["Game"]) {
            Self::Play
        } else if has(&["Development"]) {
            Self::Build
        } else if has(&["Graphics", "AudioVideo", "Audio", "Video", "Photography"]) {
            Self::Create
        } else if has(&["Office", "Education", "Science", "Network"]) {
            Self::Work
        } else {
            Self::Tools
        }
    }
}

/// Programs that are a good start, for the first page. Only names: whatever isn't in the lists is left out.
pub const GOOD: [&str; 18] = [
    "gimp",
    "libreoffice-fresh",
    "vlc",
    "krita",
    "thunderbird",
    "inkscape",
    "blender",
    "obs-studio",
    "steam",
    "kdenlive",
    "signal-desktop",
    "audacity",
    "telegram-desktop",
    "code",
    "keepassxc",
    "darktable",
    "gnome-maps",
    "calibre",
];

/// A subject for the top of the first page. Another one each week.
pub struct Theme {
    pub title: &'static str,
    pub words: &'static str,
    pub programs: &'static [&'static str],
}

pub const THEMES: [Theme; 5] = [
    Theme {
        title: "Make music from nothing",
        words: "Programs to record, cut and mix. All free.",
        programs: &["ardour", "lmms", "audacity", "musescore", "hydrogen", "mixxx"],
    },
    Theme {
        title: "Bring out the light in your photos",
        words: "Develop, retouch and sort pictures. All free.",
        programs: &["darktable", "gimp", "rawtherapee", "digikam", "krita", "hugin"],
    },
    Theme {
        title: "Tell it as a film",
        words: "Record, cut and animate. All free.",
        programs: &["kdenlive", "obs-studio", "shotcut", "blender", "synfigstudio", "handbrake"],
    },
    Theme {
        title: "Write something long",
        words: "Letters, books and papers. All free.",
        programs: &["libreoffice-fresh", "calibre", "ghostwriter", "focuswriter", "scribus", "apostrophe"],
    },
    Theme {
        title: "Learn how things work",
        words: "Stars, maps and numbers. All free.",
        programs: &["stellarium", "gnome-maps", "marble", "kalzium", "geogebra", "step"],
    },
];

/// The theme for a day, counted in seconds since 1970.
pub fn theme_of(seconds: u64) -> &'static Theme {
    // 1 January 1970 was a Thursday. The week begins on Monday.
    &THEMES[((seconds / 86_400 + 3) / 7) as usize % THEMES.len()]
}

const ARCH: &str = "/usr/share/swcatalog";
const FLATHUB: &str = "/var/lib/flatpak/appstream/flathub/x86_64/active";

/// Everything that can be installed on this PC, by name.
pub fn read(lang: &str) -> Vec<Program> {
    let mut all = Vec::new();
    // Another folder is for tests.
    let arch = std::env::var_os("ITERUM_CATALOG").map_or_else(|| ARCH.into(), PathBuf::from);
    for list in ["core", "extra", "multilib"] {
        let icons = arch.join(format!("icons/archlinux-arch-{list}"));
        if let Ok(p) = read_file(&arch.join(format!("xml/{list}.xml.gz")), &icons, Source::Arch, lang) {
            all.extend(p);
        }
    }
    let place = Path::new(FLATHUB);
    if let Ok(p) = read_file(&place.join("appstream.xml.gz"), &place.join("icons"), Source::Flathub, lang) {
        all.extend(p);
    }
    tidy(all)
}

/// One entry for each program and source, by name.
fn tidy(mut all: Vec<Program>) -> Vec<Program> {
    all.sort_by_cached_key(|p| (p.name.to_lowercase(), p.source, p.install.clone()));
    all.dedup_by(|a, b| a.source == b.source && a.install == b.install);
    all
}

fn read_file(file: &Path, icons: &Path, source: Source, lang: &str) -> Done<Vec<Program>> {
    let f = File::open(file).map_err(|e| format!("{}: {e}", file.display()))?;
    parse(BufReader::with_capacity(1 << 16, GzDecoder::new(BufReader::new(f))), icons, source, lang)
}

/// A text in the best language so far. More is better.
#[derive(Default)]
struct Best(u8, String);

impl Best {
    fn take(&mut self, rank: u8, text: String) {
        if rank > self.0 {
            *self = Self(rank, text);
        }
    }
}

/// `de_AT.UTF-8`, as programs hear it, and `de-AT`, as the lists write it.
fn rank(tag: Option<&str>, lang: &str) -> u8 {
    let clean = |t: &str| t.split(['.', '@']).next().unwrap_or("").replace('_', "-").to_lowercase();
    let (want, short) = (clean(lang), clean(lang).split('-').next().unwrap_or("").to_string());
    match tag.map(clean) {
        None => 1,
        Some(t) if t == want => 4,
        Some(t) if t == short => 3,
        Some(t) if t.split('-').next() == Some(&short) && !short.is_empty() => 2,
        Some(_) => 0,
    }
}

fn attribute(e: &BytesStart, name: &str) -> Option<String> {
    let a = e.try_get_attribute(name).ok()??;
    Some(String::from_utf8_lossy(&a.value).into_owned())
}

fn parse(from: impl BufRead, icons: &Path, source: Source, lang: &str) -> Done<Vec<Program>> {
    let mut r = Reader::from_reader(from);
    let (mut buffer, mut all) = (Vec::new(), Vec::new());
    let mut p: Option<Program> = None;
    let (mut name, mut summary, mut developer, mut description) = (Best::default(), Best::default(), Best::default(), Best::default());
    // Where we are inside a program, and the text there.
    let (mut path, mut text): (Vec<String>, String) = (Vec::new(), String::new());
    let (mut mine, mut long, mut long_rank, mut icon) = (0, String::new(), 0, (0, None));
    loop {
        buffer.clear();
        match r.read_event_into(&mut buffer).map_err(|e| format!("The list of programs can't be read: {e}"))? {
            Event::Eof => break,
            Event::Start(e) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                if tag == "component" {
                    let kind = attribute(&e, "type").unwrap_or_default();
                    p = matches!(kind.as_str(), "desktop-application" | "desktop" | "console-application")
                        .then(|| Program { source: Some(source), ..Program::default() });
                    if kind == "console-application" {
                        p = None;
                    }
                    (name, summary, developer, description) = Default::default();
                    icon = (0, None);
                    path.clear();
                    continue;
                }
                if p.is_none() {
                    continue;
                }
                match (path.len(), tag.as_str()) {
                    (0, "name" | "summary" | "developer_name") | (1, "name" | "p" | "li") => {
                        mine = rank(attribute(&e, "xml:lang").as_deref(), lang)
                    }
                    (0, "description") => {
                        long.clear();
                        long_rank = rank(attribute(&e, "xml:lang").as_deref(), lang);
                    }
                    (0, "icon") => {
                        mine = 0;
                        if attribute(&e, "type").as_deref() == Some("cached") {
                            mine = match attribute(&e, "width").as_deref() {
                                Some("128") => 3,
                                Some("64") => 2,
                                _ => 1,
                            };
                        }
                    }
                    _ => {}
                }
                path.push(tag);
                text.clear();
            }
            Event::Text(t) => {
                if p.is_some() {
                    text.push_str(&t.decode().map_err(|e| e.to_string())?);
                }
            }
            Event::GeneralRef(e) => {
                if p.is_some() {
                    let name = String::from_utf8_lossy(&e).into_owned();
                    let known = quick_xml::escape::unescape(&format!("&{name};")).map(std::borrow::Cow::into_owned);
                    text.push_str(&known.unwrap_or_default());
                }
            }
            Event::CData(t) => {
                if p.is_some() {
                    text.push_str(&String::from_utf8_lossy(&t));
                }
            }
            Event::End(e) => {
                if e.local_name().as_ref() == b"component" {
                    if let Some(mut done) = p.take() {
                        done.name = std::mem::take(&mut name.1);
                        done.summary = std::mem::take(&mut summary.1);
                        done.developer = std::mem::take(&mut developer.1);
                        done.description = std::mem::take(&mut description.1).trim().to_string();
                        done.icon = icon.1.take();
                        if done.file.is_empty() {
                            done.file = done.id.clone();
                        }
                        if source == Source::Flathub {
                            done.install = done.id.clone();
                        }
                        if !done.name.is_empty() && !done.install.is_empty() {
                            all.push(done);
                        }
                    }
                    continue;
                }
                let Some(q) = &mut p else { continue };
                path.pop();
                let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
                let around: Vec<&str> = path.iter().map(String::as_str).collect();
                match (around.as_slice(), e.local_name().as_ref()) {
                    ([], b"id") => q.id = t.strip_suffix(".desktop").unwrap_or(&t).to_string(),
                    ([], b"launchable") if q.file.is_empty() => q.file = t.strip_suffix(".desktop").unwrap_or(&t).to_string(),
                    ([], b"pkgname") => q.install = t,
                    ([], b"name") => name.take(mine, t),
                    ([], b"summary") => summary.take(mine, t),
                    ([], b"developer_name") | (["developer"], b"name") => developer.take(mine, t),
                    ([], b"project_license") => q.license = t,
                    ([], b"url") if q.homepage.is_empty() && t.starts_with("https://") => q.homepage = t,
                    (["categories"], b"category") => q.categories.push(t),
                    ([], b"icon") if mine > icon.0 && !t.contains('/') => {
                        let size = ["48x48", "64x64", "128x128"][usize::from(mine) - 1];
                        icon = (mine, Some(icons.join(size).join(t)));
                    }
                    (["description", ..], b"p") if !t.is_empty() => {
                        long.push_str(&t);
                        long.push_str("\n\n");
                    }
                    (["description", ..], b"li") if !t.is_empty() => {
                        long.push_str(&format!("•  {t}\n"));
                    }
                    (["description", ..], b"ul" | b"ol") => long.push('\n'),
                    ([], b"description") => description.take(long_rank, std::mem::take(&mut long)),
                    _ => {}
                }
                text.clear();
            }
            _ => {}
        }
    }
    Ok(all)
}

/// The programs that fit the words best, first those whose name does.
pub fn search<'a>(all: &'a [Program], words: &str) -> Vec<&'a Program> {
    let wanted: Vec<String> = words.to_lowercase().split_whitespace().map(String::from).collect();
    if wanted.is_empty() {
        return vec![];
    }
    let mut hits: Vec<(u8, &Program)> = all
        .iter()
        .filter_map(|p| {
            let (name, package, summary) = (p.name.to_lowercase(), p.install.to_lowercase(), p.summary.to_lowercase());
            let mut worst = 0;
            for w in &wanted {
                worst = worst.max(if name == *w || package == *w {
                    0
                } else if name.starts_with(w.as_str()) {
                    1
                } else if name.contains(w.as_str()) || package.contains(w.as_str()) {
                    2
                } else if summary.contains(w.as_str()) {
                    3
                } else if p.categories.iter().any(|c| c.to_lowercase() == *w) {
                    4
                } else if p.description.to_lowercase().contains(w.as_str()) {
                    5
                } else {
                    return None;
                });
            }
            Some((worst, p))
        })
        .collect();
    hits.sort_by_key(|(n, _)| *n);
    hits.into_iter().map(|(_, p)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"<?xml version="1.0"?><components version="1.0" origin="x">
<component type="desktop-application"><id>org.paint.Paint.desktop</id><pkgname>paint</pkgname>
 <name xml:lang="de">Malen</name><name>Paint</name><name xml:lang="de-AT">Mahlen</name>
 <summary>Draw &amp; colour</summary><summary xml:lang="de">Zeichnen</summary>
 <description xml:lang="de"><p>Auf Deutsch.</p></description>
 <description><p>First
   part.</p><ul><li>One</li><li>Two</li></ul><p>Last.</p></description>
 <icon type="cached" height="48" width="48">paint_s.png</icon><icon type="cached" height="128" width="128">paint_l.png</icon><icon type="stock">paint</icon>
 <categories><category>Graphics</category><category>2DGraphics</category></categories>
 <developer id="x"><name>Ada</name></developer><project_license>GPL-3.0+</project_license>
 <url type="homepage">https://paint.example</url><url type="bugtracker">https://bugs.example</url>
 <releases><release version="1"><description><p>Not this one</p></description></release></releases></component>
<component type="addon"><id>paint.more</id><pkgname>paint-more</pkgname><name>More</name></component>
<component type="desktop-application"><id>game</id><launchable type="desktop-id">net.chess.desktop</launchable><pkgname>chess</pkgname><name>Chess</name><summary>Paint the board</summary><categories><category>Game</category></categories>
 <icon type="cached" width="64">../../etc/x.png</icon></component>
</components>"#;

    fn list(source: Source, lang: &str) -> Vec<Program> {
        tidy(parse(LIST.as_bytes(), Path::new("/i"), source, lang).unwrap())
    }

    #[test]
    fn programs_are_read_in_the_language_of_the_user() {
        let all = list(Source::Arch, "en_GB.UTF-8");
        assert_eq!(all.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Chess", "Paint"], "extras for programs aren't programs");
        let p = &all[1];
        assert_eq!((p.id.as_str(), p.install.as_str(), p.summary.as_str()), ("org.paint.Paint", "paint", "Draw & colour"));
        assert_eq!(p.description, "First part.\n\n•  One\n•  Two\n\nLast.");
        assert_eq!(p.icon.as_deref(), Some(Path::new("/i/128x128/paint_l.png")));
        assert_eq!((p.developer.as_str(), p.license.as_str(), p.homepage.as_str()), ("Ada", "GPL-3.0+", "https://paint.example"));
        assert_eq!((all[0].file.as_str(), p.file.as_str()), ("net.chess", "org.paint.Paint"));
        assert_eq!(all[0].icon, None, "a name can't lead out of the folder");

        let de = &list(Source::Arch, "de_DE.UTF-8")[1];
        assert_eq!((de.name.as_str(), de.summary.as_str(), de.description.as_str()), ("Malen", "Zeichnen", "Auf Deutsch."));
        assert_eq!(list(Source::Arch, "de_AT")[1].name, "Mahlen");
        assert_eq!(list(Source::Flathub, "C")[1].install, "org.paint.Paint");
    }

    #[test]
    fn names_count_more_than_descriptions() {
        let all = list(Source::Arch, "C");
        let found = |w: &str| search(&all, w).iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        assert_eq!(found("paint"), ["Paint", "Chess"]);
        assert_eq!(found("PAINT board"), ["Chess"], "every word has to be there");
        assert_eq!(found("last"), ["Paint"]);
        assert!(found("").is_empty() && found("nothing").is_empty());
    }

    #[test]
    fn every_program_has_a_section() {
        let all = list(Source::Arch, "C");
        assert_eq!((Section::of(&all[0]), Section::of(&all[1])), (Section::Play, Section::Create));
        assert_eq!(Section::of(&Program::default()), Section::Tools);
        for s in Section::ALL {
            assert_eq!(Section::find(s.name()), Some(s));
        }
    }

    #[test]
    fn a_theme_stays_from_monday_to_sunday() {
        let monday = 1_798_416_000; // 28 December 2026
        let title = |s| theme_of(s).title;
        assert_eq!(title(monday), title(monday + 7 * 86_400 - 1));
        assert_ne!(title(monday), title(monday + 7 * 86_400));
        assert_ne!(title(monday), title(monday - 1));
    }

    #[test]
    fn a_damaged_list_is_an_error_and_not_a_crash() {
        for bad in ["<components><component type=\"desktop-application\"><name>x</id>", "<a", "\u{0}"] {
            let _ = parse(bad.as_bytes(), Path::new("/i"), Source::Arch, "C");
        }
        assert!(read_file(Path::new("/nowhere"), Path::new("/i"), Source::Arch, "C").is_err());
    }
}
