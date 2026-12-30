// SPDX-License-Identifier: GPL-3.0-or-later
//! Changes one setting inside KDL text.
//!
//! The text is cut and joined at the places the parser reports. Nothing is
//! printed anew except the changed line, so the rest stays byte for byte.

use std::ops::Range;

use iterum_schema::{ComponentInfo, Kind, Record, Setting, Value};
use kdl::{KdlDocument, KdlNode};

use crate::read;

pub fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control()
                || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}' | '\u{2028}' | '\u{2029}' | '\u{85}') =>
            {
                out.push_str(&format!("\\u{{{:x}}}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A value as it stands in a file. `None` for lists, which are several lines.
fn value_text(value: &Value) -> Option<String> {
    Some(match value {
        Value::None => "#null".into(),
        Value::Bool(b) => format!("#{b}"),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => {
            let short = f.to_string();
            if short.contains(['.', 'e']) { short } else { format!("{short}.0") }
        }
        Value::Text(t) => quote(t),
        Value::Gradient(g) => {
            let mut parts: Vec<_> = g.colors.iter().map(|c| quote(c)).collect();
            if g.angle != 0 {
                parts.push(format!("angle={}", g.angle));
            }
            parts.join(" ")
        }
        Value::List(_) | Value::Records(_) => return None,
    })
}

pub fn node_text(setting: &Setting, value: &Value) -> Option<String> {
    Some(format!("{} {}", setting.key, value_text(value)?))
}

fn record_text(name: &str, settings: &[Setting], record: &Record, indent: &str) -> String {
    let mut line = name.to_string();
    let mut children = Vec::new();
    for s in settings.iter().filter(|s| s.positional) {
        if let Some(v) = record.get(s.key).and_then(value_text) {
            line.push(' ');
            line.push_str(&v);
        }
    }
    for s in settings.iter().filter(|s| !s.positional) {
        match record.get(s.key) {
            None | Some(Value::None) => {}
            Some(Value::List(l)) => children.extend(l.iter().map(|t| format!("{} {}", s.key, quote(t)))),
            Some(v @ Value::Gradient(_)) => children.extend(node_text(s, v)),
            Some(v) if s.child => children.extend(node_text(s, v)),
            Some(v) => {
                if let Some(v) = value_text(v) {
                    line.push_str(&format!(" {}={v}", s.key));
                }
            }
        }
    }
    if !children.is_empty() {
        line.push_str(" {\n");
        for c in children {
            line.push_str(&format!("{indent}    {c}\n"));
        }
        line.push_str(indent);
        line.push('}');
    }
    line
}

/// A place settings can go: the whole file, or inside `name { }`.
struct Block<'a> {
    text: &'a str,
    nodes: Vec<&'a KdlNode>,
    /// Where the closing brace is. `None` for the whole file.
    close: Option<usize>,
    indent: String,
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

fn span(node: &KdlNode, text: &str) -> Range<usize> {
    let start = node.span().offset();
    let end = (start + node.span().len()).min(text.len());
    start..start + text[start..end].trim_end().len()
}

/// The rest of the line holds nothing but an optional `;` and a comment.
fn last_on_line(text: &str, end: usize) -> bool {
    let rest = text[end..].split('\n').next().unwrap_or("").trim();
    let rest = rest.strip_prefix(';').unwrap_or(rest).trim_start();
    rest.is_empty() || rest.starts_with("//")
}

fn first_on_line(text: &str, start: usize) -> bool {
    text[line_start(text, start)..start].trim().is_empty()
}

impl<'a> Block<'a> {
    fn whole(text: &'a str, doc: &'a KdlDocument) -> Self {
        Self { text, nodes: doc.nodes().iter().collect(), close: None, indent: String::new() }
    }

    fn inside(text: &'a str, node: &'a KdlNode) -> Option<Self> {
        let range = span(node, text);
        let close = range.start + text[range].rfind('}')?;
        let nodes: Vec<_> = node.children()?.nodes().iter().collect();
        let outer = &text[line_start(text, node.span().offset())..node.span().offset()];
        let outer: String = outer.chars().take_while(|c| c.is_whitespace()).collect();
        let indent = nodes
            .iter()
            .map(|n| n.span().offset())
            .find(|s| first_on_line(text, *s))
            .map_or_else(|| format!("{outer}    "), |s| text[line_start(text, s)..s].to_string());
        Some(Self { text, nodes, close: Some(close), indent })
    }

    /// Where a new line goes, and the text to put there.
    fn insertion(&self, after: Option<&KdlNode>, lines: &[String]) -> (Range<usize>, String) {
        let text = self.text;
        let block = |lines: &[String]| lines.iter().map(|l| format!("{}{l}\n", self.indent)).collect::<String>();
        if let Some(node) = after {
            let end = span(node, text).end;
            if last_on_line(text, end) {
                return match text[end..].find('\n') {
                    Some(i) => (end + i + 1..end + i + 1, block(lines)),
                    None => (text.len()..text.len(), format!("\n{}", block(lines).trim_end_matches('\n'))),
                };
            }
            return (end..end, lines.iter().map(|l| format!("; {l}")).collect());
        }
        match self.close {
            None => {
                let gap = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
                (text.len()..text.len(), format!("{gap}{}", block(lines)))
            }
            Some(close) => {
                let start = line_start(text, close);
                if first_on_line(text, close) {
                    return (start..start, block(lines));
                }
                let before = text[..close].trim_end();
                if before.ends_with('{') {
                    let outer = self.indent.strip_suffix("    ").unwrap_or("");
                    return (before.len()..close, format!("\n{}{outer}", block(lines)));
                }
                let gap = if before.ends_with(';') { " " } else { "; " };
                (before.len()..close, format!("{gap}{} ", lines.join("; ")))
            }
        }
    }

    fn removal(&self, node: &KdlNode) -> Range<usize> {
        let r = span(node, self.text);
        if first_on_line(self.text, r.start) && last_on_line(self.text, r.end) {
            let end = self.text[r.end..].find('\n').map_or(self.text.len(), |i| r.end + i + 1);
            return line_start(self.text, r.start)..end;
        }
        let rest = &self.text[r.end..];
        let skipped = rest.len() - rest.trim_start_matches([' ', '\t']).trim_start_matches(';').trim_start_matches([' ', '\t']).len();
        if first_on_line(self.text, r.start) || rest.trim_start_matches([' ', '\t']).starts_with(';') {
            return r.start..r.end + skipped;
        }
        // Last of several on a line: also take the ";" before it.
        let before = self.text[..r.start].trim_end_matches([' ', '\t']);
        before.strip_suffix(';').map_or(r.start, |b| b.trim_end().len())..r.end
    }
}

fn splice(text: &str, mut cuts: Vec<(Range<usize>, String)>) -> String {
    let mut out = text.to_string();
    cuts.sort_by_key(|(r, _)| (r.start, r.end));
    // Two removals on one line can both claim the ";" between them.
    let mut done = 0;
    for (range, _) in &mut cuts {
        range.start = range.start.max(done);
        range.end = range.end.max(range.start);
        done = range.end;
    }
    for (range, new) in cuts.into_iter().rev() {
        out.replace_range(range, &new);
    }
    out
}

/// Changes one plain setting inside a block. `None` removes it.
fn set_plain(block: &Block<'_>, setting: &Setting, value: Option<&Value>) -> Vec<(Range<usize>, String)> {
    let text = block.text;
    let found: Vec<_> = block.nodes.iter().filter(|n| n.name().value() == setting.key).collect();
    let Some(value) = value else {
        return found.iter().map(|n| (block.removal(n), String::new())).collect();
    };
    let new = value_text(value).expect("not a list");
    let Some(node) = found.last() else {
        return vec![block.insertion(None, &[format!("{} {new}", setting.key)])];
    };
    let entries = node.entries();
    match (entries.first(), entries.last()) {
        (Some(a), Some(b)) => {
            let start = a.span().offset();
            let end = b.span().offset() + b.span().len();
            let end = start + text[start..end].trim_end().len();
            vec![(start..end, new)]
        }
        _ => {
            let at = node.span().offset() + node.name().span().len();
            vec![(at..at, format!(" {new}"))]
        }
    }
}

/// Changes an existing entry, keeping its comments and the order of its parts.
fn update_record(text: &str, settings: &[Setting], old: &Record, new: &Record, indent: &str) -> Option<String> {
    let mut current = text.to_string();
    for s in settings {
        let (before, after) = (old.get(s.key), new.get(s.key).filter(|v| **v != Value::None));
        if before.unwrap_or(&s.default) == after.unwrap_or(&s.default) {
            continue;
        }
        let doc = KdlDocument::parse_v2(&current).ok()?;
        let node = doc.nodes().first()?;
        if s.positional || matches!(s.kind, Kind::List { .. }) {
            return None;
        }
        let property = node.entries().iter().find(|e| e.name().is_some_and(|n| n.value() == s.key));
        let cuts = if let Some(e) = property {
            let start = e.span().offset();
            let end = start + e.span().len();
            match after.and_then(value_text) {
                Some(_) if matches!(s.kind, Kind::Gradient) => return None,
                Some(v) => {
                    let repr = e.format().map_or(0, |f| f.value_repr.len());
                    vec![(end - repr..end, v)]
                }
                None => vec![(current[..start].trim_end().len()..end, String::new())],
            }
        } else if node.children().is_some() {
            let mut block = Block::inside(&current, node)?;
            if !block.nodes.iter().any(|n| first_on_line(&current, n.span().offset())) {
                block.indent = format!("{indent}    ");
            }
            if after.is_some() && !s.child && !block.nodes.iter().any(|n| n.name().value() == s.key) {
                let at = property_end(node, &current);
                vec![(at..at, format!(" {}={}", s.key, value_text(after?)?))]
            } else {
                set_plain(&block, s, after)
            }
        } else {
            let after = after?;
            let at = property_end(node, &current);
            if s.child || matches!(s.kind, Kind::Gradient) {
                vec![(at..at, format!(" {{\n{indent}    {}\n{indent}}}", node_text(s, after)?))]
            } else {
                vec![(at..at, format!(" {}={}", s.key, value_text(after)?))]
            }
        };
        current = splice(&current, cuts);
    }
    Some(current)
}

fn property_end(node: &KdlNode, text: &str) -> usize {
    node.entries().last().map_or(node.span().offset() + node.name().span().len(), |e| {
        let start = e.span().offset();
        start + text[start..start + e.span().len()].trim_end().len()
    })
}

/// Makes the lines called `setting.key` match `wanted`, moving as few as possible.
fn set_lines(block: &Block<'_>, name: &str, wanted: &[(Option<usize>, String)]) -> Vec<(Range<usize>, String)> {
    let text = block.text;
    let nodes: Vec<_> = block.nodes.iter().copied().filter(|n| n.name().value() == name).collect();
    // The longest run of lines that are already in the right order stays put.
    let olds: Vec<usize> = wanted.iter().filter_map(|(o, _)| *o).collect();
    let mut best: Vec<Vec<usize>> = Vec::new();
    for (i, old) in olds.iter().enumerate() {
        let longest = (0..i).filter(|j| olds[*j] < *old).max_by_key(|j| best[*j].len());
        let mut run = longest.map_or_else(Vec::new, |j: usize| best[j].clone());
        run.push(*old);
        best.push(run);
    }
    let kept = best.into_iter().max_by_key(Vec::len).unwrap_or_default();

    let mut cuts = Vec::new();
    let mut after: Option<usize> = None;
    let mut waiting: Vec<String> = Vec::new();
    // Puts new lines between two lines that stay. Lines that go away there are
    // overwritten first, so the text around them stays valid.
    let place = |cuts: &mut Vec<(Range<usize>, String)>, after: Option<usize>, next: usize, waiting: &mut Vec<String>| {
        let mut lines = std::mem::take(waiting).into_iter();
        let mut last = after;
        for (i, node) in nodes.iter().enumerate().take(next).skip(after.map_or(0, |i| i + 1)) {
            match lines.next() {
                Some(line) => {
                    cuts.push((span(node, text), line));
                    last = Some(i);
                }
                None => cuts.push((block.removal(node), String::new())),
            }
        }
        let lines: Vec<String> = lines.collect();
        if lines.is_empty() {
            return;
        }
        cuts.push(match (last, nodes.get(next).map(|n| span(n, text).start)) {
            (Some(i), _) => block.insertion(Some(nodes[i]), &lines),
            (None, None) => block.insertion(None, &lines),
            (None, Some(s)) if first_on_line(text, s) => {
                let at = line_start(text, s);
                (at..at, lines.iter().map(|l| format!("{}{l}\n", block.indent)).collect())
            }
            (None, Some(s)) => (s..s, lines.iter().map(|l| format!("{l}; ")).collect()),
        });
    };
    for (old, line) in wanted {
        match old {
            Some(i) if kept.contains(i) => {
                place(&mut cuts, after, *i, &mut waiting);
                after = Some(*i);
                let r = span(nodes[*i], text);
                if text[r.clone()] != **line {
                    cuts.push((r, line.clone()));
                }
            }
            _ => waiting.push(line.clone()),
        }
    }
    place(&mut cuts, after, nodes.len(), &mut waiting);
    cuts
}

fn set_in_block(block: &Block<'_>, setting: &Setting, value: Option<&Value>) -> Vec<(Range<usize>, String)> {
    let nodes: Vec<_> = block.nodes.iter().copied().filter(|n| n.name().value() == setting.key).collect();
    let text = |n: &KdlNode| block.text[span(n, block.text)].to_string();
    let wanted: Vec<(Option<usize>, String)> = match (&setting.kind, value) {
        (Kind::List { .. } | Kind::Records { .. }, None) => vec![],
        (Kind::List { .. }, Some(Value::List(l))) if l.is_empty() => vec![(None, setting.key.into())],
        (Kind::List { .. }, Some(Value::List(l))) => {
            let old: Vec<Vec<String>> =
                nodes.iter().map(|n| n.entries().iter().filter_map(|e| e.value().as_string().map(String::from)).collect()).collect();
            let mut used = vec![false; nodes.len()];
            l.iter()
                .map(|t| match (0..nodes.len()).find(|i| !used[*i] && old[*i].len() == 1 && old[*i][0] == *t) {
                    Some(i) => {
                        used[i] = true;
                        (Some(i), text(nodes[i]))
                    }
                    None => (None, format!("{} {}", setting.key, quote(t))),
                })
                .collect()
        }
        (Kind::Records { settings, .. }, Some(Value::Records(l))) => {
            if l.is_empty() {
                vec![(None, setting.key.into())]
            } else {
                let old: Vec<Option<Record>> = nodes.iter().map(|n| read::record(settings, n).ok()).collect();
                let twins = |a: &Record, b: &Record| {
                    settings.iter().filter(|s| s.identity).all(|s| a.get(s.key).unwrap_or(&s.default) == b.get(s.key).unwrap_or(&s.default))
                };
                let has_identity = settings.iter().any(|s| s.identity);
                let mut used = vec![false; nodes.len()];
                let mut chosen: Vec<Option<usize>> = vec![None; l.len()];
                for exact in [true, false] {
                    for (n, r) in l.iter().enumerate() {
                        if chosen[n].is_some() {
                            continue;
                        }
                        let fits = |i: usize| {
                            old[i].as_ref().is_some_and(|o| {
                                if exact {
                                    read::same(settings, o, r)
                                } else if has_identity {
                                    twins(o, r)
                                } else {
                                    i == n
                                }
                            })
                        };
                        if let Some(i) = (0..nodes.len()).find(|i| !used[*i] && fits(*i)) {
                            used[i] = true;
                            chosen[n] = Some(i);
                        }
                    }
                }
                l.iter()
                    .zip(chosen)
                    .map(|(r, i)| {
                        let new = || record_text(setting.key, settings, r, &block.indent);
                        let line = match i {
                            Some(i) => {
                                let old_record = old[i].as_ref().expect("matched");
                                if read::same(settings, old_record, r) {
                                    text(nodes[i])
                                } else {
                                    update_record(&text(nodes[i]), settings, old_record, r, &block.indent).unwrap_or_else(new)
                                }
                            }
                            None => new(),
                        };
                        (i, line)
                    })
                    .collect()
            }
        }
        _ => return set_plain(block, setting, value),
    };
    set_lines(block, setting.key, &wanted)
}

/// Returns the text with one setting changed, or removed when `value` is `None`.
pub fn set(text: &str, doc: &KdlDocument, info: &ComponentInfo, setting: &Setting, value: Option<&Value>) -> String {
    let homes: Vec<&KdlNode> = doc.nodes().iter().filter(|n| !info.bare && n.name().value() == info.name).collect();
    if info.bare {
        return splice(text, set_in_block(&Block::whole(text, doc), setting, value));
    }
    let blocks: Vec<Block<'_>> = homes.iter().filter_map(|n| Block::inside(text, n)).collect();
    let has = |b: &Block<'_>| b.nodes.iter().any(|n| n.name().value() == setting.key);
    // With several blocks of one name, the last one that has the setting counts.
    let target = blocks.iter().rposition(has).or(blocks.len().checked_sub(1));
    let mut cuts = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        if Some(i) == target {
            cuts.extend(set_in_block(b, setting, value));
        } else if has(b) && (value.is_none() || matches!(setting.kind, Kind::List { .. } | Kind::Records { .. })) {
            cuts.extend(set_in_block(b, setting, None));
        }
    }
    if target.is_none() && value.is_some() {
        let mut start = splice(text, vec![]);
        if let Some(n) = homes.last() {
            // `taskbar` without a block
            let end = span(n, text).end;
            start.insert_str(end, " {\n}");
        } else {
            if !start.is_empty() && !start.ends_with('\n') {
                start.push('\n');
            }
            start.push_str(&format!("{} {{\n}}\n", info.name));
        }
        if let Ok(doc) = KdlDocument::parse_v2(&start)
            && let Some(b) = doc.nodes().iter().rfind(|n| n.name().value() == info.name).and_then(|n| Block::inside(&start, n))
        {
            return splice(&start, set_in_block(&b, setting, value));
        }
    }
    splice(text, cuts)
}

/// The lines that set a value, as they would stand in a new file.
pub fn snippet(info: &ComponentInfo, setting: &Setting, value: &Value) -> String {
    set("", &KdlDocument::new(), info, setting, Some(value))
}
