// SPDX-License-Identifier: GPL-3.0-or-later
//! Everyday sentences, understood on this PC and at once, without any model (SPEC section 14, step B).
//!
//! The sentences are in `data/words.txt`, in English, German and Spanish. All three are tried, whatever the language of the
//! desktop is: people mix them, and a name such as "Files" is the same in all.

use std::sync::OnceLock;

use crate::pattern::{Found, Pattern, number};
use crate::step::Step;

const SENTENCES: &str = include_str!("../data/words.txt");

struct Known {
    language: &'static str,
    /// The step as JSON, with names in braces for what stands in the sentence.
    step: &'static str,
    pattern: Pattern,
}

fn known() -> &'static [Known] {
    static ALL: OnceLock<Vec<Known>> = OnceLock::new();
    ALL.get_or_init(|| {
        let (mut all, mut step) = (vec![], "");
        for l in SENTENCES.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
            match l.split_once(' ') {
                Some(("=", s)) => step = s,
                Some((language, p)) => all.push(Known { language, step, pattern: Pattern::new(p) }),
                None => {}
            }
        }
        all
    })
}

/// The known sentences of a language. `unknown` stands where somebody can say anything.
pub(crate) fn sentences(language: &str, programs: &[String], unknown: &str) -> Vec<String> {
    /// From one pattern. Some have thousands of ways to say the same.
    const MOST: usize = 500;
    let slot = |name: &str| match name {
        "n" => crate::pattern::numbers(language).into_iter().step_by(3).collect(),
        "app" => programs.iter().cloned().chain([unknown.to_string()]).collect(),
        _ => vec![unknown.to_string()],
    };
    known().iter().filter(|k| k.language == language).flat_map(|k| k.pattern.all(&slot, MOST)).collect()
}

/// Words that say nothing about what shall be done. Longer ones first.
const POLITE: &[&str] = &[
    "could you please",
    "can you please",
    "would you please",
    "could you",
    "can you",
    "would you",
    "i want you to",
    "i'd like you to",
    "please",
    "now please",
    "kannst du bitte",
    "könntest du bitte",
    "kannst du",
    "könntest du",
    "würdest du",
    "ich möchte dass du",
    "bitte",
    "mal",
    "doch",
    "puedes por favor",
    "podrías por favor",
    "puedes",
    "podrías",
    "quiero que",
    "por favor",
    "hey kuroko",
    "ok kuroko",
    "okay kuroko",
    "hallo kuroko",
    "hola kuroko",
    "kuroko",
];

/// Whether somebody wants it done in the background, and the sentence without that.
pub fn behind(sentence: &str) -> Option<String> {
    let low = sentence.to_lowercase();
    ["in the background", "im hintergrund", "en segundo plano"].iter().find_map(|w| {
        let at = low.find(w).filter(|_| low.len() == sentence.len())?;
        let rest = format!("{} {}", sentence[..at].trim(), sentence[at + w.len()..].trim_start_matches([',', ' ', ':']))
            .trim()
            .trim_end_matches(',')
            .to_string();
        (!rest.is_empty()).then_some(rest)
    })
}

/// The name somebody gives to what was just done: "remember this as Morning".
pub fn remembers(sentence: &str) -> Option<String> {
    let low = sentence.to_lowercase();
    let begins = [
        "remember this as ",
        "remember that as ",
        "save this as the routine ",
        "merk dir das als ",
        "merke dir das als ",
        "recuerda esto como ",
        "guarda esto como la rutina ",
    ];
    let b = begins.iter().find(|b| low.starts_with(**b) && low.len() == sentence.len())?;
    let name = sentence[b.len()..].trim().trim_matches(['.', '!', '"', '\'']).to_string();
    (!name.is_empty() && name.chars().count() <= 60).then_some(name)
}

