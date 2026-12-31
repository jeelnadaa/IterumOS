// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads `hyprland.lua`, the format since version 0.55.
//!
//! The file is **never run**. A config from the internet is a program and could do anything. Only what
//! such files usually have is understood: values, tables, variables, joined texts, sums, counting
//! loops, and calls of `hl.…`. Anything else is reported.

use std::collections::BTreeMap;

use super::{Bind, Item, Line, Notes, Rule};

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Name(String),
    Text(String),
    Number(f64),
    Sign(&'static str),
}

const SIGNS: [&str; 23] =
    ["..", "==", "~=", "<=", ">=", "(", ")", "{", "}", "[", "]", ",", ";", "=", ".", ":", "+", "-", "*", "/", "%", "<", ">"];
/// Many times more than anyone has shortcuts.
const MOST: usize = 5000;

fn tokens(text: &str) -> Result<Vec<(usize, Token)>, String> {
    let c: Vec<char> = text.chars().collect();
    let (mut i, mut line, mut out) = (0, 1, Vec::new());
    while i < c.len() {
        let x = c[i];
        let starts = |s: &str| s.chars().enumerate().all(|(k, y)| c.get(i + k) == Some(&y));
        if x == '\n' {
            line += 1;
            i += 1;
        } else if x.is_whitespace() {
            i += 1;
        } else if starts("--[[") || starts("[[") {
            let comment = starts("--");
            let from = i + if comment { 4 } else { 2 };
            let end = (from..c.len()).find(|k| c[*k] == ']' && c.get(k + 1) == Some(&']')).unwrap_or(c.len());
            let inside: String = c[from.min(end)..end].iter().collect();
            if !comment {
                out.push((line, Token::Text(inside.clone())));
            }
            line += inside.matches('\n').count();
            i = end + 2;
        } else if starts("--") {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
        } else if x == '"' || x == '\'' {
            let mut t = String::new();
            i += 1;
            loop {
                match c.get(i) {
                    None | Some('\n') => return Err(format!("line {line}: a text without an end")),
                    Some(y) if *y == x => break,
                    Some('\\') => {
                        i += 1;
                        t.push(match c.get(i) {
                            Some('n') => '\n',
                            Some('t') => '\t',
                            Some(y) => *y,
                            None => return Err(format!("line {line}: a text without an end")),
                        });
                    }
                    Some(y) => t.push(*y),
                }
                i += 1;
            }
            i += 1;
            out.push((line, Token::Text(t)));
        } else if x.is_ascii_digit() || (x == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit)) {
            let from = i;
            let hex = starts("0x") || starts("0X");
            i += if hex { 2 } else { 0 };
            while i < c.len() && (c[i].is_ascii_alphanumeric() || (c[i] == '.' && !hex && c.get(i + 1) != Some(&'.'))) {
                i += 1;
            }
            let t: String = c[from..i].iter().collect();
            let n = if hex { u64::from_str_radix(&t[2..], 16).ok().map(|n| n as f64) } else { t.parse().ok() };
            out.push((line, Token::Number(n.ok_or_else(|| format!("line {line}: {t} isn't a number"))?)));
        } else if x.is_alphabetic() || x == '_' {
            let from = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push((line, Token::Name(c[from..i].iter().collect())));
        } else if let Some(s) = SIGNS.iter().find(|s| starts(s)) {
            out.push((line, Token::Sign(s)));
            i += s.len();
        } else {
            i += 1;
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
pub enum V {
    Nil,
    Bool(bool),
    Number(f64),
    Text(String),
    /// With names, or without for a list.
    Table(Vec<(Option<String>, V)>),
    /// `hl.dsp.window.close()`, not carried out.
    Call(String, Vec<V>),
    /// What stands between `function()` and `end`, by the places of its words.
    Function(usize, usize),
}

impl V {
    pub fn text(&self) -> String {
        match self {
            Self::Text(t) => t.clone(),
            Self::Number(n) if n.fract() == 0.0 && n.abs() < 1e15 => format!("{}", *n as i64),
            Self::Number(n) => format!("{n}"),
            Self::Bool(b) => b.to_string(),
            _ => String::new(),
        }
    }

    fn get(&self, key: &str) -> Option<&V> {
        match self {
            Self::Table(t) => t.iter().find(|(k, _)| k.as_deref() == Some(key)).map(|(_, v)| v),
            _ => None,
        }
    }

    fn list(&self) -> Vec<&V> {
        match self {
            Self::Table(t) => t.iter().filter(|(k, _)| k.is_none()).map(|(_, v)| v).collect(),
            _ => vec![],
        }
    }

    fn yes(&self, key: &str) -> bool {
        self.get(key) == Some(&V::Bool(true))
    }

    fn pairs(&self) -> Vec<(String, String)> {
        match self {
            Self::Table(t) => t.iter().filter_map(|(k, v)| Some((k.clone()?, v.text()))).collect(),
            _ => vec![],
        }
    }
}

pub struct Reader {
    words: Vec<(usize, Token)>,
    at: usize,
    vars: BTreeMap<String, V>,
    mode: String,
    file: String,
    pub items: Vec<(Line, Item)>,
    pub notes: Notes,
}

impl Reader {
    pub fn new(text: &str, file: &str) -> Result<Self, String> {
        Ok(Self {
            words: tokens(text)?,
            at: 0,
            vars: BTreeMap::new(),
            mode: String::new(),
            file: file.into(),
            items: vec![],
            notes: vec![],
        })
    }

    fn line(&self) -> Line {
        let n = self.words.get(self.at.min(self.words.len().saturating_sub(1))).map_or(0, |w| w.0);
        Line { file: self.file.clone(), number: n }
    }

    fn peek(&self) -> Option<&Token> {
        self.words.get(self.at).map(|w| &w.1)
    }

    fn is(&self, s: &str) -> bool {
        match self.peek() {
            Some(Token::Sign(x)) => *x == s,
            Some(Token::Name(x)) => x == s,
            _ => false,
        }
    }

    fn take(&mut self, s: &str) -> bool {
        let yes = self.is(s);
        self.at += usize::from(yes);
        yes
    }

    /// Everything until the end of the file or the part that `end` closes.
    pub fn read(&mut self) {
        self.until(self.words.len());
    }

    fn until(&mut self, end: usize) {
        while self.at < end {
            let (from, line) = (self.at, self.line());
            if self.items.len() > MOST {
                self.notes.push((line, "too much for one file".into()));
                self.at = end;
                return;
            }
            if let Err(e) = self.statement(end) {
                self.notes.push((line, e));
                // On to the next line that begins with something known.
                self.at = self.at.max(from + 1);
                let now = self.words.get(self.at - 1).map_or(0, |w| w.0);
                while self.at < end && (self.words[self.at].0 == now || !matches!(self.peek(), Some(Token::Name(_)))) {
                    self.at += 1;
                }
            }
        }
    }

    fn statement(&mut self, _: usize) -> Result<(), String> {
        if self.take(";") {
            return Ok(());
        }
        if self.is("for") {
            return self.count();
        }
        for word in ["if", "while", "repeat", "return"] {
            if self.is(word) {
                self.skip_block();
                return Err(format!("\"{word}\" is only decided when the file runs, which never happens here"));
            }
        }
        let line = self.line();
        let local = self.take("local");
        if self.is("function") {
            self.skip_block();
            return Err("functions of your own aren't understood".into());
        }
        let from = self.at;
        if let Some(Token::Name(n)) = self.peek().cloned()
            && matches!(self.words.get(self.at + 1), Some((_, Token::Sign("="))))
        {
            self.at += 2;
            let v = self.value()?;
            if let V::Call(..) = v {
                self.call(&line, &v);
            }
            self.vars.insert(n, v);
            return Ok(());
        }
        if local {
            return Err("not understood".into());
        }
        self.at = from;
        match self.value()? {
            v @ V::Call(..) => {
                self.call(&line, &v);
                Ok(())
            }
            _ => Err("not understood".into()),
        }
    }

    /// `for i = 1, 10 do … end`
    fn count(&mut self) -> Result<(), String> {
        self.at += 1;
        let Some(Token::Name(n)) = self.peek().cloned() else { return Err("not understood".into()) };
        self.at += 1;
        if !self.take("=") {
            self.skip_block();
            return Err("only counting loops are understood".into());
        }
        let V::Number(first) = self.value()? else { return Err("not understood".into()) };
        self.take(",");
        let V::Number(last) = self.value()? else { return Err("not understood".into()) };
        let step = if self.take(",") { self.value()?.text().parse().unwrap_or(1.0) } else { 1.0 };
        if !self.take("do") || step == 0.0 {
            return Err("not understood".into());
        }
        let (from, end) = (self.at, self.end_of_block());
        let old = self.vars.get(&n).cloned();
        let mut i = first;
        let mut turns = 0;
        while (step > 0.0 && i <= last || step < 0.0 && i >= last) && turns < 100 {
            self.vars.insert(n.clone(), V::Number(i));
            self.at = from;
            self.until(end);
            i += step;
            turns += 1;
        }
        match old {
            Some(v) => self.vars.insert(n, v),
            None => self.vars.remove(&n),
        };
        self.at = end + 1;
        Ok(())
    }

    /// The place of the `end` that belongs to where we are.
    fn end_of_block(&self) -> usize {
        let mut depth = 1;
        for (i, (_, t)) in self.words.iter().enumerate().skip(self.at) {
            if let Token::Name(n) = t {
                match n.as_str() {
                    "do" | "then" | "function" | "repeat" => depth += 1,
                    // `then` counts a second time after these.
                    "elseif" => depth -= 1,
                    "end" | "until" => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    return i;
                }
            }
        }
        self.words.len()
    }

    fn skip_block(&mut self) {
        while self.at < self.words.len() && !["do", "then", "function", "repeat", "return"].iter().any(|w| self.is(w)) {
            self.at += 1;
        }
        let only_one = self.is("return");
        self.at += 1;
        if !only_one {
            self.at = self.end_of_block() + 1;
        }
    }

    // -- values, from what binds least to what binds most

    fn value(&mut self) -> Result<V, String> {
        let mut v = self.sum()?;
        while self.take("..") {
            let b = self.sum()?;
            if matches!(v, V::Table(_) | V::Nil) || matches!(b, V::Table(_) | V::Nil) {
                return Err("a name that isn't known".into());
            }
            v = V::Text(v.text() + &b.text());
        }
        // Whatever is compared or chosen is only decided when the file runs.
        for w in ["and", "or", "==", "~=", "<", ">", "<=", ">="] {
            if self.is(w) {
                return Err("this is only decided when the file runs, which never happens here".into());
            }
        }
        Ok(v)
    }

    fn sum(&mut self) -> Result<V, String> {
        let mut v = self.product()?;
        while let Some(s) = ["+", "-"].into_iter().find(|s| self.is(s)) {
            self.at += 1;
            let b = self.product()?;
            v = Self::math(&v, &b, s)?;
        }
        Ok(v)
    }

    fn product(&mut self) -> Result<V, String> {
        let mut v = self.one()?;
        while let Some(s) = ["*", "/", "%"].into_iter().find(|s| self.is(s)) {
            self.at += 1;
            let b = self.one()?;
            v = Self::math(&v, &b, s)?;
        }
        Ok(v)
    }

    fn math(a: &V, b: &V, s: &str) -> Result<V, String> {
        let (V::Number(a), V::Number(b)) = (a, b) else { return Err("a sum of something that isn't a number".into()) };
        Ok(V::Number(match s {
            "+" => a + b,
            "-" => a - b,
            "*" => a * b,
            "/" => a / b,
            _ => a - (a / b).floor() * b,
        }))
    }

    fn one(&mut self) -> Result<V, String> {
        let Some(t) = self.peek().cloned() else { return Err("the file ends too early".into()) };
        self.at += 1;
        match t {
            Token::Text(t) => Ok(V::Text(t)),
            Token::Number(n) => Ok(V::Number(n)),
            Token::Sign("-") => match self.one()? {
                V::Number(n) => Ok(V::Number(-n)),
                _ => Err("not understood".into()),
            },
            Token::Sign("(") => {
                let v = self.value()?;
                if self.take(")") { Ok(v) } else { Err("a \")\" is missing".into()) }
            }
            Token::Sign("{") => self.table(),
            Token::Name(n) => match n.as_str() {
                "nil" => Ok(V::Nil),
                "true" => Ok(V::Bool(true)),
                "false" => Ok(V::Bool(false)),
                "function" => {
                    while self.at < self.words.len() && !self.take(")") {
                        self.at += 1;
                    }
                    let (from, end) = (self.at, self.end_of_block());
                    self.at = end + 1;
                    Ok(V::Function(from, end))
                }
                _ => self.name(n),
            },
            Token::Sign(_) => Err("not understood".into()),
        }
    }

    fn table(&mut self) -> Result<V, String> {
        let mut all = Vec::new();
        while !self.take("}") {
            if self.at >= self.words.len() {
                return Err("a \"}\" is missing".into());
            }
            let key = match (self.peek().cloned(), self.words.get(self.at + 1).map(|w| &w.1)) {
                (Some(Token::Name(n)), Some(Token::Sign("="))) => {
                    self.at += 2;
                    Some(n)
                }
                (Some(Token::Sign("[")), _) => {
                    self.at += 1;
                    let k = self.value()?.text();
                    if !self.take("]") || !self.take("=") {
                        return Err("not understood".into());
                    }
                    Some(k)
                }
                _ => None,
            };
            all.push((key, self.value()?));
            if !self.take(",") {
                self.take(";");
            }
        }
        Ok(V::Table(all))
    }

    /// A variable, or a call such as `hl.dsp.exec_cmd("kitty")`.
    fn name(&mut self, first: String) -> Result<V, String> {
        let mut whole = first;
        while self.is(".") || self.is(":") {
            self.at += 1;
            let Some(Token::Name(n)) = self.peek().cloned() else { return Err("not understood".into()) };
            self.at += 1;
            whole = format!("{whole}.{n}");
        }
        let mut args = Vec::new();
        match self.peek() {
            Some(Token::Sign("(")) => {
                self.at += 1;
                while !self.take(")") {
                    if self.at >= self.words.len() {
                        return Err("a \")\" is missing".into());
                    }
                    args.push(self.value()?);
                    self.take(",");
                }
            }
            // `hl.config { … }` and `f "x"` need no brackets.
            Some(Token::Sign("{") | Token::Text(_)) => args.push(self.one()?),
            _ => {
                let mut v = self.vars.get(whole.split('.').next().unwrap_or(""));
                for k in whole.split('.').skip(1) {
                    v = v.and_then(|v| v.get(k));
                }
                return v.cloned().ok_or_else(|| format!("\"{whole}\" isn't known"));
            }
        }
        Ok(V::Call(whole, args))
    }

    // -- what a call means

    fn call(&mut self, line: &Line, v: &V) {
        let V::Call(name, a) = v else { return };
        let none = V::Nil;
        let (first, second, third) = (a.first().unwrap_or(&none), a.get(1).unwrap_or(&none), a.get(2).unwrap_or(&none));
        let item = match name.as_str() {
            "hl.config" => {
                self.options(line, "", first);
                return;
            }
            "hl.env" => Item::Env(first.text(), second.text()),
            "hl.monitor" => {
                Item::Monitor(first.pairs().into_iter().map(|(k, v)| (if k == "output" { "name".into() } else { k }, v)).collect())
            }
            "hl.device" => Item::Device(first.pairs()),
            "hl.curve" => {
                let mut n: Vec<f64> = Vec::new();
                for p in second.get("points").map(V::list).unwrap_or_default() {
                    n.extend(p.list().iter().filter_map(|n| n.text().parse::<f64>().ok()));
                }
                if second.get("type").is_some_and(|t| t.text() == "spring") {
                    let get = |k: &str| second.get(k).and_then(|v| v.text().parse().ok()).unwrap_or(1.0);
                    Item::Spring { name: first.text(), mass: get("mass"), stiffness: get("stiffness"), damping: get("damping") }
                } else {
                    Item::Curve(first.text(), n)
                }
            }
            "hl.animation" => {
                let get = |k: &str| first.get(k).map(V::text).unwrap_or_default();
                Item::Animation {
                    name: get("leaf"),
                    on: get("enabled") != "false",
                    speed: get("speed").parse().unwrap_or(8.0),
                    curve: if get("bezier").is_empty() { get("spring") } else { get("bezier") },
                    style: get("style"),
                }
            }
            "hl.gesture" => {
                let get = |k: &str| first.get(k).map(V::text).unwrap_or_default();
                let direction = get("direction");
                Item::Gesture { fingers: get("fingers").parse().unwrap_or(3), direction, action: get("action"), arg: String::new() }
            }
            "hl.window_rule" | "hl.layer_rule" => {
                let mut r = Rule { matches: first.get("match").map(V::pairs).unwrap_or_default(), effects: vec![] };
                if let V::Table(t) = first {
                    for (k, v) in t.iter().filter_map(|(k, v)| Some((k.clone()?, v))).filter(|(k, _)| k != "match" && k != "name") {
                        let words =
                            if let V::Table(_) = v { v.list().iter().map(|v| v.text()).collect::<Vec<_>>().join(" ") } else { v.text() };
                        r.effects.push((k, words));
                    }
                }
                if name == "hl.window_rule" { Item::WindowRule(r) } else { Item::LayerRule(r) }
            }
            "hl.workspace_rule" => {
                let mut p = first.pairs();
                let at = p.iter().position(|(k, _)| k == "workspace");
                Item::Workspace(at.map(|i| p.remove(i).1).unwrap_or_default(), p)
            }
            "hl.unbind" => {
                let (m, k) = keys(&first.text());
                Item::Unbind(m, k)
            }
            "hl.bind" => match bind(first, second, third, &self.mode) {
                Ok(b) => Item::Bind(b),
                Err(e) => {
                    self.notes.push((line.clone(), format!("{}: {e}", first.text())));
                    return;
                }
            },
            "hl.exec_cmd" | "hl.dispatch" => {
                self.notes.push((line.clone(), "runs at the start only, and not again when a file changes".into()));
                Item::Start(first.text())
            }
            // The same again with other words around: at the start, or the shortcuts of a mode.
            "hl.on" | "hl.define_submap" => {
                let f = a.iter().find_map(|v| if let V::Function(from, end) = v { Some((*from, *end)) } else { None });
                let start = name == "hl.on" && first.text() == "hyprland.start";
                let (Some((from, end)), true) = (f, start || name == "hl.define_submap") else {
                    self.notes.push((
                        line.clone(),
                        format!("what happens on \"{}\" has to be written anew, with `on \"…\"` in automation.kdl", first.text()),
                    ));
                    return;
                };
                let back = self.at;
                let mode = std::mem::take(&mut self.mode);
                self.mode = if start { String::new() } else { first.text() };
                self.at = from;
                let notes = self.notes.len();
                self.until(end);
                if start {
                    // Here it is meant to run once.
                    let keep: Vec<_> = self.notes.drain(notes..).filter(|(_, n)| !n.starts_with("runs at the start only")).collect();
                    self.notes.extend(keep);
                }
                self.mode = mode;
                self.at = back;
                return;
            }
            _ => {
                self.notes.push((line.clone(), format!("not known here: {name}")));
                return;
            }
        };
        self.items.push((line.clone(), item));
    }

    fn options(&mut self, line: &Line, before: &str, v: &V) {
        let V::Table(t) = v else { return };
        for (k, v) in t.iter().filter_map(|(k, v)| Some((k.as_ref()?, v))) {
            let whole = if before.is_empty() { k.clone() } else { format!("{before}:{k}") };
            // `{ colors = { … }, angle = 45 }` is one value.
            if let Some(c) = v.get("colors") {
                let colors = c.list().iter().map(|c| c.text()).collect::<Vec<_>>().join(" ");
                let angle = v.get("angle").map(|a| format!(" {}deg", a.text())).unwrap_or_default();
                self.items.push((line.clone(), Item::Set(whole, colors + &angle)));
            } else if matches!(v, V::Table(t) if t.iter().any(|(k, _)| k.is_some())) {
                self.options(line, &whole, v);
            } else if let V::Table(_) = v {
                let all = v.list().iter().map(|v| v.text()).collect::<Vec<_>>().join(" ");
                self.items.push((line.clone(), Item::Set(whole, all)));
            } else {
                // 0xee1a1a1a is written as a number.
                let text = match v {
                    V::Number(n) if *n > f64::from(0x00FF_FFFF) => format!("0x{:08x}", *n as u64),
                    v => v.text(),
                };
                self.items.push((line.clone(), Item::Set(whole, text)));
            }
        }
    }
}

/// `SUPER + SHIFT + Q`
fn keys(text: &str) -> (String, String) {
    let parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let (key, before) = parts.split_last().unwrap_or((&"", &[]));
    (before.join(" "), (*key).to_string())
}

/// Turns the new calls into the old words, so that both formats are converted by the same rules.
fn bind(at: &V, what: &V, flags: &V, mode: &str) -> Result<Bind, String> {
    let (modifiers, key) = keys(&at.text());
    let V::Call(name, a) = what else { return Err("a function of your own can't be converted".into()) };
    let none = V::Nil;
    let first = a.first().unwrap_or(&none);
    let get = |k: &str| first.get(k).map(V::text).unwrap_or_default();
    let mouse = flags.yes("mouse");
    let short = name.trim_start_matches("hl.dsp.");
    let (what, arg) = match short {
        "exec_cmd" | "exec_raw" => ("exec".to_string(), first.text()),
        "window.close" => ("killactive".into(), String::new()),
        "window.kill" => ("forcekillactive".into(), String::new()),
        "window.float" => (
            match get("action").as_str() {
                "set" | "enable" => "setfloating",
                "unset" | "disable" => "settiled",
                _ => "togglefloating",
            }
            .into(),
            String::new(),
        ),
        "window.fullscreen" => ("fullscreen".into(), if get("mode") == "maximized" { "1".into() } else { "0".into() }),
        "window.pseudo" => ("pseudo".into(), String::new()),
        "window.pin" => ("pin".into(), String::new()),
        "window.center" => ("centerwindow".into(), String::new()),
        "window.drag" => ("mouse:movewindow".into(), String::new()),
        "window.resize" if mouse || a.is_empty() => ("mouse:resizewindow".into(), String::new()),
        "window.resize" => ("resizeactive".into(), format!("{} {}", get("x"), get("y"))),
        "window.swap" => ("swapwindow".into(), get("direction")),
        "window.cycle_next" => ("cyclenext".into(), if first.get("next") == Some(&V::Bool(false)) { "prev".into() } else { String::new() }),
        "window.move" if first.get("workspace").is_some() => {
            let silent = first.get("follow") == Some(&V::Bool(false));
            (if silent { "movetoworkspacesilent" } else { "movetoworkspace" }.into(), get("workspace"))
        }
        "window.move" if first.get("direction").is_some() => ("movewindow".into(), get("direction")),
        "window.move" if first.get("monitor").is_some() => ("movewindow".into(), format!("mon:{}", get("monitor"))),
        "focus" if first.get("workspace").is_some() => ("workspace".into(), get("workspace")),
        "focus" if first.get("direction").is_some() => ("movefocus".into(), get("direction")),
        "focus" if first.get("monitor").is_some() => ("focusmonitor".into(), get("monitor")),
        "workspace.toggle_special" => ("togglespecialworkspace".into(), first.text()),
        "layout" => ("layoutmsg".into(), first.text()),
        "submap" => ("submap".into(), first.text()),
        "group.toggle" => ("togglegroup".into(), String::new()),
        "group.next" => ("changegroupactive".into(), "f".into()),
        "group.prev" => ("changegroupactive".into(), "b".into()),
        "exit" => ("exit".into(), String::new()),
        "dpms" => ("dpms".into(), if get("action").is_empty() { first.text() } else { get("action") }),
        other => return Err(format!("\"{other}\" isn't known here")),
    };
    Ok(Bind {
        modifiers,
        key,
        what,
        arg,
        mode: mode.into(),
        release: flags.yes("release"),
        long: flags.yes("long_press"),
        repeat: flags.yes("repeating"),
        locked: flags.yes("locked"),
        pass: flags.yes("non_consuming"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Reader {
        let mut r = Reader::new(text, "test.lua").unwrap();
        r.read();
        r
    }

    #[test]
    fn values_loops_and_calls() {
        let r = read(
            "local mod = \"SUPER\" -- the key\nlocal t = { term = 'kitty' }\nhl.config({ general = { gaps_in = 5, col = { active_border = { colors = {\"rgba(33ccffee)\", \"rgba(00ff99ee)\"}, angle = 45 } } }, decoration = { shadow = { color = 0xee1a1a1a } } })\n\
             for i = 1, 10 do\n  local key = i % 10\n  hl.bind(mod .. \" + SHIFT + \" .. key, hl.dsp.window.move({ workspace = i }))\nend\nhl.bind(mod .. \" + Q\", hl.dsp.exec_cmd(t.term), { locked = true })\n",
        );
        assert!(r.notes.is_empty(), "{:?}", r.notes);
        let sets: Vec<_> =
            r.items.iter().filter_map(|(_, i)| if let Item::Set(k, v) = i { Some((k.as_str(), v.as_str())) } else { None }).collect();
        assert_eq!(
            sets,
            [
                ("general:gaps_in", "5"),
                ("general:col:active_border", "rgba(33ccffee) rgba(00ff99ee) 45deg"),
                ("decoration:shadow:color", "0xee1a1a1a")
            ]
        );
        let binds: Vec<_> = r.items.iter().filter_map(|(l, i)| if let Item::Bind(b) = i { Some((l.number, b)) } else { None }).collect();
        assert_eq!(binds.len(), 11);
        assert_eq!((binds[9].1.modifiers.as_str(), binds[9].1.key.as_str(), binds[9].1.arg.as_str()), ("SUPER SHIFT", "0", "10"));
        assert_eq!((binds[10].0, binds[10].1.what.as_str(), binds[10].1.arg.as_str(), binds[10].1.locked), (8, "exec", "kitty", true));
    }

    #[test]
    fn what_only_running_could_decide_is_reported_and_not_run() {
        let r = read(
            "os.execute(\"rm -rf ~\")\nif os.getenv('X') then\n  hl.env('A', '1')\nend\nlocal function f() return 1 end\nhl.env('B', unknown)\nhl.env('C', '3')\n",
        );
        assert_eq!(r.items.len(), 1, "{:?}", r.items);
        assert!(matches!(&r.items[0].1, Item::Env(k, _) if k == "C"));
        assert!(r.notes.len() >= 4 && r.notes[0].1.contains("os.execute"), "{:?}", r.notes);
    }

    #[test]
    fn programs_at_the_start_and_modes() {
        let r = read(
            "hl.on(\"hyprland.start\", function()\n  hl.exec_cmd(\"waybar\")\n  hl.exec_cmd('nm-applet')\nend)\nhl.define_submap(\"resize\", function()\n hl.bind('escape', hl.dsp.submap('reset'))\nend)\nhl.on('window.open', function() end)\n",
        );
        assert!(matches!(&r.items[1].1, Item::Start(c) if c == "nm-applet"));
        assert!(matches!(&r.items[2].1, Item::Bind(b) if b.mode == "resize" && b.what == "submap"));
        assert_eq!(r.notes.len(), 1, "{:?}", r.notes);
    }

    #[test]
    fn damaged_files_end() {
        for bad in [
            "hl.config({",
            "for i = 1, 1000000000 do hl.env('a','b') end",
            "hl.bind(",
            "x = = =",
            "((((",
            "function",
            "for",
            "\"abc",
            "hl.a.",
            "[[",
        ] {
            if let Ok(mut r) = Reader::new(bad, "x") {
                r.read();
                assert!(r.items.len() <= MOST + 1);
            }
        }
    }
}
