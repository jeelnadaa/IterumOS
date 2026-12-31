// SPDX-License-Identifier: GPL-3.0-or-later
//! Setting up a backup, starting one, and getting files back. The same as `iterumctl backup`.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iterum_components::Backup;
use iterum_schema::Value;
use iterum_system::backup::{self as store, Kept, Plan};
use iterum_system::load::size;
use iterum_ui::controls::{fact, named_button};
use iterum_ui::{Live, tr};

use crate::look::card;

struct Page {
    live: Live,
    all: gtk::Box,
    error: gtk::Label,
    busy: Cell<bool>,
}

pub fn page(live: &Live) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let error = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).accessible_role(gtk::AccessibleRole::Alert).build();
    error.add_css_class("bad");
    let all = gtk::Box::new(gtk::Orientation::Vertical, 12);
    column.append(&error);
    column.append(&all);
    let p = Rc::new(Page { live: live.clone(), all, error, busy: Cell::default() });
    p.draw();
    let keep = std::cell::RefCell::new(Some(p));
    column.connect_unrealize(move |_| drop(keep.take()));
    column.upcast()
}

fn plan(b: &Backup) -> Plan {
    Plan { to: b.to.clone(), folders: b.folders.clone(), leave_out: b.leave_out.clone() }
}

fn when(at: u64) -> String {
    glib::DateTime::from_unix_local(at as i64).and_then(|t| t.format("%x, %H:%M")).map(Into::into).unwrap_or_default()
}

impl Page {
    fn say(&self, r: &Result<(), String>) {
        self.error.set_visible(r.is_err());
        self.error.set_label(&r.as_ref().err().map_or(String::new(), |e| tr(e)));
    }

    fn draw(self: &Rc<Self>) {
        while let Some(c) = self.all.first_child() {
            self.all.remove(&c);
        }
        let set: Backup = self.live.get();
        if set.to.is_empty() || !store::has_key() {
            self.all.append(&card([self.set_up()]));
            return;
        }
        self.all.append(&card([self.now(&set)]));
        let title = gtk::Label::builder().label(tr("Get files back")).xalign(0.0).accessible_role(gtk::AccessibleRole::Heading).build();
        title.add_css_class("heading");
        self.all.append(&title);
        let list = gtk::Box::new(gtk::Orientation::Vertical, 12);
        self.all.append(&list);
        let (me, to) = (self.clone(), set.to.clone());
        glib::spawn_future_local(async move {
            let place = to.clone();
            let r = gio::spawn_blocking(move || {
                if store::reachable(&place) { store::list(&place) } else { Err("The drive with the backup isn't connected.".into()) }
            })
            .await;
            let r = r.unwrap_or_else(|_| Err(String::new()));
            match r {
                Ok(all) if !all.is_empty() => list.append(&card(all.iter().take(12).map(|k| me.kept(&to, k)))),
                Ok(_) => list.append(&card([fact(&tr("Nothing is stored yet"), "", &gtk::Label::new(None))])),
                Err(e) => list.append(&card([fact(&tr(&e), &to, &gtk::Label::new(None))])),
            }
        });
    }

    fn set_up(self: &Rc<Self>) -> gtk::ListBoxRow {
        let ends = gtk::Box::new(gtk::Orientation::Vertical, 8);
        ends.set_valign(gtk::Align::Center);
        let entry =
            gtk::PasswordEntry::builder().show_peek_icon(true).placeholder_text(tr("A password for the backup")).width_request(230).build();
        entry.update_property(&[Property::Label(&tr("A password for the backup"))]);
        let choose = named_button(&tr("Choose a folder"), &tr("Choose a folder on another drive"));
        choose.add_css_class("suggested-action");
        ends.append(&entry);
        ends.append(&choose);
        let me = Rc::downgrade(self);
        choose.connect_clicked(move |b| {
            let Some(me) = me.upgrade() else { return };
            let password = entry.text().to_string();
            if password.chars().count() < 8 {
                // Said before choosing a folder, not after.
                me.say(&Err("The password needs at least 8 letters. Without it nobody can open the backup, so it may be long.".into()));
                entry.grab_focus();
                return;
            }
            let window = b.root().and_downcast::<gtk::Window>();
            let b = b.clone();
            glib::spawn_future_local(async move {
                let d = gtk::FileDialog::builder().title(tr("Where the backup goes")).build();
                let Ok(f) = d.select_folder_future(window.as_ref()).await else { return };
                let Some(mut to) = f.path() else { return };
                // In a folder of its own, unless there is a backup already.
                if !to.join("config").exists() {
                    to.push("IterumOS backup");
                }
                me.begin(&b, &to, password);
            });
        });
        fact(
            &tr("No backup yet"),
            &tr(
                "Your files go to another drive, encrypted, and by themselves whenever it is connected. Remember the password: without it nobody can open the backup, not even you.",
            ),
            &ends,
        )
    }