/// Whether a sentence is the name of a routine, or asks for it.
pub fn is_routine(sentence: &str, name: &str) -> bool {
    let (said, name) = (plain(sentence).join(" "), plain(name).join(" "));
    !name.is_empty()
        && ["", "do ", "start ", "run ", "play ", "mach ", "starte ", "haz ", "inicia "].iter().any(|b| said.strip_prefix(b) == Some(&name))
}

/// Small letters, no signs, and nothing that is only polite. A file name keeps its dot, and "don't" its apostrophe.
pub fn plain(sentence: &str) -> Vec<String> {
    let text: String = sentence
        .to_lowercase()
        .replace('’', "'")
        .chars()
        .map(|c| if c.is_alphanumeric() || "'-%.:/+".contains(c) { c } else { ' ' })
        .collect();
    let mut words: Vec<String> =
        text.split_whitespace().map(|w| w.trim_matches(['.', ':', '-', '\'']).to_string()).filter(|w| !w.is_empty()).collect();
    // "Kuroko, please": until nothing is left of it.
    loop {
        let before = words.len();
        for p in POLITE {
            let p: Vec<&str> = p.split(' ').collect();
            // Only at the ends. In the middle it may be what somebody wants to write.
            while words.len() > p.len() && words[..p.len()] == p[..] {
                words.drain(..p.len());
            }
            while words.len() > p.len() && words[words.len() - p.len()..] == p[..] {
                words.truncate(words.len() - p.len());
            }
        }
        if words.len() == before {
            break;
        }
    }
    words
}

fn fill(step: &str, found: &Found) -> Option<Step> {
    let mut text = step.to_string();
    for (k, v) in found {
        let safe = serde_json::to_string(v).ok()?;
        text = text.replace(&format!("{{{k}}}"), safe.trim_matches('"'));
    }
    serde_json::from_str(&text).ok()
}

/// "One hundred and five" is one number, and no two things to do. The word in between would take it apart.
fn with_digits(words: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < words.len() {
        let long = (3..=(words.len() - i).min(5)).rev().find_map(|k| {
            let w = &words[i..i + k];
            w.iter().any(|w| matches!(w.as_str(), "and" | "y")).then(|| number(w)).flatten().map(|n| (k, n))
        });
        if let Some((k, n)) = long {
            out.push(n.to_string());
            i += k;
        } else {
            out.push(words[i].clone());
            i += 1;
        }
    }
    out
}

/// The steps for a sentence. Nothing when it isn't known: then a model may have a look at it.
pub fn understand(sentence: &str) -> Option<Vec<Step>> {
    let words = plain(sentence);
    if words.is_empty() {
        return None;
    }
    let words = with_digits(words);
    // "Open Files and close this": several that are all known by themselves. Otherwise the word belongs to what is said, as
    // in "write bread and butter".
    let parts: Vec<&[String]> =
        words.split(|w| ["and", "und", "y", "then", "dann", "luego"].contains(&w.as_str())).filter(|p| !p.is_empty()).collect();
    if (2..=5).contains(&parts.len())
        && let Some(all) = parts.iter().map(|p| timer(p).or_else(|| one(p))).collect::<Option<Vec<Step>>>()
    {
        return Some(all);
    }
    // The text that is typed keeps its capital letters.
    let s = timer(&words).or_else(|| one(&words))?;
    // "Show me how I can go on" asks something, and no program is called like that.
    const ASKS: [&str; 20] = [
        "how", "what", "where", "why", "which", "who", "when", "if", "wie", "was", "wo", "warum", "welche", "welcher", "wer", "wann",
        "cómo", "qué", "dónde", "cuál",
    ];
    if let Step::Do { action, app, .. } = &s
        && action == "open"
        && app.split(' ').count() > 1
        && ASKS.contains(&app.split(' ').next().unwrap_or_default())
    {
        return None;
    }
    // "Write Ada into the field for the name" isn't about these very words. Which field that is, a model has to find out.
    if let Step::Do { action, to, .. } = &s
        && action == "type-text"
        && [" into the ", " in the field", " into ", " in das ", " ins feld", " in die ", " en el campo", " en la casilla"]
            .iter()
            .any(|w| to.contains(w))
    {
        return None;
    }
    Some(vec![as_written(s, sentence)])
}

