// SPDX-License-Identifier: GPL-3.0-or-later
//! Turns KDL text into checked values.

use std::path::{Path, PathBuf};

use iterum_schema::{ComponentInfo, Gradient, Kind, Problem, Record, Setting, Value, Values, closest, unknown};
use kdl::{KdlDocument, KdlEntry, KdlNode, KdlValue};

use crate::Diagnostic;

/// A file that parsed. `fallback` is the last version without any mistake.
#[derive(Clone, Debug)]
pub struct Source {
    pub path: PathBuf,
    pub text: String,
    pub doc: KdlDocument,
}

fn place(text: &str, offset: usize) -> (usize, usize) {
    let mut end = offset.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let before = &text[..end];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    (line, column)
}

pub fn diagnostic(path: &Path, text: &str, offset: usize, problem: Problem) -> Diagnostic {
    let (line, column) = place(text, offset);
    Diagnostic { file: path.into(), line, column, message: problem.message, hint: problem.hint }
}

/// Explains the usual mistakes in plain words. The parser's own messages are for programmers.
fn explain(text: &str, offset: usize, len: usize, message: &str) -> Problem {
    let part = text.get(offset..(offset + len).min(text.len())).unwrap_or("").trim();
    match part {
        "true" | "false" | "null" => return Problem::new(format!("\"{part}\" needs a # in front."), format!("Write #{part}.")),
        "=" => return Problem::new("There is a stray \"=\".", "Write the setting and its value with a space between: height 48"),
        "}" => return Problem::new("There is a \"}\" without a matching \"{\".", "Remove it, or add the missing \"{\"."),
        _ => {}
    }
    if message.contains("closing '}'") || message.contains("Closing '}'") {
        return Problem::new("A \"{\" is never closed.", "Add a \"}\" where the block ends.");
    }
    if message.contains("quoted string") {
        return Problem::new("A piece of text is missing its closing quote.", "Add a \" at the end of the text.");
    }
    if part.starts_with(|c: char| c.is_ascii_digit()) {
        let number: String = part.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        return Problem::new(format!("\"{part}\" isn't a number."), format!("Write only the number: {number}"));
    }
    Problem::new("This line can't be understood.", format!("{message}."))
}

pub fn parse(path: &Path, text: &str) -> Result<Source, Diagnostic> {
    match KdlDocument::parse_v2(text) {
        Ok(doc) => Ok(Source { path: path.into(), text: text.into(), doc }),
        Err(e) => {
            // A mistake inside a block also makes the block look unclosed. Report the real one.
            let closing = |d: &&kdl::KdlDiagnostic| d.message.as_deref().is_some_and(|m| m.to_lowercase().contains("closing '}'"));
            let first = e.diagnostics.iter().min_by_key(|d| (closing(d), d.span.offset()));
            Err(match first {
                Some(d) => {
                    let problem = explain(text, d.span.offset(), d.span.len(), d.message.as_deref().unwrap_or(""));
                    diagnostic(path, text, d.span.offset(), problem)
                }
                None => diagnostic(path, text, 0, Problem::new("The file can't be read.", "")),
            })
        }
    }
}

/// The blocks a component's settings are in.
pub fn blocks<'a>(info: &ComponentInfo, doc: &'a KdlDocument) -> Vec<&'a KdlDocument> {
    if info.bare {
        return vec![doc];
    }
    doc.nodes().iter().filter(|n| n.name().value() == info.name).filter_map(KdlNode::children).collect()
}

fn plain(v: &KdlValue) -> Value {
    match v {
        KdlValue::String(s) => Value::Text(s.clone()),
        KdlValue::Integer(i) => i64::try_from(*i).map_or(Value::Float(*i as f64), Value::Int),
        KdlValue::Float(f) => Value::Float(*f),
        KdlValue::Bool(b) => Value::Bool(*b),
        KdlValue::Null => Value::None,
    }
}

fn arguments(node: &KdlNode) -> impl Iterator<Item = &KdlEntry> {
    node.entries().iter().filter(|e| e.name().is_none())
}

fn offset(node: &KdlNode) -> usize {
    node.span().offset()
}

type Found = Result<Value, (usize, Problem)>;

