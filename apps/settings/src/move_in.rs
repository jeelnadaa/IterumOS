// SPDX-License-Identifier: GPL-3.0-or-later
//! "Move in": files, bookmarks and the wallpaper from the system used before. The same as `iterumctl move-in`.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gtk::{gio, glib, prelude::*};
use iterum_schema::Value;
use iterum_system::load::size;
use iterum_system::move_in::{self as old, From, Person, Report};
use iterum_ui::controls::{fact, named_button};
use iterum_ui::{Live, tr};

use crate::look::card;

pub fn page(live: &Live) -> gtk::Widget {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let (live, to) = (live.clone(), all.clone());
    glib::spawn_future_local(async move {
        let found = gio::spawn_blocking(|| {
            let drives = iterum_system::drives::read().unwrap_or_default();
            // Its own drive has the user's own files, which are here already.
            let old: Vec<Person> =
                drives.iter().filter(|d| !d.folder.is_empty() && !d.system).flat_map(|d| old::people(d.folder.as_ref())).collect();
            let closed = drives
                .iter()
                .any(|d| d.folder.is_empty() && !d.system && ["ntfs", "BitLocker", "ext4", "btrfs"].contains(&d.format.as_str()));
            (old, closed)
        })
        .await;
        let Ok((people, closed)) = found else { return };
        for p in &people {
            to.append(&card(rows(&live, p)));
        }
        if people.is_empty() || closed {
            let (title, help) = if people.is_empty() {
                (tr("Nobody found"), tr("Connect the drive of the other system first, such as the one of Windows, and come back."))
            } else {
                (tr("Another drive isn't connected"), tr("Somebody else's files may be on it"))
            };
            let b = named_button(&tr("Drives"), &tr("Show the drives"));
            b.connect_clicked(|_| {
                let _ = std::process::Command::new("iterum-settings").arg("storage").spawn();
            });
            to.append(&card([fact(&title, &help, &b)]));
        }
    });
    all.upcast()
}

/// The own folder with this name, wherever the user put it.
fn here(name: &str) -> PathBuf {
    use glib::UserDirectory as U;
    let which = match name {
        "Desktop" => U::Desktop,
        "Downloads" => U::Downloads,
        "Pictures" => U::Pictures,
        "Music" => U::Music,
        "Videos" => U::Videos,
        _ => U::Documents,
    };
    // Where a folder is missing, the system names the home folder instead.
    glib::user_special_dir(which).filter(|p| *p != glib::home_dir()).unwrap_or_else(|| glib::home_dir().join(name))
}

fn system(f: From) -> &'static str {
    match f {
        From::Windows => "Windows",
        From::Mac => "Mac",
        From::Linux => "Linux",
    }
}

fn rows(live: &Live, p: &Person) -> Vec<gtk::ListBoxRow> {
    let mut rows = vec![fact(&p.name, &format!("{} · {}", system(p.from), p.home.display()), &gtk::Label::new(None))];
    if !p.folders.is_empty() {
        rows.push(files(p));
    }
    if !p.bookmarks.is_empty() {
        let b = named_button(&tr("Bring over"), &format!("{}: {}", tr("Bring over the bookmarks"), p.name));
        let mut names: Vec<&str> = p.bookmarks.iter().map(|b| b.0.as_str()).collect();
        names.dedup();
        let p2 = p.clone();
        b.connect_clicked(move |b| {
            let said = match old::bookmarks(&p2, &here("Documents")) {
                Ok(l) if l.is_empty() => tr("There are none"),
                Ok(l) => {
                    let n: usize = l.iter().map(|x| x.1).sum();
                    format!("{n} · {}", tr("In Documents. Import them in Firefox: Bookmarks, Manage, Import."))
                }
                Err(e) => tr(&e),
            };
            say(b, &said);
        });
        rows.push(fact(&tr("Bookmarks"), &names.join(", "), &b));
    }
    if p.wallpaper.is_some() {
        let b = named_button(&tr("Use it"), &format!("{}: {}", tr("Use the wallpaper"), p.name));
        let (p2, live) = (p.clone(), live.clone());
        b.connect_clicked(move |b| {
            let done = old::wallpaper(&p2, &here("Pictures")).and_then(|f| {
                live.set("wallpaper", "picture", Some(Value::Text(f.to_string_lossy().into_owned()))).map_err(|e| e.to_string())
            });
            say(b, &done.map_or_else(|e| tr(&e), |()| tr("Done")));
        });
        rows.push(fact(&tr("Wallpaper"), &tr("The picture that is behind everything there"), &b));
    }
    rows
}