fn one(words: &[String]) -> Option<Step> {
    known().iter().find_map(|k| fill(k.step, &k.pattern.find(words)?))
}

fn as_written(s: Step, sentence: &str) -> Step {
    match s {
        Step::Do { action, to, app, window } if action == "type-text" => {
            let at = sentence.to_lowercase().find(to.split(' ').next().unwrap_or_default()).filter(|i| sentence.is_char_boundary(*i));
            Step::Do { to: at.map_or(to, |i| sentence[i..].trim().trim_end_matches(" please").to_string()), action, app, window }
        }
        s => s,
    }
}

/// "Set a timer for five minutes", "wecke mich in einer Stunde". Times have units, which a pattern can't count with.
fn timer(words: &[String]) -> Option<Step> {
    // "In ten minutes remind me of the tea": the same with its halves the other way round.
    if words.first().is_some_and(|w| w == "in" || w == "en") {
        let asks: [&[&str]; 6] =
            [&["remind", "me"], &["wake", "me"], &["erinnere", "mich"], &["wecke", "mich"], &["recuérdame"], &["avísame"]];
        let (at, n) = asks.iter().find_map(|a| Some((words.windows(a.len()).position(|w| w == *a)?, a.len())))?;
        let turned: Vec<String> = [&words[at..at + n], &words[..at], &words[at + n..]].concat();
        return timer(&turned);
    }
    let starts: [&[&str]; 14] = [
        &["set", "a", "timer", "for"],
        &["timer", "for"],
        &["remind", "me", "in"],
        &["wake", "me", "in"],
        &["stell", "einen", "timer", "auf"],
        &["stelle", "einen", "timer", "auf"],
        &["timer", "auf"],
        &["timer", "für"],
        &["erinnere", "mich", "in"],
        &["wecke", "mich", "in"],
        &["pon", "un", "temporizador", "de"],
        &["temporizador", "de"],
        &["avísame", "en"],
        &["recuérdame", "en"],
    ];
    let rest = starts.iter().find_map(|s| (words.len() > s.len() && words[..s.len()] == s[..]).then(|| &words[s.len()..]))?;
    let (mut at, mut seconds) = (0, 0u64);
    // "half an hour" has no number in it.
    let half = [&["half", "an", "hour"][..], &["einer", "halben", "stunde"], &["eine", "halbe", "stunde"], &["media", "hora"]];
    if let Some(h) = half.iter().find(|h| rest.starts_with(&h.iter().map(ToString::to_string).collect::<Vec<_>>())) {
        // The word in between is "to" or "of".
        let name = rest[h.len()..].iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
        return Some(Step::Timer { seconds: 1800, name });
    }
    while at < rest.len() {
        let (k, n) = (1..=(rest.len() - at).min(3)).rev().find_map(|k| Some((k, number(&rest[at..at + k])?)))?;
        let unit = match rest.get(at + k)?.as_str() {
            "second" | "seconds" | "sekunde" | "sekunden" | "segundo" | "segundos" => 1,
            "minute" | "minutes" | "minuten" | "minuto" | "minutos" => 60,
            "hour" | "hours" | "stunde" | "stunden" | "hora" | "horas" => 3600,
            _ => return None,
        };
        seconds += u64::from(n) * unit;
        at += k + 1;
        // "one hour and ten minutes", and what it is for: "to call Ada".
        match rest.get(at).map(String::as_str) {
            Some("and" | "und" | "y") => at += 1,
            Some("to" | "for" | "of" | "about" | "zum" | "für" | "an" | "daran" | "para" | "de") => {
                return Some(Step::Timer { seconds, name: rest[at + 1..].join(" ") });
            }
            Some(_) => return None,
            None => {}
        }
    }
    (seconds > 0).then(|| Step::Timer { seconds, name: String::new() })
}