/// Reads one line such as `height 48`.
pub fn node_value(setting: &Setting, node: &KdlNode) -> Found {
    let args: Vec<_> = arguments(node).collect();
    let at = args.first().map_or(offset(node), |e| e.span().offset());
    let fail = |p| (at, p);
    let value = match setting.kind {
        Kind::Gradient if args.len() > 1 || node.get("angle").is_some() => {
            let colors: Option<Vec<_>> = args.iter().map(|e| e.value().as_string().map(String::from)).collect();
            let angle = match node.get("angle") {
                None => Some(0),
                Some(KdlValue::Integer(i)) => i64::try_from(*i).ok(),
                Some(_) => None,
            };
            let (Some(colors), Some(angle)) = (colors, angle) else {
                return Err(fail(Problem::new(
                    format!("\"{}\" needs colours.", setting.key),
                    "For example: \"#F2B01E\" \"#C27A00\" angle=45",
                )));
            };
            Value::Gradient(Gradient { colors, angle })
        }
        _ => match args[..] {
            [one] => plain(one.value()),
            [] => {
                return Err(fail(Problem::new(format!("\"{}\" has no value.", setting.key), format!("For example: {}", example(setting)))));
            }
            _ => {
                return Err(fail(Problem::new(
                    format!("\"{}\" has more than one value.", setting.key),
                    format!("For example: {}", example(setting)),
                )));
            }
        },
    };
    setting.check(value).map_err(fail)
}

fn example(s: &Setting) -> String {
    crate::edit::node_text(s, &s.default).unwrap_or_else(|| s.key.into())
}

/// Reads one entry such as `bind "Super+E" action="open"`.
pub fn record(settings: &[Setting], node: &KdlNode) -> Result<Record, (usize, Problem)> {
    let mut out = Record::new();
    let mut positional = settings.iter().filter(|s| s.positional);
    let mut put = |s: &Setting, at: usize, value: Value| -> Result<(), (usize, Problem)> {
        if out.insert(s.key.into(), s.check(value).map_err(|p| (at, p))?).is_some() {
            return Err((at, Problem::new(format!("\"{}\" is given twice.", s.key), "Remove one.")));
        }
        Ok(())
    };
    for e in node.entries() {
        let at = e.span().offset();
        let s = match e.name() {
            None => positional
                .next()
                .ok_or_else(|| (at, Problem::new("There is a value too many.", "Give it a name, such as name=\"value\".")))?,
            Some(n) => settings.iter().find(|s| s.key == n.value()).ok_or_else(|| (at, unknown(n.value(), settings)))?,
        };
        put(s, at, plain(e.value()))?;
    }
    let mut lists: Vec<(&Setting, usize, Vec<String>)> = Vec::new();
    for child in node.children().map(KdlDocument::nodes).unwrap_or_default() {
        let name = child.name().value();
        let s = settings.iter().find(|s| s.key == name).ok_or_else(|| (offset(child), unknown(name, settings)))?;
        if matches!(s.kind, Kind::List { .. }) {
            for e in arguments(child) {
                let text = e
                    .value()
                    .as_string()
                    .ok_or_else(|| (e.span().offset(), Problem::new(format!("\"{name}\" needs text."), "Put it in quotes.")))?;
                match lists.iter_mut().find(|(l, ..)| l.key == s.key) {
                    Some((.., l)) => l.push(text.into()),
                    None => lists.push((s, offset(child), vec![text.into()])),
                }
            }
        } else {
            put(s, offset(child), node_value(s, child)?)?;
        }
    }
    for (s, at, list) in lists {
        put(s, at, Value::List(list))?;
    }
    if let Some(s) = settings.iter().find(|s| s.identity && s.positional && !out.contains_key(s.key)) {
        return Err((
            offset(node),
            Problem::new(format!("\"{}\" is missing.", s.key), format!("Write it in quotes after \"{}\".", node.name().value())),
        ));
    }
    Ok(out)
}

/// Entries mean the same when they only differ in defaults that are written out.
pub fn same(settings: &[Setting], a: &Record, b: &Record) -> bool {
    settings.iter().all(|s| a.get(s.key).unwrap_or(&s.default) == b.get(s.key).unwrap_or(&s.default))
}

pub fn same_value(setting: &Setting, a: Option<&Value>, b: Option<&Value>) -> bool {
    match (&setting.kind, a, b) {
        (Kind::Records { settings, .. }, Some(Value::Records(a)), Some(Value::Records(b))) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(settings, a, b))
        }
        _ => a == b,
    }
}

