// SPDX-License-Identifier: GPL-3.0-or-later
//! The gallery: looks and add-ons of others, with a picture, what they change and what they may do. The same as
//! `iterumctl gallery`. Nothing is asked from the internet before this page is opened.

use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, pango, prelude::*};
use iterum_components::Theme;
use iterum_runtime::gallery::{self as store, Entry, Kind};
use iterum_runtime::{Manifest, manifest};
use iterum_schema::Value;
use iterum_ui::controls::{fact, named_button};
use iterum_ui::{Live, tr};

use crate::look::card;

struct Page {
    live: Live,
    all: gtk::Box,
    words: gtk::Label,
    search: gtk::SearchEntry,
    have: std::cell::RefCell<Vec<Rc<Entry>>>,
}

pub fn page(live: &Live) -> gtk::Widget {
    let top = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let words = gtk::Label::builder().label(tr("Getting the list…")).xalign(0.0).wrap(true).build();
    words.add_css_class("muted");
    let search = gtk::SearchEntry::builder().placeholder_text(tr("Search the gallery")).build();
    search.update_property(&[Property::Label(&tr("Search the gallery"))]);
    let all = gtk::Box::new(gtk::Orientation::Vertical, 12);
    top.append(&search);
    top.append(&words);
    top.append(&all);
    let p = Rc::new(Page { live: live.clone(), all, words, search: search.clone(), have: Default::default() });
    let me = p.clone();
    search.connect_search_changed(move |_| me.draw());
    let me = p.clone();
    live.follow(&top, move |changed| {
        if changed.contains(&"theme") {
            me.draw();
        }
    });
    glib::spawn_future_local(async move {
        match gio::spawn_blocking(store::list).await {
            Ok(Ok(l)) => {
                p.have.replace(l.into_iter().map(Rc::new).collect());
                p.draw();
            }
            Ok(Err(e)) => p.words.set_label(&tr(&e)),
            Err(_) => {}
        }
    });
    top.upcast()
}

impl Page {
    fn draw(self: &Rc<Self>) {
        while let Some(c) = self.all.first_child() {
            self.all.remove(&c);
        }
        let have = self.have.borrow();
        if have.is_empty() {
            return;
        }
        let word = self.search.text().to_lowercase();
        let fits = |e: &&Rc<Entry>| [&tr(&e.title), &tr(&e.about), &e.author].iter().any(|t| t.to_lowercase().contains(&word));
        let found: Vec<_> = have.iter().filter(fits).collect();
        self.words.set_label(&if found.is_empty() {
            tr("Nothing in the gallery fits.")
        } else {
            tr("A look changes only what things look like. An add-on can do only what you allow.")
        });
        for e in found {
            self.all.append(&self.card(e));
        }
    }

