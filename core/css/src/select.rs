// SPDX-License-Identifier: GPL-3.0-or-later
//! Selectors: unfolding nested ones, taking them apart, and putting them together again.

use crate::value::split;

/// The selectors of a rule inside others. `&` stands for what is around it.
pub fn nest(around: &[String], text: &str) -> Result<Vec<String>, String> {
    let mut out = vec![];
    for s in split(text, ',') {
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        check(&s)?;
        if around.is_empty() {
            if s.contains('&') {
                return Err("There is nothing around this \"&\".".into());
            }
            out.push(s);
            continue;
        }
        for a in around {
            out.push(if s.contains('&') { s.replace('&', a) } else { format!("{a} {s}") });
        }
        // `a, b { c, d { e, f { …` grows quickly. Nobody writes that many by hand.
        if out.len() > 500 {
            return Err("This stands for more than 500 selectors.".into());
        }
    }
    if out.is_empty() { Err("There is a \"{\" without a name in front.".into()) } else { Ok(out) }
}

fn check(s: &str) -> Result<(), String> {
    let strange = s.chars().find(|c| !(c.is_alphanumeric() || " .#:-_*>+~&()[]=\"'^$|%,".contains(*c)));
    match strange {
        Some(c) => Err(format!("\"{s}\" has a \"{c}\" in it, which no name can have.")),
        None if s.ends_with(['>', '+', '~', '.', '#', ':']) => Err(format!("\"{s}\" ends too early.")),
        None => Ok(()),
    }
}

/// One place in a selector: `button.app:hover` is a type, a class and a state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Compound {
    /// Empty when it isn't said, or for `*`.
    pub kind: String,
    pub id: String,
    pub classes: Vec<String>,
    /// With their colons and brackets, such as `:hover` or `:not(.active)`.
    pub states: Vec<String>,
}

impl Compound {
    pub fn has(&self, class: &str) -> bool {
        self.classes.iter().any(|c| c == class)
    }

    pub fn text(&self) -> String {
        let id = if self.id.is_empty() { String::new() } else { format!("#{}", self.id) };
        let classes: String = self.classes.iter().map(|c| format!(".{c}")).collect();
        let all = format!("{}{id}{classes}{}", self.kind, self.states.concat());
        if all.is_empty() { "*".into() } else { all }
    }
}

/// A selector taken apart: each place, and what stands between it and the one before.
pub fn parts(selector: &str) -> Vec<(char, Compound)> {
    let mut out = vec![];
    let mut between = ' ';
    for word in split(selector, ' ') {
        if let (1, Some(c @ ('>' | '+' | '~'))) = (word.chars().count(), word.chars().next()) {
            between = c;
            continue;
        }
        // `a>b` without spaces.
        let mut rest = word.as_str();
        let mut depth = 0;
        let mut start = 0;
        for (i, c) in word.char_indices() {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                '>' | '+' | '~' if depth == 0 => {
                    if i > start {
                        out.push((between, compound(&word[start..i])));
                    }
                    between = c;
                    start = i + 1;
                    rest = &word[start..];
                }
                _ => {}
            }
        }
        if !rest.is_empty() {
            out.push((between, compound(rest)));
            between = ' ';
        }
    }
    out
}

fn compound(text: &str) -> Compound {
    let mut c = Compound::default();
    let mut from = 0;
    let mut depth = 0;
    let mut pieces = vec![];
    for (i, x) in text.char_indices() {
        match x {
            '(' => depth += 1,
            ')' => depth -= 1,
            '.' | '#' | ':' | '[' if depth == 0 && i > from && !text[from..i].chars().all(|c| c == ':') => {
                pieces.push(&text[from..i]);
                from = i;
            }
            _ => {}
        }
    }
    pieces.push(&text[from..]);
    for p in pieces {
        match p.chars().next() {
            Some('.') => c.classes.push(p[1..].into()),
            Some('#') => c.id = p[1..].into(),
            Some(':' | '[') => c.states.push(p.into()),
            _ if p == "*" => {}
            _ => c.kind = p.into(),
        }
    }
    c
}

/// The opposite of [`parts`].
pub fn join(all: &[(char, Compound)]) -> String {
    let mut out = String::new();
    for (i, (between, c)) in all.iter().enumerate() {
        match (i, between) {
            (0, _) => {}
            (_, ' ') => out.push(' '),
            (_, b) => out.push_str(&format!(" {b} ")),
        }
        out.push_str(&c.text());
    }
    out
}

/// How exactly a selector says what it means. The more exact one wins: names, then classes and states, then types.
pub fn weight(selector: &str) -> (u32, u32, u32) {
    parts(selector).iter().fold((0, 0, 0), |(a, b, c), (_, p)| {
        (a + u32::from(!p.id.is_empty()), b + p.classes.len() as u32 + p.states.len() as u32, c + u32::from(!p.kind.is_empty()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_ones_unfold() {
        let n = |a: &[&str], t: &str| nest(&a.iter().map(ToString::to_string).collect::<Vec<_>>(), t);
        assert_eq!(n(&[], ".a,  .b  > c").unwrap(), [".a", ".b > c"]);
        assert_eq!(n(&[".a", ".b"], "&:hover, .c").unwrap(), [".a:hover", ".b:hover", ".a .c", ".b .c"]);
        assert_eq!(n(&[".a"], ".dark &").unwrap(), [".dark .a"]);
        assert_eq!(n(&[], ":is(.a, .b) c").unwrap(), [":is(.a, .b) c"], "a comma in brackets divides nothing");
        assert!(n(&[], "&.a").is_err() && n(&[], "a@b").is_err() && n(&[], "a >").is_err() && n(&[], "").is_err());
    }

    #[test]
    fn taken_apart_and_together() {
        for t in [
            "button.app.lit:hover",
            ".a > .b c",
            "#x .y:not(.z):nth-child(2n + 1)",
            "window:backdrop titlebar",
            "* label",
            "a::before",
            "x[title*=\"b\"] y",
        ] {
            assert_eq!(join(&parts(t)), t);
        }
        assert_eq!(join(&parts(".a>.b")), ".a > .b");
        let p = parts("button#back.flat:hover:not(.on)");
        assert_eq!((p[0].1.kind.as_str(), p[0].1.id.as_str(), p[0].1.classes.len(), p[0].1.states.len()), ("button", "back", 1, 2));
        assert!(weight("#a") > weight(".a.b.c") && weight(".a") > weight("a b c") && weight(".a b") > weight(".a"));
    }
}
