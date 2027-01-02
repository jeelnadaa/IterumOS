// SPDX-License-Identifier: GPL-3.0-or-later
//! Who can use this PC. The same as `iter people`.

use std::io::Write;
use std::process::{Command, Stdio};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iter::people::{self, Person};
use iter::system::Root;
use iterum_ui::controls::{fact, icon_button};
use iterum_ui::tr;

use crate::limits;
use crate::look::card;

pub fn page() -> gtk::Widget {
    let b = gtk::Box::new(gtk::Orientation::Vertical, 12);
    draw(&b);
    b.upcast()
}

fn draw(b: &gtk::Box) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
    let me = glib::user_name().to_string_lossy().into_owned();
    let mut all = people::all(&Root::to_read());
    all.sort_by_key(|p| p.id != me);
    let guest = iter::guest::is_on(&Root::to_read());
    all.retain(|p| !guest || p.id != iter::guest::GUEST);
    b.append(&card(all.iter().map(|p| row(b, p, p.id == me))));
    let s = gtk::Switch::builder().active(guest).valign(gtk::Align::Center).build();
    s.update_property(&[Property::Label(&tr("Guest"))]);
    let page = b.clone();
    s.connect_active_notify(move |s| run(&page, vec!["guest".into(), if s.is_active() { "on" } else { "off" }.into()], String::new()));
    b.append(&card([fact(
        &tr("Guest"),
        &tr("Somebody who needs the PC for an hour, without a password. Nothing they do stays afterwards"),
        &s,
    )]));
    let add = gtk::Button::builder().label(tr("Add somebody")).halign(gtk::Align::Start).build();
    let page = b.clone();
    add.connect_clicked(move |_| add_somebody(&page));
    b.append(&add);
}

fn row(page: &gtk::Box, p: &Person, me: bool) -> gtk::ListBoxRow {
    let ends = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let password = gtk::Button::builder().label(tr("New password")).valign(gtk::Align::Center).build();
    password.update_property(&[Property::Description(&p.name)]);
    let (b, id, name) = (page.clone(), p.id.clone(), p.name.clone());
    password.connect_clicked(move |_| {
        let id = id.clone();
        ask(&b, &format!("{} {name}", tr("New password for")), false, tr("Change"), move |a| {
            (vec!["password".into(), id.clone()], a.password)
        });
    });
    if !me {
        let s = gtk::Switch::builder().active(p.admin).valign(gtk::Align::Center).tooltip_text(tr("Administrator")).build();
        s.update_property(&[Property::Label(&format!("{}: {}", tr("Administrator"), p.name))]);
        let (b, id) = (page.clone(), p.id.clone());
        s.connect_active_notify(move |s| {
            run(&b, vec!["admin".into(), id.clone(), if s.is_active() { "on" } else { "off" }.into()], String::new())
        });
        ends.append(&s);
        if !p.admin {
            let limit = gtk::Button::builder().label(tr("Limits")).valign(gtk::Align::Center).build();
            limit.update_property(&[Property::Description(&p.name)]);
            let (b, p) = (page.clone(), p.clone());
            limit.connect_clicked(move |_| {
                let b2 = b.clone();
                limits::open(window(&b).as_ref(), &p, move |words| run(&b2, words, String::new()));
            });
            ends.append(&limit);
        }
        let remove = icon_button("user-trash-symbolic", &format!("{} {}", tr("Remove"), p.name));
        let (b, p) = (page.clone(), p.clone());
        remove.connect_clicked(move |_| remove_somebody(&b, &p));
        ends.append(&remove);
    }
    ends.append(&password);
    let left = limits::summary(&p.id).map_or(String::new(), |t| format!(" · {t}"));
    let what = if p.admin { tr("Administrator: may install programs and change the PC") } else { tr("Uses the PC, can't change it") };
    fact(&p.name, &format!("{}{} · {what}{left}", p.id, if me { format!(" ({})", tr("you")) } else { String::new() }), &ends)
}

fn window(page: &gtk::Box) -> Option<gtk::Window> {
    page.root().and_downcast()
}

