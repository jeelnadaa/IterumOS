// SPDX-License-Identifier: GPL-3.0-or-later
//! A short tour after the first start (SPEC section 7). Each step waits until the user has really done it, and
//! the last one changes something real. It never blocks anything, and can be left at any time.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use iterum_components::{Action, Shortcuts};
use iterum_schema::Value;
use iterum_ui::tr;

use crate::{panel, shell};

const STEPS: usize = 3;
const COLORS: [(&str, &str); 5] =
    [("#FF6B4A", "Coral"), ("#F2B01E", "Amber"), ("#18B7A6", "Teal"), ("#4A8DFF", "Blue"), ("#A970FF", "Purple")];

pub struct Tour {
    window: gtk::Window,
    page: gtk::Box,
    step: Cell<usize>,
    running: Cell<bool>,
}

thread_local! {
    static UNWANTED: Cell<bool> = const { Cell::new(false) };
    static OPEN: RefCell<Option<Rc<Tour>>> = const { RefCell::new(None) };
}

/// The keys for something on this PC, in this design, with the user's own changes.
fn keys(action: Action, to: &str) -> Option<String> {
    let set: Shortcuts = shell().live.get();
    set.binds.into_iter().find(|b| b.mode.is_empty() && b.action == action && (to.is_empty() || b.to == to)).map(|b| b.keys)
}

/// It won't begin by itself after the first start.
pub fn forget() {
    UNWANTED.set(true);
}

/// Begins it after the first start, unless it isn't wanted.
pub fn offer() {
    if !UNWANTED.get() {
        start();
    }
}

pub fn start() {
    if let Some(t) = OPEN.with_borrow_mut(Option::take) {
        t.end();
    }
    let s = shell();
    let window = panel::surface(&s.app, "tour", Layer::Top);
    window.set_monitor(panel::monitor(&s.desk.active_screen()).as_ref());
    for (e, m) in [(Edge::Bottom, 20), (Edge::Right, 20)] {
        window.set_anchor(e, true);
        window.set_margin(e, m);
    }
    window.set_keyboard_mode(KeyboardMode::OnDemand);
    window.update_property(&[Property::Label(&tr("A short tour"))]);
    let page = gtk::Box::new(gtk::Orientation::Vertical, 10);
    page.add_css_class("note");
    page.set_size_request(340, -1);
    window.set_child(Some(&page));
    let me = Rc::new(Tour { window, page, step: Cell::new(0), running: Cell::new(true) });
    me.show();
    me.window.present();
    // Looks a few times a second whether it was done. Whoever does it another way than described is right too.
    let weak = Rc::downgrade(&me);
    glib::timeout_add_local(Duration::from_millis(300), move || {
        let Some(t) = weak.upgrade().filter(|t| t.running.get()) else { return glib::ControlFlow::Break };
        if t.done() {
            t.next();
        }
        glib::ControlFlow::Continue
    });
    OPEN.set(Some(me));
}

impl Tour {
    fn done(&self) -> bool {
        let s = shell();
        match self.step.get() {
            0 => s.start.is_open() || s.search.is_open(),
            1 => s.desk.state().windows.iter().any(|w| w.snapped),
            _ => false,
        }
    }

    fn next(self: &Rc<Self>) {
        self.step.set(self.step.get() + 1);
        self.show();
    }

    fn end(&self) {
        self.running.set(false);
        self.window.destroy();
    }

    fn show(self: &Rc<Self>) {
        while let Some(c) = self.page.first_child() {
            self.page.remove(&c);
        }
        let step = self.step.get();
        let line = |text: &str, class: &str| {
            // What it is has to be known before it is shown, or screen readers never hear of it.
            let role = if class == "heading" { gtk::AccessibleRole::Heading } else { gtk::AccessibleRole::Label };
            let l = gtk::Label::builder().label(text).xalign(0.0).wrap(true).max_width_chars(38).accessible_role(role).build();
            l.add_css_class(class);
            self.page.append(&l);
        };
        if step < STEPS {
            line(&format!("{} {} / {STEPS}", tr("Tour"), step + 1), "small");
        }
        let press = |keys: Option<String>, other: String| keys.map_or(other.clone(), |k| format!("{} {k}. {other}", tr("Press")));
        match step {
            0 => {
                line(&tr("Everything starts here"), "heading");
                line(
                    &press(
                        keys(Action::StartMenu, "").or(keys(Action::Search, "")),
                        tr("Then just type what you are looking for: a program, a file, a setting or a sum."),
                    ),
                    "muted",
                );
            }
            1 => {
                line(&tr("Two windows side by side"), "heading");
                let how = tr("Open a program, and it goes to the left half. You can also drag a window to the edge of the screen.");
                line(&press(keys(Action::Snap, "left"), how), "muted");
            }
            2 => {
                line(&tr("Make it yours"), "heading");
                line(&tr("Choose a colour. It changes everywhere at once."), "muted");
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                for (color, name) in COLORS {
                    let dot = gtk::DrawingArea::builder().content_width(26).content_height(26).build();
                    let c = gtk::gdk::RGBA::parse(color).unwrap_or(gtk::gdk::RGBA::BLACK);
                    dot.set_draw_func(move |_, cx, w, h| {
                        cx.set_source_rgb(c.red().into(), c.green().into(), c.blue().into());
                        cx.arc(f64::from(w) / 2.0, f64::from(h) / 2.0, f64::from(w.min(h)) / 2.0, 0.0, std::f64::consts::TAU);
                        let _ = cx.fill();
                    });
                    let b = gtk::Button::builder().child(&dot).tooltip_text(tr(name)).build();
                    b.add_css_class("flat");
                    b.update_property(&[Property::Label(&tr(name))]);
                    let me = Rc::downgrade(self);
                    b.connect_clicked(move |_| {
                        if let Err(e) = shell().live.set("theme", "accent", Some(Value::Text(color.into()))) {
                            eprintln!("{e}");
                        }
                        if let Some(t) = me.upgrade() {
                            t.next();
                        }
                    });
                    row.append(&b);
                }
                self.page.append(&row);
            }
            _ => {
                line(&tr("That was your first change"), "heading");
                line(
                    &tr("Right-click the desktop or the bar to change more. Every setting says what it does, and can be taken back."),
                    "muted",
                );
            }
        }
        let ends = gtk::Box::builder().spacing(8).halign(gtk::Align::End).build();
        let button = |text: String, f: fn(&Rc<Self>)| {
            let b = gtk::Button::with_label(&text);
            let me = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(t) = me.upgrade() {
                    f(&t);
                }
            });
            ends.append(&b);
            b
        };
        if step < STEPS {
            button(tr("End the tour"), |t| t.end()).add_css_class("flat");
            button(tr("Next"), Self::next);
        } else {
            button(tr("Open the guide"), |t| {
                crate::apps::spawn(std::process::Command::new("iterum-guide"));
                t.end();
            })
            .add_css_class("flat");
            button(tr("Done"), |t| t.end());
        }
        self.page.append(&ends);
        self.window.set_default_size(-1, -1);
    }
}
