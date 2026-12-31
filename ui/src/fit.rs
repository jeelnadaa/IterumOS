// SPDX-License-Identifier: GPL-3.0-or-later
//! Finds text that doesn't fit, for tests (SPEC section 4: "Text always fits").
//!
//! With `ITERUM_CHECK_TEXT=1` in the environment a program looks at every label in its windows twice
//! a second and writes each one that is cut to its log. Names of files and windows can be of any
//! length and may end in "…"; words of our own may not, so only those are reported.

use std::cell::RefCell;
use std::collections::HashSet;
use std::time::Duration;

use gtk::{glib, prelude::*};

thread_local! {
    /// Everything `tr` gave out, which is every text that is ours.
    static OURS: RefCell<Option<HashSet<String>>> = const { RefCell::new(None) };
    static TOLD: RefCell<HashSet<String>> = RefCell::default();
    /// Seen in the last look. While a window is being resized its layout is behind for a moment, so
    /// only what is still cut half a second later counts.
    static BEFORE: RefCell<HashSet<String>> = RefCell::default();
}

/// Remembers a text of ours, while a test is looking.
pub(crate) fn ours(text: &str) {
    OURS.with_borrow_mut(|o| {
        if let Some(o) = o {
            o.insert(text.to_string());
        }
    });
}

pub(crate) fn watch() {
    if std::env::var_os("ITERUM_CHECK_TEXT").is_none() {
        return;
    }
    OURS.set(Some(HashSet::new()));
    glib::timeout_add_local(Duration::from_millis(500), || {
        let mut seen = HashSet::new();
        for w in gtk::Window::list_toplevels() {
            if w.is_mapped() {
                look(&w, &w, &mut seen);
            }
        }
        let before = BEFORE.replace(seen.clone());
        for what in seen.intersection(&before) {
            if TOLD.with_borrow_mut(|t| t.insert(what.clone())) {
                eprintln!("{what}");
            }
        }
        glib::ControlFlow::Continue
    });
}

fn look(top: &gtk::Widget, w: &gtk::Widget, seen: &mut HashSet<String>) {
    if let Some(l) = w.downcast_ref::<gtk::Label>() {
        if let Some(why) = fault(top, l) {
            let what = format!(
                "text cut: \"{}\" {why}, in {}",
                l.text(),
                top.downcast_ref::<gtk::Window>().and_then(gtk::Window::title).unwrap_or_default()
            );
            seen.insert(what);
        }
        return;
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        if c.is_mapped() && c.is_child_visible() {
            look(top, &c, seen);
        }
        child = c.next_sibling();
    }
}

/// What needs the most room inside of something, to find the one that has to change.
fn widest(w: &gtk::Widget) -> String {
    let least = |w: &gtk::Widget| w.measure(gtk::Orientation::Horizontal, -1).0;
    let mut path = Vec::new();
    let mut at = w.clone();
    loop {
        let mut child = at.first_child();
        let mut most: Option<gtk::Widget> = None;
        while let Some(c) = child {
            child = c.next_sibling();
            if c.is_visible() && most.as_ref().is_none_or(|m| least(&c) > least(m)) {
                most = Some(c);
            }
        }
        let Some(m) = most else { break };
        path.push(format!("{} {}", m.css_name(), least(&m)));
        at = m;
    }
    path.join(" > ")
}

fn fault(top: &gtk::Widget, l: &gtk::Label) -> Option<String> {
    let text = l.text();
    let known = OURS.with_borrow(|o| o.as_ref().is_some_and(|o| o.contains(text.as_str())));
    if !known || text.is_empty() || l.width() == 0 {
        return None;
    }
    let layout = l.layout();
    if layout.is_ellipsized() {
        return Some(format!("ends in … at {} px", l.width()));
    }
    let (w, h) = layout.pixel_size();
    if w > l.width() + 1 || h > l.height() + 1 {
        return Some(format!("needs {w} × {h} px and has {} × {}", l.width(), l.height()));
    }
    // A part of it may lie outside of something that cuts. What scrolls may.
    let mut up = l.parent();
    while let Some(p) = up {
        if p.is::<gtk::ScrolledWindow>() || p.is::<gtk::Viewport>() || p.is::<gtk::Revealer>() || p.is::<gtk::Stack>() {
            return None;
        }
        if let Some(b) = l.compute_bounds(&p) {
            // Long lists scroll by themselves, so a row may be half visible at their end. Sideways it may not.
            let scrolls = p.is::<gtk::Scrollable>();
            let (sideways, upright) = (b.x().min(p.width() as f32 - b.x() - b.width()), b.y().min(p.height() as f32 - b.y() - b.height()));
            let out = -if scrolls { sideways } else { sideways.min(upright) };
            if out > 2.0 && (p.overflow() == gtk::Overflow::Hidden || p == *top) {
                return Some(format!("reaches {out:.0} px out of its {} ({})", p.css_name(), widest(&p)));
            }
        }
        if p.is::<gtk::Scrollable>() {
            return None;
        }
        up = p.parent();
    }
    None
}
