// SPDX-License-Identifier: GPL-3.0-or-later
//! Works out a value: variables, sums, and colours in every way CSS can write them.

/// How deep variables may point to each other. One that points to itself ends here.
const DEEP: u32 = 24;

/// Replaces every `var(--name, otherwise)` and works out `calc()`, `min()`, `max()`, `clamp()`, `color-mix()` and
/// `light-dark()`. `None` when a variable isn't there and nothing else is given.
pub fn resolve(value: &str, dark: bool, var: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let text = variables(value, var, 0)?;
    Some(functions(&text, dark))
}

fn variables(value: &str, var: &dyn Fn(&str) -> Option<String>, depth: u32) -> Option<String> {
    if depth > DEEP {
        return None;
    }
    let Some((before, inside, after)) = call(value, "var") else { return Some(value.to_string()) };
    let (name, otherwise) = split_once(&inside, ',').map_or((inside.as_str(), None), |(n, o)| (n, Some(o)));
    let name = name.trim().strip_prefix("--")?;
    let found = match var(name) {
        Some(v) => variables(&v, var, depth + 1),
        None => None,
    };
    let new = match (found, otherwise) {
        (Some(v), _) => v,
        (None, Some(o)) => variables(o.trim(), var, depth + 1)?,
        (None, None) => return None,
    };
    Some(format!("{before}{new}{}", variables(after, var, depth)?))
}

/// Finds `name(…)` and gives what is before, inside and after it.
fn call<'a>(text: &'a str, name: &str) -> Option<(&'a str, String, &'a str)> {
    let mut from = 0;
    while let Some(i) = text[from..].find(name).map(|i| i + from) {
        let open = i + name.len();
        let alone = !text[..i].ends_with(|c: char| c.is_alphanumeric() || c == '-');
        if alone && text[open..].starts_with('(') {
            let mut depth = 0;
            for (k, c) in text[open..].char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    return Some((&text[..i], text[open + 1..open + k].to_string(), &text[open + k + 1..]));
                }
            }
            return None;
        }
        from = open;
    }
    None
}

/// At the first sign that isn't inside brackets.
pub fn split_once(text: &str, at: char) -> Option<(&str, &str)> {
    let mut depth = 0;
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            c if c == at && depth == 0 => return Some((&text[..i], &text[i + c.len_utf8()..])),
            _ => {}
        }
    }
    None
}

/// The parts between commas, or between spaces, that aren't inside brackets or quotes.
pub fn split(text: &str, at: char) -> Vec<String> {
    let (mut depth, mut quote, mut now, mut out) = (0, None, String::new(), vec![]);
    for c in text.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            _ => {}
        }
        if c == at && depth == 0 && quote.is_none() {
            out.push(std::mem::take(&mut now));
        } else {
            now.push(c);
        }
    }
    out.push(now);
    out.into_iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
}

fn functions(text: &str, dark: bool) -> String {
    let mut text = text.to_string();
    for name in ["light-dark", "color-mix", "calc", "min", "max", "clamp"] {
        let mut from = String::new();
        let mut rest = text.clone();
        while let Some((before, inside, after)) = call(&rest, name) {
            let inside = functions(&inside, dark);
            let parts = split(&inside, ',');
            let new = match name {
                "light-dark" if parts.len() == 2 => Some(parts[usize::from(dark)].clone()),
                "color-mix" => mixed(&parts),
                "calc" => sum(&inside).map(|q| q.text()),
                "min" | "max" | "clamp" => extreme(name, &parts),
                _ => None,
            };
            // What can't be worked out here stays as it is. GTK may know it.
            from.push_str(before);
            from.push_str(&new.unwrap_or_else(|| format!("{name}({inside})")));
            rest = after.to_string();
        }
        text = from + &rest;
    }
    text
}

/// A number with its unit.
#[derive(Clone, Debug, PartialEq)]
pub struct Quantity {
    pub number: f64,
    pub unit: String,
}

impl Quantity {
    fn text(&self) -> String {
        let n = (self.number * 1e4).round() / 1e4;
        format!("{n}{}", self.unit)
    }
}