/// Every setting one file gives a component. Mistakes are reported and skipped.
pub fn component(info: &ComponentInfo, source: &Source, problems: &mut Vec<Diagnostic>) -> Values {
    let mut out = Values::new();
    let mut report = |at: usize, p: Problem| problems.push(diagnostic(&source.path, &source.text, at, p));
    for block in blocks(info, &source.doc) {
        for node in block.nodes() {
            let name = node.name().value();
            let Some(s) = info.setting(name) else {
                if !info.bare {
                    report(offset(node), unknown(name, &info.settings));
                }
                continue;
            };
            match s.kind {
                Kind::List { .. } => {
                    let mut items = Vec::new();
                    for e in arguments(node) {
                        let checked = match e.value().as_string() {
                            Some(t) => s.check(Value::List(vec![t.into()])),
                            None => Err(Problem::new(format!("\"{name}\" needs text."), "Put it in quotes.")),
                        };
                        match checked {
                            Ok(Value::List(l)) => items.extend(l),
                            Ok(_) => {}
                            Err(p) => report(e.span().offset(), p),
                        }
                    }
                    // `item` alone means "none", so a theme's list can be emptied.
                    if let Value::List(l) = out.entry(s.key).or_insert_with(|| Value::List(vec![])) {
                        l.extend(items);
                    }
                }
                Kind::Records { settings, .. } => {
                    let empty = node.entries().is_empty() && node.children().is_none();
                    let list = out.entry(s.key).or_insert_with(|| Value::Records(vec![]));
                    if empty {
                        continue;
                    }
                    match record(settings, node) {
                        Ok(r) => {
                            if let Value::Records(l) = list {
                                l.push(r);
                            }
                        }
                        Err((at, p)) => report(at, p),
                    }
                }
                _ => match node_value(s, node) {
                    Ok(v) => {
                        out.insert(s.key, v);
                    }
                    Err((at, p)) => report(at, p),
                },
            }
        }
    }
    out
}

/// Reports top-level names that belong to nothing.
pub fn strays(all: &[&'static ComponentInfo], source: &Source, problems: &mut Vec<Diagnostic>) {
    let known: Vec<&str> =
        all.iter().flat_map(|i| if i.bare { i.settings.iter().map(|s| s.key).collect() } else { vec![i.name] }).collect();
    for node in source.doc.nodes() {
        let name = node.name().value();
        if known.contains(&name) {
            continue;
        }
        let hint = match closest(name, known.iter().copied()) {
            Some(k) => format!("Did you mean \"{k}\"?"),
            None => match all.iter().find(|i| i.setting(name).is_some()) {
                Some(i) => format!("Put it inside: {} {{ }}", i.name),
                None => String::new(),
            },
        };
        problems.push(diagnostic(
            &source.path,
            &source.text,
            offset(node),
            Problem::new(format!("\"{name}\" isn't part of IterumOS."), hint),
        ));
    }
}

/// Reads a value given as words on a command line.
pub fn parse_value(setting: &Setting, words: &[&str]) -> Result<Value, Problem> {
    let one = words.join(" ");
    let nodes = |text: &str| parse(Path::new("value"), text).map(|s| s.doc).map_err(|d| Problem::new(d.message, d.hint));
    match setting.kind {
        Kind::Bool => match one.to_lowercase().as_str() {
            "true" | "#true" | "on" | "yes" | "1" => Ok(Value::Bool(true)),
            "false" | "#false" | "off" | "no" | "0" => Ok(Value::Bool(false)),
            _ => setting.check(Value::Text(one)),
        },
        Kind::Int { .. } | Kind::Float { .. } => {
            let value = one.parse::<i64>().map(Value::Int).or_else(|_| one.parse::<f64>().map(Value::Float)).unwrap_or(Value::Text(one));
            setting.check(value)
        }
        Kind::Text { .. } | Kind::Choice(_) => setting.check(Value::Text(one)),
        Kind::List { .. } => setting.check(Value::List(words.iter().map(|w| (*w).to_string()).collect())),
        Kind::Gradient => {
            let mut g = Gradient { colors: vec![], angle: 0 };
            for w in one.split_whitespace() {
                match w.strip_prefix("angle=").map(str::parse) {
                    Some(Ok(a)) => g.angle = a,
                    Some(Err(_)) => return Err(Problem::new(format!("\"{w}\" isn't an angle."), "For example: angle=45")),
                    None => g.colors.push(w.into()),
                }
            }
            setting.check(Value::Gradient(g))
        }
        Kind::Records { settings, .. } => {
            let mut all = Vec::new();
            for w in words {
                let line = if w.trim_start().starts_with(setting.key) { (*w).to_string() } else { format!("{} {w}", setting.key) };
                for node in nodes(&line)?.nodes() {
                    all.push(record(settings, node).map_err(|(_, p)| p)?);
                }
            }
            Ok(Value::Records(all))
        }
    }
}
