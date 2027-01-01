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
    /// Which items stand on it and where their middle is, from 0 at its start to 1 at its end.
    fn items(&self) -> Vec<(iterum_components::BarItem, f64)> {
        vec![]
    }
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

/// The name of the screen a surface is on.
pub fn screen_of(w: &gtk::Window) -> Option<String> {
    w.monitor().and_then(|m| m.connector()).map(Into::into)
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
    /// Where the pointer is.
    At(i32, i32),
}

impl Place {
    /// "240,120", or another place when there is none.
    pub fn at(text: &str, other: Self) -> Self {
        let number = |t: &str| t.trim().parse().ok();
        text.split_once(',').and_then(|(x, y)| Some(Self::At(number(x)?, number(y)?))).unwrap_or(other)
    }
}

type Filler = Box<dyn Fn()>;

thread_local! {
    /// Buttons that show whether their menu is open, by the name of the menu.
    static LIT: RefCell<Vec<(&'static str, glib::WeakRef<gtk::Button>)>> = RefCell::default();
}

/// Makes a button on a bar light up while a menu is open.
pub fn light(b: &gtk::Button, menu: &'static str) {
    LIT.with_borrow_mut(|l| {
        l.retain(|(_, b)| b.upgrade().is_some());
        l.push((menu, b.downgrade()));
    });
}

fn lit(menu: &str, on: bool) {
    LIT.with_borrow(|l| {
        for b in l.iter().filter(|(m, _)| *m == menu).filter_map(|(_, b)| b.upgrade()) {
            mark(&b, "lit", on);
        }
    });
}

/// How a panel lies in the frame: the edge it grows from, and which of its other sides touch the frame too.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Grown {
    from: Side,
    also: [Option<Side>; 2],
}

const SIDES: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

fn opposite(s: Side) -> Side {
    match s {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
        Side::Top => Side::Bottom,
        Side::Bottom => Side::Top,
    }
}

impl Grown {
    fn touches(&self, s: Side) -> bool {
        self.from == s || self.also.contains(&Some(s))
    }

    /// The inner corners between the panel and the frame, which are round so that both look like one
    /// piece: on which side of the panel each lies, and which edge of the frame it touches.
    fn notches(&self) -> Vec<(Side, Side)> {
        let mut out = Vec::new();
        for side in SIDES.into_iter().filter(|s| !self.touches(*s)) {
            let across = !matches!(
                (side, self.from),
                (Side::Left | Side::Right, Side::Left | Side::Right) | (Side::Top | Side::Bottom, Side::Top | Side::Bottom)
            );
            if across {
                out.push((side, self.from));
            }
            for a in self.also.into_iter().flatten().filter(|a| *a != opposite(side)) {
                out.push((side, a));
            }
        }
        out
    }

    /// The class for a corner piece: where the middle of its circle is.
    fn shape(side: Side, edge: Side) -> &'static str {
        let away = opposite(edge);
        let has = |s| side == s || away == s;
        match (has(Side::Top), has(Side::Left)) {
            (true, true) => "tl",
            (true, false) => "tr",
            (false, true) => "bl",
            (false, false) => "br",
        }
    }
}

pub struct Menu {
    pub window: gtk::Window,
    name: String,
    place: Cell<Place>,
    /// Holds the content in the middle, and the corner pieces around it.
    around: gtk::Grid,
    content: gtk::Widget,
    grown: Cell<Option<(Grown, i32, i32)>>,
    /// When it closed because something else was clicked.
    closed: Cell<Option<Instant>>,
    on_open: RefCell<Option<Filler>>,
    /// The search box. Whatever is typed anywhere in the menu goes there.
    search: RefCell<Option<gtk::Text>>,
    /// Stays open when something else gets the keyboard.
    pub sticky: Cell<bool>,
}

