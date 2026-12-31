// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages of the Store.

use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gtk::{gio, glib, prelude::*};
use iter::catalog::{self, Program, Section};
use iter::packages::{self, Source};
use iter::system::Root;
use iter::update::{self, News};
use iterum_ui::controls::fact;
use iterum_ui::tr;

use crate::cards;
use crate::work::Job;
use crate::{App, Place};

pub fn news() -> Option<News> {
    // Another folder is for tests. The window only reads here.
    let root = std::env::var_os("ITERUM_ROOT").map_or_else(Root::default, |r| Root(r.into()));
    let n = update::known(&root);
    (n.checked > 0).then_some(n)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn part(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).accessible_role(gtk::AccessibleRole::Heading).build();
    l.add_css_class("part");
    l
}

fn muted(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
    l.add_css_class("muted");
    l
}

fn card(rows: impl IntoIterator<Item = gtk::ListBoxRow>) -> gtk::ListBox {
    let l = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    l.add_css_class("card");
    for r in rows {
        l.append(&r);
    }
    l
}

/// The programs with these package names, in this order. What isn't in the lists is left out.
fn named(all: &[Program], names: &[&str]) -> Vec<Program> {
    names.iter().filter_map(|n| all.iter().find(|p| p.install == *n)).cloned().collect()
}

pub fn make(app: &Rc<App>, place: &Place) -> gtk::Widget {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 12);
    page.set_hexpand(true);
    page.set_margin_start(18);
    page.set_margin_end(18);
    page.set_margin_bottom(18);
    let all = app.all.borrow().clone();
    if !app.ready.get() {
        let s =
            gtk::Spinner::builder().spinning(true).width_request(32).height_request(32).vexpand(true).valign(gtk::Align::Center).build();
        page.append(&s);
        return page.upcast();
    }
    let list = |programs: Vec<Program>| -> gtk::Widget {
        if programs.is_empty() { muted(&tr("Nothing found")).upcast() } else { cards::grid(app, programs) }
    };
    match place {
        Place::Discover => {
            if all.is_empty() {
                page.append(&muted(&tr("The list of programs isn't there yet. It comes with the first look for updates.")));
                page.append(&look_button(app));
            } else {
                page.append(&banner(app));
                page.append(&part(&tr("Good to begin with")));
                page.append(&list(named(&all, &catalog::GOOD)));
            }
        }
        Place::Theme => {
            let t = catalog::theme_of(now());
            let title = gtk::Label::builder().label(tr(t.title)).xalign(0.0).wrap(true).build();
            title.add_css_class("shop-name");
            page.append(&title);
            page.append(&muted(&tr(t.words)));
            page.append(&list(named(&all, t.programs)));
        }
        Place::Section(s) => page.append(&list(all.iter().filter(|p| Section::of(p) == *s).cloned().collect())),
        Place::Search(words) => page.append(&list(catalog::search(&all, words).into_iter().cloned().collect())),
        Place::Installed => installed(app, &page, &all),
        Place::Updates => updates(app, &page),
        Place::Program(p) => program(app, &page, p),
    }
    page.upcast()
}

fn banner(app: &Rc<App>) -> gtk::Widget {
    let t = catalog::theme_of(now());
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    b.add_css_class("banner");
    let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).hexpand(true).valign(gtk::Align::Center).build();
    let line = |text: &str, class: &str| {
        let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).build();
        l.add_css_class(class);
        l
    };
    words.append(&line(&tr("This week"), "what"));
    words.append(&line(&tr(t.title), "title"));
    words.append(&line(&tr(t.words), "words"));
    let look = gtk::Button::builder().label(tr("Look")).halign(gtk::Align::Start).margin_top(8).build();
    look.add_css_class("cta");
    let a = app.clone();
    look.connect_clicked(move |_| a.go(Place::Theme));
    words.append(&look);
    b.append(&words);
    // The pictures of what is inside say more than a drawing.
    let all = app.all.borrow();
    let shown = gtk::Grid::builder().row_spacing(12).column_spacing(12).valign(gtk::Align::Center).build();
    for (i, p) in named(&all, t.programs).iter().take(6).enumerate() {
        shown.attach(&cards::picture(p, 54), (i % 3) as i32, (i / 3) as i32, 1, 1);
    }
    shown.set_visible(app.wide.get());
    b.append(&shown);
    b.upcast()
}

