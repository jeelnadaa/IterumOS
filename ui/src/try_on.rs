// SPDX-License-Identifier: GPL-3.0-or-later
//! Pointing at something shows it on the real desktop, and moving away brings the old one back (SPEC section 5.11).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::{glib, prelude::*};
use iterum_config::Change;
use iterum_schema::Value;

use crate::Live;

/// Who only passes over something doesn't want to see it.
const REST: Duration = Duration::from_millis(280);
/// On the way from one to the next, the old look shall not come back for a moment.
const LEAVE: Duration = Duration::from_millis(160);

thread_local! {
    static WAITS: RefCell<Option<glib::SourceId>> = const { RefCell::new(None) };
}

fn later(after: Duration, f: impl FnOnce() + 'static) {
    let id = glib::timeout_add_local_once(after, move || {
        WAITS.take();
        f();
    });
    if let Some(old) = WAITS.replace(Some(id)) {
        old.remove();
    }
}

pub fn change(component: &str, key: &str, value: Value) -> Change {
    Change { component: component.into(), key: key.into(), value: Some(value) }
}

/// Shows `what` while the pointer rests on a widget. With the keys nothing is shown by itself: that would change the whole
/// desktop with each step through a list.
pub fn on(live: &Live, widget: &impl IsA<gtk::Widget>, what: impl Fn() -> Vec<Change> + 'static) {
    let what = Rc::new(what);
    let shown = Rc::new(Cell::new(false));
    let motion = gtk::EventControllerMotion::new();
    let (l, s) = (live.clone(), shown.clone());
    motion.connect_enter(move |_, _, _| {
        let (l, s, what) = (l.clone(), s.clone(), what.clone());
        later(REST, move || match l.preview(&what()) {
            Ok(()) => s.set(true),
            Err(e) => eprintln!("It can't be shown: {e}"),
        });
    });
    let (l, s) = (live.clone(), shown.clone());
    motion.connect_leave(move |_| {
        let l = l.clone();
        s.set(false);
        later(LEAVE, move || l.end_preview());
    });
    widget.add_controller(motion);
    let l = live.clone();
    widget.as_ref().connect_unmap(move |_| {
        if shown.take() {
            l.end_preview();
        }
    });
}
