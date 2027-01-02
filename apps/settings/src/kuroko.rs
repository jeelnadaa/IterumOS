// SPDX-License-Identifier: GPL-3.0-or-later
//! Kuroko, the assistant: what it thinks with, what that costs, and what it did. The same as `iterumctl kuroko`.
//!
//! Keys go straight to the service behind it over its input, and from there into the password store. They are never
//! in a setting, and this page doesn't keep them either.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, pango, prelude::*};
use iterum_components::{Kuroko, ModelService, Speaks};
use iterum_kuroko::costs::Costs;
use iterum_kuroko::log;
use iterum_schema::{Component, Value};
use iterum_ui::controls::{self, fact, icon_button, named_button};
use iterum_ui::{Live, tr, tr_told};

use crate::look::card;
use crate::pc::says;

/// How many of the last steps are shown.
const SHOWN: usize = 12;

/// Programs for models on this PC or in the house, and where they usually are.
const HERE: [(&str, u16); 4] = [("Ollama", 11434), ("LM Studio", 1234), ("llama.cpp", 8080), ("vLLM", 8000)];

/// Services that can be set up with a click: the name, the way, the address, and where a key is made. Without that page
/// one signs in.
const KNOWN: [(&str, Speaks, &str, Option<&str>); 3] = [
    ("OpenRouter", Speaks::Openai, "https://openrouter.ai/api/v1", None),
    ("Anthropic", Speaks::Anthropic, "https://api.anthropic.com/v1", Some("https://platform.claude.com/settings/keys")),
    ("OpenAI", Speaks::Openai, "https://api.openai.com/v1", Some("https://platform.openai.com/api-keys")),
];

pub fn page(live: &Live) -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 12);
    draw(&b, live);
    b.upcast()
}

fn title(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).accessible_role(gtk::AccessibleRole::Heading).build();
    l.add_css_class("heading");
    l
}

fn note(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("muted");
    l
}

fn tell(page: &gtk::Box, why: &str) {
    let window = page.root().and_downcast::<gtk::Window>();
    gtk::AlertDialog::builder().modal(true).message(tr("That didn't work")).detail(tr_told(why.trim())).build().show(window.as_ref());
}

/// The program behind the assistant. It is there whether the assistant is on or not.
fn service(args: &[&str], secret: Option<String>) -> Result<String, String> {
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("iterum-kuroko"))).filter(|p| p.exists());
    let mut c = iterum_ui::alone::command(beside.unwrap_or_else(|| "iterum-kuroko".into()));
    c.args(args);
    run(c, secret)
}

fn run(mut c: Command, secret: Option<String>) -> Result<String, String> {
    let mut c = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("iterum-kuroko: {e}"))?;
    if let (Some(mut i), Some(s)) = (c.stdin.take(), secret) {
        let _ = i.write_all(format!("{s}\n").as_bytes());
    }
    let mut said = String::new();
    for l in BufReader::new(c.stdout.take().ok_or("")?).lines().map_while(Result::ok) {
        said.push_str(&l);
        said.push('\n');
    }
    let o = c.wait_with_output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(said) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_string()) }
}

/// Does something beside the window, and draws the page again afterwards.
fn then(page: &gtk::Box, live: &Live, work: impl FnOnce() -> Result<String, String> + Send + 'static) {
    let (page, live) = (page.clone(), live.clone());
    glib::spawn_future_local(async move {
        match gio::spawn_blocking(work).await {
            Ok(Err(e)) => tell(&page, &e),
            Err(_) => tell(&page, "iterum-kuroko"),
            Ok(Ok(_)) => {}
        }
        draw(&page, &live);
    });
}

