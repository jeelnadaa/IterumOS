// SPDX-License-Identifier: GPL-3.0-or-later
//! Speaks (SPEC section 14, step B) with a natural voice: `iterum-voice VOICE.onnx LANGUAGE < text`.
//!
//! Gives raw sound on its output, 16 bits and one channel, sentence by sentence, so that the first one is heard while the
//! next is still being made. The voices are those of Piper. How words are spoken is asked from espeak-ng, as Piper does.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::process::{Command, ExitCode, Stdio};

use ort::session::Session;
use ort::value::Tensor;
use serde::Deserialize;

/// What stands in the file beside a voice.
#[derive(Deserialize)]
struct Card {
    audio: Audio,
    inference: How,
    phoneme_id_map: HashMap<String, Vec<i64>>,
}

#[derive(Deserialize)]
struct Audio {
    sample_rate: u32,
}

#[derive(Deserialize)]
struct How {
    noise_scale: f32,
    length_scale: f32,
    noise_w: f32,
}

/// The signs that end a part of a sentence, and how they are heard.
const PAUSES: &str = ",;:.!?";
/// More than this in one go would take long to begin with.
const LONGEST: usize = 240;
/// Between two sentences, in seconds.
const BREATH: f32 = 0.18;
/// Before the first word, in seconds. Speakers that were asleep and wireless headphones swallow the first moment.
const LEAD: f32 = 0.2;

/// Sentences, each as its parts with the sign after them.
fn sentences(text: &str) -> Vec<Vec<(String, char)>> {
    let mut all = vec![];
    let (mut now, mut part): (Vec<(String, char)>, String) = (vec![], String::new());
    let letters: Vec<char> = text.chars().collect();
    for (i, c) in letters.iter().enumerate() {
        // "3.5" and "example.org" have no end in the middle.
        let ends = PAUSES.contains(*c) && letters.get(i + 1).is_none_or(|n| n.is_whitespace());
        if *c == '\n' || ends {
            if part.chars().any(char::is_alphanumeric) {
                now.push((part.trim().to_string(), if *c == '\n' { '.' } else { *c }));
            }
            part.clear();
            let long = now.iter().map(|(p, _)| p.chars().count()).sum::<usize>() > LONGEST;
            if (*c == '\n' || ".!?".contains(*c) || long) && !now.is_empty() {
                all.push(std::mem::take(&mut now));
            }
        } else {
            part.push(*c);
        }
    }
    if part.chars().any(char::is_alphanumeric) {
        now.push((part.trim().to_string(), '.'));
    }
    if !now.is_empty() {
        all.push(now);
    }
    all
}

