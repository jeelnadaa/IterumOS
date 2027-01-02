// SPDX-License-Identifier: GPL-3.0-or-later
//! Tells a child in time that the PC will lock. `iter people tick` counts, this only reads.

use std::cell::Cell;

use gtk::glib;
use iter::limits::{self, Left, Now};
use iter::system::Root;
use iterum_ui::{tr, tr_n};

use crate::shell;

/// How many minutes before the end something is said.
const TOLD: [u32; 3] = [10, 5, 1];

pub fn start() {
    let root = Root::to_read();
    let me = glib::user_name().to_string_lossy().into_owned();
    let last = Cell::new(u32::MAX);
    glib::timeout_add_seconds_local(30, move || {
        // Most people have none, and then this is one look for a file that isn't there.
        let l = limits::of(&root, &me);
        if l.is_empty() {
            return glib::ControlFlow::Continue;
        }
        let Ok(now) = Now::read() else { return glib::ControlFlow::Continue };
        let Left::Minutes(m) = l.left(&limits::used(&root, &me), &now) else { return glib::ControlFlow::Continue };
        if let Some(t) = TOLD.iter().rev().find(|t| m <= **t) {
            if last.replace(*t) > *t {
                let text = tr("Save what you are doing. Everything stays open behind the lock screen.");
                shell().notes.say("alarm", &tr_n("One minute left", "{} minutes left", m.max(1)), &text, &[], |_| {});
            }
        } else {
            last.set(u32::MAX);
        }
        glib::ControlFlow::Continue
    });
}