fn change(live: &Live, f: impl FnOnce(&mut Kuroko)) -> Result<(), String> {
    let mut k = live.get::<Kuroko>();
    f(&mut k);
    let new = k.values();
    for key in ["service", "thinking", "instead"] {
        let v = new.get(key).cloned().unwrap_or(Value::None);
        if live.value("kuroko", key) != v {
            live.set("kuroko", key, Some(v)).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn draw(b: &gtk::Box, live: &Live) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
    let k = live.get::<Kuroko>();
    let info = Kuroko::info();
    let row = |key: &str| info.settings.iter().find(|s| s.key == key).map(|s| controls::row(live, info, s));
    b.append(&card(["enabled", "does", "ask", "only-here"].into_iter().filter_map(row)));
    b.append(&note(&tr(
        "Simple sentences such as \"open Files\" or \"make everything dark\" work at once and without the internet. For everything else it needs a model: on this PC, or a service in the cloud.",
    )));

    b.append(&title(&tr("What it thinks with")));
    if k.services.is_empty() {
        b.append(&note(&tr("Nothing yet.")));
    } else {
        b.append(&card(k.services.iter().map(|s| one(b, live, &k, s))));
        b.append(&card([choice(b, live, &k, false), choice(b, live, &k, true)]));
    }

    b.append(&title(&tr("Add one")));
    let mut rows = vec![here(b, live)];
    for (name, way, address, keys) in KNOWN.into_iter().filter(|(n, ..)| k.service(n).is_none()) {
        let words = if keys.is_some() { tr("Use a key") } else { tr("Sign in") };
        let (page, live) = (b.clone(), live.clone());
        let add = named_button(&words, &format!("{words}: {name}"));
        add.connect_clicked(move |_| {
            let (page2, live2) = (page.clone(), live.clone());
            let new = move || {
                change(&live2, |k| {
                    k.services.push(made(name, way, address));
                    if k.thinking.is_empty() {
                        k.thinking = name.into();
                    }
                })
            };
            match keys {
                None => {
                    if let Err(e) = new() {
                        return tell(&page, &e);
                    }
                    then(&page, &live, move || service(&["sign-in", name], None));
                }
                Some(site) => {
                    let live = live.clone();
                    ask_key(&page, name, Some(site), move |key| {
                        if let Err(e) = new() {
                            return tell(&page2, &e);
                        }
                        then(&page2, &live, move || service(&["keep", name], Some(key)));
                    });
                }
            }
        });
        let help = if keys.is_some() {
            tr("In the cloud. You pay there for what you use")
        } else {
            tr("In the cloud. Many models with one account, paid there")
        };
        rows.push(fact(name, &help, &add));
    }
    let (page, live2) = (b.clone(), live.clone());
    let other = named_button(&tr("Enter"), &tr("Enter another service"));
    other.connect_clicked(move |_| another(&page, &live2));
    rows.push(fact(&tr("Another one"), &tr("Anything that is spoken to like OpenAI or Anthropic, also in your house"), &other));
    b.append(&card(rows));
    b.append(&note(&tr(
        "What goes to a service: your sentence, the names of the open programs, and the words in a window if the task needs them. Never passwords, and nothing of programs you leave out. A model on this PC sends nothing at all.",
    )));

    b.append(&title(&tr("Talking to it")));
    b.append(&talking(b, live));
    b.append(&note(&tr("What you say becomes text on this PC. The sound is never kept, and it is sent only if you choose a service that hears or talks live. The sign for the microphone stands on the bar while it listens.")));

    b.append(&title(&tr("What it cost and did")));
    b.append(&costs());
    b.append(&done(b, live));
}

/// Hearing and speaking. What is needed to hear is fetched only when somebody wants it, and says how large it is before.
fn talking(page: &gtk::Box, live: &Live) -> gtk::ListBox {
    let info = Kuroko::info();
    let row = |key: &str| info.settings.iter().find(|s| s.key == key).map(|s| controls::row(live, info, s));
    let missing: Vec<(String, u64)> = service(&["hears"], None)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once(' ').and_then(|(l, n)| Some((l.to_string(), n.parse().ok()?))))
        .filter(|(_, n)| *n > 0)
        .collect();
    let mut rows: Vec<gtk::ListBoxRow> = vec![];
    if missing.is_empty() {
        rows.extend(row("listens"));
        rows.extend(row("wakes"));
    } else {
        let size: u64 = missing.iter().map(|m| m.1).sum();
        let get = named_button(&format!("{} ({} MB)", tr("Download"), size.div_ceil(1_000_000)), &tr("Download what it needs to hear"));
        let (page, live) = (page.clone(), live.clone());
        get.connect_clicked(move |b| {
            b.set_sensitive(false);
            b.set_label(&tr("Loading…"));
            let (page, live, missing) = (page.clone(), live.clone(), missing.clone());
            glib::spawn_future_local(async move {
                let done = gio::spawn_blocking(move || missing.iter().try_for_each(|(l, _)| service(&["hear", l], None).map(|_| ()))).await;
                match done {
                    Ok(Ok(())) => drop(live.set("kuroko", "listens", Some(Value::Bool(true)))),
                    Ok(Err(e)) => tell(&page, &e),
                    Err(_) => tell(&page, "iterum-kuroko"),
                }
                draw(&page, &live);
            });
        });
        rows.push(fact(&tr("Listening"), &tr("For this a small model of your language is needed (Vosk, Apache-2.0)"), &get));
    }
    rows.extend(["language", "speaks"].into_iter().filter_map(row));
    rows.extend(natural_voice(page, live));
    let k = live.get::<Kuroko>();
    if k.services.iter().any(|s| s.way == Speaks::Openai) {
        rows.extend([Sound::Hears, Sound::Speaks].into_iter().flat_map(|w| with_service(page, live, &k, w)));
    }
    rows.extend(row("live"));
    card(rows)
}

/// What a service can do with sound.
#[derive(Clone, Copy, PartialEq)]
enum Sound {
    Hears,
    Speaks,
}

impl Sound {
    fn service(self, k: &mut Kuroko) -> &mut String {
        if self == Self::Hears { &mut k.hears_with } else { &mut k.speaks_with }
    }

    fn model(self, s: &mut ModelService) -> &mut String {
        if self == Self::Hears { &mut s.hears } else { &mut s.speaks }
    }

    /// Names of models that do this have one of these in them nearly everywhere.
    fn fits(self, model: &str) -> bool {
        let words: &[&str] = if self == Self::Hears { &["transcri", "whisper", "stt", "asr"] } else { &["tts", "speech", "voice"] };
        words.iter().any(|w| model.to_lowercase().contains(w))
    }
}

/// This PC or a service, and then which of its models.
fn with_service(page: &gtk::Box, live: &Live, k: &Kuroko, what: Sound) -> Vec<gtk::ListBoxRow> {
    let now = what.service(&mut k.clone()).clone();
    let names: Vec<String> = k.services.iter().filter(|s| s.way == Speaks::Openai).map(|s| s.name.clone()).collect();
    let all: Vec<String> = [tr("This PC")].into_iter().chain(names.iter().cloned()).collect();
    let d = gtk::DropDown::from_strings(&all.iter().map(String::as_str).collect::<Vec<_>>());
    d.set_valign(gtk::Align::Center);
    d.set_selected(names.iter().position(|n| *n == now).map_or(0, |i| i as u32 + 1));
    let (head, help) = match what {
        Sound::Hears => (tr("Hears with"), tr("A service gets your voice only for what this PC doesn't understand by itself")),
        Sound::Speaks => (tr("Speaks with"), tr("If the service doesn't answer, this PC speaks")),
    };
    controls::name_list(&d, &head);
    let (p, l) = (page.clone(), live.clone());
    d.connect_selected_notify(move |d| {
        let name = (d.selected() as usize).checked_sub(1).and_then(|i| names.get(i).cloned()).unwrap_or_default();
        match change(&l, |k| *what.service(k) = name) {
            Ok(()) => draw(&p, &l),
            Err(e) => tell(&p, &e),
        }
    });
    let mut rows = vec![fact(&head, &help, &d)];
    if let Some(s) = k.service(&now) {
        let model = what.model(&mut s.clone()).clone();
        let d = gtk::DropDown::from_strings(&[if model.is_empty() { tr("Loading…") } else { model.clone() }.as_str()]);
        d.set_valign(gtk::Align::Center);
        d.set_sensitive(false);
        let head = if what == Sound::Hears { tr("Model that hears") } else { tr("Model that speaks") };
        controls::name_list(&d, &head);
        rows.push(fact(&head, &s.name, &d));
        offer_models(live, &s.name, &model, what, &d);
    }
    rows
}

/// Fills a list with the models of a service. Those that are made for it come first.
fn offer_models(live: &Live, name: &str, now: &str, what: Sound, list: &gtk::DropDown) {
    let (live, name, now, weak) = (live.clone(), name.to_string(), now.to_string(), list.downgrade());
    glib::spawn_future_local(async move {
        let n = name.clone();
        let all = gio::spawn_blocking(move || service(&["models", &n], None)).await.unwrap_or_else(|_| Err(String::new()));
        let (Some(d), Ok(all)) = (weak.upgrade(), all) else { return };
        let mut models: Vec<String> = all.lines().map(String::from).collect();
        models.sort_by_key(|m| !what.fits(m));
        let at = models.iter().position(|m| *m == now).unwrap_or_else(|| {
            models.insert(0, if now.is_empty() { tr("Choose a model") } else { now.clone() });
            0
        });
        d.set_model(Some(&gtk::StringList::new(&models.iter().map(String::as_str).collect::<Vec<_>>())));
        d.set_selected(at as u32);
        d.set_enable_search(models.len() > 12);
        d.set_sensitive(true);
        let none = now.is_empty();
        d.connect_selected_notify(move |d| {
            let i = d.selected() as usize;
            if let Some(m) = models.get(i).filter(|_| !(none && i == 0)) {
                let new = change(&live, |k| k.services.iter_mut().filter(|s| s.name == name).for_each(|s| *what.model(s) = m.clone()));
                if let Err(e) = new {
                    eprintln!("{e}");
                }
            }
        });
    });
}

/// Fetches a voice that sounds like a person, or deletes it again.
fn natural_voice(page: &gtk::Box, live: &Live) -> Option<gtk::ListBoxRow> {
    let all: Vec<(String, u64)> = service(&["voices"], None)
        .ok()?
        .lines()
        .filter_map(|l| l.split_once(' ').and_then(|(l, n)| Some((l.to_string(), n.parse().ok()?))))
        .collect();
    let size: u64 = all.iter().map(|v| v.1).sum();
    let there = size == 0;
    let b = if there {
        named_button(&tr("Remove"), &tr("Remove the natural voice"))
    } else {
        named_button(&format!("{} ({} MB)", tr("Download"), size.div_ceil(1_000_000)), &tr("Download a natural voice"))
    };
    let (page, live) = (page.clone(), live.clone());
    b.connect_clicked(move |b| {
        b.set_sensitive(false);
        b.set_label(&tr("Loading…"));
        let (page, live, all) = (page.clone(), live.clone(), all.clone());
        glib::spawn_future_local(async move {
            let what = if there { "voiceless" } else { "voice" };
            let done = gio::spawn_blocking(move || all.iter().try_for_each(|(l, _)| service(&[what, l], None).map(|_| ()))).await;
            match done {
                Ok(Ok(())) if !there => drop(live.set("kuroko", "speaks", Some(Value::Bool(true)))),
                Ok(Err(e)) => tell(&page, &e),
                Err(_) => tell(&page, "iterum-kuroko"),
                _ => {}
            }
            draw(&page, &live);
        });
    });
    Some(fact(
        &tr("Natural voice"),
        &tr("Sounds like a person, and is made on this PC (Piper). Without it the voice sounds like a machine"),
        &b,
    ))
}

fn made(name: &str, way: Speaks, address: &str) -> ModelService {
    ModelService { name: name.into(), way, address: address.into(), ..ModelService::from_values(&iterum_schema::Values::default()) }
}

/// The smaller words of a line.
fn help_of(w: &gtk::Widget) -> Option<gtk::Label> {
    if w.has_css_class("help") {
        return w.clone().downcast().ok();
    }
    let mut c = w.first_child();
    while let Some(x) = c {
        if let Some(l) = help_of(&x) {
            return Some(l);
        }
        c = x.next_sibling();
    }
    None
}

/// A service that is set up: which model, its key, and away with it.
fn one(page: &gtk::Box, live: &Live, k: &Kuroko, s: &ModelService) -> gtk::ListBoxRow {
    let end = gtk::Box::builder().spacing(6).valign(gtk::Align::Center).build();
    let models = gtk::DropDown::from_strings(&[if s.model.is_empty() { tr("Loading…") } else { s.model.clone() }.as_str()]);
    controls::name_list(&models, &format!("{}: {}", tr("Model of"), s.name));
    models.set_sensitive(false);
    let key = named_button(&tr("Key…"), &format!("{}: {}", tr("New key for"), s.name));
    let away = icon_button("list-remove-symbolic", &format!("{}: {}", tr("Disconnect"), s.name));
    end.append(&models);
    end.append(&key);
    end.append(&away);
    let (p, l, name) = (page.clone(), live.clone(), s.name.clone());
    key.connect_clicked(move |_| {
        let (p2, l2, n) = (p.clone(), l.clone(), name.clone());
        ask_key(&p, &name, None, move |key| {
            let n = n.clone();
            then(&p2, &l2, move || service(&["keep", &n], Some(key)));
        });
    });
    let (p, l, name) = (page.clone(), live.clone(), s.name.clone());
    away.connect_clicked(move |_| {
        let gone = change(&l, |k| {
            k.services.retain(|s| s.name != name);
            for c in [&mut k.thinking, &mut k.instead, &mut k.hears_with, &mut k.speaks_with] {
                if *c == name {
                    c.clear();
                }
            }
        });
        if let Err(e) = gone {
            return tell(&p, &e);
        }
        let n = name.clone();
        // Who never had a password store has nothing in it either.
        then(&p, &l, move || service(&["forget", &n], None).or(Ok(String::new())));
    });
    let used = if k.thinking == s.name { format!("{} · ", tr("In use")) } else { String::new() };
    let row = fact(&s.name, &format!("{used}{}", s.address), &end);
    // What it has is asked now, which also tells whether the key is right.
    let (live, name, now) = (live.clone(), s.name.clone(), s.model.clone());
    let (row2, weak, n) = (row.downgrade(), models.downgrade(), name.clone());
    glib::spawn_future_local(async move {
        let all = gio::spawn_blocking(move || service(&["models", &n], None)).await.unwrap_or_else(|_| Err(String::new()));
        let (Some(row), Some(models)) = (row2.upgrade(), weak.upgrade()) else { return };
        match all {
            Ok(t) => {
                let mut list: Vec<String> = t.lines().map(String::from).collect();
                let at = list.iter().position(|m| *m == now).unwrap_or_else(|| {
                    // Nothing is chosen by itself: models differ a lot in what they cost.
                    list.insert(0, if now.is_empty() { tr("Choose a model") } else { now.clone() });
                    0
                });
                let strings: Vec<&str> = list.iter().map(String::as_str).collect();
                models.set_model(Some(&gtk::StringList::new(&strings)));
                models.set_selected(at as u32);
                models.set_enable_search(list.len() > 12);
                models.set_sensitive(true);
                let none = now.is_empty();
                models.connect_selected_notify(move |d| {
                    let i = d.selected() as usize;
                    if none && i == 0 {
                        return;
                    }
                    let Some(m) = list.get(i).cloned() else { return };
                    let new = change(&live, |k| k.services.iter_mut().filter(|s| s.name == name).for_each(|s| s.model = m.clone()));
                    if let Err(e) = new {
                        eprintln!("{e}");
                    }
                });
            }
            Err(e) => {
                models.set_visible(false);
                let why = tr_told(e.trim());
                row.set_tooltip_text(Some(&why));
                row.update_property(&[Property::Description(&why)]);
                if let Some(words) = help_of(row.upcast_ref()) {
                    words.set_label(&why);
                }
            }
        }
    });
    row
}

/// Which service is asked first, or second.
fn choice(page: &gtk::Box, live: &Live, k: &Kuroko, second: bool) -> gtk::ListBoxRow {
    let names: Vec<String> = [tr("None")].into_iter().chain(k.services.iter().map(|s| s.name.clone())).collect();
    let now = if second { &k.instead } else { &k.thinking };
    let list: Vec<&str> = names.iter().map(String::as_str).collect();
    let d = gtk::DropDown::from_strings(&list);
    d.set_valign(gtk::Align::Center);
    d.set_selected(k.services.iter().position(|s| s.name == *now).map_or(0, |i| i as u32 + 1));
    let (head, help) = if second {
        (tr("If it doesn't answer"), tr("This one is asked instead"))
    } else {
        (tr("Ask first"), tr("With none, only simple sentences work"))
    };
    controls::name_list(&d, &head);
    let (page, live) = (page.clone(), live.clone());
    d.connect_selected_notify(move |d| {
        let name = if d.selected() == 0 { String::new() } else { names.get(d.selected() as usize).cloned().unwrap_or_default() };
        if let Err(e) = change(&live, |k| *(if second { &mut k.instead } else { &mut k.thinking }) = name) {
            tell(&page, &e);
        }
    });
    fact(&head, &help, &d)
}

/// Looks for a program with models on this PC.
fn here(page: &gtk::Box, live: &Live) -> gtk::ListBoxRow {
    let look = named_button(&tr("Look for it"), &tr("Look for models on this PC"));
    let (page, live) = (page.clone(), live.clone());
    look.connect_clicked(move |b| {
        b.set_sensitive(false);
        let (page, live, b) = (page.clone(), live.clone(), b.clone());
        glib::spawn_future_local(async move {
            let found = gio::spawn_blocking(|| {
                let there = |p: u16| {
                    std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], p).into(), std::time::Duration::from_millis(300)).is_ok()
                };
                HERE.into_iter().filter(|(_, p)| there(*p)).collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default();
            b.set_sensitive(true);
            let k = live.get::<Kuroko>();
            let new: Vec<_> = found.iter().filter(|(n, _)| k.service(n).is_none()).collect();
            if new.is_empty() {
                let known = found.iter().map(|f| f.0).collect::<Vec<_>>().join(", ");
                return tell(
                    &page,
                    &if known.is_empty() {
                        tr("No program with models runs on this PC. Ollama is one: install it with \"iter add ollama\" and start it.")
                    } else {
                        format!("{}: {known}", tr("It is in the list already"))
                    },
                );
            }
            let added = change(&live, |k| {
                for (n, p) in new {
                    k.services.push(made(n, Speaks::Openai, &format!("http://127.0.0.1:{p}/v1")));
                    if k.thinking.is_empty() {
                        k.thinking = (*n).into();
                    }
                }
            });
            if let Err(e) = added {
                tell(&page, &e);
            }
            draw(&page, &live);
        });
    });
    fact(&tr("On this PC"), &tr("Nothing leaves it, and it costs nothing. It is weaker than the large ones, and needs a strong PC"), &look)
}

