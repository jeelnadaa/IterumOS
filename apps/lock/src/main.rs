// SPDX-License-Identifier: GPL-3.0-or-later
//! The lock screen, and with `--login` the login screen.
//!
//! Both cover every screen through the session lock protocol. If this program
//! ends without unlocking, the compositor keeps the screens covered, so a crash
//! never shows the desktop.

mod check;
mod face;
mod reader;

use std::rc::Rc;

use gtk::{gdk, gio, glib, prelude::*};
use gtk4_session_lock as lock;

const HELP: &str = "\
iterum-lock: locks the PC until the password is typed

  iterum-lock            lock this session
  iterum-lock --login    the login screen; started by greetd
";

/// Where the answer to a password comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Unlock,
    Login,
}

fn main() -> glib::ExitCode {
    let mode = match std::env::args().nth(1).as_deref() {
        None => Mode::Unlock,
        Some("--login") => Mode::Login,
        Some(o) => {
            print!("{HELP}");
            return if o == "--help" || o == "-h" { glib::ExitCode::SUCCESS } else { 2.into() };
        }
    };
    iterum_ui::alone::start(false);
    // The portal is for programs in a sandbox. Only asking it for settings would start it, and the lock screen knows them
    // better. That saves 24 MB until a program really needs it.
    gtk::disable_portals();
    let app = gtk::Application::builder().application_id("org.iterum.Lock").flags(gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_activate(move |app| {
        let live = iterum_ui::start("org.iterum.Lock");
        iterum_ui::theme::install(&live);
        face::style();
        if !lock::is_supported() {
            eprintln!("This desktop can't be locked by a program");
            std::process::exit(1);
        }
        let instance = lock::Instance::new();
        let done: Rc<dyn Fn()> = {
            let instance = instance.clone();
            Rc::new(move || {
                instance.unlock();
                // Make sure it arrives, or the PC would stay locked without a lock screen.
                if let Some(d) = gdk::Display::default() {
                    d.sync();
                }
                reader::stop();
                std::process::exit(0);
            })
        };
        if mode == Mode::Login {
            reader::start(&live);
        }
        let faces = face::Faces::new(mode, &live, done);
        let (a, f, l) = (app.clone(), faces.clone(), live.clone());
        instance.connect_monitor(move |i, monitor| {
            let w = f.window(&a);
            if mode == Mode::Login {
                reader::listen(&w, &l);
            }
            i.assign_window_to_monitor(&w, monitor);
        });
        instance.connect_failed(|_| {
            // Another lock screen is already there.
            std::process::exit(0);
        });
        instance.lock();
        std::mem::forget(app.hold());
    });
    app.run_with_args::<&str>(&[])
}