/// `12px`, `1.5`, `80%`, `180ms`.
pub fn quantity(text: &str) -> Option<Quantity> {
    let t = text.trim();
    let end = t.find(|c: char| !(c.is_ascii_digit() || ".+-".contains(c))).unwrap_or(t.len());
    // `1e3` is rare, and `1em` isn't a power of ten.
    let (n, unit) = t.split_at(end);
    let good = unit.is_empty() || unit == "%" || unit.chars().all(|c| c.is_ascii_alphabetic());
    Some(Quantity { number: n.parse().ok().filter(|_| good)?, unit: unit.to_lowercase() })
}

/// A length in pixels. `em` and `rem` count from 16 px and points from 96 to an inch, as in a browser.
pub fn length(text: &str) -> Option<f64> {
    let q = quantity(text)?;
    Some(match q.unit.as_str() {
        "px" => q.number,
        "" if q.number == 0.0 => 0.0,
        "em" | "rem" => q.number * 16.0,
        "pt" => q.number * 96.0 / 72.0,
        "cm" => q.number * 96.0 / 2.54,
        "mm" => q.number * 96.0 / 25.4,
        "in" => q.number * 96.0,
        _ => return None,
    })
}

/// A time in milliseconds.
pub fn time(text: &str) -> Option<f64> {
    let q = quantity(text)?;
    match q.unit.as_str() {
        "ms" => Some(q.number),
        "s" => Some(q.number * 1000.0),
        _ => None,
    }
}

/// An angle in degrees.
pub fn angle(text: &str) -> Option<f64> {
    let q = quantity(text)?;
    match q.unit.as_str() {
        "deg" => Some(q.number),
        "turn" => Some(q.number * 360.0),
        "rad" => Some(q.number.to_degrees()),
        "" if q.number == 0.0 => Some(0.0),
        _ => None,
    }
}

/// A share: `50%` and `0.5` are the same.
pub fn share(text: &str) -> Option<f64> {
    let q = quantity(text)?;
    match q.unit.as_str() {
        "" => Some(q.number),
        "%" => Some(q.number / 100.0),
        _ => None,
    }
}

/// The same unit for both, where that is possible.
fn same(a: Quantity, b: Quantity) -> Option<(Quantity, Quantity)> {
    if a.unit == b.unit {
        return Some((a, b));
    }
    let px = |q: &Quantity| length(&format!("{}{}", q.number, q.unit)).map(|n| Quantity { number: n, unit: "px".into() });
    px(&a).zip(px(&b))
}

fn extreme(name: &str, parts: &[String]) -> Option<String> {
    let all: Vec<Quantity> = parts.iter().map(|p| sum(p)).collect::<Option<_>>()?;
    let pick = |a: Quantity, b: Quantity, less: bool| {
        let (x, y) = same(a.clone(), b.clone())?;
        Some(if (x.number <= y.number) == less { a } else { b })
    };
    let found = match (name, all.as_slice()) {
        ("clamp", [low, now, high]) => pick(low.clone(), pick(now.clone(), high.clone(), true)?, false)?,
        ("clamp", _) => return None,
        (n, [first, rest @ ..]) => rest.iter().try_fold(first.clone(), |a, b| pick(a, b.clone(), n == "min"))?,
        _ => return None,
    };
    Some(found.text())
}

/// Works out `2 * (10px + 4px)`. `None` when units don't fit, such as `100% - 4px`, which only who places it knows.
fn sum(text: &str) -> Option<Quantity> {
    let mut words: Vec<String> = vec![];
    let mut now = String::new();
    let all: Vec<char> = text.chars().collect();
    for (i, c) in all.iter().enumerate() {
        // `-4px` is a number, `a - b` has spaces around it, as CSS asks for.
        let sign = "+-".contains(*c) && !all.get(i + 1).is_some_and(|n| n.is_whitespace());
        if "()*/".contains(*c) || ("+-".contains(*c) && !sign) {
            words.push(std::mem::take(&mut now));
            words.push(c.to_string());
        } else if c.is_whitespace() {
            words.push(std::mem::take(&mut now));
        } else {
            now.push(*c);
        }
    }
    words.push(now);
    words.retain(|w| !w.is_empty());
    let mut at = 0;
    let q = plus(&words, &mut at)?;
    (at == words.len()).then_some(q)
}

