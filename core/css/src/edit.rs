// SPDX-License-Identifier: GPL-3.0-or-later
//! Changes one property in the user's file and leaves the rest as it was: comments, order and spaces.
//!
//! What is changed by sight is written here, so it must look as if somebody had written it, and it must be easy to take
//! back.

use std::path::Path;

/// A rule at the top of the file, where its text is.
struct Place {
    selector: String,
    /// From the first letter of the selector to behind the closing brace.
    from: usize,
    to: usize,
    /// Behind the opening brace.
    inside: usize,
}

/// One property in a rule: where its line begins, its name and value, and where it ends with its semicolon.
struct Line {
    from: usize,
    to: usize,
    name: String,
    value: (usize, usize),
}

fn places(text: &str) -> Vec<Place> {
    // Comments are spaces here, and every letter keeps its place.
    let plain = super::without_comments(text);
    let mut out = vec![];
    let (mut depth, mut start, mut inside, mut quote) = (0, 0, 0, None);
    for (i, c) in plain.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q || c == '\n' => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '{') => {
                if depth == 0 {
                    inside = i + 1;
                }
                depth += 1;
            }
            (None, '}') => {
                depth -= 1;
                if depth == 0 {
                    let head = &plain[start..inside - 1];
                    let from = start + head.len() - head.trim_start().len();
                    let selector = head.split_whitespace().collect::<Vec<_>>().join(" ");
                    out.push(Place { selector, from, to: i + 1, inside });
                }
                if depth <= 0 {
                    depth = 0;
                    start = i + 1;
                }
            }
            (None, ';') if depth == 0 => start = i + 1,
            _ => {}
        }
    }
    out
}

