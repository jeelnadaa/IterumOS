// SPDX-License-Identifier: GPL-3.0-or-later
//! A program as a card, and the button that gets it.

use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gio, pango, prelude::*};
use iter::catalog::Program;
use iter::packages::Source;
use iterum_ui::tr;

use crate::work::Job;
use crate::{App, Place};

pub fn picture(p: &Program, size: i32) -> gtk::Image {
    let i = gtk::Image::builder().pixel_size(size).valign(gtk::Align::Center).build();
    match &p.icon {
        Some(f) if f.exists() => crate::pictures::show(&i, f),
        _ => i.set_icon_name(Some("application-x-executable")),
    }
    i
}

/// Whether it runs in a sandbox. The most important thing to know before getting it.
pub fn trust(p: &Program) -> gtk::Box {
    let safe = p.source == Some(Source::Flathub);
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    b.add_css_class("trust");
    if !safe {
        b.add_css_class("open");
    }
    b.append(&gtk::Image::from_icon_name(if safe { "security-high-symbolic" } else { "avatar-default-symbolic" }));
    b.append(&gtk::Label::new(Some(&if safe { tr("Sandboxed") } else { tr("Full access") })));
    b.set_tooltip_text(Some(&if safe {
        tr("It only reaches what it asks for")
    } else {
        tr("It may do everything you may do. The packages are tested by Arch Linux.")
    }));
    b
}

/// Starts a program by its name in the Start menu.
pub fn start(id: &str) {
    if let Some(a) =
        gio::AppInfo::all().into_iter().find(|a| a.id().is_some_and(|i| i.trim_end_matches(".desktop").eq_ignore_ascii_case(id)))
    {
        let _ = a.launch(&[], gio::AppLaunchContext::NONE);
    }
}

fn startable(id: &str) -> bool {
    gio::AppInfo::all().iter().any(|a| a.id().is_some_and(|i| i.trim_end_matches(".desktop").eq_ignore_ascii_case(id)))
}

/// "Get", a wheel while it is on its way, then "Open".
pub fn get(app: &Rc<App>, p: &Program) -> gtk::Button {
    let b = gtk::Button::builder().valign(gtk::Align::Center).build();
    b.add_css_class("get");
    let (a, q) = (app.clone(), p.clone());
    let show = Rc::new({
        let b = b.downgrade();
        let (app, p) = (Rc::downgrade(app), p.clone());
        move || {
            let (Some(b), Some(app)) = (b.upgrade(), app.upgrade()) else { return };
            let (busy, has) = (app.work.busy(&p.install), app.work.has(&p.install));
            let words = if busy {
                tr("Working…")
            } else if !has {
                tr("Get")
            } else if startable(&p.file) {
                tr("Open")
            } else {
                tr("Installed")
            };
            if busy {
                b.set_child(Some(&gtk::Spinner::builder().spinning(true).width_request(18).height_request(18).build()));
            } else {
                b.set_child(Some(&gtk::Label::new(Some(&words))));
            }
            if has && !busy {
                b.add_css_class("done")
            } else {
                b.remove_css_class("done")
            }
            b.set_sensitive(!busy && (!has || startable(&p.file)));
            b.update_property(&[Property::Label(&format!("{words}: {}", p.name))]);
        }
    });
    show();
    let (s, mine) = (show, p.install.clone());
    let alive = b.downgrade();
    app.work.listen(move |job, _| {
        if alive.upgrade().is_some() && matches!(job, Job::Install(n) | Job::Remove(n) if *n == mine) {
            s();
        }
    });
    b.connect_clicked(move |_| {
        if a.work.has(&q.install) {
            start(&q.file);
        } else {
            a.work.add(Job::Install(q.install.clone()));
        }
    });
    b
}

pub fn card(app: &Rc<App>, p: &Program) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 13);
    row.add_css_class("program");
    row.append(&picture(p, 50));
    let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
    let name =
        gtk::Label::builder().label(&p.name).xalign(0.0).ellipsize(pango::EllipsizeMode::End).max_width_chars(1).hexpand(true).build();
    name.add_css_class("name");
    let about =
        gtk::Label::builder().label(&p.summary).xalign(0.0).ellipsize(pango::EllipsizeMode::End).max_width_chars(1).hexpand(true).build();
    about.add_css_class("about");
    about.set_tooltip_text(Some(&p.summary));
    words.append(&name);
    words.append(&about);
    words.append(&trust(p));
    row.append(&words);
    row.append(&get(app, p));
    let click = gtk::GestureClick::new();
    let (a, q) = (app.clone(), p.clone());
    click.connect_released(move |_, _, _, _| a.go(Place::Program(Box::new(q.clone()))));
    words.add_controller(click);
    row.upcast()
}

/// Cards in one, two or three columns. Only as many as can be seen are made; the rest follows when
/// the page is scrolled, because some sections have hundreds.
pub fn grid(app: &Rc<App>, programs: Vec<Program>) -> gtk::Widget {
    const STEP: usize = 24;
    let f = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(true)
        .min_children_per_line(1)
        .max_children_per_line(3)
        .column_spacing(10)
        .row_spacing(10)
        .valign(gtk::Align::Start)
        .activate_on_single_click(false)
        .build();
    f.add_css_class("programs");
    let left = std::cell::RefCell::new(programs.into_iter());
    let app = app.clone();
    let grid = f.downgrade();
    let more = Rc::new(move || {
        let Some(f) = grid.upgrade() else { return false };
        let next: Vec<Program> = left.borrow_mut().by_ref().take(STEP).collect();
        for p in &next {
            let c = gtk::FlowBoxChild::builder().child(&card(&app, p)).build();
            c.set_width_request(270);
            c.update_property(&[Property::Label(&format!("{}. {}", p.name, p.summary))]);
            let (a, q) = (app.clone(), p.clone());
            c.connect_activate(move |_| a.go(Place::Program(Box::new(q.clone()))));
            f.append(&c);
        }
        next.len() == STEP
    });
    more();
    // Near the end of what is there, the next ones are made.
    f.connect_map(move |f| {
        let Some(s) = f.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>() else { return };
        let (more, alive) = (more.clone(), f.downgrade());
        s.vadjustment().connect_value_changed(move |v| {
            if alive.upgrade().is_some() && v.value() + v.page_size() * 2.0 > v.upper() {
                more();
            }
        });
    });
    f.upcast()
}
