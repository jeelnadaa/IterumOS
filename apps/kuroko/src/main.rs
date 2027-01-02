// SPDX-License-Identifier: GPL-3.0-or-later
//! The service of Kuroko, the assistant (SPEC section 14).
//!
//! It listens on a socket that only the user can reach. One thread carries steps out, one after the other, and everybody
//! who follows hears what happens. It stays ready, so that no step has to start anything.

mod door;
mod ears;
mod eyes;
mod hands;
mod live;
mod minds;
mod vault;
mod voice;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use iterum_kuroko::engine::{self, End, Stop};
use iterum_kuroko::guard::{From, Why};
use iterum_kuroko::model::Message;
use iterum_kuroko::step::Step;
use iterum_kuroko::talk::{Event, Mood, Request, socket};
use iterum_kuroko::words;
use iterum_kuroko::{brain, costs, log};

/// How long it knows what was talked about. Later "the other one" means something else.
const REMEMBERS: Duration = Duration::from_secs(300);
/// How long a question stays open. Nobody may find hours later that something still waits for a yes.
const PATIENCE: Duration = Duration::from_secs(120);

/// Everybody who wants to know what happens.
#[derive(Clone, Default)]
struct News(Arc<Mutex<Vec<UnixStream>>>, Arc<Mutex<Mood>>, bool, Arc<Mutex<Vec<Step>>>);

impl News {
    /// For what is done in the background. The same people hear it, marked as such.
    fn behind(&self) -> Self {
        Self(self.0.clone(), Arc::default(), true, Arc::default())
    }
}

fn send(to: &mut UnixStream, e: &Event) -> bool {
    serde_json::to_string(e).is_ok_and(|t| to.write_all(format!("{t}\n").as_bytes()).is_ok())
}

