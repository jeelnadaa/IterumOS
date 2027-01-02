// SPDX-License-Identifier: GPL-3.0-or-later
//! Small patterns for sentences: `(open|start) [the] {app}`.
//!
//! Words in round brackets are alternatives, words in square ones can be left out, and a name in braces takes what
//! stands there. `{n}` is a number, in digits or in words.

use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Word(Vec<Vec<String>>),
    Maybe(Vec<Vec<String>>),
    Slot(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pattern(Vec<Piece>);

pub type Found = BTreeMap<String, String>;

fn words(t: &str) -> Vec<String> {
    t.split_whitespace().map(String::from).collect()
}

impl Pattern {
    /// Patterns are ours, so a wrong one is a fault of ours and is found by the tests.
    pub fn new(text: &str) -> Self {
        let mut out = vec![];
        let mut rest = text.trim();
        while let Some(c) = rest.chars().next() {
            let (end, close) = match c {
                '(' => (')', true),
                '[' => (']', true),
                '{' => ('}', true),
                _ => (' ', false),
            };
            let (inside, after) = if close {
                rest[1..].split_once(end).expect("a bracket is never closed in a pattern")
            } else {
                rest.split_once(' ').unwrap_or((rest, ""))
            };
            let all = || inside.split('|').map(words).collect();
            out.push(match c {
                '(' => Piece::Word(all()),
                '[' => Piece::Maybe(all()),
                '{' => Piece::Slot(inside.into()),
                _ => Piece::Word(vec![vec![inside.into()]]),
            });
            rest = after.trim_start();
        }
        Self(out)
    }

    /// Every sentence that fits, or a fair choice of them if there are more than `most`. `slot` gives what can stand in
    /// place of a name.
    pub fn all(&self, slot: &dyn Fn(&str) -> Vec<String>, most: usize) -> Vec<String> {
        let parts: Vec<Vec<String>> = self
            .0
            .iter()
            .map(|p| match p {
                Piece::Word(all) => all.iter().map(|w| w.join(" ")).collect(),
                Piece::Maybe(all) => std::iter::once(String::new()).chain(all.iter().map(|w| w.join(" "))).collect(),
                Piece::Slot(name) => slot(name),
            })
            .collect();
        let count = parts.iter().fold(1usize, |n, p| n.saturating_mul(p.len()));
        // Steps of a size that has nothing in common with the number of choices, so that each of them comes up.
        let (take, step) = if count <= most { (count, 1) } else { (most, (count / most) | 1) };
        (0..take)
            .map(|i| {
                let mut at = i.wrapping_mul(step) % count.max(1);
                let words: Vec<&str> = parts
                    .iter()
                    .map(|p| {
                        let w = p.get(at % p.len().max(1)).map_or("", String::as_str);
                        at /= p.len().max(1);
                        w
                    })
                    .filter(|w| !w.is_empty())
                    .collect();
                words.join(" ")
            })
            .collect()
    }

    /// Takes a whole sentence, never only a part of it: "don't close this" is not "close this".
    pub fn find(&self, sentence: &[String]) -> Option<Found> {
        let mut found = Found::new();
        fits(&self.0, sentence, &mut found).then_some(found)
    }
}

fn fits(pieces: &[Piece], words: &[String], found: &mut Found) -> bool {
    let Some((first, rest)) = pieces.split_first() else { return words.is_empty() };
    let one_of = |all: &[Vec<String>], found: &mut Found| {
        all.iter().any(|a| words.len() >= a.len() && words[..a.len()] == a[..] && fits(rest, &words[a.len()..], found))
    };
    match first {
        Piece::Word(all) => one_of(all, found),
        Piece::Maybe(all) => one_of(all, found) || fits(rest, words, found),
        Piece::Slot(name) if name == "n" => {
            // "twenty five" is one number of two words.
            (1..=words.len().min(5)).rev().any(|k| {
                let Some(n) = number(&words[..k]) else { return false };
                let good = fits(rest, &words[k..], found);
                if good {
                    found.insert(name.clone(), n.to_string());
                }
                good
            })
        }
        Piece::Slot(name) => (1..=words.len()).any(|k| {
            let good = fits(rest, &words[k..], found);
            if good {
                found.insert(name.clone(), words[..k].join(" "));
            }
            good
        }),
    }
}

/// Numbers from 0 to 999 in English, German and Spanish.
pub fn number(words: &[String]) -> Option<u32> {
    if let [one] = words
        && let Ok(n) = one.trim_end_matches(['%', '.']).parse()
    {
        return Some(n);
    }
    // "fünfundzwanzig" is one word, and "twenty five" and "treinta y cinco" are several.
    let text = words.join(" ").replace('-', " ");
    static ALL: std::sync::OnceLock<std::collections::HashMap<String, u32>> = std::sync::OnceLock::new();
    let all = ALL.get_or_init(|| (0..=999).rev().flat_map(|n| spelled(n).into_iter().map(move |t| (t, n))).collect());
    all.get(&text).copied()
}

const EN: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const EN10: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
const DE: [&str; 20] = [
    "null",
    "eins",
    "zwei",
    "drei",
    "vier",
    "fünf",
    "sechs",
    "sieben",
    "acht",
    "neun",
    "zehn",
    "elf",
    "zwölf",
    "dreizehn",
    "vierzehn",
    "fünfzehn",
    "sechzehn",
    "siebzehn",
    "achtzehn",
    "neunzehn",
];
const DE10: [&str; 10] = ["", "", "zwanzig", "dreißig", "vierzig", "fünfzig", "sechzig", "siebzig", "achtzig", "neunzig"];
const ES: [&str; 30] = [
    "cero",
    "uno",
    "dos",
    "tres",
    "cuatro",
    "cinco",
    "seis",
    "siete",
    "ocho",
    "nueve",
    "diez",
    "once",
    "doce",
    "trece",
    "catorce",
    "quince",
    "dieciséis",
    "diecisiete",
    "dieciocho",
    "diecinueve",
    "veinte",
    "veintiuno",
    "veintidós",
    "veintitrés",
    "veinticuatro",
    "veinticinco",
    "veintiséis",
    "veintisiete",
    "veintiocho",
    "veintinueve",
];
const ES10: [&str; 10] = ["", "", "", "treinta", "cuarenta", "cincuenta", "sesenta", "setenta", "ochenta", "noventa"];

/// The words for numbers in one language, for telling them to a recognizer. Those above a hundred are made of these.
pub fn numbers(language: &str) -> Vec<String> {
    match language {
        "en" => (0..100).map(spelled_en).chain(["hundred".into(), "one hundred".into()]).collect(),
        "de" => (0..100).map(spelled_de).chain(["hundert".into()]).collect(),
        "es" => (0..100).map(spelled_es).chain(["cien".into(), "ciento".into()]).collect(),
        _ => vec![],
    }
}

fn spelled_en(i: usize) -> String {
    match (i / 10, i % 10) {
        _ if i < 20 => EN[i].into(),
        (t, 0) => EN10[t].into(),
        (t, o) => format!("{} {}", EN10[t], EN[o]),
    }
}

fn spelled_de(i: usize) -> String {
    match (i / 10, i % 10) {
        _ if i < 20 => DE[i].into(),
        (t, 0) => DE10[t].into(),
        (t, 1) => format!("einund{}", DE10[t]),
        (t, o) => format!("{}und{}", DE[o], DE10[t]),
    }
}

fn spelled_es(i: usize) -> String {
    match (i / 10, i % 10) {
        _ if i < 30 => ES[i].into(),
        (t, 0) => ES10[t].into(),
        (t, o) => format!("{} y {}", ES10[t], ES[o]),
    }
}

fn spelled(n: u32) -> Vec<String> {
    let i = n as usize;
    let mut out = vec![];
    if i < 100 {
        out.extend([spelled_en(i), spelled_de(i), spelled_es(i)]);
    }
    if i == 1 {
        out.extend(["a", "an", "ein", "eine", "einen", "einer", "un", "una"].map(String::from));
    }
    if i == 100 {
        out.extend(["a hundred", "one hundred", "hundert", "einhundert", "cien"].map(String::from));
    } else if i > 100 {
        const HUNDREDS: [&str; 10] = [
            "",
            "ciento",
            "doscientos",
            "trescientos",
            "cuatrocientos",
            "quinientos",
            "seiscientos",
            "setecientos",
            "ochocientos",
            "novecientos",
        ];
        let (h, rest) = (i / 100, i % 100);
        let (en, de) = (format!("{} hundred", EN[h]), format!("{}hundert", if h == 1 { "ein" } else { DE[h] }));
        if rest == 0 {
            out.extend([en, de, HUNDREDS[h].into()]);
        } else {
            for r in spelled(rest as u32) {
                // Words of other languages get in as well, and nobody says them.
                out.extend([format!("{en} {r}"), format!("{en} and {r}"), format!("{de}{r}"), format!("{} {r}", HUNDREDS[h])]);
                if h == 1 {
                    out.extend([format!("hundert{r}"), format!("a hundred {r}"), format!("a hundred and {r}")]);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_sentences_only() {
        let p = Pattern::new("(open|start up) [the|my] {app} [now]");
        let f = |t: &str| p.find(&words(t)).map(|f| f["app"].clone());
        assert_eq!(f("open the files").as_deref(), Some("files"));
        assert_eq!(f("start up text editor now").as_deref(), Some("text editor"));
        assert_eq!(f("open firefox").as_deref(), Some("firefox"));
        assert_eq!(f("don't open firefox"), None);
        assert_eq!(f("open"), None);
        let p = Pattern::new("volume [to] {n} [percent]");
        let f = |t: &str| p.find(&words(t)).map(|f| f["n"].clone());
        assert_eq!(
            (f("volume to twenty five percent").as_deref(), f("volume 30%").as_deref(), f("volume up")),
            (Some("25"), Some("30"), None)
        );
    }

    #[test]
    fn numbers_in_three_languages() {
        for (t, n) in [
            ("five", 5),
            ("twenty-one", 21),
            ("einundzwanzig", 21),
            ("dreißig", 30),
            ("fünfundsiebzig", 75),
            ("treinta y cinco", 35),
            ("veintidós", 22),
            ("cien", 100),
            ("hundert", 100),
            ("eine", 1),
            ("99", 99),
        ] {
            assert_eq!(number(&words(t)), Some(n), "{t}");
        }
        assert_eq!(number(&words("many")), None);
    }
}
