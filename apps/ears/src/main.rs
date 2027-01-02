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
    /// With `keep` the sound comes back as well, for a service that hears better.
    Listen {
        hold: bool,
        #[serde(default)]
        keep: bool,
        /// There is no model for this language, so only the sound comes back, from the first word to the last.
        #[serde(default)]
        only_sound: bool,
    },
    /// The key was only tapped. From now on a pause in the speech ends it.
    Free,
    /// That was all. What was said so far counts.
    Hush,
    /// Forgets what was said.
    Cancel,
    /// Waits for its name whenever nobody talks. `names` is how the name sounds, in words that the first language knows,
    /// and `near` are words that could be taken for it.
    Wait {
        names: Vec<String>,
        near: Vec<String>,
        #[serde(default)]
        keep: bool,
    },
    /// Doesn't wait any more, and the microphone is closed.
    Rest,
}

#[derive(Serialize)]
#[serde(rename_all = "kebab-case")]
enum News {
    /// The microphone is open.
    Listens,
    /// Somebody said its name. What follows is listened to as after the key.
    Woken,
    /// So far.
    Part(String),
    /// What was said, as sound in base64. Comes before `Heard`, and only if it was asked for.
    Sound(String),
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
    /// For another recognizer, when it waits for its name.
    model: Model,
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
        Ok(Self { name, model, told, open, so_far: Default::default() })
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
    let mut wake: Option<Wake> = None;
    loop {
        // Nobody talks and nothing was asked for: it waits for its name, until an order comes.
        if let Some(w) = wake.as_mut().filter(|_| waiting.is_empty() && !all.is_empty()) {
            w.wait(&mut all, &orders, &mut waiting);
            if waiting.is_empty() {
                continue;
            }
        }
        let o = if waiting.is_empty() { orders.recv() } else { Ok(waiting.remove(0)) };
        let Ok(o) = o else { break };
        match o {
            Order::Model { language, path, sentences } => match Language::new(language, &path, &sentences) {
                Ok(l) => all.push(l),
                Err(e) => say(&News::Error(e)),
            },
            Order::Listen { hold, only_sound: true, .. } => match Microphone::open() {
                Ok(m) => record(hold, &orders, &mut waiting, &m),
                Err(e) => say(&News::Error(e)),
            },
            Order::Listen { hold, keep, .. } => match Microphone::open() {
                Ok(m) => listen(&mut all, (hold, keep), &orders, &mut waiting, &m, vec![]),
                Err(e) => say(&News::Error(e)),
            },
            Order::Wait { names, near, keep } => match all.first().map(|l| Wake::new(l, names, near)) {
                Some(Ok(w)) => wake = Some(Wake { keep, ..w }),
                Some(Err(e)) => say(&News::Error(e)),
                None => {}
            },
            Order::Rest => wake = None,
            Order::Hush | Order::Cancel | Order::Free => {}
        }
    }
    ExitCode::SUCCESS
}

/// Hears its name, and nothing else. Of what is said before that, two seconds are kept, in memory only.
struct Wake {
    names: Vec<String>,
    said: Recognizer,
    /// How much sound it got so far, in seconds. It counts from its beginning, over all that was said.
    got: f32,
    /// How loud it is when nobody speaks.
    still: f32,
    /// Whether the sound of what follows is wanted, too.
    keep: bool,
}

/// Seconds in a piece of sound.
const SECONDS: f32 = PIECE as f32 / 2.0 / RATE;

fn samples(piece: &[u8]) -> Vec<i16> {
    piece.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)).collect()
}

fn loudness(sound: &[i16]) -> f32 {
    (sound.iter().map(|s| f32::from(*s).powi(2)).sum::<f32>() / sound.len().max(1) as f32).sqrt()
}

impl Wake {
    /// The name has to be there for so many more pieces. While it is being said, other words look like it for a moment.
    const SURE: u32 = 2;
    /// Pieces that were too quiet for speech, kept for the beginning of the first word.
    const BEFORE: usize = 5;
    /// So much silence ends a sentence, and then nothing is worked out any more until somebody speaks.
    const AFTER: u32 = 8;
    /// More than anybody needs for a name. Music and films go on and on.
    const LONGEST: usize = 100;

    fn new(l: &Language, names: Vec<String>, near: Vec<String>) -> Result<Self, String> {
        let words: Vec<String> = names.iter().cloned().chain(near).chain(["[unk]".into()]).collect();
        let mut said = Recognizer::new_with_grammar(&l.model, RATE, &words).ok_or("It can't wait for its name.")?;
        said.set_words(true);
        Ok(Self { names, said, got: 0.0, still: 100.0, keep: false })
    }

    fn is_in(&self, text: &str) -> bool {
        let text = format!(" {text} ");
        self.names.iter().any(|n| text.contains(&format!(" {n} ")))
    }

