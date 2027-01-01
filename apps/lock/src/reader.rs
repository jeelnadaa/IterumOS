// SPDX-License-Identifier: GPL-3.0-or-later
//! The screen reader at the login screen, where no bar runs that could start it. At the lock screen the one of the
//! session goes on.

use std::cell::RefCell;
use std::process::{Child, Stdio};

use gtk::{gdk, glib, prelude::*};
use iterum_components::ScreenReader;
use iterum_ui::{Live, Value};

thread_local! {
    static RUNS: RefCell<Option<Child>> = const { RefCell::new(None) };
}

pub fn start(live: &Live) {
    follow(live);
    let l = live.clone();
    std::mem::forget(live.on_change(move |changed| {
        if changed.contains(&"screen-reader") {
            follow(&l);
        }
    }));
}

/// The same keys as on the desktop. While the screen is locked, the compositor leaves them to us.
pub fn listen(window: &impl IsA<gtk::Widget>, live: &Live) {
    let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    let live = live.clone();
    keys.connect_key_pressed(move |_, k, _, held| {
        let with = |m: gdk::ModifierType| held.contains(m);
        let enter = matches!(k, gdk::Key::Return | gdk::Key::KP_Enter);
        let asked = with(gdk::ModifierType::SUPER_MASK) && (enter && with(gdk::ModifierType::CONTROL_MASK) || k == gdk::Key::F5);
        if !asked {
            return glib::Propagation::Proceed;
        }
        let on = live.get::<ScreenReader>().enabled;
        if let Err(e) = live.set("screen-reader", "enabled", Some(Value::Bool(!on))) {
            eprintln!("The screen reader can't be switched: {e}");
        }
        glib::Propagation::Stop
    });
    window.add_controller(keys);
}

/// Ends with the login screen, because the session starts its own.
pub fn stop() {
    if let Some(mut c) = RUNS.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

fn follow(live: &Live) {
    stop();
    if live.get::<ScreenReader>().enabled {
        match iterum_ui::alone::command("orca").arg("--replace").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
            Ok(c) => RUNS.set(Some(c)),
            Err(e) => eprintln!("The screen reader doesn't start: {e}"),
        }
    }
}
