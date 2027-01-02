// SPDX-License-Identifier: GPL-3.0-or-later
//! The service of Kuroko, the assistant (SPEC section 14).
//!
//! It listens on a socket that only the user can reach. One thread carries steps out, one after the other, and everybody
//! who follows hears what happens. It stays ready, so that no step has to start anything.

mod ears;
mod eyes;
mod hands;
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
struct News(Arc<Mutex<Vec<UnixStream>>>, Arc<Mutex<Mood>>);

fn send(to: &mut UnixStream, e: &Event) -> bool {
    serde_json::to_string(e).is_ok_and(|t| to.write_all(format!("{t}\n").as_bytes()).is_ok())
}

impl News {
    fn tell(&self, e: &Event) {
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
    Heard(Vec<(String, String)>),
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
            for l in ears::languages(&k.languages) {
                println!("{l} {}", ears::missing(&l));
            }
            Ok(())
        }
        ["hear", language] => ears::fetch(language),
        ["deaf", language] => ears::forget(language),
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
    let talk = Talk::new(&news, &stop, &give);
    let worker = {
        let (news, question, stop) = (news.clone(), question.clone(), stop.clone());
        std::thread::spawn(move || work(&take, &news, &question, &stop))
    };
    for c in listener.incoming().flatten() {
        // The worker ends only when the desktop is gone.
        if worker.is_finished() {
            break;
        }
        let (news, question, give, talk) = (news.clone(), question.clone(), give.clone(), talk.clone());
        std::thread::spawn(move || listen(c, &news, &question, &give, &talk));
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
}

impl Talk {
    fn new(news: &News, stop: &Stop, give: &Sender<Work>) -> Self {
        let on = Arc::new(AtomicBool::new(false));
        let itself: Arc<OnceLock<ears::Ears>> = Arc::default();
        let tell = {
            let (news, on, give, itself) = (news.clone(), on.clone(), Mutex::new(give.clone()), itself.clone());
            move |n: ears::News| {
                let ended = !matches!(n, ears::News::Listens | ears::News::Part(_));
                if ended {
                    on.store(false, Ordering::Release);
                    itself.get().into_iter().for_each(ears::Ears::rest);
                }
                match n {
                    ears::News::Listens => news.tell(&Event::Mood(Mood::Listening)),
                    ears::News::Part(text) => news.tell(&Event::Heard { text, done: false }),
                    ears::News::Heard(h) => drop(give.lock().unwrap_or_else(std::sync::PoisonError::into_inner).send(Work::Heard(h))),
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
        Self { ears, voice: voice::Voice::default(), stop: stop.clone(), news: news.clone(), on }
    }

    fn set() -> iterum_components::Kuroko {
        iterum_components::load().get()
    }

    fn listen(&self, hold: bool) -> Result<(), String> {
        // Whoever talks wants to be listened to. What it does and says ends at once.
        self.stop.stop();
        self.voice.hush();
        let k = Self::set();
        if !k.listens {
            return Err("It doesn't listen. That can be switched on in Settings.".into());
        }
        if self.on.swap(true, Ordering::AcqRel) {
            // The key once more. Only here it is known whether it listens already.
            if !hold {
                self.stop();
            }
            return Ok(());
        }
        let begun = self.ears.listen(&ears::languages(&k.languages), hands::spoken_programs, hold);
        if begun.is_err() {
            self.on.store(false, Ordering::Release);
        }
        begun
    }

    fn speak(&self, text: &str) {
        let k = Self::set();
        // Not into the words of the person.
        if k.speaks && !self.on.load(Ordering::Acquire) {
            self.voice.say(text, &ears::languages(&k.languages)[0]);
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
fn listen(mut c: UnixStream, news: &News, question: &Question, give: &Sender<Work>, talk: &Talk) {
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
                let _ = give.send(Work::Say(t));
                Event::Ok
            }
            Ok(Request::Steps(s)) => {
                let _ = give.send(Work::Steps(s));
                Event::Ok
            }
            Ok(Request::Answer { question: n, yes }) => {
                if question.answer(n, yes) {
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
            Ok(Request::Hush) => {
                talk.ears.hush();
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
fn work(take: &Receiver<Work>, news: &News, question: &Question, stop: &Stop) {
    let context = glib::MainContext::new();
    let _ = context.clone().with_thread_default(|| {
        let mut hands = match hands::Desktop::connect(context.clone(), {
            let news = news.clone();
            Box::new(move |e| news.tell(&e))
        }) {
            Ok(h) => h,
            Err(e) => {
                eprintln!("{e}");
                return;
            }
        };
        let hand = Hand::new(stop);
        question.1.set(hand.clone()).ok();
        let (mut before, mut spoken) = (vec![], std::time::Instant::now());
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
            hands.watch(true);
            let (steps, from) = match w {
                Work::Steps(s) => (s, From::Person),
                Work::Heard(all) => {
                    let steps = all.iter().find_map(|(told, open)| iterum_kuroko::heard::meaning(told, open));
                    let text = all.iter().flat_map(|(told, open)| [open, told]).max_by_key(|t| t.len()).cloned().unwrap_or_default();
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

/// What a model is told of something that was done without one. "No, the other one" can follow on that, too.
fn did(sentence: &str, before: &[Message], steps: &[Step]) -> Vec<Message> {
    let job = brain::Job { sentence: sentence.into(), before: before.to_vec(), ..brain::Job::default() };
    job.remember(&format!("(done: {})", steps.iter().map(Step::in_short).collect::<Vec<_>>().join("; ")))
}

fn today() -> String {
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