    fn begin(self: &Rc<Self>, b: &gtk::Button, to: &std::path::Path, password: String) {
        b.set_sensitive(false);
        let (me, b, to) = (self.clone(), b.clone(), to.to_string_lossy().into_owned());
        glib::spawn_future_local(async move {
            let place = to.clone();
            let r = gio::spawn_blocking(move || store::begin(&place, &password)).await.unwrap_or_else(|_| Err(String::new()));
            b.set_sensitive(true);
            let r = r.and_then(|()| me.live.set("backup", "to", Some(Value::Text(to))).map_err(|e| e.to_string()));
            me.say(&r);
            if r.is_ok() {
                me.draw();
            }
        });
    }

    fn now(self: &Rc<Self>, set: &Backup) -> gtk::ListBoxRow {
        let ends = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let bar = gtk::ProgressBar::builder().valign(gtk::Align::Center).width_request(110).visible(false).build();
        bar.update_property(&[Property::Label(&tr("How far the backup is"))]);
        let b = named_button(&tr("Back up now"), &tr("Back up now"));
        ends.append(&bar);
        ends.append(&b);
        let me = Rc::downgrade(self);
        let p = plan(set);
        b.connect_clicked(move |b| {
            let Some(me) = me.upgrade().filter(|m| !m.busy.replace(true)) else { return };
            b.set_sensitive(false);
            bar.set_visible(true);
            let part = Arc::new(Mutex::new(0.0f64));
            let (seen, shown, watched) = (part.clone(), bar.downgrade(), Rc::downgrade(&me));
            glib::timeout_add_local(Duration::from_millis(200), move || {
                let (Some(bar), Some(_)) = (shown.upgrade(), watched.upgrade().filter(|m| m.busy.get())) else {
                    return glib::ControlFlow::Break;
                };
                bar.set_fraction(seen.lock().map_or(0.0, |v| *v));
                glib::ControlFlow::Continue
            });
            let p = p.clone();
            glib::spawn_future_local(async move {
                let r = gio::spawn_blocking(move || {
                    store::back_up(&p, |v| {
                        if let Ok(mut x) = part.lock() {
                            *x = v;
                        }
                    })
                })
                .await
                .unwrap_or_else(|_| Err(String::new()));
                me.busy.set(false);
                me.draw();
                me.say(&r.map(drop));
            });
        });
        let last = store::last().filter(|l| l.to == set.to);
        let help = match &last {
            Some(l) if l.error.is_empty() => format!("{} {} · {} {}", tr("Last time:"), when(l.at), size(l.new_bytes), tr("were new")),
            Some(l) => format!("{} {}: {}", tr("Last time:"), when(l.at), tr(&l.error)),
            None => tr("Nothing is stored yet"),
        };
        fact(&set.to, &help, &ends)
    }

    fn kept(self: &Rc<Self>, to: &str, k: &Kept) -> gtk::ListBoxRow {
        let time =
            glib::DateTime::from_iso8601(&k.time, None).ok().and_then(|t| t.to_local().ok()).and_then(|t| t.format("%A, %x, %H:%M").ok());
        let time = time.map_or(k.time.clone(), Into::into);
        let b = named_button(&tr("Get it back"), &format!("{}: {time}", tr("Get it back")));
        let (me, to, id, day) = (Rc::downgrade(self), to.to_string(), k.id.clone(), k.time.chars().take(10).collect::<String>());
        b.connect_clicked(move |b| {
            let Some(me) = me.upgrade() else { return };
            b.set_sensitive(false);
            b.set_child(Some(&gtk::Label::new(Some(&tr("Copying…")))));
            let into: PathBuf = (1..100)
                .map(|n| glib::home_dir().join(if n == 1 { format!("Restored {day}") } else { format!("Restored {day} ({n})") }))
                .find(|p| !p.exists())
                .unwrap_or_else(|| glib::home_dir().join("Restored"));
            let (b, to, id, place) = (b.clone(), to.clone(), id.clone(), into.clone());
            glib::spawn_future_local(async move {
                let r = gio::spawn_blocking(move || store::restore(&to, &id, None, &place)).await.unwrap_or_else(|_| Err(String::new()));
                b.set_sensitive(true);
                b.set_child(Some(&gtk::Label::new(Some(&tr("Get it back")))));
                if r.is_ok() {
                    let window = b.root().and_downcast::<gtk::Window>();
                    gtk::FileLauncher::new(Some(&gio::File::for_path(&into))).launch(window.as_ref(), gio::Cancellable::NONE, |_| {});
                }
                me.say(&r);
            });
        });
        let names: Vec<String> =
            k.paths.iter().filter_map(|p| Some(std::path::Path::new(p).file_name()?.to_string_lossy().into_owned())).collect();
        fact(&time, &names.join(", "), &b)
    }
}
