// SPDX-License-Identifier: GPL-3.0-or-later
//! Folders, printers and the screen of this PC for others. The same as `iter share` and `iterumctl remote`.

use std::io::Write;
use std::process::{Command, Stdio};

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iter::share::{self, Shared};
use iter::system::Root;
use iterum_system::remote;
use iterum_ui::controls::{fact, icon_button};
use iterum_ui::{Live, tr};

use crate::look::card;
use crate::pc::{says, words};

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

fn draw(b: &gtk::Box, live: &Live) {
    while let Some(c) = b.first_child() {
        b.remove(&c);
    }
    let now: Shared = share::now(&Root::to_read());
    let me = glib::user_name().to_string_lossy().into_owned();
    let host = glib::host_name().to_string();

    b.append(&title(&tr("Folders")));
    let mut rows = Vec::new();
    for f in &now.folders {
        let x = icon_button("list-remove-symbolic", &format!("{}: {}", tr("Don't share any more"), f.name));
        let (page, live, name) = (b.clone(), live.clone(), f.name.clone());
        x.connect_clicked(move |_| run(&page, &live, &["share", "remove", &name], None));
        let may = if f.write { tr("others may change it") } else { tr("others may only read it") };
        rows.push(fact(&f.name, &format!("{} · {may}", f.folder.display()), &x));
    }
    let add = gtk::Button::builder().label(tr("Share a folder")).valign(gtk::Align::Center).build();
    let (page, live2) = (b.clone(), live.clone());
    add.connect_clicked(move |_| choose(&page, &live2));
    let help = if now.folders.is_empty() {
        tr("Other PCs in your network can open it. What is needed for it is installed first")
    } else {
        format!("{} \\\\{host}  ·  smb://{host}.local", tr("In the network it is called"))
    };
    rows.push(fact(&tr("Share a folder"), &help, &add));
    if !now.folders.is_empty() {
        let p = gtk::Button::builder().label(tr("New password")).valign(gtk::Align::Center).build();
        p.update_property(&[Property::Description(&tr("For shared folders"))]);
        let (page, live2) = (b.clone(), live.clone());
        p.connect_clicked(move |_| {
            let (page2, live2) = (page.clone(), live2.clone());
            ask_password(&page, &tr("Password for shared folders"), 6, move |t| run(&page2, &live2, &["share", "password"], Some(t)));
        });
        rows.push(fact(&tr("Password"), &format!("{} {me}", tr("Others need it, together with the name")), &p));
    }
    b.append(&card(rows));

    b.append(&title(&tr("Printers")));
    let s = gtk::Switch::builder().active(now.printers).valign(gtk::Align::Center).build();
    s.update_property(&[Property::Label(&tr("Share the printers"))]);
    let (page, live2) = (b.clone(), live.clone());
    s.connect_active_notify(move |s| run(&page, &live2, &["share", "printers", if s.is_active() { "on" } else { "off" }], None));
    b.append(&card([fact(&tr("Share the printers"), &tr("Other PCs and phones in your network find them by themselves"), &s)]));

    b.append(&title(&tr("This PC from another one")));
    let p = gtk::Button::builder().label(tr("New password")).valign(gtk::Align::Center).build();
    p.update_property(&[Property::Description(&tr("For this PC from another one"))]);
    let (page, live2) = (b.clone(), live.clone());
    p.connect_clicked(move |_| {
        let (page2, live2) = (page.clone(), live2.clone());
        ask_password(&page, &tr("Password for this PC from another one"), 8, move |t| {
            if let Err(e) = remote::set_password(&t) {
                return tell(&page2, &e);
            }
            // Who is connected with the old one is thrown out, and the new one counts at once.
            let on = live2.get::<iterum_components::Remote>().enabled;
            if on {
                let set = |v: bool| live2.set("remote", "enabled", Some(iterum_ui::Value::Bool(v)));
                if let Err(e) = set(false).and_then(|()| set(true)) {
                    eprintln!("{e}");
                }
            }
            draw(&page2, &live2);
        });
    });
    let help = if remote::has_password() {
        format!("{} {me}", tr("Others need it, together with the name"))
    } else {
        tr("Set one first. Without it nobody can come in")
    };
    let where_ = remote::addresses().first().map_or_else(|| tr("No network"), |a| format!("{a}:{}", remote::PORT));
    let mut rows = vec![
        fact(&tr("Password"), &help, &p),
        fact(&tr("Address"), &tr("For a program for VNC on the other side, such as TigerVNC or Connections"), &says(&where_)),
    ];
    let open = iter::firewall::doors("screen").is_ok_and(|d| {
        let now = iter::firewall::open(&Root::to_read());
        d.iter().all(|d| now.contains(d))
    });
    let door = gtk::Switch::builder().active(open).valign(gtk::Align::Center).build();
    door.update_property(&[Property::Label(&tr("Open the firewall for it"))]);
    let (page, live2) = (b.clone(), live.clone());
    door.connect_active_notify(move |s| run(&page, &live2, &["firewall", if s.is_active() { "allow" } else { "forbid" }, "screen"], None));
    rows.push(fact(&tr("Open the firewall for it"), &tr("Without this nobody in the network reaches it"), &door));
    b.append(&card(rows));
}

fn tell(page: &gtk::Box, why: &str) {
    gtk::AlertDialog::builder()
        .modal(true)
        .message(tr("This couldn't be changed"))
        .detail(tr(why))
        .build()
        .show(page.root().and_downcast::<gtk::Window>().as_ref());
}

