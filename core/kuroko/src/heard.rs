// SPDX-License-Identifier: GPL-3.0-or-later
//! From what a recognizer heard to what was meant (SPEC section 14, step B).
//!
//! Two recognizers listen to the same sound. One was told all known sentences before, so it is sure about those and bad at
//! everything else. The other one knows every word of the language, and is a little worse at our sentences. What they
//! heard is put together here.

use std::sync::OnceLock;

use crate::step::Step;
use crate::words::{self, understand};

/// The languages it can hear, each with the name of its model.
pub const LANGUAGES: [(&str, &str); 3] =
    [("en", "vosk-model-small-en-us-0.15"), ("de", "vosk-model-small-de-0.15"), ("es", "vosk-model-small-es-0.42")];

/// How "Kuroko" sounds in the words that each model knows, and words that could be taken for it. No model knows the name
/// itself. Found by trying with nine voices: see `tests/voice`.
const NAMES: [(&str, &[&str], &[&str]); 3] = [
    (
        "en",
        &["kuh row ko", "cure oh ko", "kyoko", "hiroko", "ko row ko"],
        &[
            "the", "a", "i", "you", "your", "core", "crow", "cocoa", "coco", "rope", "roll", "cooker", "go", "okay", "hello", "open",
            "close", "window", "hey", "can", "could", "curious", "hero", "euro", "coat", "call", "rock", "car", "who", "zero",
        ],
    ),
    (
        "de",
        &["kuh roco", "kuh rock oh"],
        &[
            "die", "der", "das", "ich", "du", "kuh", "guru", "hugo", "euro", "roco", "rock", "kurz", "kuchen", "hallo", "öffne", "fenster",
            "hey", "kann", "zurück", "cookies", "konto", "büro", "gut", "und", "zu", "oh", "groß", "komm", "kommt", "los", "gurke", "grün",
            "ruhe", "buch", "tür", "kultur", "ruf", "uhr", "rück", "kuckuck", "große", "größer", "kopf", "schrift", "kopiere", "koch",
            "ruck",
        ],
    ),
    (
        "es",
        &["curo ko", "curó co", "curo co", "colocó"],
        &[
            "el", "la", "los", "yo", "tú", "curo", "coco", "loco", "poco", "juro", "truco", "trucos", "euro", "hola", "abre", "cierra",
            "ventana", "oye", "puede", "colocar", "cuando", "cuatro", "curso", "oro", "como", "con", "y", "que",
        ],
    ),
];

/// The name in a language, and what is near it.
pub fn name(language: &str) -> Option<(&'static [&'static str], &'static [&'static str])> {
    NAMES.iter().find(|(l, ..)| *l == language).map(|(_, names, near)| (*names, *near))
}

/// What the recognizer writes for a word it wasn't told.
const UNKNOWN: &str = "[unk]";

/// Words of sentences that aren't in the list of patterns: times, and what stands between two sentences.
const MORE: [(&str, &[&str]); 3] = [
    (
        "en",
        &[
            "and",
            "and then",
            "then",
            "please",
            "can you",
            "could you",
            "set a timer for",
            "timer for",
            "remind me in",
            "wake me in",
            "remind me to",
            "remind me of",
            "in",
            "second",
            "seconds",
            "minute",
            "minutes",
            "hour",
            "hours",
            "half an hour",
            "in half an hour",
        ],
    ),
    (
        "de",
        &[
            "und",
            "und dann",
            "dann",
            "bitte",
            "kannst du",
            "könntest du",
            "stell einen timer auf",
            "timer auf",
            "erinnere mich in",
            "wecke mich in",
            "erinnere mich an",
            "in",
            "sekunde",
            "sekunden",
            "minute",
            "minuten",
            "stunde",
            "stunden",
            "einer halben stunde",
            "in einer halben stunde",
        ],
    ),
    (
        "es",
        &[
            "y",
            "y luego",
            "luego",
            "por favor",
            "puedes",
            "podrías",
            "pon un temporizador de",
            "temporizador de",
            "avísame en",
            "recuérdame en",
            "en",
            "segundo",
            "segundos",
            "minuto",
            "minutos",
            "hora",
            "horas",
            "media hora",
            "en media hora",
        ],
    ),
];

