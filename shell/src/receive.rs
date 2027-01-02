// SPDX-License-Identifier: GPL-3.0-or-later
//! Files that a phone or another PC sends by Bluetooth. Each is asked about, and lands in the downloads.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::{gio, glib};
use iterum_bluetooth::{Bluetooth, files};
use iterum_system::load::size;
use iterum_ui::tr;

use crate::shell;

thread_local! {
    static OPEN: RefCell<Option<files::Receiving>> = const { RefCell::new(None) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Only while Bluetooth is on, so that nothing runs for it on a PC without it.
pub fn start() {
    shell().status.follow(|n| {
        look(n.bluetooth_on);
        true
    });
    std::mem::forget(shell().live.on_change(|_| look(shell().status.now().bluetooth_on)));
}

fn look(on: bool) {
    let wanted = on && shell().live.get::<iterum_components::Bluetooth>().take_files;
    if !wanted {
        drop(OPEN.take());
        return;
    }
    if BUSY.get() || OPEN.with_borrow(Option::is_some) {
        return;
    }
    BUSY.set(true);
    glib::spawn_future_local(async {
        let to = glib::user_special_dir(glib::UserDirectory::Downloads).unwrap_or_else(|| glib::home_dir().join("Downloads"));
        let _ = std::fs::create_dir_all(&to);
        match files::receive(to, offer, done).await {
            Ok(r) => drop(OPEN.replace(Some(r))),
            // Without that part of BlueZ nothing can come, and trying again at each change costs nothing.
            Err(e) => eprintln!("Files by Bluetooth: {e}"),
        }
        BUSY.set(false);
    });
}

fn offer(o: files::Offer, yes: files::Yes) {
    glib::spawn_future_local(async move {
        let known = async { Bluetooth::connect().await.ok()?.read().await.ok()?.device(&o.from).ok().map(|d| d.name.clone()) };
        let who = known.await.unwrap_or_else(|| o.from.clone());
        let text = format!("{} · {}", o.name, size(o.size));
        let buttons = [("yes", tr("Take it")), ("no", tr("Refuse"))];
        let yes = Rc::new(RefCell::new(Some(yes)));
        shell().notes.say("bluetooth-active", &format!("{who} {}", tr("wants to send a file")), &text, &buttons, move |b| {
            // A click on the message itself is no answer, or a wrong click would take it.
            if b != "default"
                && let Some(f) = yes.take()
            {
                f(b == "yes");
            }
        });
    });
}

fn done(o: files::Offer, r: Result<std::path::PathBuf, String>) {
    match r {
        Ok(path) => {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            shell().notes.say("bluetooth-active", &tr("The file has arrived"), &name, &[("open", tr("Show"))], move |_| {
                let f = gtk::FileLauncher::new(Some(&gio::File::for_path(&path)));
                f.open_containing_folder(gtk::Window::NONE, gio::Cancellable::NONE, |r| {
                    if let Err(e) = r {
                        eprintln!("{e}");
                    }
                });
            });
        }
        Err(e) => shell().notes.say("bluetooth-active", &format!("{} {}", tr("Didn't arrive:"), o.name), &tr(&e), &[], |_| {}),
    }
}