/// How it is spoken, in the letters of the phonetic alphabet.
fn sounds(text: &str, language: &str) -> Result<String, String> {
    // After "--" nothing is taken for an option, whatever a model writes.
    let out = Command::new("espeak-ng")
        .args(["-q", "--ipa", "-v", language, "--", text])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("espeak-ng: {e}"))?;
    if !out.status.success() {
        return Err(format!("espeak-ng: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(without_marks(&String::from_utf8_lossy(&out.stdout)))
}

/// A word of another language has the name of it around: "(en)fˈaɪl(de)".
fn without_marks(t: &str) -> String {
    let mut inside = false;
    let kept: String = t
        .chars()
        .filter(|c| {
            inside |= *c == '(';
            let keep = !inside;
            inside &= *c != ')';
            keep
        })
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The numbers that the voice knows its sounds by, with an empty one between all of them.
fn numbers(spoken: &[(String, char)], map: &HashMap<String, Vec<i64>>) -> Vec<i64> {
    let of = |c: char| map.get(c.encode_utf8(&mut [0; 4]) as &str).cloned().unwrap_or_default();
    let none = of('_');
    let mut all = of('^');
    all.extend(&none);
    for (i, (words, sign)) in spoken.iter().enumerate() {
        let between = (i + 1 < spoken.len()).then_some(' ');
        for c in words.chars().chain([*sign]).chain(between) {
            let n = of(c);
            // A sound that this voice doesn't know is left out.
            if !n.is_empty() {
                all.extend(n);
                all.extend(&none);
            }
        }
    }
    all.extend(of('$'));
    all
}

/// As loud as it goes without getting cut off.
fn samples(sound: &[f32]) -> Vec<u8> {
    let most = sound.iter().fold(0.01f32, |m, s| m.max(s.abs()));
    sound.iter().flat_map(|s| ((s / most * 29_000.0) as i16).to_le_bytes()).collect()
}

fn speak(voice: &str, language: &str, text: &str) -> Result<(), String> {
    let bad = |e: &dyn std::fmt::Display| format!("{voice}: {e}");
    let card = std::fs::read_to_string(format!("{voice}.json")).map_err(|e| bad(&e))?;
    let card: Card = serde_json::from_str(&card).map_err(|e| bad(&e))?;
    let library = std::env::var("ORT_DYLIB_PATH").unwrap_or_else(|_| "libonnxruntime.so".into());
    let runtime = ort::init_from(&library).map_err(|e| format!("{library}: {e}"))?;
    let runtime = runtime.with_telemetry(false).build().map_err(|e| format!("{library}: {e}"))?;
    // Two threads are fast enough, and leave the rest of a small PC to what somebody does with it.
    let mut session = Session::builder(&runtime)
        .and_then(|b| b.with_intra_threads(2).map_err(Into::into))
        .and_then(|mut b| b.commit_from_file(voice))
        .map_err(|e| bad(&e))?;
    let mut out = std::io::stdout().lock();
    let how = &card.inference;
    let silence = |seconds: f32| vec![0u8; (seconds * card.audio.sample_rate as f32) as usize * 2];
    // It goes out together with the first sentence, and not before there is one.
    let mut before = silence(LEAD);
    for s in sentences(text) {
        let spoken: Vec<(String, char)> = s.into_iter().map(|(t, c)| Ok((sounds(&t, language)?, c))).collect::<Result<_, String>>()?;
        let ids = numbers(&spoken, &card.phoneme_id_map);
        let n = ids.len();
        let made = session
            .run(ort::inputs![
                "input" => Tensor::from_array(([1, n], ids)).map_err(|e| bad(&e))?,
                "input_lengths" => Tensor::from_array(([1], vec![n as i64])).map_err(|e| bad(&e))?,
                "scales" => Tensor::from_array(([3], vec![how.noise_scale, how.length_scale, how.noise_w])).map_err(|e| bad(&e))?,
            ])
            .map_err(|e| bad(&e))?;
        let (_, sound) = made[0].try_extract_tensor::<f32>().map_err(|e| bad(&e))?;
        before.extend(samples(sound));
        before.extend(silence(BREATH));
        // Who listened has gone, and that is no fault.
        if out.write_all(&before).and_then(|()| out.flush()).is_err() {
            return Ok(());
        }
        before.clear();
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [voice, language] = &args[..] else {
        eprintln!("iterum-voice VOICE.onnx LANGUAGE < text");
        return ExitCode::FAILURE;
    };
    let mut text = String::new();
    if let Err(e) = std::io::stdin().read_to_string(&mut text) {
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }
    match speak(voice, language, &text) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_falls_into_sentences_and_parts() {
        let f = |t: &str| {
            sentences(t).iter().map(|s| s.iter().map(|(p, c)| format!("{p}{c}")).collect::<Vec<_>>().join("|")).collect::<Vec<_>>()
        };
        assert_eq!(f("Done. The file is saved, shall I send it?"), ["Done.", "The file is saved,|shall I send it?"]);
        assert_eq!(f("Version 3.5 of example.org is here"), ["Version 3.5 of example.org is here."]);
        assert_eq!(f("one\n\ntwo\n ... \n"), ["one.", "two."]);
        assert!(f("  \n ?! ").is_empty());
        let long = "a word, ".repeat(200);
        assert!(sentences(&long).iter().all(|s| s.iter().map(|(p, _)| p.len()).sum::<usize>() <= LONGEST + 10));
    }

    #[test]
    fn sounds_become_the_numbers_of_the_voice() {
        let map: HashMap<String, Vec<i64>> = [("_", 0), ("^", 1), ("$", 2), (" ", 3), (",", 8), (".", 10), ("a", 14), ("b", 15)]
            .map(|(k, v)| (k.to_string(), vec![v]))
            .into();
        assert_eq!(numbers(&[("ab".into(), ','), ("bˣa".into(), '.')], &map), [1, 0, 14, 0, 15, 0, 8, 0, 3, 0, 15, 0, 14, 0, 10, 0, 2]);
        assert_eq!(without_marks("das (en)fˈaɪl(de) ɪst\nda"), "das fˈaɪl ɪst da");
        assert_eq!(samples(&[0.5, -0.25, 0.0]), [29000i16, -14500, 0].map(i16::to_le_bytes).concat());
    }
}