/// Runs `iter people …` as administrator. The password goes in through its input, never in the command.
fn run(page: &gtk::Box, words: Vec<String>, password: String) {
    let page = page.clone();
    glib::spawn_future_local(async move {
        let done = gio::spawn_blocking(move || {
            let mut c = Command::new("pkexec")
                .args(["/usr/bin/iter", "people"])
                .args(words)
                .stdin(Stdio::piped())
                .stderr(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .map_err(|e| e.to_string())?;
            if let Some(mut i) = c.stdin.take() {
                // It may have ended already, such as when the user said no.
                let _ = i.write_all(format!("{password}\n").as_bytes());
            }
            let o = c.wait_with_output().map_err(|e| e.to_string())?;
            match o.status.code() {
                // 126: the question for the administrator's password was closed.
                Some(0 | 126) => Ok(()),
                _ => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
            }
        });
        if let Err(e) = done.await.unwrap_or_else(|_| Err(String::new())) {
            gtk::AlertDialog::builder()
                .modal(true)
                .message(tr("This couldn't be changed"))
                .detail(tr(&e))
                .build()
                .show(window(&page).as_ref());
        }
        draw(&page);
    });
}

struct Answers {
    login: String,
    name: String,
    admin: bool,
    password: String,
}

/// A small window with the password twice, and for somebody new also the names.
fn ask(page: &gtk::Box, head: &str, new: bool, yes: String, then: impl Fn(Answers) -> (Vec<String>, String) + 'static) {
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
        .margin_top(20)
        .margin_bottom(20)
        .margin_start(22)
        .margin_end(22)
        .build();
    let title = gtk::Label::builder().label(head).wrap(true).xalign(0.0).build();
    title.add_css_class("heading");
    b.append(&title);
    let field = |words: &str, w: &gtk::Widget| {
        let l = gtk::Label::builder().label(words).xalign(0.0).mnemonic_widget(w).build();
        w.update_property(&[Property::Label(words)]);
        b.append(&l);
        b.append(w);
    };
    let (name, login) = (gtk::Entry::new(), gtk::Entry::builder().max_length(31).build());
    let admin = gtk::CheckButton::with_label(&tr("May install programs and change the PC"));
    if new {
        field(&tr("Name"), name.upcast_ref());
        field(&tr("Name to log in with"), login.upcast_ref());
        let l = login.clone();
        name.connect_changed(move |n| l.set_text(&people::suggest(&n.text())));
    }
    let secret = || gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).build();
    let (one, two) = (secret(), secret());
    field(&tr("Password"), one.upcast_ref());
    field(&tr("The same password again"), two.upcast_ref());
    if new {
        b.append(&admin);
    }
    let says = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).accessible_role(gtk::AccessibleRole::Alert).build();
    says.add_css_class("bad");
    b.append(&says);
    let line = gtk::Box::builder().spacing(8).halign(gtk::Align::End).margin_top(6).build();
    let (no, ok) = (gtk::Button::with_label(&tr("Cancel")), gtk::Button::with_label(&yes));
    ok.add_css_class("suggested-action");
    line.append(&no);
    line.append(&ok);
    b.append(&line);
    let w = gtk::Window::builder().modal(true).title(head).resizable(false).default_width(380).child(&b).build();
    w.set_transient_for(window(page).as_ref());
    w.set_default_widget(Some(&ok));
    let win = w.clone();
    no.connect_clicked(move |_| win.destroy());
    let (win, page) = (w.clone(), page.clone());
    ok.connect_clicked(move |_| {
        let bad = |text: String| {
            says.set_label(&text);
            says.set_visible(true);
        };
        if new && (name.text().trim().is_empty() || login.text().is_empty()) {
            return bad(tr("A name is needed."));
        }
        if one.text().is_empty() {
            return bad(tr("A password is needed."));
        }
        if one.text() != two.text() {
            return bad(tr("The two passwords aren't the same."));
        }
        let (words, password) = then(Answers {
            login: login.text().to_string(),
            name: name.text().trim().to_string(),
            admin: admin.is_active(),
            password: one.text().to_string(),
        });
        // Not kept a moment longer than needed.
        one.set_text("");
        two.set_text("");
        win.destroy();
        run(&page, words, password);
    });
    w.present();
}

fn add_somebody(page: &gtk::Box) {
    ask(page, &tr("Add somebody"), true, tr("Add"), |a| {
        let mut words = vec!["add".to_string(), a.login, a.name];
        if a.admin {
            words.push("--admin".into());
        }
        (words, a.password)
    });
}

fn remove_somebody(page: &gtk::Box, p: &Person) {
    let ask = gtk::AlertDialog::builder()
        .modal(true)
        .message(format!("{} {}?", tr("Remove"), p.name))
        .detail(tr("Their files can stay in /home, or go for good."))
        .buttons([tr("Cancel"), tr("Remove, keep the files"), tr("Remove with all files")])
        .cancel_button(0)
        .default_button(0)
        .build();
    let (b, id) = (page.clone(), Rc::new(p.id.clone()));
    ask.choose(window(page).as_ref(), gio::Cancellable::NONE, move |r| {
        let mut words = vec!["remove".to_string(), id.to_string()];
        match r {
            Ok(1) => {}
            Ok(2) => words.push("--files".into()),
            _ => return,
        }
        run(&b, words, String::new());
    });
}
