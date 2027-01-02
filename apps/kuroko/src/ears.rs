// SPDX-License-Identifier: GPL-3.0-or-later
//! Listening (SPEC section 14, step B): the models for it, and the process that hears.
//!
//! That process has no network, and is there only while somebody talks and a minute longer. What it hears is text when it
//! gets here, and the sound is nowhere any more.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iterum_kuroko::heard;
use serde_json::{Value, json};

/// How long it stays ready after the last word. Reading the model again takes a third of a second.
const STAYS: Duration = Duration::from_secs(60);

/// The small models of Vosk (Apache-2.0), where they come from, and what they have to be.
const MODELS: [(&str, &str, u64); 3] = [
    ("vosk-model-small-en-us-0.15", "30f26242c4eb449f948e42cb302dd7a686cb29a3423a8367f99ff41780942498", 41_205_931),
    ("vosk-model-small-de-0.15", "b7e53c90b1f0a38456f4cd62b366ecd58803cd97cd42b06438e2c131713d5e43", 46_499_967),
    ("vosk-model-small-es-0.42", "09b239888f633ef2f0b4e09736e3d9936acfd810bc65d53fad45261762c6511f", 39_817_833),
];
const FROM: &str = "https://alphacephei.com/vosk/models";

pub fn folder() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute());
    data.unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")).join("iterum/kuroko/models")
}

fn model_of(language: &str) -> Option<&'static (&'static str, &'static str, u64)> {
    let (_, name) = heard::LANGUAGES.iter().find(|(l, _)| *l == language)?;
    MODELS.iter().find(|m| m.0 == *name)
}

pub fn has(language: &str) -> bool {
    model_of(language).is_some_and(|m| folder().join(m.0).join("am").exists())
}

/// The languages it listens for: those that were chosen, or the one of the desktop, or English.
pub fn languages(chosen: &[String]) -> Vec<String> {
    let known = |l: &str| heard::LANGUAGES.iter().any(|(k, _)| *k == l);
    let mut all: Vec<String> = chosen.iter().filter(|l| known(l)).cloned().collect();
    if all.is_empty() {
        let of = |v: &str| std::env::var(v).ok().filter(|l| !l.is_empty());
        let desktop = of("LC_ALL").or_else(|| of("LC_MESSAGES")).or_else(|| of("LANG")).unwrap_or_default();
        let short = desktop.split(['_', '.', '@']).next().unwrap_or_default().to_string();
        all.push(if known(&short) { short } else { "en".into() });
    }
    all.dedup();
    all
}

/// The language that somebody speaks, if there is no model for it here. Then only a service can hear it.
pub fn foreign(chosen: &[String]) -> Option<String> {
    let known = |l: &str| heard::LANGUAGES.iter().any(|(k, _)| *k == l);
    if !chosen.is_empty() {
        return chosen.iter().all(|l| !known(l)).then(|| chosen[0].clone());
    }
    let of = |v: &str| std::env::var(v).ok().filter(|l| !l.is_empty());
    let desktop = of("LC_ALL").or_else(|| of("LC_MESSAGES")).or_else(|| of("LANG"))?;
    let short = desktop.split(['_', '.', '@']).next()?.to_string();
    // "C" and "POSIX" are no languages.
    (short.len() == 2 && !known(&short)).then_some(short)
}

/// How many bytes would have to be fetched for a language. 0 if it is there.
pub fn missing(language: &str) -> u64 {
    if has(language) { 0 } else { model_of(language).map_or(0, |m| m.2) }
}