fn installed(app: &Rc<App>, page: &gtk::Box, all: &[Program]) {
    let mine: Vec<&Program> = all.iter().filter(|p| app.work.has(&p.install)).collect();
    if mine.is_empty() {
        page.append(&muted(&tr("Nothing found")));
        return;
    }
    let rows = mine.into_iter().map(|p| {
        let end = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        end.append(&remove(app, p));
        end.append(&cards::get(app, p));
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 13);
        row.add_css_class("fact");
        row.append(&cards::picture(p, 36));
        let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
        let cut = |text: &str, class: &str| {
            let l = gtk::Label::builder()
                .label(text)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .tooltip_text(text)
                .hexpand(true)
                .build();
            l.add_css_class(class);
            l
        };
        words.append(&cut(&p.name, "what"));
        words.append(&cut(&p.summary, "about"));
        row.append(&words);
        row.append(&end);
        let r = gtk::ListBoxRow::builder().child(&row).build();
        r.update_property(&[gtk::accessible::Property::Label(&format!("{}. {}", p.name, p.summary))]);
        let (a, q) = (app.clone(), p.clone());
        (r, move || a.go(Place::Program(Box::new(q.clone()))))
    });
    let (rows, opens): (Vec<_>, Vec<_>) = rows.unzip();
    let l = card(rows);
    l.connect_row_activated(move |_, r| {
        if let Some(f) = opens.get(r.index() as usize) {
            f();
        }
    });
    page.append(&l);
}

/// What belongs to the system itself. Without it the PC wouldn't be what it is.
fn stays(p: &Program) -> bool {
    p.id.starts_with("org.iterum.") || p.install == "iterum"
}

fn remove(app: &Rc<App>, p: &Program) -> gtk::Button {
    let b = iterum_ui::controls::icon_button("user-trash-symbolic", &format!("{} {}", tr("Remove"), p.name));
    b.set_valign(gtk::Align::Center);
    b.set_visible(app.work.has(&p.install) && !stays(p));
    b.set_sensitive(!app.work.busy(&p.install));
    let (a, p) = (app.clone(), p.clone());
    b.connect_clicked(move |b| {
        let ask = gtk::AlertDialog::builder()
            .modal(true)
            .message(format!("{} {}?", tr("Remove"), p.name))
            .detail(tr("Your own files stay."))
            .buttons([tr("Keep it"), tr("Remove")])
            .cancel_button(0)
            .default_button(0)
            .build();
        let (a, p, w) = (a.clone(), p.clone(), b.root().and_downcast::<gtk::Window>());
        ask.choose(w.as_ref(), gio::Cancellable::NONE, move |r| {
            if r == Ok(1) {
                a.work.add(Job::Remove(p.install.clone()));
            }
        });
    });
    b
}

fn look_button(app: &Rc<App>) -> gtk::Button {
    let busy = app.work.doing(&Job::Check);
    let b = gtk::Button::builder()
        .label(if busy { tr("Looking…") } else { tr("Look for updates") })
        .valign(gtk::Align::Center)
        .halign(gtk::Align::Start)
        .sensitive(!busy)
        .build();
    let a = app.clone();
    b.connect_clicked(move |b| {
        b.set_sensitive(false);
        a.work.add(Job::Check);
    });
    b
}