/// Runs `iter …` as administrator and draws the page again. A password goes in through its input.
fn run(page: &gtk::Box, live: &Live, line: &[&str], secret: Option<String>) {
    let (page, live, mut line) = (page.clone(), live.clone(), words(line));
    if line == ["share", "password"] {
        line.push(glib::user_name().to_string_lossy().into_owned());
    }
    glib::spawn_future_local(async move {
        let r = gio::spawn_blocking(move || {
            let mut c = Command::new("pkexec")
                .arg("/usr/bin/iter")
                .args(&line)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| e.to_string())?;
            if let (Some(mut i), Some(s)) = (c.stdin.take(), secret) {
                let _ = i.write_all(format!("{s}\n").as_bytes());
            }
            let o = c.wait_with_output().map_err(|e| e.to_string())?;
            match o.status.code() {
                Some(0 | 126) => Ok(()),
                _ => Err(String::from_utf8_lossy(&o.stderr).lines().rfind(|l| !l.trim().is_empty()).unwrap_or("").to_string()),
            }
        });
        if let Err(e) = r.await.unwrap_or_else(|_| Err(String::new())) {
            tell(&page, &e);
        }
        draw(&page, &live);
    });
}

fn edges(w: &impl IsA<gtk::Widget>) {
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] {
        m(w.upcast_ref(), 16);
    }
}

fn choose(page: &gtk::Box, live: &Live) {
    let (page, live) = (page.clone(), live.clone());
    let window = page.root().and_downcast::<gtk::Window>();
    glib::spawn_future_local(async move {
        let Ok(f) = gtk::FileDialog::builder().title(tr("Share a folder")).build().select_folder_future(window.as_ref()).await else {
            return;
        };
        if let Some(path) = f.path() {
            ask_how(&page, &live, &path);
        }
    });
}

/// How others see the folder, and whether they may change it.
fn ask_how(page: &gtk::Box, live: &Live, path: &std::path::Path) {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    edges(&column);
    let head = gtk::Label::builder().label(path.display().to_string()).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::Start).build();
    head.add_css_class("heading");
    column.append(&head);
    let name = gtk::Entry::builder().text(path.file_name().unwrap_or_default().to_string_lossy()).activates_default(true).build();
    name.update_property(&[Property::Label(&tr("Name for others"))]);
    let write = gtk::Switch::builder().valign(gtk::Align::Center).build();
    write.update_property(&[Property::Label(&tr("Others may change what is in it"))]);
    column.append(&card([
        fact(&tr("Name for others"), "", &name),
        fact(&tr("Others may change what is in it"), &tr("Also delete it"), &write),
    ]));
    let ends = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
    let (no, ok) = (gtk::Button::with_label(&tr("Cancel")), gtk::Button::with_label(&tr("Share")));
    ok.add_css_class("suggested-action");
    ends.append(&no);
    ends.append(&ok);
    column.append(&ends);
    let w = gtk::Window::builder().title(tr("Share a folder")).modal(true).default_width(440).resizable(false).child(&column).build();
    w.set_transient_for(page.root().and_downcast::<gtk::Window>().as_ref());
    w.set_default_widget(Some(&ok));
    let win = w.downgrade();
    no.connect_clicked(move |_| win.upgrade().into_iter().for_each(|w| w.close()));
    let (page, live, path, win) = (page.clone(), live.clone(), path.display().to_string(), w.downgrade());
    ok.connect_clicked(move |_| {
        let who = format!("--for={}", glib::user_name().to_string_lossy());
        let name = name.text();
        let mut line = vec!["share", "add", &path, &name, &who];
        if write.is_active() {
            line.push("--write");
        }
        run(&page, &live, &line, None);
        win.upgrade().into_iter().for_each(|w| w.close());
    });
    w.present();
}

fn ask_password(page: &gtk::Box, head: &str, least: usize, then: impl Fn(String) + 'static) {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 10);
    edges(&column);
    let field = |name: String| {
        let e = gtk::PasswordEntry::builder().show_peek_icon(true).activates_default(true).build();
        e.update_property(&[Property::Label(&name)]);
        column.append(&gtk::Label::builder().label(&name).xalign(0.0).build());
        column.append(&e);
        e
    };
    let (one, two) = (field(tr("Password")), field(tr("The same password again")));
    let says = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).accessible_role(gtk::AccessibleRole::Alert).build();
    says.add_css_class("bad");
    column.append(&says);
    let ends = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
    let (no, ok) = (gtk::Button::with_label(&tr("Cancel")), gtk::Button::with_label(&tr("Save")));
    ok.add_css_class("suggested-action");
    ends.append(&no);
    ends.append(&ok);
    column.append(&ends);
    let w = gtk::Window::builder().title(head).modal(true).default_width(380).resizable(false).child(&column).build();
    w.set_transient_for(page.root().and_downcast::<gtk::Window>().as_ref());
    w.set_default_widget(Some(&ok));
    let win = w.downgrade();
    no.connect_clicked(move |_| win.upgrade().into_iter().for_each(|w| w.close()));
    let win = w.downgrade();
    ok.connect_clicked(move |_| {
        let bad = |t: String| {
            says.set_label(&t);
            says.set_visible(true);
        };
        if one.text().chars().count() < least {
            return bad(format!("{} {least}", tr("Letters it needs at least:")));
        }
        if one.text() != two.text() {
            return bad(tr("The two passwords aren't the same."));
        }
        let t = one.text().to_string();
        one.set_text("");
        two.set_text("");
        win.upgrade().into_iter().for_each(|w| w.close());
        then(t);
    });
    w.present();
}
