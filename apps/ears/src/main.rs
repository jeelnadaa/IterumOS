// SPDX-License-Identifier: GPL-3.0-or-later
//! Hears (SPEC section 14, step B). `iterum-kuroko` starts it when somebody wants to talk, and ends it a minute later.
//!
//! It gets lines of JSON on its input and gives lines of JSON back. The sound comes from a program that records, and is
//! never written anywhere. Recording begins at once, while the model is still being read from the disk, so that no word is
//! lost.

use std::io::{BufRead, Read, Write};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use vosk::{DecodingState, LogLevel, Model, Recognizer};

const RATE: f32 = 16_000.0;
/// A tenth of a second of sound.
const PIECE: usize = 3200;
/// Silence this long ends what somebody says, if no key is held.
const QUIET: Duration = Duration::from_millis(6000);

/// What to do. `Model` has to come first, once for each language.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Order {
    Model {
        language: String,
        path: String,
        sentences: Vec<String>,
    },
    /// Begins to listen. With `hold` only `Hush` ends it, and without it a pause in the speech does.
    Listen {
        hold: bool,
    },
    /// That was all. What was said so far counts.
    Hush,
    /// Forgets what was said.
    Cancel,
}

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
enum News {
    /// The microphone is open.
    Listens,
    /// So far.
    Part(String),
    /// What each language heard: with the told sentences, and with all words.
    Heard(Vec<Heard>),
    /// Nobody said anything, or it was cancelled.
    Nothing,
    Error(String),
}

#[derive(Serialize)]
struct Heard {
    language: String,
    told: String,
    open: String,
}

fn say(n: &News) {
    let mut out = std::io::stdout().lock();
    // Whoever started it is gone if this fails, and then its input ends, too.
    let _ = serde_json::to_string(n).map(|t| out.write_all(format!("{t}\n").as_bytes()).and_then(|()| out.flush()));
}

/// The sound of the microphone. Ends with this value.
struct Microphone(Child, Receiver<Vec<u8>>);

impl Microphone {
    fn open() -> Result<Self, String> {
        // Tests have a microphone made of a file.
        let program = std::env::var("ITERUM_RECORDER").unwrap_or_else(|_| "pw-record --raw --rate 16000 --channels 1 --format s16 --latency 20ms --media-role Communication -P {\"node.name\":\"Kuroko\",\"application.name\":\"Kuroko\"} -".into());
        let mut parts = program.split(' ');
        let mut c = Command::new(parts.next().unwrap_or_default())
            .args(parts)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("The microphone can't be opened: {e}"))?;
        let mut sound = c.stdout.take().ok_or("The microphone can't be opened.")?;
        let (give, take) = channel();
        // Read at once, or the recorder would have to wait for the model and lose what is said.
        std::thread::spawn(move || {
            let mut b = vec![0; PIECE];
            while sound.read_exact(&mut b).is_ok() && give.send(b.clone()).is_ok() {}
        });
        Ok(Self(c, take))
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Language {
    name: String,
    told: Recognizer,
    open: Recognizer,
    /// What was finished while a key is still held.
    so_far: (String, String),
}

impl Language {
    fn new(name: String, path: &str, sentences: &[String]) -> Result<Self, String> {
        let model = Model::new(path).ok_or_else(|| format!("The model for \"{name}\" can't be read."))?;
        let bad = || format!("The model for \"{name}\" can't be used.");
        let told = Recognizer::new_with_grammar(&model, RATE, sentences).ok_or_else(bad)?;
        let open = Recognizer::new(&model, RATE).ok_or_else(bad)?;
        // The recognizers keep the model alive in the library.
        Ok(Self { name, told, open, so_far: Default::default() })
    }

    /// Takes more sound. Gives true when a sentence seems to be over.
    fn hear(&mut self, sound: &[i16]) -> bool {
        let told = matches!(self.told.accept_waveform(sound), Ok(DecodingState::Finalized));
        let open = matches!(self.open.accept_waveform(sound), Ok(DecodingState::Finalized));
        let add = |to: &mut String, t: &str| {
            if !t.is_empty() {
                to.push(' ');
                to.push_str(t);
            }
        };
        if told {
            add(&mut self.so_far.0, self.told.result().single().map_or("", |r| r.text));
        }
        if open {
            add(&mut self.so_far.1, self.open.result().single().map_or("", |r| r.text));
        }
        open
    }