/// Fetches the model for a language, and checks that it is the one it should be before anything is unpacked.
pub fn fetch(language: &str) -> Result<(), String> {
    let m = model_of(language).ok_or("It can't listen in this language yet.")?;
    if has(language) {
        return Ok(());
    }
    let to = folder();
    let _alone = iterum_kuroko::fetch::alone(&to)?;
    if has(language) {
        return Ok(());
    }
    let zip = to.join(format!("{}.zip", m.0));
    let result = iterum_kuroko::fetch::file(&format!("{FROM}/{}.zip", m.0), &zip, m.1, m.2).and_then(|()| {
        // Into a folder of its own first, so that half a model is never taken for a whole one.
        let part = to.join(format!("part-{language}"));
        let _ = std::fs::remove_dir_all(&part);
        std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
        let done = Command::new("bsdtar").arg("-xf").arg(&zip).arg("-C").arg(&part).status().map_err(|e| format!("bsdtar: {e}"))?;
        if !done.success() {
            return Err("The model can't be unpacked.".into());
        }
        std::fs::rename(part.join(m.0), to.join(m.0)).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_dir_all(&part);
        Ok(())
    });
    let _ = std::fs::remove_file(&zip);
    result
}

/// Deletes the models again.
pub fn forget(language: &str) -> Result<(), String> {
    let Some(m) = model_of(language) else { return Ok(()) };
    match std::fs::remove_dir_all(folder().join(m.0)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// What comes from it.
pub enum News {
    Listens,
    /// Somebody said the name.
    Woken,
    Part(String),
    /// Each language: with the told sentences, and with all words. And the sound of it, if it was asked for.
    Heard(Vec<(String, String)>, Option<Vec<u8>>),
    Nothing,
    Failed(String),
}

struct Running {
    child: Child,
    input: ChildStdin,
    languages: Vec<String>,
    /// It waits for its name whenever nobody talks, so it stays.
    waits: bool,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The process that hears, if it is there.
#[derive(Clone)]
pub struct Ears {
    now: Arc<Mutex<Option<Running>>>,
    /// Counts what was asked of it, so that it ends only if nothing came in the last minute.
    round: Arc<AtomicU64>,
    tell: Arc<dyn Fn(News) + Send + Sync>,
}

/// The program beside this one, and otherwise the installed one.
pub fn beside(name: &str) -> PathBuf {
    let here = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join(name))).filter(|p| p.exists());
    here.unwrap_or_else(|| name.into())
}

/// Starts it without network. Nothing that hears may send.
fn start(languages: &[String], tell: &Arc<dyn Fn(News) + Send + Sync>) -> Result<Running, String> {
    let program = beside("iterum-ears");
    let mut c = if Path::new("/usr/bin/bwrap").exists() {
        let mut c = Command::new("/usr/bin/bwrap");
        c.args(["--dev-bind", "/", "/", "--unshare-net", "--die-with-parent", "--"]).arg(program);
        c
    } else {
        return Err("Without bubblewrap it can't be made sure that nothing is sent, so it doesn't listen.".into());
    };
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| format!("It can't listen: {e}"))?;
    let (input, output) = (child.stdin.take().ok_or("It can't listen.")?, child.stdout.take().ok_or("It can't listen.")?);
    let tell = tell.clone();
    std::thread::spawn(move || {
        let mut sound = None;
        for l in BufReader::new(output).lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<Value>(&l) else { continue };
            let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
            if let Some(s) = v.get("sound") {
                sound = Some(gio::glib::base64_decode(&text(s)));
                continue;
            }
            tell(if v == "listens" {
                News::Listens
            } else if v == "woken" {
                News::Woken
            } else if v == "nothing" {
                News::Nothing
            } else if let Some(e) = v.get("error") {
                News::Failed(text(e))
            } else if let Some(p) = v.get("part") {
                News::Part(text(p))
            } else {
                News::Heard(
                    v["heard"].as_array().into_iter().flatten().map(|h| (text(&h["told"]), text(&h["open"]))).collect(),
                    sound.take(),
                )
            });
        }
    });
    Ok(Running { child, input, languages: languages.to_vec(), waits: false })
}

impl Running {
    fn say(&mut self, v: &Value) -> Result<(), String> {
        self.input.write_all(format!("{v}\n").as_bytes()).map_err(|_| "It can't listen.".to_string())
    }
}

