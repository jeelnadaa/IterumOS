// SPDX-License-Identifier: GPL-3.0-or-later
//! Kuroko, the assistant (SPEC section 14), as people see it: the field for writing to it, a line that says what it does,
//! and its questions. The work itself is done by a service of its own, which runs only while the assistant is on.

use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::process::{Child, Stdio};
use std::rc::Rc;
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{glib, pango, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use iterum_components::{Action, Kuroko};
use iterum_kuroko::guard::Why;
use iterum_kuroko::step::Step;
use iterum_kuroko::talk::{Event, Mood, Request, socket};
use iterum_schema::Choice;
use iterum_ui::{tr, tr_told};

use crate::panel::{self, Menu, Place, heading};
use crate::{drawing, shell};

/// The line at the edge of the screen that says what it does.
struct Line {
    window: gtk::Window,
    words: gtk::Label,
    wheel: gtk::Spinner,
    stop: gtk::Button,
    round: Cell<u32>,
}

#[derive(Default)]
struct State {
    service: Option<Child>,
    /// What was asked for before the service was ready.
    first: Option<String>,
    talk: Option<UnixStream>,
    line: Option<Rc<Line>>,
    write: Option<Rc<Menu>>,
    question: Option<Rc<Menu>>,
    listens: bool,
    /// It runs without network. Only a new start changes that.
    only_here: bool,
    /// Something that was asked for by voice is answered by voice.
    spoken: bool,
}

thread_local! {
    static NOW: RefCell<State> = RefCell::default();
}

pub fn is_on() -> bool {
    NOW.with_borrow(|n| n.service.is_some())
}

pub fn start() {
    look();
    std::mem::forget(shell().live.on_change(|changed| {
        if changed.contains(&"kuroko") {
            look();
            waits();
        }
    }));
    let locked = Cell::new(shell().desk.state().locked);
    std::mem::forget(shell().desk.on_state(move |s| {
        if locked.replace(s.locked) != s.locked {
            waits();
        }
    }));
}

/// Whether it may wait for its name. Nobody can use it on a locked screen, so the microphone is closed there.
fn waits() {
    tell(&Request::Waits(!shell().desk.fresh().locked));
}

/// Starts or ends the service, as the settings say.
fn look() {
    let set = shell().live.get::<Kuroko>();
    let on = set.enabled;
    let changed = on && is_on() && NOW.with_borrow(|n| n.only_here) != set.only_here;
    if on == is_on() && !changed {
        return;
    }
    if !on || changed {
        let mut old = NOW.take();
        if let Some(mut c) = old.service.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        for m in [old.write, old.question].into_iter().flatten() {
            m.close();
        }
        if let Some(l) = old.line {
            l.window.destroy();
        }
        if !on {
            return;
        }
    }
    match iterum_ui::alone::command("iterum-kuroko").stdin(Stdio::null()).spawn() {
        Ok(c) => {
            NOW.with_borrow_mut(|n| (n.service, n.only_here) = (Some(c), set.only_here));
            follow();
        }
        Err(e) => shell().notes.say("dialog-warning", &tr("Kuroko can't start"), &format!("iterum-kuroko: {e}"), &[], |_| {}),
    }
}

/// Hears everything the service tells, until it ends.
fn follow() {
    enum News {
        Here(UnixStream),
        Event(Event),
        Gone,
    }
    let (send, got) = crate::status::async_pipe();
    std::thread::spawn(move || {
        let open = || {
            // It is there within a few milliseconds, and a slow PC may take a moment.
            for _ in 0..200 {
                if let Ok(c) = UnixStream::connect(socket()) {
                    return Some(c);
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            None
        };
        if let Some(mut c) = open()
            && let Ok(read) = c.try_clone()
            && say(&mut c, &Request::Follow)
        {
            send(News::Here(c));
            for l in BufReader::new(read).lines().map_while(Result::ok) {
                if let Ok(e) = serde_json::from_str(&l) {
                    send(News::Event(e));
                }
            }
        }
        send(News::Gone);
    });
    glib::spawn_future_local(async move {
        while let Some(n) = got.next().await {
            match n {
                News::Here(c) => {
                    let first = NOW.with_borrow_mut(|n| {
                        n.talk = Some(c);
                        n.first.take()
                    });
                    waits();
                    if let Some(t) = first {
                        ask(&t);
                    }
                }
                News::Event(e) => hear(e),
                News::Gone => break,
            }
        }
        // It ended by itself. It comes back, but not in a hurry, and not if it was switched off.
        glib::timeout_add_seconds_local_once(3, || {
            let ended = NOW.with_borrow_mut(|n| n.service.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))));
            if ended {
                NOW.with_borrow_mut(|n| {
                    n.service = None;
                    n.talk = None;
                });
                look();
            }
        });
    });
}

