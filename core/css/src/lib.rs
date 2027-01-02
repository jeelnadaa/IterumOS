// SPDX-License-Identifier: GPL-3.0-or-later
//! The user's own CSS (SPEC section 5.10).
//!
//! What draws the desktop knows less than a browser: GTK has no nesting, the compositor no CSS at all, and Qt something
//! else. So the file is read here, and each of them gets what it understands.
//!
//! * [`read`] and [`parse`] make rules out of text, and name every mistake with its line.
//! * [`value`] works out variables, sums and colours.
//! * [`select`] turns nested selectors into plain ones, and our names into those of GTK.
//! * [`names`] is the list of names that users can rely on.
//! * [`settings`] finds what belongs to a setting of a part, such as `--side: left`.
//! * [`windows`] does the same for the frame of windows, which the compositor draws.
//! * [`moves`] is how windows and panels move, which is the compositor's too.
//! * [`edit`] changes one property in the file and leaves the rest alone.
//! * [`gtk`] writes the rest for GTK.

pub mod edit;
pub mod gtk;
pub mod moves;
pub mod names;
pub mod select;
pub mod settings;
pub mod value;
pub mod windows;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Something that can't be read, with its place and what to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mistake {
    pub file: PathBuf,
    pub line: usize,
    pub message: String,
    pub hint: String,
}

/// `property: value`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub name: String,
    pub value: String,
    pub important: bool,
    pub line: usize,
}

/// Plain selectors and what counts for them. Nested rules are unfolded already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub selectors: Vec<String>,
    /// Conditions of every `@media` around it.
    pub media: Vec<String>,
    pub declarations: Vec<Declaration>,
    pub file: PathBuf,
    pub line: usize,
}

/// `@keyframes`, which are given on as they are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keyframes {
    pub name: String,
    pub body: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sheet {
    pub rules: Vec<Rule>,
    pub keyframes: Vec<Keyframes>,
    pub mistakes: Vec<Mistake>,
}

/// What `@media` can ask about.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Situation {
    pub dark: bool,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    /// Size of the screen or window in pixels, where it is known.
    pub size: Option<(u32, u32)>,
}

impl Sheet {
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty() && self.keyframes.is_empty() && self.mistakes.is_empty()
    }

    /// The rules of another one come after these, so they win.
    pub fn add(&mut self, other: Self) {
        self.rules.extend(other.rules);
        self.keyframes.extend(other.keyframes);
        self.mistakes.extend(other.mistakes);
    }

    /// The rules whose conditions are met now.
    pub fn now(&self, s: Situation) -> impl Iterator<Item = &Rule> {
        self.rules.iter().filter(move |r| self.holds(r, s))
    }

    /// Whether the conditions around a rule are met now.
    pub fn holds(&self, rule: &Rule, s: Situation) -> bool {
        rule.media.iter().all(|m| meets(m, s).unwrap_or(false))
    }

    /// Every variable of `:root`, the last one of a name wins.
    pub fn variables(&self, s: Situation) -> Vec<(String, String)> {
        let mut all: Vec<(String, String)> = vec![];
        for d in self.now(s).filter(|r| r.selectors.iter().any(|s| s == ":root")).flat_map(|r| &r.declarations) {
            if let Some(name) = d.name.strip_prefix("--") {
                all.retain(|(n, _)| n != name);
                all.push((name.into(), d.value.clone()));
            }
        }
        all
    }
}

/// Whether a condition is met. `None` when it isn't understood.
fn meets(media: &str, s: Situation) -> Option<bool> {
    let text = media.trim().to_lowercase();
    // `a, b` is one of them, `a and b` is both.
    if text.contains(',') {
        let all: Vec<Option<bool>> = text.split(',').map(|p| meets(p, s)).collect();
        return if all.contains(&None) { None } else { Some(all.contains(&Some(true))) };
    }
    let mut good = true;
    for part in text.split(" and ").map(str::trim) {
        let (part, not) = part.strip_prefix("not ").map_or((part, false), |p| (p.trim(), true));
        let yes = match part {
            "all" | "screen" => true,
            "print" => false,
            p => {
                let inside = p.strip_prefix('(')?.strip_suffix(')')?;
                let (name, value) = inside.split_once(':').map_or((inside.trim(), ""), |(n, v)| (n.trim(), v.trim()));
                let px = || value::length(value).map(|v| v as u32);
                match (name, value) {
                    ("prefers-color-scheme", "dark") => s.dark,
                    ("prefers-color-scheme", "light") => !s.dark,
                    ("prefers-contrast", "more") => s.high_contrast,
                    ("prefers-contrast", "no-preference") => !s.high_contrast,
                    ("prefers-reduced-motion", "reduce") => s.reduced_motion,
                    ("prefers-reduced-motion", "no-preference") => !s.reduced_motion,
                    ("min-width", _) => s.size?.0 >= px()?,
                    ("max-width", _) => s.size?.0 <= px()?,
                    ("min-height", _) => s.size?.1 >= px()?,
                    ("max-height", _) => s.size?.1 <= px()?,
                    ("orientation", "landscape") => s.size?.0 >= s.size?.1,
                    ("orientation", "portrait") => s.size?.0 < s.size?.1,
                    _ => return None,
                }
            }
        };
        good &= yes != not;
    }
    Some(good)
}

