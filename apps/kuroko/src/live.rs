// SPDX-License-Identifier: GPL-3.0-or-later
//! Talking to a model in real time: it hears while somebody speaks, sees the window as it changes, and answers and acts at
//! the same time (SPEC section 14, "All in one, for talking in real time").
//!
//! The rules are the same as for every other model. What a task may touch is settled by the thinking model from the words
//! of the person alone, and a step that comes before that is known waits for it.

use std::io::{Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use iterum_kuroko::brain::{self, Job, Mind, World};
use iterum_kuroko::costs::Usage;
use iterum_kuroko::engine::Stop;
use iterum_kuroko::guard::Why;
use iterum_kuroko::live::{self, Line, News, RATE};
use iterum_kuroko::model::{Message, Service};
use iterum_kuroko::scope::Scope;
use iterum_kuroko::step::Step;
use iterum_kuroko::talk::{Event, Mood};

/// Nobody said or did anything for so long: the talk is over. It costs as long as it is open.
const QUIET: Duration = Duration::from_secs(90);
/// How often it is looked whether the window changed. Each picture costs something, so the same one is never sent twice.
const LOOKS: Duration = Duration::from_millis(700);
/// How long a step waits until it is known what the person wants.
const SETTLES: Duration = Duration::from_secs(6);

/// The sound of the microphone, a twenty-fifth of a second at a time. Nobody hears it but the service that was chosen.
struct Microphone(Child, Receiver<Vec<u8>>);

impl Microphone {
    fn open() -> Result<Self, String> {
        let program = std::env::var("ITERUM_RECORDER").unwrap_or_else(|_| {
            format!("pw-record --raw --rate {RATE} --channels 1 --format s16 --latency 20ms --media-role Communication -P {{\"node.name\":\"Kuroko\",\"application.name\":\"Kuroko\"}} -")
        });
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
        std::thread::spawn(move || {
            let mut b = vec![0; RATE as usize * 2 / 25];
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

/// Plays the answer. Started when there is something to play, and ended at once when somebody talks over it.
#[derive(Default)]
struct Player(Option<(Child, ChildStdin)>);

impl Player {
    fn play(&mut self, pcm: &[u8]) {
        if self.0.is_none() {
            let program = std::env::var("ITERUM_PLAYER").unwrap_or_else(|_| {
                format!("pw-play --raw --rate {RATE} --channels 1 --format s16 --latency 60ms --media-role Communication -")
            });
            let mut parts = program.split(' ');
            let c = Command::new(parts.next().unwrap_or_default())
                .args(parts)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            self.0 = c.ok().and_then(|mut c| c.stdin.take().map(|i| (c, i)));
        }
        if let Some((_, i)) = &mut self.0
            && i.write_all(pcm).is_err()
        {
            self.hush();
        }
    }

    fn hush(&mut self) {
        if let Some((mut c, _)) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // What was said last is heard to its end.
        if let Some((mut c, i)) = self.0.take() {
            drop(i);
            std::thread::spawn(move || c.wait());
        }
    }
}

/// Who is talked to, and who settles what may be touched.
pub struct Talk<'a> {
    pub service: &'a Service,
    /// The model that talks.
    pub model: &'a str,
    pub voice: &'a str,
    pub speaks: bool,
    pub thinks: Option<Service>,
    /// What it may still use, in words of the model.
    pub most: Option<u64>,
}

/// Talks until somebody ends it, and gives what it used.
pub fn talk(
    t: &Talk<'_>,
    hands: &mut crate::hands::Desktop,
    stop: &Stop,
    ask: &mut dyn FnMut(&Step, Why, &Stop) -> bool,
    tell: &mut dyn FnMut(Event),
) -> (Usage, Result<(), String>) {
    let mut used = Usage::default();
    let result = run(t, hands, stop, &mut used, ask, tell);
    (used, result)
}

fn run(
    t: &Talk<'_>,
    hands: &mut crate::hands::Desktop,
    stop: &Stop,
    used: &mut Usage,
    ask: &mut dyn FnMut(&Step, Why, &Stop) -> bool,
    tell: &mut dyn FnMut(Event),
) -> Result<(), String> {
    t.service.check()?;
    // The microphone first: what is said while the connection is made is kept, and sent then.
    let microphone = Microphone::open()?;
    tell(Event::Mood(Mood::Listening));
    let mut line = Line::open(&t.service.address, t.model, &t.service.secret)?;
    line.say(&live::begin(
        t.model,
        &brain::live_instructions(hands),
        &[brain::tools(true), hands.more_tools()].concat(),
        t.voice,
        t.speaks,
    ))?;
    let mut player = Player::default();
    let (mut scope, mut settles): (Option<Scope>, Option<Receiver<(Scope, Usage)>>) = (None, None);
    let mut before: Vec<Message> = vec![];
    let (mut said, mut heard, mut waiting, mut answered) = (String::new(), String::new(), vec![], false);
    let (mut last, mut looked) = (Instant::now(), Instant::now() - LOOKS);
    let mut ready = false;
    while !stop.is_stopped() {
        if last.elapsed() > QUIET {
            break;
        }
        if t.most.is_some_and(|m| used.input + used.output > m) {
            return Err("This task would cost more than you allowed.".into());
        }
        if ready {
            for piece in microphone.1.try_iter() {
                line.say(&live::sound(&piece))?;
            }
            if looked.elapsed() > LOOKS {
                looked = Instant::now();
                // Nothing is sent of a window that isn't to be looked at.
                if let Some(png) = hands.new_picture() {
                    line.say(&live::picture(&png))?;
                }
            }
        }
        match line.hear()? {
            Some(News::Ready) => ready = true,
            Some(News::Speaks) => {
                player.hush();
                said.clear();
                last = Instant::now();
                tell(Event::Mood(Mood::Listening));
            }
            Some(News::Heard { text, done: false }) => {
                heard.push_str(&text);
                tell(Event::Heard { text: heard.clone(), done: false });
            }
            Some(News::Heard { text, done: true }) => {
                heard.clear();
                last = Instant::now();
                tell(Event::Heard { text: text.clone(), done: true });
                // What this is about is settled beside the talk, by somebody who saw nothing but these words.
                let (give, take) = channel();
                let mut job = Job { sentence: text.clone(), before: before.clone(), ..Job::default() };
                before.push(Message::said(text));
                let many = before.len().saturating_sub(6);
                before.drain(..many);
                let (thinks, mut world, stop) = (t.thinks.clone(), Names(hands.programs(), hands.names()), stop.clone());
                std::thread::spawn(move || {
                    let s = thinks.and_then(|m| brain::settle(&mut job, &Plain(&m), &mut world, &stop).ok()).unwrap_or_default();
                    let _ = give.send((s, job.used));
                });
                (scope, settles) = (None, Some(take));
            }
            Some(News::Says(t)) => said.push_str(&t),
            Some(News::Sound(s)) => player.play(&s),
            Some(News::Call { id, name, input }) => waiting.push((id, name, input, Instant::now())),
            Some(News::Turn(u)) => {
                used.input += u.input;
                used.output += u.output;
                if !said.trim().is_empty() {
                    tell(Event::Says(std::mem::take(&mut said)));
                    last = Instant::now();
                }
                if std::mem::take(&mut answered) {
                    line.say(&live::go_on())?;
                }
            }
            Some(News::Failed(e)) => return Err(format!("{}: {e}", t.service.name)),
            None => {}
        }
        if let Some((s, u)) = settles.as_ref().and_then(|r| r.try_recv().ok()) {
            used.input += u.input;
            used.output += u.output;
            (scope, settles) = (Some(s), None);
        }
        // Steps wait until it is known what the person wants, and after that nobody waits for them.
        while let Some((_, _, _, since)) = waiting.first()
            && (settles.is_none() || since.elapsed() > SETTLES)
        {
            let (id, name, input, _) = waiting.remove(0);
            let nothing = Scope::default();
            let Some(u) = brain::use_tool((&name, &input), scope.as_ref().unwrap_or(&nothing), hands, stop, ask, tell) else {
                return Ok(());
            };
            line.say(&live::result(&id, &u.text))?;
            if let Some(p) = u.picture {
                line.say(&live::picture(&p))?;
            }
            last = Instant::now();
            looked = Instant::now() - LOOKS;
            // If its turn is over already, it has to be told to go on.
            answered = true;
            if waiting.is_empty() {
                line.say(&live::go_on())?;
                answered = false;
            }
        }
    }
    line.end();
    Ok(())
}

/// The service, asked for one thing.
struct Plain<'a>(&'a Service);

impl Mind for Plain<'_> {
    fn think(
        &self,
        system: &str,
        messages: &[Message],
        tools: &[iterum_kuroko::model::Tool],
        on: &mut dyn FnMut(&iterum_kuroko::model::Bit) -> bool,
    ) -> Result<iterum_kuroko::model::Turn, String> {
        self.0.think(system, messages, tools, on)
    }
}

/// The names of programs, for a thread that can't ask the desktop: those that are open, and all with their IDs.
struct Names(Vec<String>, Vec<(String, String)>);

impl World for Names {
    fn programs(&mut self) -> Vec<String> {
        self.0.clone()
    }
    fn known_as(&mut self, name: &str) -> Vec<String> {
        let n = name.to_lowercase();
        self.1.iter().filter(|(_, called)| called.to_lowercase() == n).map(|(id, _)| id.clone()).collect()
    }
    fn look(&mut self) -> String {
        String::new()
    }
    fn see(&mut self) -> Result<(String, u32, u32), String> {
        Err(String::new())
    }
    fn windows(&mut self) -> String {
        String::new()
    }
    fn settings(&mut self, _: &str) -> String {
        String::new()
    }
}