    fn card(self: &Rc<Self>, e: &Rc<Entry>) -> gtk::Widget {
        let title = tr(&e.title);
        let here = store::installed(e);
        // One below the other, so that the words beside them keep their room in every language.
        let buttons = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).valign(gtk::Align::Center).build();
        let button = |words: String, name: String, f: fn(&Rc<Self>, &Rc<Entry>, &gtk::Button)| {
            let b = named_button(&words, &name);
            let (me, e) = (self.clone(), e.clone());
            b.connect_clicked(move |b| f(&me, &e, b));
            buttons.append(&b);
            b
        };
        let used = e.kind == Kind::Look && self.live.get::<Theme>().look == e.name;
        match &here {
            None => button(tr("Get"), format!("{} {title}", tr("Get")), Self::get).add_css_class("suggested-action"),
            Some(v) => {
                if *v != e.version {
                    button(tr("Update"), format!("{} {title}", tr("Update")), Self::get);
                }
                if e.kind == Kind::Look {
                    let words = if used { tr("Stop using") } else { tr("Use") };
                    button(words.clone(), format!("{words} {title}"), Self::switch);
                } else {
                    // This program is already open, so it only changes the page.
                    button(tr("Add-ons"), tr("Show add-ons"), |_, _, _| {
                        let _ = std::process::Command::new("iterum-settings").arg("addons").spawn();
                    });
                }
                button(tr("Remove"), format!("{} {title}", tr("Remove")), Self::remove);
            }
        }
        let size = e.files.iter().map(|f| f.size).sum::<u64>().div_ceil(1024);
        let kind = if e.kind == Kind::Look { tr("Look") } else { tr("Add-on") };
        let about = format!("{}\n{kind} · {} · {} · {size} KB", tr(&e.about), e.author, e.license);
        let box_ = gtk::Box::new(gtk::Orientation::Vertical, 0);
        if let Some(p) = e.picture.clone() {
            let pic = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).height_request(220).build();
            pic.add_css_class("gallery-picture");
            pic.set_alternative_text(Some(&format!("{}: {title}", tr("Picture"))));
            box_.append(&pic);
            let pic = pic.downgrade();
            glib::spawn_future_local(async move {
                let Ok(Ok(data)) = gio::spawn_blocking(move || store::file(&p)).await else { return };
                if let (Some(pic), Ok(t)) = (pic.upgrade(), gdk::Texture::from_bytes(&glib::Bytes::from_owned(data))) {
                    pic.set_paintable(Some(&t));
                }
            });
        }
        let inside =
            gtk::Expander::builder().label(if e.kind == Kind::Look { tr("What it changes") } else { tr("What it wants to do") }).build();
        inside.update_property(&[Property::Label(&format!("{}: {title}", inside.label().unwrap_or_default()))]);
        let text = gtk::Label::builder().xalign(0.0).selectable(true).wrap(true).wrap_mode(pango::WrapMode::WordChar).build();
        if e.kind == Kind::Look {
            text.add_css_class("monospace");
        }
        inside.set_child(Some(&text));
        let who = e.clone();
        inside.connect_expanded_notify(move |x| {
            if !x.is_expanded() || !text.label().is_empty() {
                return;
            }
            let (text, who) = (text.clone(), who.clone());
            glib::spawn_future_local(async move { text.set_label(&inside_of(&who).await) });
        });
        let rows = card([fact(&title, &about, &buttons), gtk::ListBoxRow::builder().activatable(false).child(&inside).build()]);
        box_.append(&rows);
        box_.upcast()
    }

    /// Runs something that takes a while and then shows how it is now.
    fn work(self: &Rc<Self>, b: &gtk::Button, f: impl FnOnce() -> Result<(), String> + Send + 'static) {
        b.set_sensitive(false);
        let (me, window) = (self.clone(), b.root().and_downcast::<gtk::Window>());
        glib::spawn_future_local(async move {
            if let Ok(Err(e)) = gio::spawn_blocking(f).await {
                gtk::AlertDialog::builder().message(tr("That didn't work")).detail(tr(&e)).build().show(window.as_ref());
            }
            me.draw();
        });
    }

    fn get(self: &Rc<Self>, e: &Rc<Entry>, b: &gtk::Button) {
        let e = Entry::clone(e);
        self.work(b, move || store::get(&e));
    }

    fn use_look(&self, name: Option<&str>) {
        if let Err(e) = self.live.set("theme", "look", name.map(|n| Value::Text(n.into()))) {
            eprintln!("gallery: {e}");
        }
    }

    fn switch(self: &Rc<Self>, e: &Rc<Entry>, _: &gtk::Button) {
        let used = self.live.get::<Theme>().look == e.name;
        self.use_look((!used).then_some(e.name.as_str()));
    }

    fn remove(self: &Rc<Self>, e: &Rc<Entry>, b: &gtk::Button) {
        // What is in use goes back to how it was first.
        if e.kind == Kind::Look && self.live.get::<Theme>().look == e.name {
            self.use_look(None);
        }
        let e = Entry::clone(e);
        self.work(b, move || store::remove(&e));
    }
}

/// The settings of a look as they are written, or the rights an add-on asks for.
async fn inside_of(e: &Rc<Entry>) -> String {
    let (kind, name) = (e.kind, e.name.clone());
    let Some(f) = e.files.iter().find(|f| f.path.ends_with(".kdl")).cloned() else { return String::new() };
    let text = match gio::spawn_blocking(move || store::file(&f)).await {
        Ok(Ok(d)) => String::from_utf8_lossy(&d).into_owned(),
        Ok(Err(e)) => return tr(&e),
        Err(_) => return String::new(),
    };
    if kind == Kind::Look {
        return text.trim().to_string();
    }
    let at = manifest::folders().into_iter().next().unwrap_or_default().join(name);
    match Manifest::parse(&text, &at) {
        Ok(m) if m.wants.is_empty() => tr("Nothing. It only shows something."),
        Ok(m) => m.wants.iter().map(|r| format!("• {}", tr(&r.plain()))).collect::<Vec<_>>().join("\n"),
        Err(e) => tr(&e),
    }
}