/// Whether anything of this kind is known, whatever it answers.
fn is_condition(media: &str) -> bool {
    meets(media, Situation { size: Some((1, 1)), ..Situation::default() }).is_some()
}

/// Reads a file and what it imports. Only files in its own folder or below: a style can be shared, and must not be able to
/// look around on the PC or ask the internet for something.
pub fn read(path: &Path) -> Option<Sheet> {
    let mut seen = BTreeSet::new();
    let folder = path.parent()?;
    read_in(path, folder, &mut seen)
}

fn read_in(path: &Path, folder: &Path, seen: &mut BTreeSet<PathBuf>) -> Option<Sheet> {
    let text = match std::fs::read(path) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(_) => return None,
    };
    if !seen.insert(path.to_path_buf()) {
        return Some(Sheet::default());
    }
    let (sheet, imports) = parse_with_imports(path, &text);
    let mut all = Sheet::default();
    for (name, line) in imports {
        let bad = |message: String, hint: &str| Mistake { file: path.into(), line, message, hint: hint.into() };
        let outside = name.contains("://") || name.starts_with("//") || name.starts_with('/') || name.split('/').any(|p| p == "..");
        if outside {
            all.mistakes
                .push(bad(format!("\"{name}\" can't be used here."), "Only files in the folder of this one, such as \"my-colours.css\"."));
            continue;
        }
        match read_in(&folder.join(&name), folder, seen) {
            Some(s) => all.add(s),
            None => all.mistakes.push(bad(format!("The file \"{name}\" isn't there."), "It has to lie beside this one.")),
        }
    }
    all.add(sheet);
    Some(all)
}

/// Makes rules out of a text. Whatever can't be read is left out and named.
pub fn parse(file: &Path, text: &str) -> Sheet {
    parse_with_imports(file, text).0
}

fn parse_with_imports(file: &Path, text: &str) -> (Sheet, Vec<(String, usize)>) {
    let text = without_comments(text);
    let mut p = Parser { file, text: &text, at: 0, sheet: Sheet::default(), imports: vec![] };
    p.block(&Around::default(), false);
    (p.sheet, p.imports)
}

/// Comments become spaces, so every line keeps its number.
fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut quote: Option<char> = None;
    while let Some(c) = rest.chars().next() {
        if quote.is_none() && rest.starts_with("/*") {
            let end = rest[2..].find("*/").map_or(rest.len(), |e| e + 4);
            out.extend(rest[..end].chars().map(|c| if c == '\n' { '\n' } else { ' ' }));
            rest = &rest[end..];
            continue;
        }
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            // A quote that is never closed ends with its line.
            Some(_) if c == '\n' => quote = None,
            _ => {}
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// What a nested rule is in.
#[derive(Clone, Default)]
struct Around {
    selectors: Vec<String>,
    media: Vec<String>,
}

struct Parser<'a> {
    file: &'a Path,
    text: &'a str,
    at: usize,
    sheet: Sheet,
    imports: Vec<(String, usize)>,
}

/// What ends a piece of text.
#[derive(Clone, Copy, PartialEq)]
enum End {
    Opens,
    Semicolon,
    Closes,
    Over,
}

