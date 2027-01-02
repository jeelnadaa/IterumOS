// SPDX-License-Identifier: GPL-3.0-or-later
//! Typing languages that have more letters than a keyboard has keys.

use iterum_schema::{Choice, Component};

#[derive(Choice, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    /// Chinese by its sound, in Latin letters (Pinyin).
    #[choice(title = "Chinese (Pinyin)")]
    Pinyin,
    /// Chinese by the shape of the signs (Wubi).
    #[choice(title = "Chinese (Wubi)")]
    Wubi,
    /// Chinese by the shape of the signs, as in Hong Kong and Taiwan (Cangjie).
    #[choice(title = "Chinese (Cangjie)")]
    Cangjie,
    /// Japanese, by its sound in Latin letters or kana.
    Japanese,
    /// Korean letters become syllables while you type.
    Korean,
    /// Vietnamese accents by letters or numbers.
    Vietnamese,
    /// Thai, which checks the order of its signs.
    Thai,
}

/// For languages with more letters than keys, such as Chinese. `Ctrl+Space` goes from one to the next and back.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(group = "Input", file = "input", title = "Typing other scripts")]
pub struct Typing {
    /// The languages you type, besides your keyboard as it is. What is needed for them is offered to be installed.
    #[setting(node = "use", title = "Languages")]
    pub languages: Vec<Script>,
}

impl Script {
    /// What fcitx calls it, and the packages it comes in.
    pub fn engine(self) -> (&'static str, &'static str) {
        match self {
            Self::Pinyin => ("pinyin", "fcitx5-chinese-addons"),
            Self::Wubi => ("wbx", "fcitx5-chinese-addons"),
            Self::Cangjie => ("cangjie", "fcitx5-chinese-addons"),
            Self::Japanese => ("mozc", "fcitx5-mozc"),
            Self::Korean => ("hangul", "fcitx5-hangul"),
            Self::Vietnamese => ("unikey", "fcitx5-unikey"),
            Self::Thai => ("libthai", "fcitx5-libthai"),
        }
    }
}

impl Typing {
    /// The list of fcitx: the keyboard as it is, then the languages.
    pub fn profile(&self, layout: &str) -> String {
        use std::fmt::Write as _;
        let first = layout.split(',').next().unwrap_or("us").trim();
        let first = if first.is_empty() || !first.bytes().all(|b| b.is_ascii_alphanumeric()) { "us" } else { first };
        let mut t = format!(
            "[Groups/0]\nName=IterumOS\nDefault Layout={first}\nDefaultIM={}\n\n",
            self.languages.first().map_or("", |l| l.engine().0)
        );
        let own = format!("keyboard-{first}");
        for (i, name) in std::iter::once(own.as_str()).chain(self.languages.iter().map(|l| l.engine().0)).enumerate() {
            let _ = write!(t, "[Groups/0/Items/{i}]\nName={name}\nLayout=\n\n");
        }
        t + "[GroupOrder]\n0=IterumOS\n"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_comes_first() {
        let t = Typing { languages: vec![Script::Korean, Script::Pinyin] }.profile("de,us");
        assert!(t.contains("Default Layout=de\nDefaultIM=hangul\n"), "{t}");
        assert!(t.contains("[Groups/0/Items/0]\nName=keyboard-de\n") && t.contains("[Groups/0/Items/2]\nName=pinyin\n"), "{t}");
        assert!(Typing { languages: vec![] }.profile("us]\n[x").contains("Layout=us\n"), "nothing else gets into the file");
    }
}
