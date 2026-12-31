// SPDX-License-Identifier: GPL-3.0-or-later
//! The installer with a window. It asks, shows what will happen, and lets
//! `iterum-install` do it.

mod helper;
mod lists;
mod pages;

use gtk::{glib, prelude::*};

pub const APP: &str = "org.iterum.Installer";

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder().application_id(APP).build();
    app.connect_activate(|app| {
        if let Some(w) = app.active_window() {
            w.present();
            return;
        }
        let live = iterum_ui::start(APP);
        iterum_ui::theme::install(&live);
        pages::open(app, live);
    });
    app.run()
}