impl Parser<'_> {
    fn line(&self, at: usize) -> usize {
        self.text[..at.min(self.text.len())].matches('\n').count() + 1
    }

    fn mistake(&mut self, at: usize, message: impl Into<String>, hint: impl Into<String>) {
        let line = self.line(at);
        self.sheet.mistakes.push(Mistake { file: self.file.into(), line, message: message.into(), hint: hint.into() });
    }

    /// Text up to the next `{`, `;` or `}` that isn't in quotes or brackets.
    fn piece(&mut self) -> (usize, String, End) {
        let start = self.at;
        let (mut depth, mut quote) = (0i32, None);
        let rest = &self.text[start..];
        for (i, c) in rest.char_indices() {
            match quote {
                Some(q) => {
                    if c == q || c == '\n' {
                        quote = None;
                    }
                    continue;
                }
                None if c == '"' || c == '\'' => {
                    quote = Some(c);
                    continue;
                }
                None => {}
            }
            let end = match c {
                '(' | '[' => {
                    depth += 1;
                    continue;
                }
                ')' | ']' => {
                    depth -= 1;
                    continue;
                }
                '{' => End::Opens,
                // A bracket that is never closed must not swallow the rest of the file.
                '}' => End::Closes,
                ';' if depth <= 0 => End::Semicolon,
                _ => continue,
            };
            self.at = start + i + 1;
            return (self.first(start), rest[..i].trim().to_string(), end);
        }
        self.at = self.text.len();
        (self.first(start), rest.trim().to_string(), End::Over)
    }

    /// The first sign that isn't a space.
    fn first(&self, at: usize) -> usize {
        at + self.text[at..].len() - self.text[at..].trim_start().len()
    }

    /// Everything up to the matching `}`, as it is.
    fn raw(&mut self) -> String {
        let start = self.at;
        let mut depth = 1;
        for (i, c) in self.text[start..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                self.at = start + i + 1;
                return self.text[start..start + i].trim().to_string();
            }
        }
        self.at = self.text.len();
        self.text[start..].trim().to_string()
    }

    /// Reads rules and properties. `braced` when it began with a `{`, so it has to end with a `}`.
    fn block(&mut self, around: &Around, braced: bool) {
        let top = around.selectors.is_empty();
        let begin = self.at;
        let mut own: Vec<Declaration> = vec![];
        // What stands in the rule itself counts before what is nested in it, so its place is kept.
        let place = self.sheet.rules.len();
        loop {
            let (at, piece, end) = self.piece();
            match end {
                End::Opens if piece.starts_with('@') => self.at_rule(at, &piece, around),
                End::Opens if looks_like_declaration(&piece) => {
                    self.mistake(at, format!("\"{piece}\" is followed by a \"{{\"."), "Write a \";\" at the end of the line before.");
                    self.raw();
                }
                End::Opens if piece.is_empty() => {
                    self.mistake(at, "There is a \"{\" without a name in front.", "Such as: .taskbar { … }");
                    self.raw();
                }
                End::Opens => {
                    let selectors = select::nest(&around.selectors, &piece);
                    match selectors {
                        Ok(selectors) => self.block(&Around { selectors, media: around.media.clone() }, true),
                        Err(why) => {
                            self.mistake(at, why, "");
                            self.raw();
                        }
                    }
                }
                End::Semicolon | End::Closes | End::Over => {
                    if piece.starts_with('@') {
                        self.at_line(at, &piece);
                    } else if !piece.is_empty() {
                        if top {
                            self.mistake(
                                at,
                                format!("\"{}\" stands outside of every rule.", short(&piece)),
                                "Put it into one, such as :root { … }",
                            );
                        } else {
                            match declaration(&piece, self.line(at)) {
                                Ok(d) => own.push(d),
                                Err(why) => self.mistake(at, why.0, why.1),
                            }
                        }
                    }
                    match end {
                        End::Closes if !braced => self.mistake(self.at - 1, "There is a \"}\" too many.", "Remove it."),
                        End::Closes => break,
                        End::Over => {
                            if braced {
                                self.mistake(begin.saturating_sub(1), "This \"{\" is never closed.", "Add a \"}\" where the rule ends.");
                            }
                            break;
                        }
                        _ => {}
                    }
                }
            }
        }
        if !own.is_empty() && !around.selectors.is_empty() {
            let line = own[0].line;
            self.sheet.rules.insert(
                place,
                Rule { selectors: around.selectors.clone(), media: around.media.clone(), declarations: own, file: self.file.into(), line },
            );
        }
    }

    fn at_rule(&mut self, at: usize, piece: &str, around: &Around) {
        let (name, rest) = piece.split_once(char::is_whitespace).map_or((piece, ""), |(n, r)| (n, r.trim()));
        match name {
            "@media" => {
                if !is_condition(rest) {
                    self.mistake(at, format!("\"@media {rest}\" asks for something that isn't known here."), "There are prefers-color-scheme, prefers-contrast, prefers-reduced-motion, orientation, and min- and max-width and -height.");
                    self.raw();
                    return;
                }
                let mut media = around.media.clone();
                media.push(rest.into());
                self.block(&Around { selectors: around.selectors.clone(), media }, true);
            }
            "@supports" | "@layer" | "@scope" => {
                // Meant for browsers of different age. Here there is only one.
                self.block(around, true);
            }
            "@keyframes" if around.selectors.is_empty() => {
                let body = self.raw();
                if rest.is_empty() || !rest.chars().all(|c| c.is_alphanumeric() || "-_".contains(c)) {
                    self.mistake(at, "These @keyframes have no name.", "Such as: @keyframes pulse { … }");
                } else {
                    self.sheet.keyframes.retain(|k| k.name != rest);
                    self.sheet.keyframes.push(Keyframes { name: rest.into(), body });
                }
            }
            _ => {
                self.mistake(at, format!("\"{name}\" isn't known here."), "There are @import, @media and @keyframes.");
                self.raw();
            }
        }
    }

    fn at_line(&mut self, at: usize, piece: &str) {
        let (name, rest) = piece.split_once(char::is_whitespace).map_or((piece, ""), |(n, r)| (n, r.trim()));
        match name {
            "@import" => {
                let inside = rest.strip_prefix("url(").and_then(|r| r.strip_suffix(')')).unwrap_or(rest);
                let name = inside.trim().trim_matches(['"', '\'']).to_string();
                let line = self.line(at);
                self.imports.push((name, line));
            }
            "@charset" | "@namespace" => {}
            _ => self.mistake(at, format!("\"{name}\" isn't known here."), "There are @import, @media and @keyframes."),
        }
    }
}