    /// When the name ended, if it is in these words.
    fn end_of(&self, words: &[(String, f32)]) -> Option<f32> {
        self.names.iter().find_map(|n| {
            let n: Vec<&str> = n.split(' ').collect();
            let at = words.windows(n.len()).position(|w| w.iter().map(|(t, _)| t.as_str()).eq(n.iter().copied()))?;
            Some(words[at + n.len() - 1].1)
        })
    }

    /// Hears until its name was said and what followed it, or until an order comes.
    fn wait(&mut self, all: &mut Vec<Language>, orders: &Receiver<Order>, waiting: &mut Vec<Order>) {
        let microphone = match Microphone::open() {
            Ok(m) => m,
            Err(_) => return Self::later(orders, waiting),
        };
        // What was given to the recognizer since somebody began to speak, and when that was.
        let (mut given, mut since): (Vec<Vec<u8>>, f32) = (vec![], self.got);
        let (mut speaks, mut quiet, mut sure) = (false, 0, 0);
        loop {
            if let Ok(o) = orders.try_recv() {
                self.said.reset();
                return waiting.push(o);
            }
            let piece = match microphone.1.recv_timeout(Duration::from_millis(400)) {
                Ok(p) => p,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                // Pulled out, or the sound system starts again.
                Err(_) => return Self::later(orders, waiting),
            };
            let loud = loudness(&samples(&piece));
            let is_speech = loud > (self.still * 2.5).max(120.0);
            self.still = if loud < self.still { loud.max(10.0) } else { self.still + (loud - self.still) * 0.005 };
            quiet = if is_speech { 0 } else { quiet + 1 };
            let over;
            if !speaks {
                given.push(piece);
                if !is_speech {
                    let many = given.len().saturating_sub(Self::BEFORE);
                    given.drain(..many);
                    continue;
                }
                (speaks, sure, since) = (true, 0, self.got);
                let first = given.concat();
                over = self.hear(&first);
            } else {
                over = self.hear(&piece);
                given.push(piece);
            }
            let partly = self.said.partial_result().partial.to_string();
            sure = if self.is_in(&partly) { sure + 1 } else { 0 };
            if over || sure > Self::SURE {
                let r = if over { self.said.result() } else { self.said.final_result() };
                let words: Vec<(String, f32)> =
                    r.single().map(|r| r.result.iter().map(|w| (w.word.to_string(), w.end)).collect()).unwrap_or_default();
                if let Some(end) = self.end_of(&words) {
                    self.said.reset();
                    // From the end of the name on. What follows it is meant for Kuroko.
                    let from = (((end - since - 0.05).max(0.0) * RATE) as usize * 2).min(given.len() * PIECE);
                    let rest = given.concat().split_off(from);
                    say(&News::Woken);
                    return listen(all, (false, self.keep), orders, waiting, &microphone, vec![rest]);
                }
                self.said.reset();
                sure = 0;
            }
            if quiet > Self::AFTER || given.len() > Self::LONGEST {
                self.said.reset();
                given.clear();
                speaks = false;
            }
        }
    }

    /// Gives true when a sentence seems to be over.
    fn hear(&mut self, piece: &[u8]) -> bool {
        self.got += piece.len() as f32 / PIECE as f32 * SECONDS;
        matches!(self.said.accept_waveform(&samples(piece)), Ok(DecodingState::Finalized))
    }

    /// Without a microphone it tries again after a while, or does what it is told.
    fn later(orders: &Receiver<Order>, waiting: &mut Vec<Order>) {
        if let Ok(o) = orders.recv_timeout(Duration::from_secs(10)) {
            waiting.push(o);
        }
    }
}

/// Notices when somebody begins to speak and when that was all, by how loud it is. What was said nobody here knows.
struct Talks {
    still: f32,
    spoke: u32,
    quiet: u32,
}

impl Talks {
    /// Pieces of speech that are more than a knock on the table.
    const WORD: u32 = 3;
    /// And so many of silence end a sentence. People stop for a moment to think.
    const PAUSE: u32 = 13;

    fn new() -> Self {
        Self { still: 0.0, spoke: 0, quiet: 0 }
    }

    /// Takes a tenth of a second. Gives true when a sentence is over.
    fn hear(&mut self, loud: f32) -> bool {
        if self.still == 0.0 {
            // How loud the room is. Not more than this, because somebody may speak from the first moment on.
            self.still = loud.clamp(10.0, 300.0);
        }
        let is_speech = loud > (self.still * 2.5).max(120.0);
        self.still = if loud < self.still { loud.max(10.0) } else { self.still + (loud - self.still) * 0.005 };
        if is_speech {
            (self.spoke, self.quiet) = (self.spoke + 1, 0);
        } else {
            self.quiet += 1;
            // Single noises far apart aren't a word together.
            if self.spoke < Self::WORD && self.quiet > 5 {
                self.spoke = 0;
            }
        }
        self.spoke >= Self::WORD && self.quiet >= Self::PAUSE
    }
}