fn say(c: &mut UnixStream, r: &Request) -> bool {
    serde_json::to_string(r).is_ok_and(|t| c.write_all(format!("{t}\n").as_bytes()).is_ok())
}

fn tell(r: &Request) {
    NOW.with_borrow_mut(|n| n.talk.as_mut().map(|c| say(c, r)));
}

/// Gives it something to do, in the words of the person.
pub fn ask(text: &str) {
    let ready = NOW.with_borrow_mut(|n| {
        if n.talk.is_none() {
            n.first = Some(text.to_string());
        }
        n.talk.is_some()
    });
    if ready {
        tell(&Request::Say(text.to_string()));
    }
}

thread_local! {
    /// When the key for talking was pressed.
    static PRESSED: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
}

/// The key for talking. Somebody who holds it talks until it is let go, and after a tap it listens until there is a pause.
/// Once more ends it. `released` is the other half of it.
pub fn listen(to: &str) {
    /// Shorter than this is a tap.
    const TAP: Duration = Duration::from_millis(350);
    if to == "released" {
        if let Some(t) = PRESSED.take() {
            tell(&if t.elapsed() < TAP { Request::Tapped } else { Request::Hush });
        }
        return;
    }
    if !is_on() || !(shell().live.get::<Kuroko>().listens || shell().live.get::<Kuroko>().live) {
        return shell().open_settings("kuroko");
    }
    if let Some(m) = NOW.with_borrow(|n| n.write.clone()) {
        m.close();
    }
    // A button in a window or a command has no second half, so it is a tap.
    let held = to == "pressed";
    PRESSED.set(held.then(std::time::Instant::now));
    tell(&Request::Listen { hold: held });
}

/// The key for it: opens the field for writing, or stops what it does.
pub fn toggle() {
    if !is_on() {
        // Somebody who presses the key wants to know what it is.
        return shell().open_settings("kuroko");
    }
    let open = NOW.with_borrow(|n| n.write.clone());
    if let Some(m) = open {
        return m.toggle();
    }
    let s = gtk::Box::new(gtk::Orientation::Vertical, 10);
    s.add_css_class("sheet");
    s.add_css_class("kuroko");
    s.set_size_request(520, -1);
    let entry = gtk::Entry::builder().placeholder_text(tr("What shall I do?")).primary_icon_name("iterum-kuroko-symbolic").build();
    entry.add_css_class("large");
    entry.update_property(&[Property::Label(&tr("What Kuroko shall do"))]);
    let row = gtk::Box::builder().spacing(8).build();
    entry.set_hexpand(true);
    row.append(&entry);
    let talk = gtk::Button::builder().icon_name("audio-input-microphone-symbolic").tooltip_text(tr("Talk")).build();
    talk.update_property(&[Property::Label(&tr("Talk"))]);
    talk.connect_clicked(|_| listen(""));
    row.append(&talk);
    s.append(&row);
    let words =
        gtk::Label::builder().label(tr("Such as: open Files, move this to the left, make everything dark.")).xalign(0.0).wrap(true).build();
    words.add_css_class("muted");
    s.append(&words);
    let m = Menu::new(&shell().app, "kuroko", Place::Upper, &s);
    m.search_with(&entry);
    let (weak, e) = (Rc::downgrade(&m), entry.clone());
    entry.connect_activate(move |_| {
        let text = e.text().trim().to_string();
        if text.is_empty() {
            return;
        }
        // The window that was in use gets the keyboard back first. It is the one that is meant.
        if let Some(m) = weak.upgrade() {
            m.close();
        }
        e.set_text("");
        ask(&text);
    });
    m.on_open(move || {
        entry.grab_focus();
    });
    NOW.with_borrow_mut(|n| n.write = Some(m.clone()));
    m.toggle();
}

fn line() -> Rc<Line> {
    if let Some(l) = NOW.with_borrow(|n| n.line.clone()) {
        return l;
    }
    // Without the keyboard, which belongs to what is worked on.
    let window = panel::surface(&shell().app, "kuroko", Layer::Overlay);
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_anchor(Edge::Bottom, true);
    window.set_margin(Edge::Bottom, 24);
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    b.add_css_class("sheet");
    b.add_css_class("kuroko-line");
    let wheel = gtk::Spinner::new();
    let words = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .max_width_chars(60)
        .lines(6)
        .ellipsize(pango::EllipsizeMode::End)
        .build();
    let stop = gtk::Button::with_label(&tr("Stop"));
    stop.connect_clicked(|_| tell(&Request::Stop));
    b.append(&wheel);
    b.append(&words);
    b.append(&stop);
    window.set_child(Some(&b));
    let l = Rc::new(Line { window, words, wheel, stop, round: Cell::new(0) });
    NOW.with_borrow_mut(|n| n.line = Some(l.clone()));
    l
}

