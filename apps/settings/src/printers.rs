// SPDX-License-Identifier: GPL-3.0-or-later
//! Printers and what waits for them. The same as `iterumctl printers`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iterum_system::printers::{self, Job, Printer, Printers, State};
use iterum_ui::controls::{fact, icon_button};
use iterum_ui::tr;

use crate::look::card;

struct Page {
    all: gtk::Box,
    error: gtk::Label,
    shown: RefCell<Option<Printers>>,
    busy: Cell<bool>,
}

pub fn page() -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let error = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).accessible_role(gtk::AccessibleRole::Alert).build();
    error.add_css_class("bad");
    let all = gtk::Box::new(gtk::Orientation::Vertical, 12);
    column.append(&error);
    column.append(&all);
    column.append(&add_one());
    let p = Rc::new(Page { all, error, shown: RefCell::default(), busy: Cell::default() });
    p.look();
    let weak = Rc::downgrade(&p);
    glib::timeout_add_local(Duration::from_secs(3), move || {
        let Some(p) = weak.upgrade() else { return glib::ControlFlow::Break };
        if p.all.is_mapped() {
            p.look();
        }
        glib::ControlFlow::Continue
    });
    let keep = RefCell::new(Some(p));
    column.connect_unrealize(move |_| drop(keep.take()));
    column.upcast()
}

impl Page {
    /// Asks again what there is. The answer can take a moment, so it is waited for elsewhere.
    fn look(self: &Rc<Self>) {
        if self.busy.replace(true) {
            return;
        }
        let me = self.clone();
        glib::spawn_future_local(async move {
            let now = gio::spawn_blocking(printers::read).await.unwrap_or_else(|_| Err(String::new())).unwrap_or_default();
            me.busy.set(false);
            if me.shown.borrow().as_ref() != Some(&now) {
                me.shown.replace(Some(now));
                me.draw();
            }
        });
    }

    fn act(self: &Rc<Self>, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
        self.error.set_visible(false);
        let me = self.clone();
        glib::spawn_future_local(async move {
            if let Err(e) = gio::spawn_blocking(f).await.unwrap_or_else(|_| Err(String::new())) {
                me.error.set_label(&tr(&e));
                me.error.set_visible(true);
            }
            me.shown.replace(None);
            me.look();
        });
    }

    fn draw(self: &Rc<Self>) {
        while let Some(c) = self.all.first_child() {
            self.all.remove(&c);
        }
        let now = self.shown.borrow().clone().unwrap_or_default();
        if now.printers.is_empty() {
            let help = tr("Switch it on. In the same network, or on a cable, it shows up here by itself and needs no driver.");
            self.all.append(&card([fact(&tr("No printer found"), &help, &gtk::Label::new(None))]));
        } else {
            self.all.append(&card(now.printers.iter().map(|p| self.printer(p))));
        }
        if !now.jobs.is_empty() {
            let title = gtk::Label::builder().label(tr("Waiting")).xalign(0.0).accessible_role(gtk::AccessibleRole::Heading).build();
            title.add_css_class("heading");
            self.all.append(&title);
            self.all.append(&card(now.jobs.iter().map(|j| self.job(j))));
        }
    }

    fn printer(self: &Rc<Self>, p: &Printer) -> gtk::ListBoxRow {
        let ends = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let button = |words: String| {
            let b = gtk::Button::builder().child(&gtk::Label::new(Some(&words))).valign(gtk::Align::Center).build();
            b.update_property(&[Property::Label(&format!("{words}: {}", p.name))]);
            b
        };
        let on = |b: &gtk::Button, f: fn(&Printer) -> Result<(), String>| {
            let (me, p) = (self.clone(), p.clone());
            b.connect_clicked(move |_| {
                let p = p.clone();
                me.act(move || f(&p));
            });
        };
        if !p.nearby {
            let b = icon_button("user-trash-symbolic", &format!("{} {}", tr("Remove"), p.name));
            on(&b, printers::remove);
            ends.append(&b);
        }
        if p.state == State::Stopped {
            let b = button(tr("Go on"));
            on(&b, printers::resume);
            ends.append(&b);
        }
        let test = button(tr("Test page"));
        on(&test, |p| printers::test_page(p).map(|_| ()));
        ends.append(&test);
        if !p.standard {
            let b = button(tr("Use always"));
            on(&b, printers::choose);
            ends.append(&b);
        }
        let state = match p.state {
            State::Ready => tr("Ready"),
            State::Printing => tr("Printing"),
            State::Stopped => tr("Stopped"),
        };
        let parts = [if p.standard { tr("Used always") } else { String::new() }, state, tr(&p.problem), p.model.clone()];
        let help = parts.iter().filter(|t| !t.is_empty()).map(String::as_str).collect::<Vec<_>>().join(" · ");
        fact(&p.name, &help, &ends)
    }

    fn job(self: &Rc<Self>, j: &Job) -> gtk::ListBoxRow {
        let b = icon_button("window-close-symbolic", &format!("{} {}", tr("Don't print"), j.id));
        let (me, id) = (self.clone(), j.id.clone());
        b.connect_clicked(move |_| {
            let id = id.clone();
            me.act(move || printers::cancel(&id));
        });
        fact(&j.id, &format!("{} · {}", j.who, iterum_system::load::size(j.bytes)), &b)
    }
}

/// For a printer that isn't found by itself.
fn add_one() -> gtk::Widget {
    let name = gtk::Entry::builder().placeholder_text(tr("Name")).valign(gtk::Align::Center).width_chars(10).build();
    let address = gtk::Entry::builder().placeholder_text("192.168.1.20").valign(gtk::Align::Center).width_chars(13).build();
    name.update_property(&[Property::Label(&tr("Name of the printer"))]);
    address.update_property(&[Property::Label(&tr("Address of the printer"))]);
    let ok = gtk::Button::builder().label(tr("Add")).valign(gtk::Align::Center).build();
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    line.append(&name);
    line.append(&address);
    line.append(&ok);
    let says = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).accessible_role(gtk::AccessibleRole::Alert).build();
    says.add_css_class("bad");
    let b = gtk::Box::new(gtk::Orientation::Vertical, 8);
    b.append(&card([fact(&tr("By its address"), &tr("Only when it isn't found by itself"), &line)]));
    b.append(&says);
    let (n, a) = (name.clone(), address.clone());
    let go = Rc::new(move |b: &gtk::Button| {
        let (n, a, b, says) = (n.clone(), a.clone(), b.clone(), says.clone());
        b.set_sensitive(false);
        glib::spawn_future_local(async move {
            let (name, address) = (n.text().to_string(), a.text().to_string());
            let r = gio::spawn_blocking(move || printers::add(&name, &address)).await.unwrap_or_else(|_| Err(String::new()));
            b.set_sensitive(true);
            says.set_visible(r.is_err());
            match r {
                Ok(()) => {
                    n.set_text("");
                    a.set_text("");
                }
                Err(e) => says.set_label(&tr(&e)),
            }
        });
    });
    let g = go.clone();
    ok.connect_clicked(move |b| g(b));
    address.connect_activate(move |_| go(&ok));
    b.upcast()
}
