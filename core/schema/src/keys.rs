// SPDX-License-Identifier: GPL-3.0-or-later
//! Key combinations such as `Super+Shift+S`, written one way everywhere.

use crate::Problem;

pub const MODIFIERS: [&str; 4] = ["Super", "Ctrl", "Alt", "Shift"];

/// Names people use, and the name we use.
const ALIASES: [(&str, &str); 36] = [
    ("win", "Super"),
    ("windows", "Super"),
    ("logo", "Super"),
    ("meta", "Super"),
    ("mod4", "Super"),
    ("cmd", "Super"),
    ("control", "Ctrl"),
    ("option", "Alt"),
    ("mod1", "Alt"),
    ("escape", "Esc"),
    ("return", "Enter"),
    ("del", "Delete"),
    ("ins", "Insert"),
    ("pgup", "PageUp"),
    ("pgdn", "PageDown"),
    ("prior", "PageUp"),
    ("next", "PageDown"),
    ("spacebar", "Space"),
    ("page_up", "PageUp"),
    ("page_down", "PageDown"),
    ("printscreen", "Print"),
    ("prtsc", "Print"),
    ("plus", "+"),
    ("minus", "-"),
    ("equal", "="),
    ("comma", ","),
    ("period", "."),
    ("slash", "/"),
    ("semicolon", ";"),
    ("apostrophe", "'"),
    ("grave", "`"),
    ("backslash", "\\"),
    ("bracketleft", "["),
    ("bracketright", "]"),
    ("mouse:272", "MouseLeft"),
    ("mouse:273", "MouseRight"),
];

/// Keys with a fixed spelling. Letters, digits, punctuation, F-keys and XF86 names are also allowed.
pub const NAMED: [&str; 31] = [
    "Esc",
    "Tab",
    "Enter",
    "Space",
    "Backspace",
    "Delete",
    "Insert",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Left",
    "Right",
    "Up",
    "Down",
    "Print",
    "Pause",
    "Menu",
    "CapsLock",
    "NumLock",
    "ScrollLock",
    "MouseLeft",
    "MouseRight",
    "MouseMiddle",
    "MouseBack",
    "MouseForward",
    "WheelUp",
    "WheelDown",
    "WheelLeft",
    "WheelRight",
    "KP_Enter",
];

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Combo {
    /// In the order of [`MODIFIERS`].
    pub modifiers: [bool; 4],
    /// Empty when the shortcut is modifiers alone, such as `Super`.
    pub key: String,
}

impl std::fmt::Display for Combo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts: Vec<&str> = MODIFIERS.iter().zip(self.modifiers).filter(|(_, on)| *on).map(|(m, _)| *m).collect();
        if !self.key.is_empty() {
            parts.push(&self.key);
        }
        f.write_str(&parts.join("+"))
    }
}

pub fn parse(text: &str) -> Result<Combo, Problem> {
    let mut combo = Combo::default();
    let trimmed = text.trim();
    // "Super++" means Super and the plus key.
    let (body, plus) = match trimmed.strip_suffix('+') {
        Some(rest) if rest.is_empty() || rest.ends_with('+') => (rest.trim_end_matches('+'), true),
        _ => (trimmed, false),
    };
    let parts = body.split('+').map(str::trim).filter(|_| !body.is_empty()).chain(plus.then_some("plus"));
    for part in parts {
        if part.is_empty() {
            return Err(Problem::new(format!("\"{text}\" isn't a shortcut."), "Write it like \"Super+Shift+S\"."));
        }
        let name = one(part)?;
        if let Some(i) = MODIFIERS.iter().position(|m| *m == name) {
            if combo.modifiers[i] {
                return Err(Problem::new(format!("\"{text}\" has {name} twice."), "Remove one."));
            }
            combo.modifiers[i] = true;
        } else if combo.key.is_empty() {
            combo.key = name;
        } else {
            return Err(Problem::new(
                format!("\"{text}\" has two keys, {} and {name}.", combo.key),
                "Use one key with any of Super, Ctrl, Alt and Shift.",
            ));
        }
    }
    if combo == Combo::default() {
        return Err(Problem::new("The shortcut is empty.", "Write it like \"Super+Shift+S\"."));
    }
    Ok(combo)
}

fn one(part: &str) -> Result<String, Problem> {
    let lower = part.to_lowercase();
    if let Some((_, name)) = ALIASES.iter().find(|(a, _)| *a == lower) {
        return Ok((*name).into());
    }
    if let Some(name) = MODIFIERS.iter().chain(&NAMED).find(|n| n.to_lowercase() == lower) {
        return Ok((*name).into());
    }
    if part.chars().count() == 1 {
        return Ok(part.to_uppercase());
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok())
        && (1..=24).contains(&n)
    {
        return Ok(format!("F{n}"));
    }
    if part.starts_with("XF86") || part.starts_with("KP_") || (part.starts_with("code:") && part[5..].parse::<u32>().is_ok()) {
        return Ok(part.into());
    }
    let hint = match crate::closest(
        &lower,
        MODIFIERS
            .iter()
            .chain(&NAMED)
            .copied()
            .collect::<Vec<_>>()
            .iter()
            .map(|s| s.to_lowercase())
            .collect::<Vec<_>>()
            .iter()
            .map(String::as_str),
    ) {
        Some(k) => format!("Did you mean \"{}\"?", one(k).unwrap_or_default()),
        None => "Use a letter, a number, or a name such as Enter, Left or F5.".into(),
    };
    Err(Problem::new(format!("There is no key \"{part}\"."), hint))
}

/// The name for a key as xkb calls it, such as `Prior` or `odiaeresis`.
pub fn from_keysym(name: &str, character: Option<char>) -> Option<String> {
    if name == "ISO_Left_Tab" {
        return Some("Tab".into());
    }
    if name.starts_with("KP_") {
        return Some(name.into());
    }
    let printable = character.filter(|c| !c.is_control() && !c.is_whitespace());
    match printable {
        Some(c) => Some(c.to_uppercase().collect()),
        None => one(name).ok(),
    }
}

pub fn normalize(text: &str) -> Result<String, Problem> {
    parse(text).map(|c| c.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_spelling_for_every_way_to_write_it() {
        for (given, want) in [
            ("super+e", "Super+E"),
            ("shift + WIN+s", "Super+Shift+S"),
            ("Ctrl+Shift+Escape", "Ctrl+Shift+Esc"),
            ("Super", "Super"),
            ("alt+f4", "Alt+F4"),
            ("Super++", "Super++"),
            ("+", "+"),
            ("Super+plus", "Super++"),
            ("Super+.", "Super+."),
            ("Super+mouse:272", "Super+MouseLeft"),
            ("XF86AudioMute", "XF86AudioMute"),
            ("super+é", "Super+É"),
            ("code:21", "code:21"),
        ] {
            assert_eq!(normalize(given).as_deref(), Ok(want), "{given}");
            assert_eq!(normalize(want).as_deref(), Ok(want), "stable: {want}");
        }
    }

    #[test]
    fn mistakes_are_explained() {
        assert!(normalize("Super+Entre").unwrap_err().hint.contains("Enter"));
        assert!(normalize("Super+A+B").unwrap_err().message.contains("two keys"));
        assert!(normalize("Super+Super+A").is_err());
        for bad in ["", " ", "Super+ +A", "F25", "code:x", "hello"] {
            assert!(normalize(bad).is_err(), "{bad:?}");
        }
    }
}