fn updates(app: &Rc<App>, page: &gtk::Box) {
    let n = news();
    let count = n.as_ref().map_or(0, |n| n.packages.len() + n.flatpaks.len());
    let when = n.as_ref().map_or_else(
        || tr("Never looked"),
        |n| {
            let t = glib::DateTime::from_unix_local(n.checked as i64).and_then(|t| t.format("%x %H:%M")).unwrap_or_default();
            format!("{} {t}", tr("Last look:"))
        },
    );
    let title = if count == 0 { tr("Everything is up to date") } else { format!("{count} {}", tr("updates are ready")) };
    let busy = app.work.doing(&Job::Update);
    let ends = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    ends.append(&look_button(app));
    if count > 0 {
        let b = gtk::Button::builder()
            .label(if busy { tr("Installing…") } else { tr("Install all") })
            .valign(gtk::Align::Center)
            .sensitive(!busy)
            .build();
        b.add_css_class("suggested-action");
        let a = app.clone();
        b.connect_clicked(move |b| {
            b.set_sensitive(false);
            a.work.add(Job::Update);
        });
        ends.append(&b);
    }
    page.append(&card([fact(&title, &when, &ends)]));
    let Some(n) = n.filter(|_| count > 0) else { return };
    page.append(&muted(&tr("The state before is kept. If something doesn't work afterwards, the PC can go back to it.")));
    let names: Vec<&str> = n.packages.iter().map(|(p, _, _)| p.as_str()).collect();
    if update::wants_restart(&names) {
        page.append(&muted(&tr("After these updates the PC should be restarted.")));
    }
    if !n.notes.trim().is_empty() {
        page.append(&muted(&n.notes));
    }
    let end = |text: &str| {
        let l = gtk::Label::builder().label(text).valign(gtk::Align::Center).ellipsize(gtk::pango::EllipsizeMode::Start).build();
        l.add_css_class("muted");
        l
    };
    let all = app.all.borrow();
    let rows = n.packages.iter().map(|(p, old, new)| {
        let name = all.iter().find(|q| q.install == *p).map_or(p.as_str(), |q| q.name.as_str());
        fact(name, "", &end(&format!("{old}  →  {new}")))
    });
    page.append(&card(rows.chain(n.flatpaks.iter().map(|f| fact(f, "", &end(&tr("Sandboxed")))))));
}

fn program(app: &Rc<App>, page: &gtk::Box, p: &Program) {
    let head = gtk::Box::new(gtk::Orientation::Horizontal, 18);
    head.append(&cards::picture(p, 84));
    let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(3).hexpand(true).valign(gtk::Align::Center).build();
    let name = gtk::Label::builder().label(&p.name).xalign(0.0).wrap(true).build();
    name.add_css_class("shop-name");
    words.append(&name);
    if !p.developer.is_empty() {
        words.append(&muted(&p.developer));
    }
    words.append(&cards::trust(p));
    head.append(&words);
    head.append(&remove(app, p));
    head.append(&cards::get(app, p));
    page.append(&head);
    let summary = gtk::Label::builder().label(&p.summary).xalign(0.0).wrap(true).build();
    summary.add_css_class("what");
    page.append(&summary);
    if !p.description.is_empty() {
        page.append(&gtk::Label::builder().label(&p.description).xalign(0.0).wrap(true).selectable(true).can_focus(false).build());
    }

    let facts = card([]);
    let says = |text: &str| gtk::Label::builder().label(text).xalign(1.0).wrap(true).max_width_chars(34).valign(gtk::Align::Center).build();
    let what = if p.source == Some(Source::Flathub) { "Flathub" } else { "Arch Linux" };
    facts.append(&fact(&tr("From"), "", &says(what)));
    if !p.license.is_empty() {
        facts.append(&fact(&tr("Licence"), "", &says(&p.license)));
    }
    if !p.homepage.is_empty() {
        let link = gtk::LinkButton::builder().uri(&p.homepage).label(tr("Open")).valign(gtk::Align::Center).build();
        facts.append(&fact(&tr("Website"), "", &link));
    }
    page.append(&facts);
    // Version, size and rights come from programs that take a moment.
    let (install, flat) = (p.install.clone(), p.source == Some(Source::Flathub));
    let to = facts.downgrade();
    glib::spawn_future_local(async move {
        let read = gio::spawn_blocking(move || {
            (packages::about(&install).unwrap_or_default(), if flat { packages::rights(&install) } else { vec![] })
        });
        let Ok((about, rights)) = read.await else { return };
        let Some(facts) = to.upgrade() else { return };
        let label =
            |text: &str| gtk::Label::builder().label(text).xalign(1.0).wrap(true).max_width_chars(34).valign(gtk::Align::Center).build();
        for (keys, title) in [(["Version", "Version"], tr("Version")), (["Installed Size", "Installed"], tr("Size"))] {
            if let Some((_, v)) = about.iter().find(|(k, _)| keys.contains(&k.as_str())) {
                facts.append(&fact(&title, "", &label(v)));
            }
        }
        if flat {
            let text = if rights.is_empty() { tr("Nothing outside of itself") } else { rights.join("\n") };
            facts.append(&fact(&tr("It may use"), "", &label(&text)));
        }
    });
}
