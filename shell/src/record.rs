// SPDX-License-Identifier: GPL-3.0-or-later
//! The sign on the bar while the screen is being recorded. A click ends it.

use gtk::accessible::Property;
use gtk::{gio, glib, prelude::*};
use iterum_system::record::{Wish, running, stop};
use iterum_ui::tr;

use crate::shell;

/// Starts recording. The command does the work, so that it goes on if the bar has to start again.
pub fn start(w: &Wish) {
    let mut c = iterum_ui::alone::command("iterumctl");
    c.arg("record");
    if let Some((x, y, width, height)) = w.area {
        c.arg(format!("area={x},{y},{width},{height}"));
    } else if !w.screen.is_empty() {
        c.arg(format!("screen={}", w.screen));
    }
    if w.sound.system {
        c.arg("--sound");
    }
    if w.sound.microphone {
        c.arg("--microphone");
    }
    c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
    glib::spawn_future_local(async move {
        let r = gio::spawn_blocking(move || c.output()).await;
        if let Ok(Ok(o)) = r
            && !o.status.success()
        {
            let why = String::from_utf8_lossy(&o.stderr);
            shell().notes.say("media-record", &tr("Nothing was recorded"), why.trim(), &[], |_| {});
        }
    });
}

fn end() {
    glib::spawn_future_local(async {
        match gio::spawn_blocking(stop).await {
            Ok(Ok(file)) => {
                let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let buttons = [("open", tr("Play")), ("folder", tr("Show in Files"))];
                shell().notes.say("media-record", &tr("The recording is saved"), &name, &buttons, move |b| {
                    if b == "folder" {
                        let mut c = iterum_ui::alone::command("iterum-files");
                        c.arg("--select").arg(&file);
                        crate::apps::spawn(c);
                    } else if let Err(e) =
                        gio::AppInfo::launch_default_for_uri(&gio::File::for_path(&file).uri(), gio::AppLaunchContext::NONE)
                    {
                        eprintln!("{}: {e}", file.display());
                    }
                });
            }
            Ok(Err(e)) => shell().notes.say("media-record", &tr("Nothing was recorded"), &tr(&e), &[], |_| {}),
            Err(_) => {}
        }
    });
}

/// Takes no room while nothing is recorded.
pub fn sign() -> gtk::Widget {
    let line = gtk::Box::builder().spacing(6).build();
    let dot = gtk::Box::builder().width_request(10).height_request(10).valign(gtk::Align::Center).build();
    dot.add_css_class("recording");
    let time = gtk::Label::new(None);
    time.add_css_class("numbers");
    line.append(&dot);
    line.append(&time);
    let b = gtk::Button::builder().child(&line).visible(false).tooltip_text(tr("The screen is being recorded. Click to end.")).build();
    b.connect_clicked(|_| end());
    let weak = b.downgrade();
    let show = move || {
        let Some(b) = weak.upgrade() else { return false };
        let now = running();
        b.set_visible(now.is_some());
        crate::using::screen(&tr("Recording of the screen"), now.is_some());
        if let Some(r) = &now {
            let since = std::time::UNIX_EPOCH + std::time::Duration::from_secs(r.since);
            let s = since.elapsed().map_or(0, |d| d.as_secs());
            let t = format!("{}:{:02}", s / 60, s % 60);
            time.set_label(&t);
            b.update_property(&[Property::Label(&format!("{} {t}", tr("Recording. End it:")))]);
        }
        now.is_some()
    };
    // While nothing is recorded, nothing looks. The file about it tells when one begins.
    if let Some(note) = iterum_system::record::note_file() {
        let _ = note.parent().map(std::fs::create_dir_all);
        if let Ok(m) = gio::File::for_path(&note).monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
            let show = std::rc::Rc::new(show);
            let ticking = std::rc::Rc::new(std::cell::Cell::new(false));
            let begin = move || {
                if show() && !ticking.replace(true) {
                    let (show, ticking) = (show.clone(), ticking.clone());
                    glib::timeout_add_seconds_local(1, move || {
                        if show() {
                            return glib::ControlFlow::Continue;
                        }
                        ticking.set(false);
                        glib::ControlFlow::Break
                    });
                }
            };
            begin();
            m.connect_changed(move |_, _, _, _| begin());
            // It has to live as long as the button.
            let keep = std::cell::RefCell::new(Some(m));
            b.connect_destroy(move |_| drop(keep.take()));
        }
    }
    b.upcast()
}