impl Line {
    fn show(&self, text: &str, works: bool) {
        self.words.set_label(text);
        let color = iterum_kuroko::draw::color(&shell().live.get::<Kuroko>().color);
        self.words.set_attributes(
            color
                .map(|(r, g, b)| {
                    let part = |v: f32| (v * 65535.0) as u16;
                    let all = pango::AttrList::new();
                    all.insert(pango::AttrColor::new_foreground(part(r), part(g), part(b)));
                    all
                })
                .as_ref(),
        );
        self.wheel.set_visible(works);
        self.wheel.set_spinning(works);
        self.stop.set_visible(works);
        let s = shell();
        self.window.set_monitor(panel::monitor(&s.desk.active_screen()).as_ref());
        self.window.present();
        self.round.set(self.round.get() + 1);
        // Said for screen readers, which don't look at the edge of the screen.
        self.words.announce(text, gtk::AccessibleAnnouncementPriority::Medium);
    }

    /// Goes away by itself, after as long as it takes to read.
    fn leave(self: &Rc<Self>, after: Duration) {
        let (me, round) = (self.clone(), self.round.get());
        glib::timeout_add_local_once(after, move || {
            if me.round.get() == round {
                me.window.set_visible(false);
            }
        });
    }
}

/// How long somebody needs to read it.
fn reading(text: &str) -> Duration {
    Duration::from_millis((1800 + text.chars().count() as u64 * 55).min(15_000))
}

fn hear(e: Event) {
    match e {
        Event::Mood(Mood::Thinking) => {
            line().show(&tr("Thinking…"), true);
            drawing::frame(shell().desk.state().focused);
        }
        Event::Mood(Mood::Listening) => {
            NOW.with_borrow_mut(|n| n.listens = true);
            line().show(&tr("Listening…"), true);
        }
        // The words stand there while they are spoken, so that one sees at once what was heard wrong.
        Event::Heard { text, done } => {
            NOW.with_borrow_mut(|n| {
                if done {
                    n.spoken = std::mem::take(&mut n.listens);
                }
            });
            if NOW.with_borrow(|n| n.listens || n.spoken) && !text.is_empty() {
                line().show(&text, true);
            }
        }
        Event::Goes { window, x, y } => drawing::go(window, x, y),
        Event::Draws(d) => drawing::show(d),
        Event::Numbers { window, areas } => drawing::numbers(window, areas),
        Event::Wiped => drawing::wipe(),
        Event::Mood(Mood::Idle) => {
            drawing::rest();
            NOW.with_borrow_mut(|n| n.listens = false);
            // What was said last stays for a moment, and a line about a step goes at once.
            if let Some(l) = NOW.with_borrow(|n| n.line.clone()).filter(|l| l.stop.is_visible()) {
                l.leave(Duration::from_millis(350));
            }
        }
        // What is done at once needs no words. The person sees it happen.
        Event::Begins(s) => {
            if let Some(l) = NOW.with_borrow(|n| n.line.clone()).filter(|l| l.window.is_visible()) {
                l.show(&in_words(&s), true);
            }
        }
        Event::Says(t) if !t.trim().is_empty() => {
            let (l, t) = (line(), tr_told(t.trim()));
            tell(&Request::Speak(t.clone()));
            l.show(&t, false);
            l.leave(reading(&t));
        }
        Event::Behind(e) => behind(*e),
        // It may be looked at much later, so it stays in the list of notifications.
        Event::Rings(name) => {
            let text = if name.is_empty() { tr("Your time is up.") } else { name };
            shell().notes.say("alarm-symbolic", &tr("Timer"), &text, &[], |_| {});
        }
        Event::Failed { why, .. } => {
            let (l, t) = (line(), tr_told(&why));
            tell(&Request::Speak(t.clone()));
            l.show(&t, false);
            l.leave(reading(&t));
        }
        Event::Question { number, step, why } => question(number, &step, why),
        Event::Finished { .. } => {
            if let Some(m) = NOW.with_borrow_mut(|n| n.question.take()) {
                m.close();
            }
        }
        _ => {}
    }
}

