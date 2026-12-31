// SPDX-License-Identifier: GPL-3.0-or-later
//! Add-ons: which there are, what each may do, and switching them on. The same as `iterumctl addons`.

use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{glib, prelude::*};
use iterum_components::Addons;
use iterum_runtime::{Manifest, manage, manifest};
use iterum_schema::Value;
use iterum_ui::controls::{fact, named_button};
use iterum_ui::{Live, tr};

use crate::look::card;

struct Page {
    live: Live,
    all: gtk::Box,
}

pub fn page(live: &Live) -> gtk::Widget {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let p = Rc::new(Page { live: live.clone(), all: all.clone() });
    p.draw();
    let me = p.clone();
    live.follow(&all, move |changed| {
        if changed.contains(&"addons") {
            me.draw();
        }
    });
    all.upcast()
}

fn put(live: &Live, set: Addons) {
    // First what it may do. The other way round it would start without.
    for (key, list) in [("allow", set.allowed), ("use", set.used)] {
        if let Err(e) = live.set("addons", key, Some(Value::List(list))) {
            eprintln!("add-ons: {e}");
        }
    }
}

impl Page {
    fn draw(self: &Rc<Self>) {
        while let Some(c) = self.all.first_child() {
            self.all.remove(&c);
        }
        let set: Addons = self.live.get();
        let add = named_button(&tr("Add"), &tr("Add an add-on from a folder"));
        let me = self.clone();
        add.connect_clicked(move |b| me.add(b));
        let help = tr("Small extras for the bar, made by anyone. Each can do only what you allow.");
        self.all.append(&card([fact(&tr("Add one"), &help, &add)]));
        for m in manifest::all(&manifest::folders()) {
            self.all.append(&card(self.rows(&set, &Rc::new(m))));
        }
    }

    fn rows(self: &Rc<Self>, set: &Addons, m: &Rc<Manifest>) -> Vec<gtk::ListBoxRow> {
        let on = set.is_on(&m.name);
        let s = gtk::Switch::builder().active(on).valign(gtk::Align::Center).build();
        s.update_property(&[Property::Label(&tr(&m.title))]);
        let (me, who) = (self.clone(), m.clone());
        s.connect_state_set(move |s, on| {
            if on && !who.wants.is_empty() {
                me.ask(s, &who);
                // It stays off until the question is answered.
                return glib::Propagation::Stop;
            }
            put(&me.live, manage::switched(&me.live.get(), &who, on));
            glib::Propagation::Proceed
        });
        let from = [m.author.as_str(), m.version.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ");
        let mut rows = vec![fact(&tr(&m.title), &format!("{} {from}", tr(&m.about)), &s)];
        for r in m.wants.iter().filter(|_| on) {
            let name = tr(&r.plain());
            let s = gtk::Switch::builder().active(set.allows(&m.name, r.words())).valign(gtk::Align::Center).build();
            s.update_property(&[Property::Label(&format!("{}: {name}", tr(&m.title)))]);
            let (live, who, r) = (self.live.clone(), m.clone(), r.clone());
            s.connect_state_set(move |_, on| {
                put(&live, manage::allowed(&live.get(), &who, &r, on));
                glib::Propagation::Proceed
            });
            rows.push(fact(&name, "", &s));
        }
        rows
    }

    /// What it wants, in plain words, before it runs for the first time.
    fn ask(self: &Rc<Self>, s: &gtk::Switch, m: &Rc<Manifest>) {
        let list = m.wants.iter().map(|r| format!("• {}", tr(&r.plain()))).collect::<Vec<_>>().join("\n");
        let q = gtk::AlertDialog::builder()
            .message(format!("{} {}", tr(&m.title), tr("wants to:")))
            .detail(list)
            .buttons([tr("Cancel"), tr("Allow and switch on")])
            .cancel_button(0)
            .default_button(0)
            .modal(true)
            .build();
        let (me, m, s) = (self.clone(), m.clone(), s.clone());
        q.choose(s.clone().root().and_downcast::<gtk::Window>().as_ref(), gtk::gio::Cancellable::NONE, move |r| {
            if r == Ok(1) {
                put(&me.live, manage::switched(&me.live.get(), &m, true));
            } else {
                s.set_active(false);
            }
        });
    }

    fn add(self: &Rc<Self>, b: &gtk::Button) {
        let (me, window) = (self.clone(), b.root().and_downcast::<gtk::Window>());
        glib::spawn_future_local(async move {
            let d = gtk::FileDialog::builder().title(tr("The folder of the add-on")).build();
            let Some(folder) = d.select_folder_future(window.as_ref()).await.ok().and_then(|f| f.path()) else { return };
            match manage::add(&folder) {
                Ok(_) => me.draw(),
                Err(e) => gtk::AlertDialog::builder().message(tr("That is no add-on")).detail(tr(&e)).build().show(window.as_ref()),
            }
        });
    }
}
