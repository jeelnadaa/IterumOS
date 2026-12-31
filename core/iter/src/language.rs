// SPDX-License-Identifier: GPL-3.0-or-later
//! The language of the system: which there are, and changing it.

use serde::Serialize;

use crate::system::{Done, Root, run};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Language {
    /// Such as `de_AT`.
    pub id: String,
    /// Such as "German (Austria)".
    pub name: String,
}

const NOW: &str = "/etc/locale.conf";
const MADE: &str = "/etc/locale.gen";
const KNOWN: &str = "/usr/share/i18n/SUPPORTED";

/// Without the part that is the same for all.
fn short(id: &str) -> &str {
    id.trim().trim_end_matches(".UTF-8").trim_end_matches(".utf8")
}

/// `de_AT.UTF-8 UTF-8`, `de_AT ISO-8859-1`, `aa_ER UTF-8`: only UTF-8 can write everything.
fn supported(text: &str) -> Vec<String> {
    let mut all: Vec<String> = text
        .lines()
        .filter_map(|l| l.split_once(' '))
        .filter(|(id, set)| set.trim() == "UTF-8" && !id.starts_with("C."))
        .map(|(id, _)| id.replacen(".UTF-8", "", 1))
        .collect();
    all.sort();
    all.dedup();
    all
}

/// `language   "German"` in the file of a language.
fn quoted(text: &str, key: &str) -> Option<String> {
    let l = text.lines().find(|l| l.split_whitespace().next() == Some(key))?;
    let t = l.split('"').nth(1)?.trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// All languages this system can use, by name.
pub fn all(root: &Root) -> Vec<Language> {
    let mut all: Vec<Language> = supported(&root.read(KNOWN).unwrap_or_default())
        .into_iter()
        .map(|id| {
            let about = std::fs::read(root.at(&format!("/usr/share/i18n/locales/{id}"))).unwrap_or_default();
            let about = String::from_utf8_lossy(&about);
            let name = match (quoted(&about, "language"), quoted(&about, "territory")) {
                (Some(l), Some(t)) => format!("{l} ({t})"),
                (Some(l), None) => l,
                _ => id.clone(),
            };
            Language { id, name }
        })
        .collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

/// The language now, such as `de_AT`.
pub fn now(root: &Root) -> String {
    let text = root.read(NOW).unwrap_or_default();
    let lang = text.lines().find_map(|l| l.trim().strip_prefix("LANG=")).unwrap_or("en_US.UTF-8");
    short(lang.trim_matches('"')).to_string()
}

/// Changes it for everyone, from the next login on. Needs to be root.
pub fn choose(root: &Root, id: &str) -> Done {
    let id = short(id);
    if !supported(&root.read(KNOWN).unwrap_or_default()).iter().any(|s| s == id) {
        return Err(format!("There is no language \"{id}\". See: iter language list"));
    }
    let made = root.read(MADE).unwrap_or_default();
    root.write(MADE, &with(&made, id))?;
    if root.0 == std::path::Path::new("/") {
        run("locale-gen", &[])?;
    }
    // Other lines, such as another format for dates, stay.
    let old = root.read(NOW).unwrap_or_default();
    let rest: String = old.lines().filter(|l| !l.trim().starts_with("LANG=")).map(|l| format!("{l}\n")).collect();
    root.write(NOW, &format!("LANG={id}.UTF-8\n{rest}"))
}

/// The list of languages to make, with this one in it.
fn with(old: &str, id: &str) -> String {
    let wanted = format!("{id}.UTF-8 UTF-8");
    if old.lines().any(|l| l.trim() == wanted) {
        return old.to_string();
    }
    let end = if old.is_empty() || old.ends_with('\n') { "" } else { "\n" };
    format!("{old}{end}{wanted}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_have_names_and_can_be_chosen() {
        let t = std::env::temp_dir().join(format!("iter-language-{}", std::process::id()));
        let r = Root(t.clone());
        r.write(KNOWN, "aa_ER UTF-8\nde_AT.UTF-8 UTF-8\nde_AT ISO-8859-1\nde_DE@euro ISO-8859-15\nC.UTF-8 UTF-8\n").unwrap();
        r.write(
            "/usr/share/i18n/locales/de_AT",
            "LC_IDENTIFICATION\ntitle      \"German locale\"\nlanguage   \"Austrian German\"\nterritory  \"Austria\"\n",
        )
        .unwrap();
        r.write(MADE, "# mine\nen_US.UTF-8 UTF-8").unwrap();
        r.write(NOW, "LANG=en_US.UTF-8\nLC_TIME=de_DE.UTF-8\n").unwrap();
        assert_eq!(
            all(&r).iter().map(|l| (l.id.as_str(), l.name.as_str())).collect::<Vec<_>>(),
            [("de_AT", "Austrian German (Austria)"), ("aa_ER", "aa_ER")]
        );
        assert_eq!(now(&r), "en_US");
        choose(&r, "de_AT.UTF-8").unwrap();
        choose(&r, "de_AT").unwrap();
        assert_eq!((now(&r).as_str(), r.read(NOW).unwrap().as_str()), ("de_AT", "LANG=de_AT.UTF-8\nLC_TIME=de_DE.UTF-8\n"));
        assert_eq!(r.read(MADE).unwrap(), "# mine\nen_US.UTF-8 UTF-8\nde_AT.UTF-8 UTF-8\n");
        assert!(choose(&r, "xx_XX").is_err() && choose(&r, "de_AT\nLD_PRELOAD=x").is_err());
        std::fs::remove_dir_all(t).unwrap();
    }
}