/// Something is done on the hidden desktop. Only the end of it is told, where it doesn't disturb.
fn behind(e: Event) {
    let (head, text) = match e {
        Event::Says(t) if !t.trim().is_empty() => (tr("Kuroko is done"), tr_told(t.trim())),
        Event::Failed { why, .. } => (tr("Kuroko couldn't do it"), tr_told(&why)),
        _ => return,
    };
    let show = [("show", tr("Show"))];
    shell().notes.say("iterum-kuroko-symbolic", &head, &text, &show, |_| shell().desk.do_to("hidden-desktop", "kuroko"));
}

/// Shows what it wants to do, and waits. Only the person can answer: the service presses nothing while a question is open.
fn question(number: u64, step: &Step, why: Why) {
    let s = gtk::Box::new(gtk::Orientation::Vertical, 12);
    s.add_css_class("sheet");
    s.set_size_request(420, -1);
    s.append(&heading(&tr("May I do this?")));
    let what = gtk::Label::builder().label(in_words(step)).wrap(true).wrap_mode(pango::WrapMode::WordChar).xalign(0.0).build();
    what.add_css_class("question");
    s.append(&what);
    let because = gtk::Label::builder().label(tr_told(why.words())).wrap(true).xalign(0.0).build();
    because.add_css_class("muted");
    s.append(&because);
    let buttons = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
    let (no, yes) = (gtk::Button::with_label(&tr("No")), gtk::Button::with_label(&tr("Do it")));
    buttons.append(&no);
    buttons.append(&yes);
    s.append(&buttons);
    let m = Menu::new(&shell().app, "kuroko-asks", Place::Middle, &s);
    m.sticky.set(true);
    m.window.set_keyboard_mode(KeyboardMode::Exclusive);
    for (b, answer) in [(&no, false), (&yes, true)] {
        b.connect_clicked(move |_| {
            tell(&Request::Answer { question: number, yes: answer });
            if let Some(m) = NOW.with_borrow_mut(|n| n.question.take()) {
                m.close();
            }
        });
    }
    let keys = gtk::EventControllerKey::new();
    let n = no.clone();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            n.emit_clicked();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    m.window.add_controller(keys);
    if let Some(old) = NOW.with_borrow_mut(|n| n.question.replace(m.clone())) {
        old.close();
    }
    m.open();
    // Whoever just typed and presses Enter once more must not have said yes.
    no.grab_focus();
}

/// A step as a person says it.
fn in_words(s: &Step) -> String {
    let setting = |name: &str| {
        let (part, key) = name.split_once('.').unwrap_or((name, ""));
        let found = iterum_components::all().into_iter().find(|i| i.name == part);
        let s = found.and_then(|i| i.settings.iter().find(|s| s.key == key).map(|s| (i.title, s.title)));
        s.map_or_else(|| name.to_string(), |(a, b)| format!("{}, {}", tr(a), tr(b)))
    };
    let with = |what: String, more: &str| if more.is_empty() { what } else { format!("{what}: {more}") };
    match s {
        Step::Do { action, app, .. } if action == "open" => with(tr("Open"), &shell().apps.name(app)),
        Step::Do { action, to, .. } if action == "type-text" => with(tr("Write"), to),
        Step::Do { action, to, .. } if action == "send-keys" => with(tr("Press"), to),
        Step::Do { action, to, .. } => {
            let help = Action::OPTIONS.iter().find(|o| o.value == action).map_or_else(|| action.clone(), |o| tr(o.help));
            with(help.trim_end_matches('.').to_string(), to)
        }
        Step::Set { setting: n, value } => format!("{} → {value}", setting(n)),
        Step::Change { setting: n, by } => format!("{} {}", setting(n), if *by > 0.0 { "+" } else { "−" }),
        Step::Undo => tr("Take back the last change"),
        Step::Volume { percent } => with(tr("Volume"), &format!("{percent} %")),
        Step::Brightness { percent } => with(tr("Brightness"), &format!("{percent} %")),
        Step::Type { text } => with(tr("Write"), text),
        Step::Fill { name, text } => with(tr("Write"), &format!("{name}: {text}")),
        Step::Press { keys } => with(tr("Press"), keys),
        Step::Click { name, .. } => with(tr("Press"), name),
        Step::Timer { name, .. } => with(tr("Timer"), name),
        Step::Web { address } => with(tr("Open"), address),
        Step::Say { text } => text.clone(),
        Step::Show { name, text, .. } => with(tr("Show"), if name.is_empty() { text } else { name }),
        Step::Tool { service, tool, .. } => with(service.clone(), tool),
        Step::Wipe => tr("Wipe the screen clean"),
        Step::Numbers => tr("Number everything that can be pressed"),
        Step::ClickAt { .. } => tr("Click at a place in this window"),
        Step::Drag { .. } => tr("Drag something in this window"),
        Step::Scroll { .. } => tr("Scroll"),
    }
}
