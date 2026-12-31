// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows that belong to the desktop: bars and the menus that open from them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::{gdk, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use iterum_components::{Edge as Side, MenuBar, Taskbar};

use crate::shell;

/// Something that stays on the screen.
pub trait Part {
    fn close(&self);
    /// Hides it, or shows it again.
    fn toggle(&self);
    fn window(&self) -> &gtk::Window;
}

/// A window without a frame, placed by the compositor.
pub fn surface(app: &gtk::Application, name: &str, layer: Layer) -> gtk::Window {
    let w = gtk::Window::builder().application(app).decorated(false).resizable(false).build();
    w.init_layer_shell();
    w.set_namespace(Some(&format!("iterum-{name}")));
    w.set_layer(layer);
    w.add_css_class("bare");
    w.add_css_class(&format!("layer-{name}"));
    w
}

/// Lets the compositor stretch it between two edges of the screen. Without this,
/// GTK keeps a window as small as its content.
pub fn stretch(w: &gtk::Window) {
    w.set_resizable(true);
}

pub fn edge(side: Side) -> Edge {
    match side {
        Side::Bottom => Edge::Bottom,
        Side::Top => Edge::Top,
        Side::Left => Edge::Left,
        Side::Right => Edge::Right,
    }
}

/// The monitor with this connection name.
pub fn monitor(name: &str) -> Option<gdk::Monitor> {
    let all = gdk::Display::default()?.monitors();
    (0..all.n_items()).filter_map(|i| all.item(i).and_downcast::<gdk::Monitor>()).find(|m| m.connector().is_some_and(|c| c == name))
}

/// Where a menu opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// Beside the Start button: in the middle or at the start of the bar.
    Start,
    /// At the end of the bar, near the clock.
    End,
    /// In the middle, a bit above the center, as search does on a Mac.
    Upper,
    Middle,
    /// The whole screen.
    Full,
}

type Filler = Box<dyn Fn()>;

pub struct Menu {
    pub window: gtk::Window,
    place: Place,
    /// When it closed because something else was clicked.
    closed: Cell<Option<Instant>>,
    on_open: RefCell<Option<Filler>>,
    /// Stays open when something else gets the keyboard.
    pub sticky: Cell<bool>,
}

impl Menu {
    pub fn new(app: &gtk::Application, name: &str, place: Place, child: &impl IsA<gtk::Widget>) -> Rc<Self> {
        let window = surface(app, &format!("menu-{name}"), Layer::Top);
        window.set_keyboard_mode(KeyboardMode::OnDemand);
        window.set_child(Some(child));
        if place == Place::Full {
            stretch(&window);
        }
        let me = Rc::new(Self { window, place, closed: Cell::new(None), on_open: RefCell::default(), sticky: Cell::new(false) });
        let keys = gtk::EventControllerKey::new();
        // After the content, so a text box or list can use Esc first.
        keys.set_propagation_phase(gtk::PropagationPhase::Bubble);
        let weak = Rc::downgrade(&me);
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape
                && let Some(m) = weak.upgrade().filter(|m| !m.sticky.get())
            {
                m.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        me.window.add_controller(keys);
        let weak = Rc::downgrade(&me);
        me.window.connect_is_active_notify(move |w| {
            if let Some(m) = weak.upgrade().filter(|m| !w.is_active() && w.is_visible() && !m.sticky.get()) {
                // A list that opens from the menu takes the keyboard for a moment.
                let w = w.clone();
                glib::timeout_add_local_once(Duration::from_millis(30), move || {
                    if !w.is_active() && !has_popup(w.upcast_ref()) && m.is_open() {
                        // Remember it only if the pointer is on a bar, where the same
                        // click is about to press the button that opened the menu.
                        m.closed.set(shell().pointer_on_bar().then(Instant::now));
                        m.close();
                    }
                });
            }
        });
        me
    }

    pub fn on_open(&self, f: impl Fn() + 'static) {
        *self.on_open.borrow_mut() = Some(Box::new(f));
    }

    pub fn is_open(&self) -> bool {
        self.window.is_visible()
    }

    pub fn toggle(&self) {
        // The click on the button that opened it already closed it.
        let just_closed = self.closed.get().is_some_and(|t| t.elapsed() < Duration::from_millis(250));
        if self.is_open() {
            self.close();
        } else if !just_closed {
            self.open();
        }
    }

    pub fn open(&self) {
        if let Some(f) = self.on_open.borrow().as_ref() {
            f();
        }
        self.arrange();
        self.window.present();
    }

    pub fn close(&self) {
        if self.window.is_visible() {
            self.window.set_visible(false);
        }
    }

    fn arrange(&self) {
        let s = shell();
        let w = &self.window;
        w.set_monitor(monitor(&s.desk.active_screen()).as_ref());
        let (bar, top) = (s.live.get::<Taskbar>(), s.live.get::<MenuBar>());
        let gap = 10;
        for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
            w.set_anchor(e, false);
            w.set_margin(e, gap);
        }
        w.set_exclusive_zone(0);
        // Menus open from the bar the user has. Without a taskbar that is the menu bar at the top.
        let side = if bar.enabled {
            bar.position
        } else if top.enabled {
            Side::Top
        } else {
            Side::Bottom
        };
        let upright = matches!(side, Side::Left | Side::Right);
        match self.place {
            Place::Start => {
                w.set_anchor(edge(side), true);
                if bar.align == iterum_components::Align::Start || !bar.enabled {
                    w.set_anchor(if upright { Edge::Top } else { Edge::Left }, true);
                }
            }
            Place::End => {
                w.set_anchor(edge(side), true);
                w.set_anchor(if upright { Edge::Bottom } else { Edge::Right }, true);
            }
            Place::Upper => {
                w.set_anchor(Edge::Top, true);
                let height = monitor(&s.desk.active_screen()).map_or(800, |m| m.geometry().height());
                w.set_margin(Edge::Top, height / 5);
            }
            Place::Middle => {}
            Place::Full => {
                for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
                    w.set_anchor(e, true);
                    w.set_margin(e, 0);
                }
                w.set_exclusive_zone(-1);
            }
        }
    }
}