/// A window with some fields. `done` gets what was entered, and gives a reason if it can't be.
fn form(
    page: &gtk::Box,
    head: &str,
    above: Option<gtk::Widget>,
    fields: Vec<(String, gtk::Widget)>,
    done: impl Fn() -> Option<String> + 'static,
) {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] {
        m(column.upcast_ref(), 16);
    }
    if let Some(w) = above {
        column.append(&w);
    }
    for (name, w) in &fields {
        w.update_property(&[Property::Label(name)]);
        column.append(&gtk::Label::builder().label(name).xalign(0.0).build());
        column.append(w);
    }
    let bad = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).accessible_role(gtk::AccessibleRole::Alert).build();
    bad.add_css_class("bad");
    column.append(&bad);
    let ends = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
    let (no, ok) = (gtk::Button::with_label(&tr("Cancel")), gtk::Button::with_label(&tr("Save")));
    ok.add_css_class("suggested-action");
    ends.append(&no);
    ends.append(&ok);
    column.append(&ends);
    let w = gtk::Window::builder().title(head).modal(true).default_width(420).resizable(false).child(&column).build();
    w.set_transient_for(page.root().and_downcast::<gtk::Window>().as_ref());
    w.set_default_widget(Some(&ok));
    let win = w.downgrade();
    no.connect_clicked(move |_| win.upgrade().into_iter().for_each(|w| w.close()));
    let win = w.downgrade();
    ok.connect_clicked(move |_| match done() {
        Some(why) => {
            bad.set_label(&why);
            bad.set_visible(true);
        }
        None => win.upgrade().into_iter().for_each(|w| w.close()),
    });
    w.present();
    if let Some((_, f)) = fields.first() {
        f.grab_focus();
    }
}