    /// A breath or a knock becomes a short word, such as "i" or "the". Nobody's sentence is over after that.
    fn is_noise(&self) -> bool {
        let told = self.so_far.0.replace("[unk]", "");
        told.trim().is_empty() && self.so_far.1.trim().chars().count() <= 4
    }

    fn part(&mut self) -> String {
        format!("{} {}", self.so_far.1, self.open.partial_result().partial).trim().to_string()
    }

    fn end(&mut self) -> Heard {
        let told = self.told.final_result().single().map_or(String::new(), |r| r.text.to_string());
        let open = self.open.final_result().single().map_or(String::new(), |r| r.text.to_string());
        let (a, b) = std::mem::take(&mut self.so_far);
        self.told.reset();
        self.open.reset();
        Heard { language: self.name.clone(), told: format!("{a} {told}").trim().into(), open: format!("{b} {open}").trim().into() }
    }
}

fn main() -> ExitCode {
    vosk::set_log_level(LogLevel::Error);
    let (give, orders) = channel();
    std::thread::spawn(move || {
        for l in std::io::stdin().lock().lines().map_while(Result::ok) {
            match serde_json::from_str::<Order>(&l) {
                Ok(o) => {
                    if give.send(o).is_err() {
                        return;
                    }
                }
                Err(e) => say(&News::Error(format!("That isn't understood: {e}"))),
            }
        }
        // Nobody is there any more.
        std::process::exit(0);
    });
    let mut all: Vec<Language> = vec![];
    // Orders that came while the models were being read.
    let mut waiting = vec![];
    while let Ok(o) = if waiting.is_empty() { orders.recv() } else { Ok(waiting.remove(0)) } {
        match o {
            Order::Model { language, path, sentences } => match Language::new(language, &path, &sentences) {
                Ok(l) => all.push(l),
                Err(e) => say(&News::Error(e)),
            },
            Order::Listen { hold } => listen(&mut all, hold, &orders, &mut waiting),
            Order::Hush | Order::Cancel => {}
        }
    }
    ExitCode::SUCCESS
}

fn listen(all: &mut Vec<Language>, hold: bool, orders: &Receiver<Order>, waiting: &mut Vec<Order>) {
    let microphone = match Microphone::open() {
        Ok(m) => m,
        Err(e) => return say(&News::Error(e)),
    };
    say(&News::Listens);
    let mut last = String::new();
    let mut since = Instant::now();
    let mut hushed = false;
    // What was said before the model was there.
    let mut early: Vec<Vec<u8>> = vec![];
    loop {
        // Everything that came meanwhile, such as the models on the first time.
        while let Ok(o) = orders.try_recv() {
            match o {
                Order::Model { language, path, sentences } => match Language::new(language, &path, &sentences) {
                    Ok(l) => all.push(l),
                    Err(e) => say(&News::Error(e)),
                },
                Order::Hush => hushed = true,
                Order::Cancel => {
                    all.iter_mut().for_each(|l| drop(l.end()));
                    return say(&News::Nothing);
                }
                o @ Order::Listen { .. } => waiting.push(o),
            }
        }
        let piece = match microphone.1.recv_timeout(Duration::from_millis(if hushed { 1 } else { 400 })) {
            Ok(p) => p,
            // Everything is heard that was said before the key was let go.
            Err(_) if hushed && !all.is_empty() => break,
            Err(_) if hushed => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => break,
        };
        if all.is_empty() {
            early.push(piece);
            continue;
        }
        if !early.is_empty() {
            let before: Vec<i16> =
                early.drain(..).flat_map(|p| p.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect::<Vec<_>>()).collect();
            for l in all.iter_mut() {
                l.hear(&before);
            }
            since = Instant::now();
        }
        let sound: Vec<i16> = piece.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
        let mut over = all.iter_mut().fold(false, |over, l| l.hear(&sound) | over);
        if over && all.iter().all(Language::is_noise) {
            all.iter_mut().for_each(|l| l.so_far = Default::default());
            over = false;
        }
        // The language that heard most is most likely the one that is spoken.
        let part = all.iter_mut().map(Language::part).max_by_key(String::len).unwrap_or_default();
        if part != last {
            say(&News::Part(part.clone()));
            last = part;
            since = Instant::now();
        }
        if !hold && ((over && !last.is_empty()) || since.elapsed() > QUIET) {
            break;
        }
    }
    drop(microphone);
    let heard: Vec<Heard> = all.iter_mut().map(Language::end).collect();
    if heard.iter().all(|h| h.open.is_empty() && h.told.is_empty()) { say(&News::Nothing) } else { say(&News::Heard(heard)) }
}