#[cfg(test)]
mod tests {
    use iterum_components::Action;
    use iterum_schema::Choice;

    use super::*;

    #[test]
    fn routines_have_names() {
        assert_eq!(remembers("Remember this as Good Morning.").as_deref(), Some("Good Morning"));
        assert_eq!(remembers("Merk dir das als Arbeit").as_deref(), Some("Arbeit"));
        assert_eq!((remembers("remember this as "), remembers("remember the milk")), (None, None));
        assert!(is_routine("good morning", "Good Morning") && is_routine("Kuroko, start good morning please", "Good Morning"));
        assert!(!is_routine("good morning everybody", "Good Morning") && !is_routine("anything", ""));
    }

    #[test]
    fn the_background_is_heard() {
        let b = |t: &str| behind(t);
        assert_eq!(b("In the background, find me a recipe").as_deref(), Some("find me a recipe"));
        assert_eq!(b("Such mir im Hintergrund ein Rezept").as_deref(), Some("Such mir ein Rezept"));
        assert_eq!((b("open files"), b("in the background")), (None, None));
    }

    #[test]
    fn every_step_in_the_list_exists() {
        let c = iterum_config::Config::load(
            iterum_config::Paths { themes: vec![], user: "/none".into(), state: "/none".into() },
            iterum_components::all(),
        );
        let found: Found = [("n", "5"), ("app", "x"), ("text", "x")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        for k in known() {
            match fill(k.step, &found).unwrap_or_else(|| panic!("{} is no step", k.step)) {
                Step::Do { action, .. } => assert!(Action::parse(&action).is_some(), "{action}"),
                Step::Set { setting, value } => {
                    let (part, key) = setting.split_once('.').unwrap();
                    let (_, s) = c.find(part, key).unwrap();
                    iterum_config::parse_value(s, &[&value]).unwrap();
                }
                Step::Change { setting, .. } => {
                    let (part, key) = setting.split_once('.').unwrap();
                    c.find(part, key).unwrap();
                }
                Step::Press { keys } => {
                    iterum_schema::keys::parse(&keys).unwrap();
                }
                _ => {}
            }
        }
        assert!(known().len() > 200);
    }

    #[test]
    fn nothing_is_understood_that_was_not_said() {
        for t in [
            "",
            "please",
            "don't close this",
            "the window is nice",
            "close to you",
            "what do you think about open source",
            "schließ bloß nicht das fenster",
            "no cierres la ventana",
            "volume of a sphere",
        ] {
            assert_eq!(understand(t), None, "{t}");
        }
    }

    #[test]
    fn what_is_written_keeps_its_letters() {
        assert_eq!(
            understand("Type Hello Ada, how are you?"),
            Some(vec![Step::Do { action: "type-text".into(), to: "Hello Ada, how are you?".into(), app: String::new(), window: None }])
        );
        let two = understand("Kuroko, please open Firefox and then go to desktop two").unwrap();
        assert_eq!(two, [Step::open("firefox"), Step::to("desktop", "2")]);
        assert_eq!(understand("open \"; rm -rf /\""), Some(vec![Step::open("rm rf /")]), "a name is only a name");
    }

    #[test]
    fn times() {
        for (t, want) in [
            ("set a timer for five minutes", Some((300, ""))),
            ("remind me in one hour and ten minutes to call Ada", Some((4200, "call ada"))),
            ("Wecke mich in einer Stunde", Some((3600, ""))),
            ("timer auf 30 sekunden", Some((30, ""))),
            ("avísame en veinte minutos para el té", Some((1200, "el té"))),
            ("set a timer for five bananas", None),
        ] {
            let got = understand(t).map(|s| match &s[0] {
                Step::Timer { seconds, name } => (*seconds, name.clone()),
                o => panic!("{o:?}"),
            });
            assert_eq!(got, want.map(|(s, n)| (s, n.to_string())), "{t}");
        }
    }
}