fn plus(w: &[String], at: &mut usize) -> Option<Quantity> {
    let mut a = times(w, at)?;
    while let Some(op) = w.get(*at).filter(|o| *o == "+" || *o == "-") {
        *at += 1;
        let (x, y) = same(a, times(w, at)?)?;
        a = Quantity { number: if op == "+" { x.number + y.number } else { x.number - y.number }, unit: x.unit };
    }
    Some(a)
}

fn times(w: &[String], at: &mut usize) -> Option<Quantity> {
    let mut a = one(w, at)?;
    while let Some(op) = w.get(*at).filter(|o| *o == "*" || *o == "/") {
        *at += 1;
        let b = one(w, at)?;
        a = match (op.as_str(), a.unit.is_empty(), b.unit.is_empty()) {
            ("*", _, true) => Quantity { number: a.number * b.number, unit: a.unit },
            ("*", true, false) => Quantity { number: a.number * b.number, unit: b.unit },
            ("/", _, true) if b.number != 0.0 => Quantity { number: a.number / b.number, unit: a.unit },
            _ => return None,
        };
    }
    Some(a)
}

fn one(w: &[String], at: &mut usize) -> Option<Quantity> {
    let word = w.get(*at)?;
    *at += 1;
    if word == "(" {
        let q = plus(w, at)?;
        if w.get(*at)? != ")" {
            return None;
        }
        *at += 1;
        return Some(q);
    }
    quantity(word)
}

/// `color-mix(in srgb, red 30%, blue)`. Mixed in sRGB, whatever is asked for: the eye sees hardly a difference here.
fn mixed(parts: &[String]) -> Option<String> {
    let [how, a, b] = parts else { return None };
    how.strip_prefix("in ")?;
    let read = |t: &str| {
        let words = split(t, ' ');
        let part = words.iter().find_map(|w| w.ends_with('%').then(|| share(w)).flatten());
        let c = words.iter().filter(|w| !w.ends_with('%')).cloned().collect::<Vec<_>>().join(" ");
        Some((csscolorparser::parse(&c).ok()?, part))
    };
    let ((ca, pa), (cb, pb)) = (read(a)?, read(b)?);
    let (pa, pb) = match (pa, pb) {
        (None, None) => (0.5, 0.5),
        (Some(a), None) => (a, 1.0 - a),
        (None, Some(b)) => (1.0 - b, b),
        (Some(a), Some(b)) => (a, b),
    };
    let all = (pa + pb).max(1e-6);
    let (wa, wb) = ((pa / all) as f32, (pb / all) as f32);
    let alpha = ca.a * wa + cb.a * wb;
    let part = |x: f32, y: f32| if alpha <= 0.0 { 0.0 } else { (x * ca.a * wa + y * cb.a * wb) / alpha };
    let c = csscolorparser::Color::new(part(ca.r, cb.r), part(ca.g, cb.g), part(ca.b, cb.b), alpha * all.min(1.0) as f32);
    Some(c.to_css_hex())
}

/// A colour as `#RRGGBB` or `#RRGGBBAA`, which the settings understand.
pub fn color(text: &str) -> Option<String> {
    let c = csscolorparser::parse(text.trim()).ok()?;
    let [r, g, b, a] = c.to_rgba8();
    Some(if a == 255 { format!("#{r:02X}{g:02X}{b:02X}") } else { format!("#{r:02X}{g:02X}{b:02X}{a:02X}") })
}