impl Ears {
    pub fn new(tell: Arc<dyn Fn(News) + Send + Sync>) -> Self {
        Self { now: Arc::default(), round: Arc::default(), tell }
    }

    /// Begins to listen. With `hold` until [`Self::hush`], and otherwise until somebody makes a pause.
    ///
    /// The microphone comes first. What is said while the model is still being read is kept and heard then.
    pub fn listen(&self, languages: &[String], programs: fn() -> Vec<String>, hold: bool, keep: bool) -> Result<(), String> {
        self.with(languages, programs, |r| r.say(&json!({ "listen": { "hold": hold, "keep": keep } })))
    }

    /// The same in a language that only a service knows: the sound of one sentence comes back, and no words.
    pub fn record(&self, hold: bool) -> Result<(), String> {
        self.with(&[], Vec::new, |r| r.say(&json!({ "listen": { "hold": hold, "only_sound": true } })))
    }

    /// Waits for its name from now on, or not any more.
    pub fn wait(&self, languages: &[String], programs: fn() -> Vec<String>, on: bool, keep: bool) -> Result<(), String> {
        if !on {
            let mut now = self.now.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(r) = now.as_mut().filter(|r| r.waits) {
                r.waits = false;
                r.say(&json!("rest"))?;
                drop(now);
                self.rest();
            }
            return Ok(());
        }
        let first = languages.first().ok_or("It can't listen in this language yet.")?;
        let (names, near) = heard::name(first).ok_or("It can't wait for its name in this language yet.")?;
        // The models have to be there first, because the name is heard with one of them.
        self.with(languages, programs, |_| Ok(()))?;
        let mut now = self.now.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match now.as_mut() {
            Some(r) => {
                r.waits = true;
                r.say(&json!({ "wait": { "names": names, "near": near, "keep": keep } }))
            }
            None => Ok(()),
        }
    }

    /// Does something with the process that hears. Starts it if it isn't there, and then tells it the models afterwards.
    fn with(
        &self,
        languages: &[String],
        programs: fn() -> Vec<String>,
        what: impl FnOnce(&mut Running) -> Result<(), String>,
    ) -> Result<(), String> {
        if let Some(l) = languages.iter().find(|l| !has(l)) {
            return Err(format!("The model for \"{l}\" isn't there yet. Settings fetches it."));
        }
        let mut now = self.now.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // It may have ended, or hear other languages.
        if now.as_mut().is_some_and(|r| r.languages != languages || !matches!(r.child.try_wait(), Ok(None))) {
            *now = None;
        }
        let new = now.is_none();
        if new {
            *now = Some(start(languages, &self.tell)?);
        }
        self.round.fetch_add(1, Ordering::Relaxed);
        let Some(r) = now.as_mut() else { return Ok(()) };
        what(r)?;
        if new {
            let programs = programs();
            for l in languages {
                let m = model_of(l).ok_or("It can't listen in this language yet.")?;
                r.say(&json!({ "model": { "language": l, "path": folder().join(m.0), "sentences": heard::sentences(l, &programs) } }))?;
            }
        }
        Ok(())
    }

    fn order(&self, what: &str) {
        if let Some(r) = &mut *self.now.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
            let _ = r.say(&json!(what));
        }
    }

    /// The key was let go.
    pub fn hush(&self) {
        self.order("hush");
    }

    /// The key was only tapped.
    pub fn free(&self) {
        self.order("free");
    }

    pub fn cancel(&self) {
        self.order("cancel");
    }

    /// Nobody talks now. It goes after a while, and with it the memory it needs.
    pub fn rest(&self) {
        let round = self.round.load(Ordering::Relaxed);
        let (now, rounds) = (self.now.clone(), self.round.clone());
        std::thread::spawn(move || {
            std::thread::sleep(STAYS);
            let mut now = now.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if rounds.load(Ordering::Relaxed) == round && now.as_ref().is_some_and(|r| !r.waits) {
                *now = None;
            }
        });
    }
}