fn ask_key(page: &gtk::Box, name: &str, site: Option<&'static str>, done: impl Fn(String) + 'static) {
    let e = gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).build();
    let link = site.map(|s| gtk::LinkButton::builder().uri(s).label(tr("Where a key is made")).halign(gtk::Align::Start).build().upcast());
    let e2 = e.clone();
    form(page, name, link, vec![(tr("Key"), e.upcast())], move || {
        let t = e2.text().trim().to_string();
        if t.is_empty() {
            return Some(tr("Paste the key first."));
        }
        e2.set_text("");
        done(t);
        None
    });
}

fn another(page: &gtk::Box, live: &Live) {
    let entry = |hint: &str| gtk::Entry::builder().placeholder_text(hint).activates_default(true).build();
    let (name, address) = (entry(&tr("Such as: Home")), entry("https://api.example.org/v1"));
    let way = gtk::DropDown::from_strings(&["OpenAI", "Anthropic"]);
    let key = gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).build();
    let fields = vec![
        (tr("Name"), name.clone().upcast()),
        (tr("Address"), address.clone().upcast()),
        (tr("Spoken to like"), way.clone().upcast()),
        (tr("Key, if it needs one"), key.clone().upcast()),
    ];
    let (page2, live) = (page.clone(), live.clone());
    form(page, &tr("Another service"), None, fields, move || {
        let (n, a) = (name.text().trim().to_string(), address.text().trim().to_string());
        if n.is_empty() {
            return Some(tr("It needs a name."));
        }
        if live.get::<Kuroko>().service(&n).is_some() {
            return Some(tr("There is one with this name already."));
        }
        let here = ["http://localhost", "http://127.0.0.1", "http://[::1]"].iter().any(|h| a.starts_with(h));
        if !here && !a.starts_with("https://") {
            return Some(tr("The address has to begin with https://, or everybody on the way could read along."));
        }
        let speaks = if way.selected() == 1 { Speaks::Anthropic } else { Speaks::Openai };
        let added = change(&live, |k| {
            k.services.push(made(&n, speaks, &a));
            if k.thinking.is_empty() {
                k.thinking = n.clone();
            }
        });
        if let Err(e) = added {
            return Some(e);
        }
        let t = key.text().trim().to_string();
        key.set_text("");
        if t.is_empty() {
            draw(&page2, &live);
        } else {
            then(&page2, &live, move || service(&["keep", &n], Some(t)));
        }
        None
    });
}