/// The properties of a rule itself, without those of rules in it.
fn lines(text: &str, p: &Place) -> Vec<Line> {
    let plain = super::without_comments(text);
    let end = p.to - 1;
    let (mut depth, mut start, mut out, mut quote) = (0, p.inside, vec![], None);
    for (i, c) in plain[p.inside..p.to].char_indices().map(|(i, c)| (i + p.inside, c)) {
        match (quote, c) {
            (Some(q), c) if c == q || c == '\n' => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(' | '{') => depth += 1,
            (None, ')') => depth -= 1,
            (None, '}') if i < end => {
                depth -= 1;
                if depth == 0 {
                    start = i + 1;
                }
            }
            (None, ';' | '}') if depth == 0 => {
                let piece = &plain[start..i];
                if let Some((name, value)) = piece.split_once(':') {
                    let from = start + piece.len() - piece.trim_start().len();
                    let v = start + name.len() + 1;
                    let begin = v + value.len() - value.trim_start().len();
                    out.push(Line {
                        from,
                        to: if c == ';' { i + 1 } else { start + piece.trim_end().len() },
                        name: name.trim().to_string(),
                        value: (begin, v + value.trim_end().len()),
                    });
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    out
}

fn same(a: &str, b: &str) -> bool {
    a == b.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the file says about a property of exactly this selector.
pub fn get(text: &str, selector: &str, property: &str) -> Option<String> {
    places(text)
        .iter()
        .filter(|p| same(&p.selector, selector))
        .find_map(|p| lines(text, p).iter().rfind(|l| l.name == property).map(|l| text[l.value.0..l.value.1].to_string()))
}

/// Everything the file says about exactly this selector.
pub fn all(text: &str, selector: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for p in places(text).iter().filter(|p| same(&p.selector, selector)) {
        for l in lines(text, p) {
            out.retain(|(n, _)| *n != l.name);
            out.push((l.name.clone(), text[l.value.0..l.value.1].to_string()));
        }
    }
    out
}

/// Sets a property, or takes it out with no value. An empty rule goes away with its last property.
pub fn set(text: &str, selector: &str, property: &str, value: Option<&str>) -> String {
    let all = places(text);
    let mine: Vec<&Place> = all.iter().filter(|p| same(&p.selector, selector)).collect();
    let mut out = text.to_string();
    // From the end, so that places further up stay right.
    let mut done = false;
    for p in mine.iter().rev() {
        let inside = lines(text, p);
        for l in inside.iter().rev().filter(|l| l.name == property) {
            match value.filter(|_| !done) {
                Some(v) => {
                    out.replace_range(l.value.0..l.value.1, v);
                    done = true;
                }
                None => {
                    let (from, to) = whole_line(&out, l.from, l.to);
                    out.replace_range(from..to, "");
                }
            }
        }
    }
    if let (Some(v), false) = (value, done) {
        out = match mine.last() {
            Some(p) => {
                let inside = lines(text, p);
                let last = inside.last();
                let indent = last.map_or_else(|| "    ".to_string(), |l| indent(text, l.from));
                let at = last.map_or(p.inside, |l| l.to);
                let semicolon = if last.is_some_and(|l| !text[..l.to].ends_with(';')) { ";" } else { "" };
                let one_line = last.is_some_and(|l| !text[p.from..l.from].contains('\n'));
                let new = if one_line { format!("{semicolon} {property}: {v};") } else { format!("{semicolon}\n{indent}{property}: {v};") };
                let mut t = text.to_string();
                t.insert_str(at, &new);
                // `{ }` becomes three lines.
                if last.is_none() && !text[p.inside..p.to - 1].contains('\n') && text[p.inside..p.to - 1].trim().is_empty() {
                    let close = at + new.len();
                    let end = close + text[p.inside..p.to - 1].len();
                    t.replace_range(close..end, "\n");
                }
                t
            }
            None => {
                let gap = match text {
                    "" => "",
                    t if t.ends_with("\n\n") => "",
                    t if t.ends_with('\n') => "\n",
                    _ => "\n\n",
                };
                format!("{text}{gap}{selector} {{\n    {property}: {v};\n}}\n")
            }
        };
    }
    if value.is_none() { without_empty(&out, selector) } else { out }
}

/// Everything about exactly this selector goes away.
pub fn clear(text: &str, selector: &str) -> String {
    all(text, selector).iter().fold(text.to_string(), |t, (n, _)| set(&t, selector, n, None))
}

/// The selectors whose pieces are hidden, to bring them back: one can't click on what isn't there.
pub fn hidden(text: &str) -> Vec<String> {
    let mut out: Vec<String> = places(text)
        .iter()
        .filter(|p| lines(text, p).iter().rfind(|l| l.name == "display").is_some_and(|l| &text[l.value.0..l.value.1] == "none"))
        .map(|p| p.selector.clone())
        .collect();
    out.dedup();
    out
}

fn indent(text: &str, at: usize) -> String {
    let begin = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[begin..at];
    if before.trim().is_empty() { before.to_string() } else { "    ".into() }
}

/// The line with its end, when nothing else is on it.
fn whole_line(text: &str, from: usize, to: usize) -> (usize, usize) {
    let begin = text[..from].rfind('\n').map_or(0, |i| i + 1);
    let end = text[to..].find('\n').map_or(text.len(), |i| to + i);
    if text[begin..from].trim().is_empty() && text[to..end].trim().is_empty() {
        (begin, (end + 1).min(text.len()))
    } else {
        let more = text[to..].len() - text[to..].trim_start_matches(' ').len();
        (from, to + more)
    }
}

/// Takes out rules for this selector with nothing in them, not even a comment.
fn without_empty(text: &str, selector: &str) -> String {
    let mut out = text.to_string();
    for p in places(text).iter().rev().filter(|p| same(&p.selector, selector) && text[p.inside..p.to - 1].trim().is_empty()) {
        let end = text[p.to..].find(|c: char| c != '\n').map_or(text.len(), |i| p.to + i.min(1));
        let before = if text[..p.from].ends_with("\n\n") { p.from - 1 } else { p.from };
        out.replace_range(before..end, "");
    }
    out
}

/// Whether a changed text still says everything it said before, apart from one property. For safety's sake: nothing is
/// written otherwise.
pub fn only_changed(before: &str, after: &str, selector: &str, property: &str) -> bool {
    let rest = |t: &str| {
        let s = super::parse(Path::new("style.css"), t);
        let rules: Vec<_> = s
            .rules
            .into_iter()
            .map(|r| {
                let mine = r.media.is_empty() && r.selectors.join(", ") == selector;
                let d = r.declarations.into_iter().filter(|d| !(mine && d.name == property)).map(|d| (d.name, d.value, d.important));
                (r.selectors, r.media, d.collect::<Vec<_>>())
            })
            .filter(|(_, _, d)| !d.is_empty())
            .collect();
        (rules, s.keyframes.len(), s.mistakes.len())
    };
    rest(before) == rest(after)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str = "/* mine: { } */\n.taskbar {\n  color: red; /* warm */\n  /* width: 3px; */\n  .app { color: blue }\n\n  background: url(\"a;b.png\");\n}\n\n.dock { color: green }\n";

    #[test]
    fn a_property_is_changed_added_and_taken_out() {
        let t = set(OWN, ".taskbar", "color", Some("#fff"));
        assert_eq!(t, OWN.replace("color: red;", "color: #fff;"));
        let t = set(OWN, ".taskbar", "--height", Some("50px"));
        assert_eq!(t, OWN.replace("b.png\");\n", "b.png\");\n  --height: 50px;\n"));
        assert_eq!(set(&t, ".taskbar", "--height", None), OWN);
        assert_eq!(set(OWN, ".dock", "margin", Some("2px")), OWN.replace("green }", "green; margin: 2px; }"));
        let t = set(OWN, ".search", "margin", Some("2px"));
        assert_eq!(t, format!("{OWN}\n.search {{\n    margin: 2px;\n}}\n"));
        assert_eq!(set(&t, ".search", "margin", None), OWN);
        assert_eq!(set("", ".a", "b", Some("c")), ".a {\n    b: c;\n}\n");
        assert_eq!(set(".a { }", ".a", "b", Some("c")), ".a {\n    b: c;\n}");
        assert_eq!(set(".a {\n}\n", ".a", "b", Some("c")), ".a {\n    b: c;\n}\n");
    }

    #[test]
    fn what_is_there_can_be_asked_for() {
        assert_eq!(get(OWN, ".taskbar", "background").as_deref(), Some("url(\"a;b.png\")"));
        assert_eq!(get(OWN, ".taskbar", "width"), None, "that is a comment");
        assert_eq!(get(OWN, ".taskbar .app", "color"), None, "a rule in a rule stays with who wrote it");
        assert_eq!(all(OWN, ".dock"), [("color".to_string(), "green".to_string())]);
        assert_eq!(clear(OWN, ".dock"), OWN.replace("\n.dock { color: green }\n", ""));
        assert_eq!(
            hidden(".a { display: none }\n.b { display: none; display: flex }\n.c  .d { color: red; display: none; }"),
            [".a", ".c .d"]
        );
    }

    #[test]
    fn whatever_is_in_the_file_the_rest_stays() {
        // Small pieces put together by chance, as somebody in a hurry would.
        let pieces = [
            "/* x { */",
            ".a {",
            " color: red;",
            "}",
            "\n",
            ".b > c{",
            "margin:1px",
            ";",
            "--x: url('}')",
            "@media print {",
            "  ",
            ".a { color: blue }",
        ];
        let mut n = 12345u64;
        let mut changed = 0;
        for _ in 0..20000 {
            let mut t = String::new();
            for _ in 0..8 {
                n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                t.push_str(pieces[(n >> 33) as usize % pieces.len()]);
            }
            for v in [Some("green"), None] {
                let after = set(&t, ".a", "color", v);
                // A broken file is refused by whoever writes, with this question.
                if super::super::parse(Path::new("s"), &t).mistakes.is_empty() {
                    assert!(only_changed(&t, &after, ".a", "color"), "{t:?}\n{after:?}");
                    assert_eq!(get(&after, ".a", "color").as_deref(), v, "{t:?}\n{after:?}");
                    changed += 1;
                }
            }
        }
        assert!(changed > 300, "{changed}");
    }
}