fn short(t: &str) -> String {
    let one = t.lines().next().unwrap_or("");
    if one.chars().count() > 40 { format!("{}…", one.chars().take(40).collect::<String>()) } else { one.into() }
}

/// `color: red` in front of a `{` is a line whose `;` is missing. `a:hover` is a selector.
fn looks_like_declaration(piece: &str) -> bool {
    piece.lines().next().and_then(|l| l.split_once(':')).is_some_and(|(n, v)| {
        v.starts_with(' ') && !n.is_empty() && n.trim().chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && piece.contains('\n')
    })
}

fn declaration(piece: &str, line: usize) -> Result<Declaration, (String, String)> {
    let Some((name, value)) = piece.split_once(':') else {
        return Err((format!("\"{}\" has no value.", short(piece)), "Write it like: color: red;".into()));
    };
    let name = name.trim();
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || "-_".contains(c)) {
        return Err((format!("\"{}\" is no name of a property.", short(name)), "Perhaps the \";\" before it is missing.".into()));
    }
    let value = value.trim();
    let (value, important) = match value.to_lowercase().strip_suffix("!important") {
        Some(v) => (value[..v.len()].trim(), true),
        None => (value, false),
    };
    if value.is_empty() {
        return Err((format!("\"{name}\" has no value."), String::new()));
    }
    // `a: b` two times in one piece: the end of the first line is missing.
    let next = value
        .lines()
        .skip(1)
        .find(|l| l.trim().split_once(": ").is_some_and(|(n, _)| n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')));
    if let Some(next) = next {
        return Err((format!("After \"{name}\" a \";\" is missing."), format!("It has to stand before \"{}\".", short(next.trim()))));
    }
    // Names of our own may have capital letters, those of CSS don't care.
    let name = if name.starts_with("--") { name.to_string() } else { name.to_lowercase() };
    Ok(Declaration { name, value: value.split_whitespace().collect::<Vec<_>>().join(" "), important, line })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(t: &str) -> Sheet {
        parse(Path::new("style.css"), t)
    }

    fn plain(s: &Sheet) -> Vec<String> {
        s.rules
            .iter()
            .map(|r| {
                let d: Vec<String> = r.declarations.iter().map(|d| format!("{}:{}", d.name, d.value)).collect();
                format!("{}{{{}}}{}", r.selectors.join(","), d.join(";"), r.media.join("&"))
            })
            .collect()
    }

    #[test]
    fn rules_nest_and_keep_their_order() {
        let s = sheet(
            "/* one\n two */ .taskbar, .dock {\n  color: red;\n  .app { opacity: .5; &:hover { opacity: 1 } }\n  &.edge { --side: left }\n  background: url(\"a;b}.png\");\n}\n:root { --A-b: 1px }",
        );
        assert_eq!(s.mistakes, []);
        assert_eq!(
            plain(&s),
            [
                ".taskbar,.dock{color:red;background:url(\"a;b}.png\")}",
                ".taskbar .app,.dock .app{opacity:.5}",
                ".taskbar .app:hover,.dock .app:hover{opacity:1}",
                ".taskbar.edge,.dock.edge{--side:left}",
                ":root{--A-b:1px}"
            ]
        );
        assert_eq!((s.rules[0].line, s.rules[1].line), (3, 4));
    }

    #[test]
    fn mistakes_are_named_and_the_rest_stays() {
        for (text, line, words) in [
            (".a { color red; }\n.b { top: 1px }", 1, "no value"),
            (".a {\n color: red\n top: 1px;\n}\n.b { top: 1px }", 2, "\";\" is missing"),
            (".a { color: red; } }\n.b { top: 1px }", 1, "too many"),
            (".b { top: 1px }\n.a {\n color: red;", 2, "never closed"),
            ("color: red;\n.b { top: 1px }", 1, "outside"),
            ("@font-face { a: b }\n.b { top: 1px }", 1, "isn't known"),
            ("@media (min-colors: 3) { .a { top: 1px } }\n.b { top: 1px }", 1, "asks for something"),
            ("@media print { .a { top: 1px } } }\n.b { top: 1px }", 1, "too many"),
            (".a { to p: 3px; }\n.b { top: 1px }", 1, "no name of a property"),
            ("{ top: 2px }\n.b { top: 1px }", 1, "without a name"),
        ] {
            let s = sheet(text);
            assert!(
                s.mistakes.len() == 1 && s.mistakes[0].line == line && s.mistakes[0].message.contains(words),
                "{text}\n{:?}",
                s.mistakes
            );
            assert!(plain(&s).iter().any(|r| r == ".b{top:1px}"), "{text}\n{:?}", plain(&s));
        }
    }

    #[test]
    fn nothing_makes_it_fall_over() {
        for t in [
            "",
            "{",
            "}",
            "}}}{{{",
            "@",
            "@media",
            "@media {",
            "a{b:c",
            "a{\"",
            "/*",
            "a{b:c;;;}",
            "a{:}",
            "&{a:b}",
            "a{&{}}",
            "é{ü:ö}",
            "a{b:'c\n;d:e}",
            "((((",
            "a[{}]{b:c}",
        ] {
            let _ = sheet(t);
        }
        // Every start of a real file.
        let real = ".taskbar { background: linear-gradient(to right, #111, #222); .app { &:hover { transform: scale(1.1) } } } @media (prefers-color-scheme: dark) { :root { --a: 1 } }";
        for i in 0..real.len() {
            let _ = sheet(&real[..i]);
            let _ = sheet(&real[i..]);
        }
    }

    #[test]
    fn conditions() {
        let s = Situation { dark: true, size: Some((1920, 1080)), ..Situation::default() };
        for (m, want) in [
            ("(prefers-color-scheme: dark)", Some(true)),
            ("not (prefers-color-scheme: dark)", Some(false)),
            ("screen and (min-width: 1000px) and (prefers-color-scheme: dark)", Some(true)),
            ("(max-width: 1000px), (orientation: landscape)", Some(true)),
            ("(max-width: 1000px)", Some(false)),
            ("print", Some(false)),
            ("(colour: 3)", None),
        ] {
            assert_eq!(meets(m, s), want, "{m}");
        }
        let all = sheet(":root { --c: 1 } @media (prefers-color-scheme: dark) { :root { --c: 2; --d: 3 } }");
        assert_eq!(all.variables(s), [("c".into(), "2".into()), ("d".into(), "3".into())]);
        assert_eq!(all.variables(Situation::default()), [("c".into(), "1".into())]);
    }

    #[test]
    fn only_files_of_its_own_folder() {
        let d = std::env::temp_dir().join(format!("iterum-css-{}", std::process::id()));
        std::fs::create_dir_all(d.join("parts")).unwrap();
        let w = |n: &str, t: &str| std::fs::write(d.join(n), t).unwrap();
        w(
            "style.css",
            "@import \"colours.css\";\n@import url('parts/bar.css');\n@import \"../secret.css\";\n@import \"https://example.org/a.css\";\n@import \"gone.css\";\n.a { top: 1px }",
        );
        w("colours.css", "@import \"style.css\";\n:root { --c: 1 }");
        w("parts/bar.css", ".bar { top: 2px }");
        let s = read(&d.join("style.css")).unwrap();
        assert_eq!(plain(&s), [":root{--c:1}", ".bar{top:2px}", ".a{top:1px}"]);
        assert_eq!(s.mistakes.iter().map(|m| m.line).collect::<Vec<_>>(), [3, 4, 5]);
        assert!(read(&d.join("no.css")).is_none());
        std::fs::remove_dir_all(d).unwrap();
    }
}