impl Menu {
    pub fn new(app: &gtk::Application, name: &str, place: Place, child: &impl IsA<gtk::Widget>) -> Rc<Self> {
        let window = surface(app, &format!("menu-{name}"), Layer::Top);
        window.set_keyboard_mode(KeyboardMode::OnDemand);
        let around = gtk::Grid::new();
        child.as_ref().set_hexpand(true);
        child.as_ref().set_vexpand(true);
        around.attach(child, 1, 1, 1, 1);
        window.set_child(Some(&around));
        if place == Place::Full {
            stretch(&window);
        }
        let content = child.as_ref().clone();
        let me = Rc::new(Self {
            window,
            name: name.into(),
            place: Cell::new(place),
            around,
            content,
            grown: Cell::new(None),
            closed: Cell::new(None),
            on_open: RefCell::default(),
            search: RefCell::default(),
            sticky: Cell::new(false),
        });
        let keys = gtk::EventControllerKey::new();
        // After the content, so a text box or list can use Esc first.
        keys.set_propagation_phase(gtk::PropagationPhase::Bubble);
        let weak = Rc::downgrade(&me);
        keys.connect_key_pressed(move |keys, key, _, held| {
            let Some(m) = weak.upgrade() else { return glib::Propagation::Proceed };
            if key == gdk::Key::Escape && !m.sticky.get() {
                m.close();
                return glib::Propagation::Stop;
            }
            // Right after opening, the search box may not have the keyboard yet. And later a
            // program may have it. Typing always means searching.
            let letter = key.to_unicode().is_some_and(|c| !c.is_control() && c != ' ');
            let shortcut = held.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK);
            let search = m.search.borrow().clone().filter(|t| letter && !shortcut && !t.has_focus());
            if let Some(t) = search
                && keys.forward(&t)
            {
                t.grab_focus_without_selecting();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        me.window.add_controller(keys);
        // What asked for the keyboard before the window was really there didn't get it. On a slow PC that
        // left a question nobody could answer with the keys.
        me.window.connect_is_active_notify(|w| {
            let w = w.clone();
            glib::idle_add_local_once(move || {
                if w.is_active() && gtk::prelude::GtkWindowExt::focus(&w).is_none() {
                    w.child_focus(gtk::DirectionType::TabForward);
                }
            });
        });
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

    pub fn set_place(&self, p: Place) {
        self.place.set(p);
    }

    pub fn on_open(&self, f: impl Fn() + 'static) {
        *self.on_open.borrow_mut() = Some(Box::new(f));
    }

    /// Everything typed in the menu goes into this text box.
    pub fn search_with(&self, entry: &impl IsA<gtk::Editable>) {
        *self.search.borrow_mut() = entry.delegate().and_then(|d| d.downcast().ok());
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
        lit(&self.name, true);
    }

    pub fn close(&self) {
        if self.window.is_visible() {
            self.window.set_visible(false);
        }
        lit(&self.name, false);
    }

    /// Makes the panel a piece of the frame, or a sheet of its own again.
    fn grow(&self, how: Option<Grown>, bar: Option<(Side, i32)>, size: i32) {
        let key = how.map(|g| (g, size, bar.map_or(-1, |(_, b)| b)));
        if self.grown.replace(key) == key {
            return;
        }
        grow(&self.around, &self.content, how, bar, size);
    }

    /// In the upper part of the screen, as far down as in the approved designs. They count from the
    /// edge of the screen, whatever is there.
    fn hang(&self, menu_bar: bool) {
        let w = &self.window;
        let height = monitor(&shell().desk.active_screen()).map_or(800, |m| m.geometry().height());
        let share = match self.name.as_str() {
            "start" => 15,
            "search" if !menu_bar => 17,
            _ => 19,
        };
        w.set_exclusive_zone(-1);
        w.set_anchor(Edge::Top, true);
        w.set_margin(Edge::Top, height * share / 90);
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
        if let Place::At(x, y) = self.place.get() {
            self.grow(None, None, 0);
            let screen = monitor(&s.desk.active_screen()).map_or((1280, 800), |m| (m.geometry().width(), m.geometry().height()));
            let (_, wide, _, _) = self.content.measure(gtk::Orientation::Horizontal, -1);
            let (_, tall, _, _) = self.content.measure(gtk::Orientation::Vertical, wide);
            // To the other side of the pointer where it wouldn't fit.
            let fit = |at: i32, size: i32, all: i32| if at + size + 4 > all { (at - size).max(4) } else { at };
            w.set_exclusive_zone(-1);
            for (e, at) in [(Edge::Left, fit(x, wide, screen.0)), (Edge::Top, fit(y, tall, screen.1))] {
                w.set_anchor(e, true);
                w.set_margin(e, at);
            }
            return;
        }
        if let Some((frame, bar_at)) = crate::style::frame_of(&s.live).filter(|_| self.place.get() != Place::Full) {
            self.arrange_in_frame(side, bar_at, frame.size as i32);
            return;
        }
        self.grow(None, None, 0);
        match self.place.get() {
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
            Place::Upper => self.hang(top.enabled),
            Place::Middle | Place::At(..) => {}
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

impl Menu {
    /// Where a panel goes when it is a piece of the frame around the desktop.
    fn arrange_in_frame(&self, side: Side, bar: Option<(Side, i32)>, size: i32) {
        let w = &self.window;
        let upright = matches!(side, Side::Left | Side::Right);
        let (first, last) = if upright { (Side::Top, Side::Bottom) } else { (Side::Left, Side::Right) };
        let start: iterum_components::StartMenu = shell().live.get();
        let how = match self.place.get() {
            Place::Start if self.name == "start" && start.style == iterum_components::StartStyle::Index && upright => {
                Some(Grown { from: side, also: [Some(first), Some(last)] })
            }
            Place::Start => Some(Grown { from: side, also: [Some(first), None] }),
            Place::End => Some(Grown { from: side, also: [Some(last), None] }),
            Place::Upper if self.name != "search" || shell().live.get::<iterum_components::Search>().at_edge => {
                Some(Grown { from: Side::Top, also: [None, None] })
            }
            _ => None,
        };
        self.grow(how, bar, size);
        // Between two edges the compositor says how long it is.
        w.set_resizable(how.is_some_and(|g| g.touches(first) && g.touches(last)));
        w.set_exclusive_zone(-1);
        for e in SIDES {
            w.set_margin(edge(e), 0);
        }
        let Some(g) = how else {
            if self.place.get() == Place::Upper {
                self.hang(false);
            }
            return;
        };
        for e in SIDES.into_iter().filter(|e| g.touches(*e)) {
            w.set_anchor(edge(e), true);
            // It starts where the bar ends. Along the other sides it covers the frame.
            if let Some((_, b)) = bar.filter(|(s, _)| *s == e) {
                w.set_margin(edge(e), b);
            }
        }
        // Search hangs a little left of the middle, nearer to the bar with its button.
        if self.name == "search" && upright && !g.touches(Side::Left) {
            let wide = monitor(&shell().desk.active_screen()).map_or(1440, |m| m.geometry().width());
            let free = wide - shell().live.get::<iterum_components::Search>().width as i32 - 40;
            w.set_anchor(Edge::Left, true);
            w.set_margin(Edge::Left, (free * 276 / 710).max(0));
        }
    }
}

/// Puts the round corner pieces around a panel, and cuts the corners that stand free.
pub fn grow_from(around: &gtk::Grid, content: &gtk::Widget, from: Side, frame: i32, bar: Option<(Side, i32)>) {
    grow(around, content, Some(Grown { from, also: [None, None] }), bar, frame);
}

/// A sheet of its own again.
pub fn flat(around: &gtk::Grid, content: &gtk::Widget) {
    grow(around, content, None, None, 0);
}

fn grow(around: &gtk::Grid, content: &gtk::Widget, how: Option<Grown>, bar: Option<(Side, i32)>, size: i32) {
    let mut child = around.first_child();
    while let Some(c) = child {
        child = c.next_sibling();
        if c != *content {
            around.remove(&c);
        }
    }
    let corners = [
        ("round-tl", Side::Top, Side::Left),
        ("round-tr", Side::Top, Side::Right),
        ("round-bl", Side::Bottom, Side::Left),
        ("round-br", Side::Bottom, Side::Right),
    ];
    for (class, a, b) in corners {
        mark(content, class, how.is_some_and(|g| !g.touches(a) && !g.touches(b)));
    }
    // One in the middle of the screen is a flat sheet with four round corners.
    mark(content, "grown", how.is_some() || size > 0);
    if how.is_none() && size > 0 {
        for (class, ..) in corners {
            mark(content, class, true);
        }
    }
    let Some(g) = how else { return };
    for (side, edge) in g.notches() {
        let n = gtk::Box::new(gtk::Orientation::Vertical, 0);
        n.add_css_class("notch");
        n.add_css_class(Grown::shape(side, edge));
        n.set_can_target(false);
        // The bar is where the panel starts, but the rest of the frame reaches a little further in.
        let off = if bar.is_some_and(|(s, _)| s == edge) { 0 } else { size };
        match edge {
            Side::Left => (n.set_halign(gtk::Align::Start), n.set_margin_start(off)),
            Side::Right => (n.set_halign(gtk::Align::End), n.set_margin_end(off)),
            Side::Top => (n.set_valign(gtk::Align::Start), n.set_margin_top(off)),
            Side::Bottom => (n.set_valign(gtk::Align::End), n.set_margin_bottom(off)),
        };
        let (column, row) = match side {
            Side::Left => (0, 1),
            Side::Right => (2, 1),
            Side::Top => (1, 0),
            Side::Bottom => (1, 2),
        };
        // Two in one place, such as at the top and the bottom of a high panel, share it.
        match around.child_at(column, row).and_downcast::<gtk::Overlay>() {
            Some(o) => o.add_overlay(&n),
            None => {
                let o = gtk::Overlay::new();
                o.set_can_target(false);
                let width = gtk::Box::new(gtk::Orientation::Vertical, 0);
                width.add_css_class("notch");
                o.set_child(Some(&width));
                o.add_overlay(&n);
                around.attach(&o, column, row, 1, 1);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corner_pieces_join_a_panel_to_the_frame() {
        let shapes = |g: Grown| {
            let mut v: Vec<_> = g.notches().into_iter().map(|(s, e)| (s, Grown::shape(s, e))).collect();
            v.sort_by_key(|(s, n)| (format!("{s:?}"), *n));
            v
        };
        // As high as the screen, beside a bar on the left.
        let start = Grown { from: Side::Left, also: [Some(Side::Top), Some(Side::Bottom)] };
        assert_eq!(shapes(start), [(Side::Right, "br"), (Side::Right, "tr")]);
        // In the lower corner.
        let end = Grown { from: Side::Left, also: [Some(Side::Bottom), None] };
        assert_eq!(shapes(end), [(Side::Right, "tr"), (Side::Top, "tr")]);
        // In the middle of the upper edge.
        let search = Grown { from: Side::Top, also: [None, None] };
        assert_eq!(shapes(search), [(Side::Left, "bl"), (Side::Right, "br")]);
        let switcher = Grown { from: Side::Bottom, also: [None, None] };
        assert_eq!(shapes(switcher), [(Side::Left, "tl"), (Side::Right, "tr")]);
    }
}