/// All sentences in a language, for telling them to a recognizer. Programs are the names of what is installed.
pub fn sentences(language: &str, programs: &[String]) -> Vec<String> {
    let mut all = words::sentences(language, programs, UNKNOWN);
    all.extend(MORE.iter().filter(|(l, _)| *l == language).flat_map(|(_, m)| m.iter().map(ToString::to_string)));
    // Numbers by themselves, so that times and "twenty five" can be put together.
    all.extend(crate::pattern::numbers(language));
    all.push(UNKNOWN.into());
    all.sort();
    all.dedup();
    all
}

/// A sentence without the noise around it: a breath, or the name of the assistant, which no recognizer knows.
fn clean(t: &str) -> String {
    let mut w: Vec<&str> = t.split_whitespace().collect();
    while w.first() == Some(&UNKNOWN) {
        w.remove(0);
    }
    while w.last() == Some(&UNKNOWN) && w.len() > 1 {
        w.pop();
    }
    w.join(" ")
}

/// How many letters are different.
pub fn distance(a: &[char], b: &[char], most: usize) -> usize {
    if a.len().abs_diff(b.len()) > most {
        return most + 1;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut before = row[0];
        row[0] = i + 1;
        let mut least = row[0];
        for (j, y) in b.iter().enumerate() {
            let new = (before + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            before = std::mem::replace(&mut row[j + 1], new);
            least = least.min(new);
        }
        if least > most {
            return most + 1;
        }
    }
    row[b.len()]
}

/// Sentences that mean one thing and have no free words in them.
fn fixed() -> &'static [(Vec<char>, Vec<Step>)] {
    static ALL: OnceLock<Vec<(Vec<char>, Vec<Step>)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let all = LANGUAGES.iter().flat_map(|(l, _)| words::sentences(l, &[], UNKNOWN));
        all.filter(|s| !s.contains(UNKNOWN)).filter_map(|s| Some((s.chars().collect(), understand(&s)?))).collect()
    })
}

/// The known sentence that sounds nearly the same: "schiebt das fenster nach links". Nothing if two that mean different
/// things are equally near, or if it is too short to be sure.
fn nearly(t: &str) -> Option<Vec<Step>> {
    let t: Vec<char> = t.chars().collect();
    let most = t.len() / 7;
    if most == 0 {
        return None;
    }
    let mut best: Option<(usize, &Vec<Step>)> = None;
    let mut unsure = false;
    for (s, steps) in fixed() {
        let d = distance(&t, s, best.map_or(most, |b| b.0));
        if d > best.map_or(most, |b| b.0) {
            continue;
        }
        match best {
            Some((b, other)) if b == d => unsure |= other != steps,
            _ => {
                best = Some((d, steps));
                unsure = false;
            }
        }
    }
    best.filter(|_| !unsure).map(|(_, s)| s.clone())
}

/// Whether a step has words in it that somebody chose freely. Those only the open recognizer can have heard.
fn is_free(s: &Step) -> bool {
    match s {
        Step::Type { .. } | Step::Fill { .. } | Step::Web { .. } | Step::Click { .. } | Step::Show { .. } => true,
        Step::Timer { name, .. } => !name.is_empty(),
        Step::Do { action, app, .. } => action == "type-text" || !app.is_empty(),
        _ => false,
    }
}

/// Words that sound the same as one of ours, and that the open recognizer writes more often.
const SOUNDS_LIKE: [(&str, &str); 6] = [
    ("right ", "write "),
    ("lunch ", "launch "),
    ("sort the ", "start the "),
    ("desktop to", "desktop two"),
    ("desktop for", "desktop four"),
    ("höfen ", "öffne "),
];

