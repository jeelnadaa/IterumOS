// SPDX-License-Identifier: GPL-3.0-or-later
//! Runs operations in the background, shows how far they are, and remembers how to take them back.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gtk::{gio, glib, pango, prelude::*};
use iterum_ui::tr;

use crate::ops::{self, Job, Progress, Report, Undo};

thread_local! {
    /// Shared by all windows, so Ctrl+Z takes back the last thing, wherever it was done.
    static DONE: RefCell<Vec<Undo>> = RefCell::default();
}
const REMEMBER: usize = 50;

pub fn remember(u: Undo) {
    DONE.with(|d| {
        let mut d = d.borrow_mut();
        d.push(u);
        let extra = d.len().saturating_sub(REMEMBER);
        d.drain(..extra);
    });
}

pub fn last() -> Option<Undo> {
    DONE.with(|d| d.borrow_mut().pop())
}

/// The strip at the bottom with everything that is going on.
pub struct Jobs {
    pub widget: gtk::Box,
    running: Rc<Cell<u32>>,
}

impl Jobs {
    pub fn new() -> Self {
        Self { widget: gtk::Box::new(gtk::Orientation::Vertical, 0), running: Rc::default() }
    }

    pub fn running(&self) -> bool {
        self.running.get() > 0
    }

    /// `undoing` keeps taking something back from being taken back again by the same key.
    pub fn run(&self, title: &str, job: impl FnOnce() -> Job + Send + 'static, undoing: bool, done: impl FnOnce(Report) + 'static) {
        let stop = gio::Cancellable::new();
        let state: Arc<Mutex<Progress>> = Arc::default();
        let line = gtk::Box::builder().spacing(12).margin_top(6).margin_bottom(6).margin_start(14).margin_end(14).build();
        let words = gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .width_chars(34)
            .max_width_chars(34)
            .ellipsize(pango::EllipsizeMode::Middle)
            .build();
        let bar = gtk::ProgressBar::builder().hexpand(true).valign(gtk::Align::Center).build();
        let cancel = gtk::Button::with_label(&tr("Stop"));
        line.append(&words);
        line.append(&bar);
        line.append(&cancel);
        let s = stop.clone();
        cancel.connect_clicked(move |b| {
            s.cancel();
            b.set_sensitive(false);
        });
        let finished = Rc::new(Cell::new(false));
        let (f, w, l, st, t) = (finished.clone(), self.widget.clone(), line.clone(), state.clone(), title.to_string());
        let mut looks = 0;
        glib::timeout_add_local(Duration::from_millis(100), move || {
            if f.get() {
                return glib::ControlFlow::Break;
            }
            looks += 1;
            // Most things are done before anyone could read this.
            if looks == 4 {
                w.append(&l);
            }
            if let Ok(p) = st.lock() {
                words.set_label(&if p.name.is_empty() { t.clone() } else { format!("{t}: {}", p.name) });
                if p.total > 0 { bar.set_fraction(p.done as f64 / p.total as f64) } else { bar.pulse() }
            }
            glib::ControlFlow::Continue
        });
        self.running.set(self.running.get() + 1);
        // The program must not end in the middle, even if the last window is closed.
        let hold = gio::Application::default().map(|a| a.hold());
        let (widget, running) = (self.widget.clone(), self.running.clone());
        glib::spawn_future_local(async move {
            let report = gio::spawn_blocking(move || {
                ops::run(&job(), &stop, &mut |p| {
                    if let Ok(mut s) = state.lock() {
                        s.clone_from(p);
                    }
                })
            });
            let report =
                report.await.unwrap_or_else(|_| Report { failed: vec![(String::new(), tr("Something went wrong."))], ..Report::default() });
            finished.set(true);
            running.set(running.get() - 1);
            if line.parent().is_some() {
                widget.remove(&line);
            }
            if let Some(u) = report.undo.clone().filter(|_| !undoing) {
                remember(u);
            }
            done(report);
            drop(hold);
        });
    }
}