fn has_popup(w: &gtk::Widget) -> bool {
    let mut child = w.first_child();
    while let Some(c) = child {
        if c.downcast_ref::<gtk::Popover>().is_some_and(gtk::Popover::is_visible) || has_popup(&c) {
            return true;
        }
        child = c.next_sibling();
    }
    false
}

/// A bar that slides away when it isn't needed.
pub struct Hider {
    window: gtk::Window,
    side: Side,
    size: i32,
    hidden: Cell<bool>,
    inside: Cell<bool>,
    pinned: Cell<bool>,
}

impl Hider {
    pub fn new(window: &gtk::Window, side: Side, size: i32) -> Rc<Self> {
        let me = Rc::new(Self {
            window: window.clone(),
            side,
            size,
            hidden: Cell::new(false),
            inside: Cell::new(false),
            pinned: Cell::new(false),
        });
        let motion = gtk::EventControllerMotion::new();
        let (a, b) = (Rc::downgrade(&me), Rc::downgrade(&me));
        motion.connect_enter(move |_, _, _| {
            if let Some(m) = a.upgrade() {
                m.inside.set(true);
                m.show(true);
            }
        });
        motion.connect_leave(move |_| {
            if let Some(m) = b.upgrade() {
                m.inside.set(false);
                let m = m.clone();
                glib::timeout_add_local_once(Duration::from_millis(500), move || {
                    if !m.inside.get() && !m.pinned.get() && !has_popup(m.window.upcast_ref()) {
                        m.show(false);
                    }
                });
            }
        });
        window.add_controller(motion);
        me
    }

    /// Keeps it on the screen, for example while no window needs the space.
    pub fn pin(&self, on: bool) {
        self.pinned.set(on);
        if on {
            self.show(true);
        } else if !self.inside.get() {
            self.show(false);
        }
    }

    pub fn show(&self, on: bool) {
        if self.hidden.get() == !on {
            return;
        }
        self.hidden.set(!on);
        // Two pixels stay, to catch the pointer.
        self.window.set_margin(edge(self.side), if on { 0 } else { 2 - self.size });
    }
}

pub fn heading(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).build();
    l.add_css_class("heading");
    l
}

pub fn clear(b: &impl IsA<gtk::Widget>) {
    while let Some(c) = b.as_ref().first_child() {
        c.unparent();
    }
}

/// A row whose parts stay when it changes. Building a button again between press and release
/// loses the click, and on a slow PC that happens often.
pub struct Kept<V>(std::cell::RefCell<Vec<(String, gtk::Widget, V)>>);

impl<V> Default for Kept<V> {
    fn default() -> Self {
        Self(std::cell::RefCell::default())
    }
}

impl<V: Clone> Kept<V> {
    /// Shows one part for each key, in this order. `make` builds a new one, `update` is called for all.
    pub fn show(
        &self,
        row: &gtk::Box,
        keys: &[String],
        make: impl Fn(usize) -> (gtk::Widget, V),
        update: impl Fn(usize, &gtk::Widget, &V),
    ) {
        let mut old = self.0.take();
        let mut now = Vec::with_capacity(keys.len());
        for (i, key) in keys.iter().enumerate() {
            now.push(match old.iter().position(|(k, ..)| k == key) {
                Some(n) => old.swap_remove(n),
                None => {
                    let (w, v) = make(i);
                    row.append(&w);
                    (key.clone(), w, v)
                }
            });
        }
        for (_, w, _) in &old {
            row.remove(w);
        }
        let mut before: Option<&gtk::Widget> = None;
        for (i, (_, w, v)) in now.iter().enumerate() {
            if w.prev_sibling().as_ref() != before {
                row.reorder_child_after(w, before);
            }
            update(i, w, v);
            before = Some(w);
        }
        self.0.replace(now);
    }

    pub fn values(&self) -> Vec<V> {
        self.0.borrow().iter().map(|(.., v)| v.clone()).collect()
    }
}

/// Adds or removes a style class.
pub fn mark(w: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    if on { w.as_ref().add_css_class(class) } else { w.as_ref().remove_css_class(class) }
}