/// What was meant. Nothing if it is none of the known sentences: then `open` is what a model gets.
pub fn meaning(told: &str, open: &str) -> Option<Vec<Step>> {
    let (told, open) = (clean(told), clean(open));
    let sure = (!told.contains(UNKNOWN)).then(|| understand(&told)).flatten();
    let free = understand(&open)
        .filter(|s| s.iter().all(|s| !is_free(s)) || SOUNDS_LIKE.iter().all(|(a, _)| !open.contains(a) && !open.ends_with(a.trim())))
        .or_else(|| {
            let mut other = open.clone();
            for (a, b) in SOUNDS_LIKE {
                if other.starts_with(a) || (a.starts_with("desktop") && other.contains(a)) {
                    other = other.replacen(a, b, 1);
                }
            }
            understand(&other)
        });
    match (sure, free) {
        // Both know it. Free words are better heard by the one that knows all words, and names of programs by the one that
        // was told them.
        (Some(a), Some(b)) => {
            let named = |s: &Step| matches!(s, Step::Do { action, app, .. } if action == "open" && app.split(' ').count() <= 2);
            let same = a.len() == b.len() && a.iter().zip(&b).all(|(a, b)| std::mem::discriminant(a) == std::mem::discriminant(b));
            let free = same && a.iter().any(|s| is_free(s) && !named(s));
            Some(if free || b.len() > a.len() { b } else { a })
        }
        (Some(a), None)
            if !a.iter().any(|s| {
                matches!(s, Step::Type { .. } | Step::Web { .. }) || matches!(s, Step::Do { action, .. } if action == "type-text")
            }) =>
        {
            Some(a)
        }
        // "Type: [something]" heard by the one that knows only our words would type nonsense.
        (_, Some(b)) => Some(b),
        _ => nearly(&told).or_else(|| nearly(&open)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_both_heard_is_put_together() {
        let m = |a: &str, b: &str| meaning(a, b).map(|s| s.iter().map(Step::in_short).collect::<Vec<_>>().join("; "));
        assert_eq!(m("lock the screen", "log the screen").as_deref(), Some("lock"));
        assert_eq!(m("write [unk]", "write see you tomorrow").as_deref(), Some("type-text see you tomorrow"));
        assert_eq!(m("open firefox", "open fire effects").as_deref(), Some("open firefox"));
        assert_eq!(m("open files in go to desktop two", "open files and go to desktop two").as_deref(), Some("open files; desktop 2"));
        assert_eq!(m("write files", "write miles").as_deref(), Some("type-text miles"));
        assert_eq!(m("[unk] close this window", "could rock close this window").as_deref(), Some("close"));
        assert_eq!(m("", "schiebt das fenster nach links").as_deref(), Some("snap left"));
        assert_eq!(m("die auf den vorherigen desktop", "die auf den vorherigen desktop").as_deref(), Some("desktop previous"));
        assert_eq!(m("write [unk] go", "right see you tomorrow").as_deref(), Some("type-text see you tomorrow"));
        assert_eq!(m("open [unk]", "open files and go to desktop to").as_deref(), Some("open files; desktop 2"));
        assert_eq!(m("[unk]", "how do i bake a cake"), None);
        assert_eq!(m("", ""), None);
        assert_eq!(m("no", "no"), None);
    }

    #[test]
    fn a_recognizer_is_told_every_sentence() {
        for (l, _) in LANGUAGES {
            let all = sentences(l, &["firefox".into()]);
            assert!((500..20_000).contains(&all.len()), "{l}: {}", all.len());
            assert!(all.iter().all(|s| !s.contains(['(', '[', '{', '|']) || s.contains(UNKNOWN)), "{l}");
            assert!(all.iter().any(|s| s.contains("firefox")), "{l}");
        }
        let en = sentences("en", &[]);
        for s in ["move this window to the left", "set a timer for", "minutes", "twenty", "make everything dark"] {
            assert!(en.iter().any(|x| x == s), "{s}");
        }
    }

    #[test]
    fn letters_are_counted() {
        let d = |a: &str, b: &str| distance(&a.chars().collect::<Vec<_>>(), &b.chars().collect::<Vec<_>>(), 9);
        assert_eq!((d("schieb", "schiebt"), d("geh", "die"), d("", "ab"), d("a", "a")), (1, 3, 2, 0));
    }
}
