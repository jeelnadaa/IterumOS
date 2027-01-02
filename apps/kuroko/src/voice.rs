// SPDX-License-Identifier: GPL-3.0-or-later
//! Reads answers out with a voice of this PC. Nothing is sent for it.
//!
//! Two ways: espeak-ng, which is always there and sounds like a machine, and the voices of Piper, which are fetched once and
//! sound like people.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use crate::ears;

/// A natural voice for each language: where it is, and what the sound and the card beside it have to be. All three were
/// trained on recordings that are free for everybody: LJ Speech (public domain), Thorsten-Voice and davefx (CC0).
const VOICES: [(&str, &str, &str, u64, &str, u64); 3] = [
    (
        "en",
        "en/en_US/ljspeech/medium/en_US-ljspeech-medium",
        "6f52a751e2349abe7a76735eb09dc1875298c77ea2342ffd2fef79ff81b87f22",
        63_531_379,
        "141d612cc0a95ed7efc1ca936b845c2364967f2e9217c5dbfcf69fc4d6c65860",
        4972,
    ),
    (
        "de",
        "de/de_DE/thorsten/medium/de_DE-thorsten-medium",
        "7e64762d8e5118bb578f2eea6207e1a35a8e0c30595010b666f983fc87bb7819",
        63_201_294,
        "974adee790533adb273a1ac88f49027d2a1b8f0f2cf4905954a4791e79264e85",
        4819,
    ),
    (
        "es",
        "es/es_ES/davefx/medium/es_ES-davefx-medium",
        "6658b03b1a6c316ee4c265a9896abc1393353c2d9e1bca7d66c2c442e222a917",
        63_201_294,
        "0e0dda87c732f6f38771ff274a6380d9252f327dca77aa2963d5fbdf9ec54842",
        4817,
    ),
];
const FROM: &str = "https://huggingface.co/rhasspy/piper-voices/resolve/v1.0.0";
/// All three have the same.
const RATE: &str = "22050";

fn file(language: &str) -> PathBuf {
    ears::folder().join(format!("voice-{language}.onnx"))
}

/// Whether a natural voice is there.
pub fn has(language: &str) -> bool {
    // The card comes last, so with it everything is there.
    file(language).with_extension("onnx.json").exists()
}

/// How many bytes would have to be fetched. 0 if it is there.
pub fn missing(language: &str) -> u64 {
    if has(language) { 0 } else { VOICES.iter().find(|v| v.0 == language).map_or(0, |v| v.3) }
}

/// Fetches the voice for a language, and checks that it is the one it should be.
pub fn fetch(language: &str) -> Result<(), String> {
    let (_, at, sum, size, card, card_size) = VOICES.iter().find(|v| v.0 == language).ok_or("It has no voice for this language yet.")?;
    if has(language) {
        return Ok(());
    }
    let to = file(language);
    std::fs::create_dir_all(ears::folder()).map_err(|e| e.to_string())?;
    iterum_kuroko::fetch::file(&format!("{FROM}/{at}.onnx"), &to, sum, *size)?;
    iterum_kuroko::fetch::file(&format!("{FROM}/{at}.onnx.json"), &to.with_extension("onnx.json"), card, *card_size)
}

/// Deletes it again. Then it speaks with the simple one.
pub fn forget(language: &str) -> Result<(), String> {
    for f in [file(language).with_extension("onnx.json"), file(language)] {
        match std::fs::remove_file(&f) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", f.display())),
            _ => {}
        }
    }
    Ok(())
}

/// What speaks now: one program, or one that makes the sound and one that plays it.
#[derive(Clone, Default)]
pub struct Voice(Arc<Mutex<Vec<Child>>>);

impl Voice {
    /// Says it, and stops what was being said before.
    pub fn say(&self, text: &str, language: &str) {
        self.hush();
        // Signs are read by their names otherwise: "asterisk asterisk".
        let text: String = text.chars().map(|c| if c.is_alphanumeric() || ".,;:!?'-%°€$ \n".contains(c) { c } else { ' ' }).collect();
        // Tests have a speaker of their own, which takes what espeak-ng takes.
        let own = std::env::var("ITERUM_SPEAKER").ok();
        let said = match &own {
            None if has(language) => naturally(&text, language),
            _ => simply(&text, language, own.as_deref().unwrap_or("espeak-ng")),
        };
        match said {
            Ok(c) => *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = c,
            Err(e) => eprintln!("It can't speak: {e}"),
        }
    }

    pub fn hush(&self) {
        for mut c in self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).drain(..) {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn simply(text: &str, language: &str, program: &str) -> Result<Vec<Child>, String> {
    // After "--" nothing is taken for an option, whatever a model writes.
    let c = Command::new(program)
        .args(["-v", language, "-s", "165", "--", text.trim()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    Ok(vec![c.map_err(|e| format!("{program}: {e}"))?])
}

fn naturally(text: &str, language: &str) -> Result<Vec<Child>, String> {
    // What makes the sound needs nothing but its voice. It gets no network, like the part that hears.
    let mut makes = Command::new("/usr/bin/bwrap");
    makes.args(["--dev-bind", "/", "/", "--unshare-net", "--die-with-parent", "--"]).arg(ears::beside("iterum-voice"));
    let mut makes = makes
        .arg(file(language))
        .arg(language)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("iterum-voice: {e}"))?;
    let sound = makes.stdout.take().ok_or("iterum-voice has no output.")?;
    let mut input = makes.stdin.take().ok_or("iterum-voice has no input.")?;
    let plays = Command::new("pw-cat")
        .args(["--playback", "--raw", "--rate", RATE, "--channels", "1", "--format", "s16", "--media-role", "Communication"])
        .args(["-P", r#"{"node.name":"Kuroko","application.name":"Kuroko"}"#, "-"])
        .stdin(sound)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("pw-cat: {e}"));
    let plays = match plays {
        Ok(p) => p,
        Err(e) => {
            let _ = makes.kill();
            let _ = makes.wait();
            return Err(e);
        }
    };
    // It reads all of it before it begins, so this never waits for long.
    let text = text.trim().to_string();
    std::thread::spawn(move || input.write_all(text.as_bytes()));
    Ok(vec![plays, makes])
}