impl News {
    /// The steps that were done since the last time, for remembering them. Looking and talking isn't one.
    fn did(&self) -> Vec<Step> {
        std::mem::take(&mut *self.3.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    fn tell(&self, e: &Event) {
        if let Event::Done { step, .. } = e
            && !step.only_shows()
        {
            self.3.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(step.clone());
        }
        let noted = match e {
            Event::Done { step, .. } => log::add(&log::file(), step, ""),
            Event::Failed { step, why } if *step != (Step::Say { text: String::new() }) => log::add(&log::file(), step, why),
            _ => Ok(()),
        };
        if let Err(e) = noted {
            eprintln!("{}: {e}", log::file().display());
        }
        if let Event::Mood(m) = e {
            *self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = *m;
        }
        // A question is a question, and nothing is drawn where nobody looks.
        let e = match e {
            Event::Goes { .. } | Event::Draws(_) | Event::Numbers { .. } | Event::Wiped if self.2 => return,
            e if self.2 && !matches!(e, Event::Question { .. }) => &Event::Behind(Box::new(e.clone())),
            e => e,
        };
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain_mut(|c| send(c, e));
    }
}

/// Its number, and the answer once there is one.
type Asked = (u64, Option<bool>);

/// The question that is open, and its answer once there is one.
#[derive(Clone, Default)]
struct Question(Arc<(Mutex<Asked>, Condvar)>, Arc<OnceLock<Hand>>);

impl Question {
    fn answer(&self, number: u64, yes: bool) -> bool {
        let (q, bell) = &*self.0;
        let mut q = q.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mine = q.0 == number && q.1.is_none();
        if mine {
            q.1 = Some(yes);
            bell.notify_all();
        }
        mine
    }

    fn ask(&self, step: &Step, why: Why, stop: &Stop, news: &News) -> bool {
        static NUMBER: AtomicU64 = AtomicU64::new(1);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let (q, bell) = &*self.0;
        let mut now = q.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *now = (number, None);
        // The mouse is needed for the answer, and doesn't mean "stop" meanwhile.
        let hand = |on: bool| self.1.get().into_iter().for_each(|h| h.watch(on));
        hand(false);
        news.tell(&Event::Mood(Mood::Asking));
        news.tell(&Event::Question { number, step: step.clone(), why });
        let end = std::time::Instant::now() + PATIENCE;
        let yes = loop {
            if let Some(a) = now.1 {
                break a;
            }
            if stop.is_stopped() || std::time::Instant::now() > end {
                break false;
            }
            now = bell.wait_timeout(now, Duration::from_millis(20)).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        };
        now.0 = 0;
        hand(true);
        news.tell(&Event::Mood(Mood::Working));
        yes
    }
}

enum Work {
    Say(String),
    Steps(Vec<Step>),
    /// What was heard: by the recognizer that knows our sentences, and by the one that knows all words.
    Heard(Vec<(String, String)>, Option<Vec<u8>>),
    /// A talk in real time, until somebody ends it.
    Live,
}

/// `keep`, `sign-in` and the like: what the command and Settings use. The secret comes in over the input, never as an
/// argument, where every program could read it.
fn manage(args: &[&str]) -> Result<(), String> {
    use vault::{Kind, Vault};
    let config = iterum_components::load();
    let k: iterum_components::Kuroko = config.get();
    let service = |name: &str| k.service(name).cloned().ok_or_else(|| format!("There is no service called \"{name}\" in the settings."));
    let line = || {
        let mut t = String::new();
        std::io::stdin().read_line(&mut t).map_err(|e| e.to_string())?;
        let t = t.trim().to_string();
        if t.is_empty() { Err("Nothing was entered.".to_string()) } else { Ok(t) }
    };
    let open = |page: &str| {
        // Also on the output, for a PC whose browser doesn't open.
        println!("{page}");
        // The browser would keep our output open for as long as it runs, and who reads it would wait for that.
        use std::process::{Command, Stdio};
        let _ = Command::new("gio").args(["open", page]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    };
    let keep = |name: &str, t: &iterum_kuroko::oauth::Token| {
        Vault::open()?.keep(name, Kind::Token, &serde_json::to_string(t).map_err(|e| e.to_string())?)
    };
    match args {
        ["keep", name] => {
            service(name)?;
            Vault::open()?.keep(name, Kind::Key, &line()?)
        }
        ["keep-client", name] => {
            service(name)?;
            Vault::open()?.keep(name, Kind::Client, &line()?)
        }
        ["forget", name] => Vault::open()?.forget(name),
        ["has", name] => {
            let v = Vault::open()?;
            let has = |k| v.read(name, k).map(|s| s.is_some());
            if has(Kind::Key)? || has(Kind::Token)? { Ok(()) } else { Err("It has no key.".into()) }
        }
        ["sign-in", name] => {
            let s = service(name)?;
            let p = minds::provider(&s, Vault::open()?.read(name, Kind::Client)?);
            if iterum_kuroko::scope::server(&s.address).as_deref() == Some("openrouter.ai") && p.client.is_empty() {
                let key = iterum_kuroko::oauth::sign_in_openrouter("https://openrouter.ai", &open, &Stop::default())?;
                return Vault::open()?.keep(name, Kind::Key, &key.0);
            }
            if p.client.is_empty() || p.sign_in_page.is_empty() || p.token_page.is_empty() {
                return Err("For signing in, this service needs a client ID and two pages. Most take a key instead.".into());
            }
            keep(name, &iterum_kuroko::oauth::sign_in(&p, &open, &Stop::default())?)
        }
        ["code", name] => {
            let p = minds::provider(&service(name)?, Vault::open()?.read(name, Kind::Client)?);
            let show = |e: &iterum_kuroko::oauth::Elsewhere| println!("{}\n{}", e.page, e.code);
            keep(name, &iterum_kuroko::oauth::sign_in_elsewhere(&p, &show, &Stop::default())?)
        }
        // What it needs to hear: the languages with their size, or fetches one.
        ["hears"] => {
            // What a service hears needs nothing here.
            if let Some(l) = ears::foreign(&k.languages).filter(|_| !k.hears_with.is_empty()) {
                println!("{l} 0");
                return Ok(());
            }
            for l in ears::languages(&k.languages) {
                println!("{l} {}", ears::missing(&l));
            }
            Ok(())
        }
        ["door"] => door::stand(),
        ["hear", language] => ears::fetch(language),
        ["deaf", language] => ears::forget(language),
        ["voices"] => {
            for l in ears::languages(&k.languages) {
                println!("{l} {}", voice::missing(&l));
            }
            Ok(())
        }
        ["voice", language] => voice::fetch(language),
        ["voiceless", language] => voice::forget(language),
        // What other programs offer.
        ["tools"] => {
            for t in &k.tools {
                match iterum_kuroko::mcp::Tools::open(&t.from) {
                    Ok(x) => x.offers.iter().for_each(|o| {
                        println!(
                            "{}: {}{}  {}",
                            t.name,
                            o.name,
                            if t.allows(&o.name) { " (allowed)" } else { "" },
                            o.about.lines().next().unwrap_or_default()
                        )
                    }),
                    Err(e) => println!("{}: {e}", t.name),
                }
            }
            Ok(())
        }
        ["models", name] => {
            let (_, m) = minds::ready(&k, name)?;
            m.models()?.iter().for_each(|m| println!("{m}"));
            Ok(())
        }
        _ => Err("There is no such command.".into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        return match manage(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    if !hands::is_desktop() {
        eprintln!("Kuroko works only on a desktop of IterumOS.");
        return ExitCode::FAILURE;
    }
    if let Err(e) = door::shut(&iterum_components::load().get()) {
        eprintln!("{e}");
        return ExitCode::FAILURE;
    }
    let path = socket();
    // One is enough. If somebody answers there, this one isn't needed.
    if UnixStream::connect(&path).is_ok() {
        eprintln!("Kuroko is there already.");
        return ExitCode::FAILURE;
    }
    let _ = log::tidy(&log::file());
    let _ = std::fs::remove_file(&path);
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{}: {e}", path.display());
            return ExitCode::FAILURE;
        }
    };
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    let (news, question, stop) = (News::default(), Question::default(), Stop::default());
    let (give, take) = channel();
    // A second one for the background. It sleeps until somebody has work for it.
    let (give_behind, take_behind) = channel();
    let question_behind = Question::default();
    let talk = Talk::new(&news, &stop, &give, &give_behind);
    let worker = {
        let (news, question, stop, on) = (news.clone(), question.clone(), stop.clone(), talk.on.clone());
        std::thread::spawn(move || work(&take, &news, &question, &stop, &on, false))
    };
    {
        let (news, question, stop) = (news.behind(), question_behind.clone(), stop.clone());
        std::thread::spawn(move || {
            // Until then it needs no connection and no memory either.
            if let Ok(first) = take_behind.recv() {
                let (give, take) = channel();
                let _ = give.send(first);
                std::thread::spawn(move || take_behind.iter().try_for_each(|w| give.send(w)));
                work(&take, &news, &question, &stop, &AtomicBool::new(false), true);
            }
        });
    }
    for c in listener.incoming().flatten() {
        // The worker ends only when the desktop is gone.
        if worker.is_finished() {
            break;
        }
        let (news, talk) = (news.clone(), talk.clone());
        let (questions, give) = ([question.clone(), question_behind.clone()], [give.clone(), give_behind.clone()]);
        std::thread::spawn(move || listen(c, &news, &questions, &give, &talk));
    }
    let _ = std::fs::remove_file(&path);
    ExitCode::SUCCESS
}

/// Hearing and speaking.
#[derive(Clone)]
struct Talk {
    ears: ears::Ears,
    voice: voice::Voice,
    stop: Stop,
    news: News,
    /// It listens now.
    on: Arc<AtomicBool>,
    give: Arc<Mutex<Sender<Work>>>,
}

impl Talk {
    fn new(news: &News, stop: &Stop, give: &Sender<Work>, give_behind: &Sender<Work>) -> Self {
        let on = Arc::new(AtomicBool::new(false));
        let itself: Arc<OnceLock<ears::Ears>> = Arc::default();
        let voice = voice::Voice::default();
        let tell = {
            let (news, on, give, give_behind, itself) =
                (news.clone(), on.clone(), Mutex::new(give.clone()), Mutex::new(give_behind.clone()), itself.clone());
            let (stop, voice) = (stop.clone(), voice.clone());
            move |n: ears::News| {
                let ended = !matches!(n, ears::News::Listens | ears::News::Woken | ears::News::Part(_));
                if ended {
                    on.store(false, Ordering::Release);
                    itself.get().into_iter().for_each(ears::Ears::rest);
                }
                match n {
                    ears::News::Listens => news.tell(&Event::Mood(Mood::Listening)),
                    // As with the key: what it does ends, because somebody wants something.
                    ears::News::Woken => {
                        stop.stop();
                        voice.hush();
                        on.store(true, Ordering::Release);
                        let k = Self::set();
                        if k.live && k.service(&k.thinking).is_some_and(|s| !s.live.is_empty()) {
                            itself.get().into_iter().for_each(ears::Ears::cancel);
                            let _ = give.lock().unwrap_or_else(std::sync::PoisonError::into_inner).send(Work::Live);
                        }
                    }
                    ears::News::Part(text) => news.tell(&Event::Heard { text, done: false }),
                    ears::News::Heard(h, _) if h.iter().any(|(_, open)| words::behind(open).is_some()) => {
                        let t = h.iter().find_map(|(_, open)| words::behind(open)).unwrap_or_default();
                        news.tell(&Event::Heard { text: t.clone(), done: true });
                        news.tell(&Event::Mood(Mood::Idle));
                        let _ = give_behind.lock().unwrap_or_else(std::sync::PoisonError::into_inner).send(Work::Say(t));
                    }
                    ears::News::Heard(h, sound) => {
                        drop(give.lock().unwrap_or_else(std::sync::PoisonError::into_inner).send(Work::Heard(h, sound)))
                    }
                    ears::News::Nothing => news.tell(&Event::Mood(Mood::Idle)),
                    ears::News::Failed(why) => {
                        news.tell(&Event::Mood(Mood::Idle));
                        news.tell(&Event::Failed { step: Step::Say { text: String::new() }, why });
                    }
                }
            }
        };
        let ears = ears::Ears::new(Arc::new(tell));
        itself.set(ears.clone()).ok();
        Self { ears, voice, stop: stop.clone(), news: news.clone(), on, give: Arc::new(Mutex::new(give.clone())) }
    }

    fn set() -> iterum_components::Kuroko {
        iterum_components::load().get()
    }

    fn listen(&self, hold: bool) -> Result<(), String> {
        // Whoever talks wants to be listened to. What it does and says ends at once.
        self.stop.stop();
        self.voice.hush();
        let k = Self::set();
        if k.live && k.service(&k.thinking).is_some_and(|s| !s.live.is_empty()) {
            if self.on.swap(true, Ordering::AcqRel) {
                self.stop();
                self.on.store(false, Ordering::Release);
                return Ok(());
            }
            let _ = self.give.lock().unwrap_or_else(std::sync::PoisonError::into_inner).send(Work::Live);
            return Ok(());
        }
        if !k.listens {
            return Err("It doesn't listen. That can be switched on in Settings.".into());
        }
        if self.on.swap(true, Ordering::AcqRel) {
            // The key once more. Only here it is known whether it listens already.
            self.stop();
            return Ok(());
        }
        let foreign = ears::foreign(&k.languages).filter(|_| !k.hears_with.is_empty());
        let begun = if foreign.is_some() {
            self.ears.record(hold)
        } else {
            self.ears.listen(&ears::languages(&k.languages), hands::spoken_programs, hold, !k.hears_with.is_empty())
        };
        if begun.is_err() {
            self.on.store(false, Ordering::Release);
        }
        begun
    }

    /// Waits for its name if the settings say so and `may` allows it.
    fn waits(&self, may: bool) {
        let k = Self::set();
        // Without a model it can't, and Settings says so where it is switched on.
        if let Err(e) =
            self.ears.wait(&ears::languages(&k.languages), hands::spoken_programs, may && k.listens && k.wakes, !k.hears_with.is_empty())
        {
            eprintln!("It can't wait for its name: {e}");
        }
    }

    fn speak(&self, text: &str) {
        let k = Self::set();
        // Not into the words of the person.
        if k.speaks && !self.on.load(Ordering::Acquire) {
            let language = ears::foreign(&k.languages).unwrap_or_else(|| ears::languages(&k.languages)[0].clone());
            self.voice.say(text, &language, &k);
        }
    }

    fn stop(&self) {
        self.stop.stop();
        self.voice.hush();
        if self.on.load(Ordering::Acquire) {
            self.ears.cancel();
            self.news.tell(&Event::Mood(Mood::Idle));
        }
    }
}

/// One who talks to Kuroko.
fn listen(mut c: UnixStream, news: &News, questions: &[Question; 2], [give, give_behind]: &[Sender<Work>; 2], talk: &Talk) {
    // One who follows and doesn't read would hold up every step. It is let go instead.
    let _ = c.set_write_timeout(Some(Duration::from_millis(40)));
    let Ok(read) = c.try_clone() else { return };
    for line in BufReader::new(read).lines() {
        let Ok(line) = line else { return };
        let answer = match serde_json::from_str::<Request>(&line) {
            Err(e) => Event::Error(format!("That isn't understood: {e}")),
            Ok(Request::Stop) => {
                talk.stop();
                Event::Ok
            }
            Ok(Request::Say(t)) => {
                let _ = match words::behind(&t) {
                    Some(t) => give_behind.send(Work::Say(t)),
                    None => give.send(Work::Say(t)),
                };
                Event::Ok
            }
            Ok(Request::SayBehind(t)) => {
                let _ = give_behind.send(Work::Say(t));
                Event::Ok
            }
            Ok(Request::Steps(s)) => {
                let _ = give.send(Work::Steps(s));
                Event::Ok
            }
            Ok(Request::Answer { question: n, yes }) => {
                if questions.iter().any(|q| q.answer(n, yes)) {
                    Event::Ok
                } else {
                    Event::Error("This question isn't open any more.".into())
                }
            }
            Ok(Request::State) => Event::Mood(*news.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner)),
            Ok(Request::Follow) => {
                let now = Event::Mood(*news.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
                if !send(&mut c, &now) {
                    return;
                }
                if let Ok(more) = c.try_clone() {
                    news.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(more);
                }
                continue;
            }
            Ok(Request::Listen { hold }) => match talk.listen(hold) {
                Ok(()) => Event::Ok,
                // Everybody has to see it, and not only who pressed the key.
                Err(why) => {
                    news.tell(&Event::Failed { step: Step::Say { text: String::new() }, why: why.clone() });
                    Event::Error(why)
                }
            },
            Ok(Request::Tapped) => {
                talk.ears.free();
                Event::Ok
            }
            Ok(Request::Hush) => {
                talk.ears.hush();
                Event::Ok
            }
            Ok(Request::Waits(may)) => {
                talk.waits(may);
                Event::Ok
            }
            Ok(Request::Speak(t)) => {
                talk.speak(&t);
                Event::Ok
            }
        };
        if !send(&mut c, &answer) {
            return;
        }
    }
}

/// Carries out what was asked for, in the order it came.
fn work(take: &Receiver<Work>, news: &News, question: &Question, stop: &Stop, on: &AtomicBool, behind: bool) {
    let context = glib::MainContext::new();
    let _ = context.clone().with_thread_default(|| {
        let mut hands = match hands::Desktop::connect(
            context.clone(),
            {
                let news = news.clone();
                Box::new(move |e| news.tell(&e))
            },
            behind,
        ) {
            Ok(h) => h,
            Err(e) => {
                eprintln!("{e}");
                return;
            }
        };
        // In the background the mouse of the person means nothing.
        let hand = if behind { Hand::none() } else { Hand::new(stop) };
        question.1.set(hand.clone()).ok();
        let (mut before, mut spoken) = (vec![], std::time::Instant::now());
        // What the last task did, in case somebody wants it remembered.
        let mut last: Vec<Step> = vec![];
        // Waits without waking up once. An assistant that nobody needs now costs nothing.
        loop {
            let w = if hands.has_drawn() {
                // What is drawn follows what it belongs to, and `Esc` takes it away.
                match take.recv_timeout(Duration::from_millis(150)) {
                    Ok(w) => w,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        if hand.took() {
                            hands.wipe()
                        } else {
                            hands.follow()
                        }
                        if !hands.has_drawn() {
                            hand.watch(false);
                            hands.watch(false);
                        }
                        continue;
                    }
                    Err(_) => break,
                }
            } else {
                let Ok(w) = take.recv() else { break };
                w
            };
            let mine = stop.begin();
            if spoken.elapsed() > REMEMBERS {
                before.clear();
            }
            let set = hands.begin();
            door::reach(&set);
            hands.watch(true);
            let did_before = news.did();
            if !did_before.is_empty() {
                last = did_before;
            }
            let said: Vec<&str> = match &w {
                Work::Say(t) => vec![t],
                Work::Heard(h, _) => h.iter().flat_map(|(a, b)| [a.as_str(), b.as_str()]).collect(),
                _ => vec![],
            };
            if let Some(name) = said.iter().find_map(|t| words::remembers(t)) {
                let answer = if last.is_empty() { Ok("There is nothing to remember yet.") } else { remember(&name, &last) };
                news.tell(&match answer {
                    Ok(t) => Event::Says(t.into()),
                    Err(why) => Event::Failed { step: Step::Say { text: String::new() }, why },
                });
                news.tell(&Event::Mood(Mood::Idle));
                news.tell(&Event::Finished { stopped: false });
                rest(&hand, &hands);
                continue;
            }
            // Something that has a name is done again as it was. A model thought of these steps, so they keep the rights of
            // one: what was asked about then is asked about each time, since something else may be on the screen now.
            let again = routine(&set, &said);
            let thought_up = again.is_some();
            let w = again.map_or(w, Work::Steps);
            let (steps, from) = match w {
                Work::Steps(s) => (s, if thought_up { From::Model } else { From::Person }),
                Work::Live => {
                    hand.only_esc();
                    talk_live(&set, &mut hands, &mine, news, question);
                    on.store(false, Ordering::Release);
                    rest(&hand, &hands);
                    news.tell(&Event::Mood(Mood::Idle));
                    continue;
                }
                Work::Heard(all, sound) => {
                    let mut steps = all.iter().find_map(|(told, open)| iterum_kuroko::heard::meaning(told, open));
                    let mut text = all.iter().flat_map(|(told, open)| [open, told]).max_by_key(|t| t.len()).cloned().unwrap_or_default();
                    // Only what this PC doesn't know is given to a service that hears better.
                    if let Some(sound) = sound.filter(|_| steps.is_none() && !set.hears_with.is_empty()) {
                        news.tell(&Event::Mood(Mood::Thinking));
                        match minds::hear(&set, &sound, &mine) {
                            Ok(t) if !t.is_empty() => {
                                steps = words::understand(&t);
                                text = t;
                            }
                            Ok(_) => {}
                            // Then what was heard here has to do. Of a language that only the service knows, that is nothing.
                            Err(why) if text.is_empty() => {
                                news.tell(&Event::Failed { step: Step::Say { text: String::new() }, why });
                            }
                            Err(e) => eprintln!("{e}"),
                        }
                        if text.is_empty() {
                            news.tell(&Event::Mood(Mood::Idle));
                            news.tell(&Event::Finished { stopped: false });
                            rest(&hand, &hands);
                            continue;
                        }
                        if mine.is_stopped() {
                            news.tell(&Event::Finished { stopped: true });
                            news.tell(&Event::Mood(Mood::Idle));
                            rest(&hand, &hands);
                            continue;
                        }
                    }
                    news.tell(&Event::Heard { text: text.clone(), done: true });
                    let Some(s) = steps else {
                        hand.watch(true);
                        let said = think(
                            &brain::Job { sentence: text, before: before.clone(), ..brain::Job::default() },
                            &set,
                            &mut hands,
                            &mine,
                            news,
                            question,
                        );
                        before = said.unwrap_or(before);
                        spoken = std::time::Instant::now();
                        rest(&hand, &hands);
                        news.tell(&Event::Mood(Mood::Idle));
                        continue;
                    };
                    before = did(&text, &before, &s);
                    (s, From::Person)
                }
                Work::Say(t) => {
                    news.tell(&Event::Heard { text: t.clone(), done: true });
                    let known = words::understand(&t).filter(|s| match &s[..] {
                        // Behind everything there is nothing yet that a short sentence could mean.
                        _ if behind && !set.thinking.is_empty() => false,
                        [Step::Show { name, .. }] => set.thinking.is_empty() || hands.knows(name),
                        _ => true,
                    });
                    let Some(s) = known else {
                        hand.watch(true);
                        let said = think(
                            &brain::Job { sentence: t, before: before.clone(), ..brain::Job::default() },
                            &set,
                            &mut hands,
                            &mine,
                            news,
                            question,
                        );
                        before = said.unwrap_or(before);
                        spoken = std::time::Instant::now();
                        rest(&hand, &hands);
                        news.tell(&Event::Mood(Mood::Idle));
                        continue;
                    };
                    before = did(&t, &before, &s);
                    (s, From::Person)
                }
            };
            spoken = std::time::Instant::now();
            news.tell(&Event::Mood(Mood::Working));
            let (timers, steps): (Vec<Step>, Vec<Step>) = steps.into_iter().partition(|s| matches!(s, Step::Timer { .. }));
            for t in timers {
                timer(&t, news);
            }
            hand.watch(true);
            let trusted = hands.trusted.clone();
            let mut ask = |s: &Step, why: Why, stop: &Stop| question.ask(s, why, stop, news) && trust(&trusted, s, why);
            let mut tell = |e: Event| news.tell(&e);
            let end = engine::run(&steps, from, &mut hands, &mine, &mut ask, &mut tell);
            if end == End::Done
                && let Some(Step::Say { text }) = steps.last()
            {
                news.tell(&Event::Says(text.clone()));
            }
            rest(&hand, &hands);
            news.tell(&Event::Mood(Mood::Idle));
        }
    });
}

/// The steps of a routine, if that is what was said.
fn routine(k: &iterum_components::Kuroko, said: &[&str]) -> Option<Vec<Step>> {
    let r = k.routines.iter().find(|r| said.iter().any(|t| words::is_routine(t, &r.name)))?;
    let steps: Option<Vec<Step>> = r.steps.iter().map(|s| serde_json::from_str(s).ok()).collect();
    steps.filter(|s| !s.is_empty())
}

/// Keeps what was just done under a name.
fn remember(name: &str, steps: &[Step]) -> Result<&'static str, String> {
    use iterum_schema::Component;
    let mut config = iterum_components::load();
    let mut k: iterum_components::Kuroko = config.get();
    k.routines.retain(|r| r.name != name);
    let steps = steps.iter().filter_map(|s| serde_json::to_string(s).ok()).collect();
    k.routines.push(iterum_components::Routine { name: name.into(), steps });
    let value = k.values().get("routine").cloned();
    config.set("kuroko", "routine", value).map_err(|e| e.to_string())?;
    Ok("Remembered. Say its name to do it again.")
}

/// What a model is told of something that was done without one. "No, the other one" can follow on that, too.
fn did(sentence: &str, before: &[Message], steps: &[Step]) -> Vec<Message> {
    let job = brain::Job { sentence: sentence.into(), before: before.to_vec(), ..brain::Job::default() };
    job.remember(&format!("(done: {})", steps.iter().map(Step::in_short).collect::<Vec<_>>().join("; ")))
}

pub fn today() -> String {
    glib::DateTime::now_local().and_then(|d| d.format("%Y-%m-%d")).map(String::from).unwrap_or_default()
}

/// In a game nobody wants to be asked about every click. Always says yes, which was said before.
fn trust(t: &std::cell::RefCell<hands::Trust>, s: &Step, why: Why) -> bool {
    if why == Why::Unclear && matches!(s, Step::ClickAt { .. } | Step::Drag { .. }) {
        t.borrow_mut().give();
    }
    true
}

/// A task is over. The mouse is the person's again, and only `Esc` still means something while there is a drawing.
fn rest(hand: &Hand, hands: &hands::Desktop) {
    if hands.has_drawn() {
        hand.only_esc();
    } else {
        hand.watch(false);
        hands.watch(false);
    }
}

/// A talk in real time with the service that thinks.
fn talk_live(k: &iterum_components::Kuroko, hands: &mut hands::Desktop, stop: &Stop, news: &News, question: &Question) {
    let trusted = hands.trusted.clone();
    let mut ask = |s: &Step, why: Why, stop: &Stop| question.ask(s, why, stop, news) && trust(&trusted, s, why);
    let mut tell = |e: Event| news.tell(&e);
    let result = minds::ready(k, &k.thinking).and_then(|(s, m)| {
        let most = costs::Costs::read().left(&today(), k, &s, m.is_here())?;
        // Only its text model is asked what may be touched. One without gets nothing for free.
        let thinks = (!m.model.is_empty()).then(|| m.clone());
        let t = live::Talk { service: &m, model: &s.live, voice: &s.voice, speaks: k.speaks, thinks, most };
        let (used, result) = live::talk(&t, hands, stop, &mut ask, &mut tell);
        costs::Costs::note(&today(), &s, used)?;
        result
    });
    if let Err(why) = result {
        news.tell(&Event::Failed { step: Step::Say { text: String::new() }, why });
    }
    news.tell(&Event::Finished { stopped: false });
}

/// Gives a sentence to the chosen model, and to the second one if the first doesn't answer.
fn think(
    job: &brain::Job,
    k: &iterum_components::Kuroko,
    hands: &mut hands::Desktop,
    stop: &Stop,
    news: &News,
    question: &Question,
) -> Option<Vec<Message>> {
    let trusted = hands.trusted.clone();
    let mut ask = |s: &Step, why: Why, stop: &Stop| question.ask(s, why, stop, news) && trust(&trusted, s, why);
    let finish = |stopped: bool| news.tell(&Event::Finished { stopped });
    let names: Vec<&str> = [k.thinking.as_str(), k.instead.as_str()].into_iter().filter(|n| !n.is_empty()).collect();
    if names.is_empty() {
        news.tell(&Event::Says("I don't know these words, and no model is connected.".into()));
        finish(false);
        return None;
    }
    let mut why = String::new();
    for name in names {
        let begun = std::cell::Cell::new(false);
        let result = minds::ready(k, name).and_then(|(s, m)| {
            let most = costs::Costs::read().left(&today(), k, &s, m.is_here())?;
            let mut tell = |e: Event| {
                // From here on something may have been done, and doing it once more from the beginning could do it twice.
                if matches!(e, Event::Begins(_)) {
                    begun.set(true);
                }
                news.tell(&e);
            };
            let mut job = brain::Job { most, sees: s.sees, ..job.clone() };
            let out = brain::task(&mut job, &brain::Patient(&m, stop), hands, stop, &mut ask, &mut tell);
            // Also a task that failed has cost something.
            costs::Costs::note(&today(), &s, job.used)?;
            out
        });
        match result {
            Ok(o) => {
                finish(o.end == End::Stopped);
                let said = if o.end == End::Stopped { "(the person stopped me)" } else { &o.said };
                return Some(job.remember(said));
            }
            Err(e) => why = e,
        }
        if begun.get() || stop.is_stopped() {
            break;
        }
    }
    if stop.is_stopped() {
        finish(true);
        return Some(job.remember("(the person stopped me)"));
    }
    news.tell(&Event::Failed { step: Step::Say { text: String::new() }, why });
    finish(false);
    None
}

/// Stops everything as soon as the person takes the mouse or presses `Esc`, while something is done.
#[derive(Clone)]
struct Hand(Arc<Mutex<Option<UnixStream>>>, Arc<AtomicBool>, Arc<AtomicBool>);

impl Hand {
    fn none() -> Self {
        Self(Arc::default(), Arc::default(), Arc::default())
    }

    /// Also ends the service with the desktop, which would leave it behind otherwise.
    fn new(stop: &Stop) -> Self {
        let on = Arc::new(AtomicBool::new(false));
        let took = Arc::new(AtomicBool::new(false));
        let c = std::env::var_os("ITERUM_SOCKET").and_then(|p| UnixStream::connect(p).ok());
        if let Some(read) = c.as_ref().and_then(|c| c.try_clone().ok()) {
            let (stop, on, took) = (stop.clone(), on.clone(), took.clone());
            std::thread::spawn(move || {
                for l in BufReader::new(read).lines().map_while(Result::ok) {
                    if on.load(Ordering::Acquire) && serde_json::from_str(&l).is_ok_and(|r: iterum_ipc::Reply| r == iterum_ipc::Reply::Hand)
                    {
                        took.store(true, Ordering::Release);
                        stop.stop();
                    }
                }
                let _ = std::fs::remove_file(socket());
                std::process::exit(0);
            });
        }
        Self(Arc::new(Mutex::new(c)), on, took)
    }

    fn watch(&self, on: bool) {
        self.say(on, false);
    }

    /// After something was drawn: the mouse is needed for what it points at.
    fn only_esc(&self) {
        self.say(true, true);
    }

    /// Whether the person wanted to have it back since the last time somebody asked.
    fn took(&self) -> bool {
        self.2.swap(false, Ordering::AcqRel)
    }

    fn say(&self, on: bool, only_esc: bool) {
        self.2.store(false, Ordering::Release);
        self.1.store(on, Ordering::Release);
        if let Some(c) = &mut *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
            let r = serde_json::to_string(&iterum_ipc::Request::Hand { watch: on, only_esc }).unwrap_or_default();
            let _ = c.write_all(format!("{r}\n").as_bytes());
        }
    }
}

/// Says something later. Each has a thread of its own that sleeps, which costs nothing.
fn timer(s: &Step, news: &News) {
    let Step::Timer { seconds, name } = s.clone() else { return };
    let news2 = news.clone();
    news.tell(&Event::Begins(s.clone()));
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds.min(86_400 * 7)));
        news2.tell(&Event::Rings(name));
    });
}