/// Gives the sound of one sentence, for a service that knows the language.
fn record(mut hold: bool, orders: &Receiver<Order>, waiting: &mut Vec<Order>, microphone: &Microphone) {
    const MOST: usize = 32_000 * 60;
    say(&News::Listens);
    let (mut talks, mut kept) = (Talks::new(), Vec::new());
    let (mut hushed, mut since) = (false, Instant::now());
    loop {
        while let Ok(o) = orders.try_recv() {
            match o {
                Order::Hush => hushed = true,
                Order::Free => (hold, since) = (false, Instant::now()),
                Order::Cancel => return say(&News::Nothing),
                o => waiting.push(o),
            }
        }
        match microphone.1.recv_timeout(Duration::from_millis(if hushed { 1 } else { 400 })) {
            Ok(p) => {
                let over = talks.hear(loudness(&samples(&p)));
                kept.extend(p);
                let nobody = talks.spoke == 0 && since.elapsed() > QUIET;
                if (!hold && (over || nobody)) || kept.len() > MOST {
                    break;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if !hushed => {}
            Err(_) => break,
        }
    }
    if talks.spoke < Talks::WORD {
        return say(&News::Nothing);
    }
    use base64::Engine;
    say(&News::Sound(base64::engine::general_purpose::STANDARD.encode(&kept)));
    say(&News::Heard(vec![]));
}

/// Listens to what somebody wants. `early` is what was said before this began.
fn listen(
    all: &mut Vec<Language>,
    (mut hold, keep): (bool, bool),
    orders: &Receiver<Order>,
    waiting: &mut Vec<Order>,
    microphone: &Microphone,
    mut early: Vec<Vec<u8>>,
) {
    say(&News::Listens);
    let mut last = String::new();
    let mut since = Instant::now();
    let mut hushed = false;
    // Nobody talks for longer in one go, and it is never more than two megabytes.
    const MOST: usize = 32_000 * 60;
    let mut kept: Vec<u8> = vec![];
    loop {
        // Everything that came meanwhile, such as the models on the first time.
        while let Ok(o) = orders.try_recv() {
            match o {
                Order::Model { language, path, sentences } => match Language::new(language, &path, &sentences) {
                    Ok(l) => all.push(l),
                    Err(e) => say(&News::Error(e)),
                },
                Order::Hush => hushed = true,
                Order::Free => (hold, since) = (false, Instant::now()),
                Order::Cancel => {
                    all.iter_mut().for_each(|l| drop(l.end()));
                    return say(&News::Nothing);
                }
                o @ (Order::Listen { .. } | Order::Wait { .. } | Order::Rest) => waiting.push(o),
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
        // A short sentence may be over before this begins. On a slow PC that happens with every one.
        let mut over = false;
        if !early.is_empty() {
            if keep {
                kept.extend(early.iter().flatten());
            }
            let before: Vec<i16> = early.drain(..).flat_map(|p| samples(&p)).collect();
            over = all.iter_mut().fold(false, |over, l| l.hear(&before) | over);
            since = Instant::now();
        }
        if keep && kept.len() < MOST {
            kept.extend(&piece);
        }
        let sound = samples(&piece);
        over = all.iter_mut().fold(over, |over, l| l.hear(&sound) | over);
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
    let heard: Vec<Heard> = all.iter_mut().map(Language::end).collect();
    if heard.iter().all(|h| h.open.is_empty() && h.told.is_empty()) {
        return say(&News::Nothing);
    }
    if keep {
        use base64::Engine;
        say(&News::Sound(base64::engine::general_purpose::STANDARD.encode(&kept)));
    }
    say(&News::Heard(heard));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How loud each tenth of a second is, and when the sentence was over.
    fn ends(loud: &[(f32, usize)]) -> Option<usize> {
        let mut t = Talks::new();
        loud.iter().flat_map(|(l, n)| std::iter::repeat_n(*l, *n)).position(|l| t.hear(l))
    }

    #[test]
    fn a_sentence_ends_with_a_pause_and_not_with_a_breath() {
        assert_eq!(ends(&[(40.0, 10), (2000.0, 15), (40.0, 30)]), Some(10 + 15 + 12));
        assert_eq!(ends(&[(40.0, 10), (2000.0, 8), (40.0, 7), (1500.0, 8), (40.0, 30)]), Some(10 + 8 + 7 + 8 + 12), "a breath in between");
        assert_eq!(ends(&[(40.0, 200)]), None, "nobody says anything");
        assert_eq!(ends(&[(40.0, 10), (9000.0, 1), (40.0, 20), (9000.0, 1), (40.0, 40)]), None, "two knocks");
        assert_eq!(ends(&[(2500.0, 15), (40.0, 30)]), Some(15 + 12), "somebody who doesn't wait");
        // A loud room, such as with a fan, and somebody who speaks over it.
        assert_eq!(ends(&[(400.0, 300), (3000.0, 12), (400.0, 30)]), Some(300 + 12 + 12));
    }
}