fn costs() -> gtk::ListBox {
    let c = Costs::read();
    let day = glib::DateTime::now_local().and_then(|d| d.format("%Y-%m-%d")).map(String::from).unwrap_or_default();
    let of = |from: &str| {
        let words: u64 = c.0.iter().filter(|(d, _)| d.starts_with(from)).flat_map(|(_, s)| s.values()).map(|s| s.sent + s.received).sum();
        format!("{:.2} · {words} {}", c.sum(from), tr("words"))
    };
    card([
        fact(&tr("Today"), &tr("By the prices you entered for a service, in your money"), &says(&of(&day))),
        fact(&tr("This month"), &tr("Limits for a day and a month are below"), &says(&of(day.get(..7).unwrap_or_default()))),
    ])
}

fn done(page: &gtk::Box, live: &Live) -> gtk::ListBox {
    let all = log::read(&log::file());
    let mut rows: Vec<gtk::ListBoxRow> = all
        .iter()
        .take(SHOWN)
        .map(|e| {
            let when =
                glib::DateTime::from_unix_local(e.at as i64).and_then(|d| d.format("%x %H:%M")).map(|t| t.to_string()).unwrap_or_default();
            let what = gtk::Label::builder()
                .label(e.step.in_short())
                .ellipsize(pango::EllipsizeMode::Middle)
                .max_width_chars(36)
                .valign(gtk::Align::Center)
                .build();
            fact(&when, &if e.not.is_empty() { tr("Done") } else { tr_told(&e.not) }, &what)
        })
        .collect();
    let forget = named_button(&tr("Forget"), &tr("Forget what Kuroko did"));
    forget.set_sensitive(!all.is_empty());
    let (page, live) = (Rc::new(page.clone()), live.clone());
    forget.connect_clicked(move |_| match log::forget(&log::file()) {
        Ok(()) => draw(&page, &live),
        Err(e) => tell(&page, &e.to_string()),
    });
    rows.push(fact(&tr("This list"), &tr("It stays on this PC, and is forgotten after thirty days"), &forget));
    card(rows)
}