/// Writes under the title of the row a button is in what became of it.
fn say(b: &gtk::Button, text: &str) {
    let mut w = b.parent();
    while let Some(x) = w {
        if let Some(l) = find_help(&x) {
            l.set_label(text);
            l.announce(text, gtk::AccessibleAnnouncementPriority::Medium);
            return;
        }
        w = x.parent();
    }
}

fn find_help(w: &gtk::Widget) -> Option<gtk::Label> {
    if w.has_css_class("help") {
        return w.clone().downcast().ok();
    }
    let mut c = w.first_child();
    while let Some(x) = c {
        if let Some(l) = find_help(&x) {
            return Some(l);
        }
        c = x.next_sibling();
    }
    None
}

fn files(p: &Person) -> gtk::ListBoxRow {
    let mut names: Vec<String> = p.folders.iter().map(|f| tr(&f.0)).collect();
    names.dedup();
    let b = named_button(&tr("Copy"), &format!("{}: {}", tr("Copy the files"), p.name));
    let running: Rc<std::cell::RefCell<Option<Arc<AtomicBool>>>> = Rc::default();
    let p = p.clone();
    b.connect_clicked(move |b| {
        if let Some(go) = running.borrow().as_ref() {
            go.store(false, Ordering::Relaxed);
            return;
        }
        let label = |b: &gtk::Button, t: String| b.set_child(Some(&gtk::Label::new(Some(&t))));
        label(b, tr("Stop"));
        let go = Arc::new(AtomicBool::new(true));
        running.replace(Some(go.clone()));
        let now = Arc::new(Mutex::new(Report::default()));
        let (b, running, p, shown) = (b.clone(), running.clone(), p.clone(), now.clone());
        // Tells a few times a second how far it is.
        let (b2, go2) = (b.downgrade(), Rc::downgrade(&running));
        glib::timeout_add_local(Duration::from_millis(400), move || {
            let (Some(b), Some(r)) = (b2.upgrade(), go2.upgrade()) else { return glib::ControlFlow::Break };
            if r.borrow().is_none() {
                return glib::ControlFlow::Break;
            }
            if let Ok(n) = shown.lock() {
                say_quietly(&b, &format!("{} {} · {}", n.copied, tr("files copied"), size(n.bytes)));
            }
            glib::ControlFlow::Continue
        });
        // The folders are asked for here, because GLib knows them only on this side.
        let places: Vec<(String, PathBuf)> = p.folders.iter().map(|f| (f.0.clone(), here(&f.0))).collect();
        glib::spawn_future_local(async move {
            let r = gio::spawn_blocking(move || {
                let to = |n: &str| places.iter().find(|x| x.0 == n).map(|x| x.1.clone()).unwrap_or_default();
                old::files(&p, to, &mut |r, _| {
                    if let Ok(mut n) = now.lock() {
                        (n.copied, n.bytes) = (r.copied, r.bytes);
                    }
                    go.load(Ordering::Relaxed)
                })
            })
            .await
            .unwrap_or_else(|_| Err(String::new()));
            running.replace(None);
            label(&b, tr("Copy"));
            let said = match r {
                Ok(r) => {
                    let mut t = format!("{} {} · {}", r.copied, tr("files copied"), size(r.bytes));
                    if r.same > 0 {
                        t += &format!(" · {} {}", r.same, tr("were here already"));
                    }
                    if let Some(first) = r.failed.first() {
                        t += &format!("\n{} {}: {first}", r.failed.len(), tr("couldn't be read. The first one"));
                    }
                    t
                }
                Err(e) => tr(&e),
            };
            say(&b, &said);
        });
    });
    fact(&tr("Files"), &names.join(", "), &b)
}

fn say_quietly(b: &gtk::Button, text: &str) {
    let mut w = b.parent();
    while let Some(x) = w {
        if let Some(l) = find_help(&x) {
            l.set_label(text);
            return;
        }
        w = x.parent();
    }
}