/// The colours and the angle of a `linear-gradient()`. 0 is from left to right here, and CSS counts from below.
pub fn gradient(text: &str) -> Option<(Vec<String>, i64)> {
    let (_, inside, _) = call(text, "linear-gradient")?;
    let parts = split(&inside, ',');
    let first = parts.first()?;
    let way = match first.as_str() {
        "to right" => Some(0.0),
        "to bottom" => Some(90.0),
        "to left" => Some(180.0),
        "to top" => Some(270.0),
        "to bottom right" | "to right bottom" => Some(45.0),
        "to bottom left" | "to left bottom" => Some(135.0),
        "to top left" | "to left top" => Some(225.0),
        "to top right" | "to right top" => Some(315.0),
        t => angle(t).map(|a| a - 90.0),
    };
    let colors: Vec<String> = parts[usize::from(way.is_some())..]
        .iter()
        // `red 20%`: where it stands doesn't count here.
        .map(|p| color(&split(p, ' ').into_iter().filter(|w| !w.ends_with('%')).collect::<Vec<_>>().join(" ")))
        .collect::<Option<_>>()?;
    Some((colors, way.unwrap_or(90.0).rem_euclid(360.0).round() as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(t: &str) -> Option<String> {
        resolve(t, true, &|n| match n {
            "a" => Some("10px".into()),
            "b" => Some("var(--a)".into()),
            "loop" => Some("var(--loop)".into()),
            "c" => Some("#ff0000".into()),
            _ => None,
        })
    }

    #[test]
    fn variables_and_sums() {
        for (t, want) in [
            ("1px solid var(--c)", Some("1px solid #ff0000")),
            ("calc(var(--b) * 2 + 4px)", Some("24px")),
            ("calc((1em + 4px) / 2)", Some("10px")),
            ("calc(100% - 4px)", Some("calc(100% - 4px)")),
            ("max(4px, 1em) min(2, 3)", Some("1em 2")),
            ("clamp(10px, 4px, 20px)", Some("10px")),
            ("var(--no, 3px) var(--no, var(--a))", Some("3px 10px")),
            ("var(--no)", None),
            ("var(--loop)", None),
            ("var(--loop, 1px)", Some("1px")),
            ("light-dark(white, black)", Some("black")),
            ("calc(-4px + 10px)", Some("6px")),
            ("calc(1px / 0)", Some("calc(1px / 0)")),
            ("linear-gradient(calc(40deg + 5deg), var(--c), blue)", Some("linear-gradient(45deg, #ff0000, blue)")),
        ] {
            assert_eq!(r(t).as_deref(), want, "{t}");
        }
    }

    #[test]
    fn colours_in_every_way() {
        for (t, want) in [
            ("red", Some("#FF0000")),
            ("#abc", Some("#AABBCC")),
            ("rgb(0 128 255 / 50%)", Some("#0080FF80")),
            ("rgba(0, 128, 255, 0.5)", Some("#0080FF80")),
            ("hsl(120, 100%, 50%)", Some("#00FF00")),
            ("transparent", Some("#00000000")),
            ("redd", None),
        ] {
            assert_eq!(color(t).as_deref(), want, "{t}");
        }
        assert_eq!(r("color-mix(in oklab, red 25%, blue)").and_then(|c| color(&c)).as_deref(), Some("#4000BF"));
        assert_eq!(gradient("linear-gradient(to right, red, #0000ff 80%)"), Some((vec!["#FF0000".into(), "#0000FF".into()], 0)));
        assert_eq!(gradient("linear-gradient(red, blue)").unwrap().1, 90);
        assert_eq!(gradient("linear-gradient(135deg, red, blue)").unwrap().1, 45);
        assert_eq!(gradient("red"), None);
    }

    #[test]
    fn units() {
        assert_eq!(
            (length("12px"), length("0"), length("2em"), length("12"), length("3%")),
            (Some(12.0), Some(0.0), Some(32.0), None, None)
        );
        assert_eq!(
            (time("180ms"), time(".2s"), share("40%"), share("0.4"), angle("0.5turn")),
            (Some(180.0), Some(200.0), Some(0.4), Some(0.4), Some(180.0))
        );
        for bad in ["", "px", "1e", "a1", "--3px", "1 2"] {
            assert_eq!(length(bad), None, "{bad}");
        }
    }
}
