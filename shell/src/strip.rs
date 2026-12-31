// SPDX-License-Identifier: GPL-3.0-or-later
//! The thin bar of the IterumOS design: one piece for each desktop, the current one longest. Under the
//! pointer it widens and shows what is on them. And the large clock on the wallpaper.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{gdk, glib, pango, prelude::*, subclass::prelude::*};
use gtk4_layer_shell::{Edge, Layer, LayerShell};
use iterum_components::{DesktopClock, DesktopStrip, Edge as Side};
use iterum_ipc::State;
use iterum_ui::tr;

use crate::desk::Guard;
use crate::panel::{self, Kept, Part, mark};
use crate::shell;

const GAP: i32 = 6;
/// How much longer the piece of the current desktop is.
const LONG: f64 = 3.2;

pub struct Strip {
    window: gtk::Window,
    _guard: Guard,
}

impl Part for Strip {
    fn close(&self) {
        self.window.destroy();
    }
    fn toggle(&self) {
        self.window.set_visible(!self.window.is_visible());
    }
    fn window(&self) -> &gtk::Window {
        &self.window
    }
}

/// Where each piece starts and how long it is, for the room there is.
fn places(shares: &[f64], room: i32) -> Vec<(i32, i32)> {
    let all: f64 = shares.iter().sum();
    let free = f64::from((room - GAP * (shares.len() as i32 - 1)).max(shares.len() as i32));
    let mut at = 0.0;
    shares
        .iter()
        .map(|s| {
            let length = free * s / all.max(0.01);
            let start = at;
            at += length + f64::from(GAP);
            (start.round() as i32, (length.round() as i32).max(1))
        })
        .collect()
}

mod layout {
    use super::*;

    /// Gives each piece its share of the length.
    #[derive(Default)]
    pub struct Pieces {
        pub shares: RefCell<Rc<RefCell<Vec<f64>>>>,
        pub width: RefCell<Rc<Cell<f64>>>,
        pub upright: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Pieces {
        const NAME: &'static str = "IterumStripPieces";
        type Type = super::Pieces;
        type ParentType = gtk::LayoutManager;
    }

    impl ObjectImpl for Pieces {}

    impl LayoutManagerImpl for Pieces {
        fn measure(&self, _: &gtk::Widget, way: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let across = (way == gtk::Orientation::Horizontal) == self.upright.get();
            let n = if across { self.width.borrow().get().round() as i32 } else { 40 };
            (n, n, -1, -1)
        }

        fn allocate(&self, row: &gtk::Widget, w: i32, h: i32, _: i32) {
            let shares = self.shares.borrow().borrow().clone();
            let upright = self.upright.get();
            let mut child = row.first_child();
            for (at, length) in places(&shares, if upright { h } else { w }) {
                let Some(c) = child else { break };
                let r = if upright { gdk::Rectangle::new(0, at, w, length) } else { gdk::Rectangle::new(at, 0, length, h) };
                // GTK insists on being asked before it places something.
                c.measure(gtk::Orientation::Horizontal, -1);
                c.measure(gtk::Orientation::Vertical, -1);
                c.size_allocate(&r, -1);
                child = c.next_sibling();
            }
        }
    }
}

glib::wrapper! {
    pub struct Pieces(ObjectSubclass<layout::Pieces>) @extends gtk::LayoutManager;
}

impl Default for Pieces {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl Pieces {
    fn set(&self, shares: Rc<RefCell<Vec<f64>>>, width: Rc<Cell<f64>>, upright: bool) {
        let me = self.imp();
        me.shares.replace(shares);
        me.width.replace(width);
        me.upright.set(upright);
    }
}

impl Strip {
    pub fn new(app: &gtk::Application, monitor: &gdk::Monitor, set: &DesktopStrip, side: Side, frame: i32) -> Self {
        let window = panel::surface(app, "strip", Layer::Top);
        panel::stretch(&window);
        window.set_monitor(Some(monitor));
        let upright = matches!(side, Side::Left | Side::Right);
        let ends = if upright { [Edge::Top, Edge::Bottom] } else { [Edge::Left, Edge::Right] };
        window.set_anchor(panel::edge(side), true);
        window.set_margin(panel::edge(side), 9);
        for e in ends {
            window.set_anchor(e, true);
            window.set_margin(e, frame + 12);
        }
        window.set_exclusive_zone(set.width as i32 + 5);
        let row = gtk::Box::new(if upright { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }, 0);
        row.add_css_class("strip");
        row.set_accessible_role(gtk::AccessibleRole::Group);
        row.update_property(&[Property::Label(&tr("Desktops"))]);
        window.set_child(Some(&row));
        window.update_property(&[Property::Label(&tr("Desktops"))]);

        // The lengths glide to where they belong instead of jumping.
        let shares: Rc<RefCell<Vec<f64>>> = Rc::default();
        let width = Rc::new(Cell::new(f64::from(set.width)));
        let layout = Pieces::default();
        layout.set(shares.clone(), width.clone(), upright);
        row.set_layout_manager(Some(layout));
        let goal: Rc<RefCell<(Vec<f64>, f64)>> = Rc::new(RefCell::new((vec![], f64::from(set.width))));
        let moving = Rc::new(Cell::new(false));
        let glide = {
            let (row, window, shares, width, goal, moving) =
                (row.downgrade(), window.downgrade(), shares.clone(), width.clone(), goal.clone(), moving.clone());
            Rc::new(move || {
                let Some(row) = row.upgrade() else { return };
                let calm = shell().live.get::<iterum_components::Theme>().reduce_motion;
                if calm || !row.is_mapped() {
                    *shares.borrow_mut() = goal.borrow().0.clone();
                    width.set(goal.borrow().1);
                    row.queue_resize();
                    return;
                }
                if moving.replace(true) {
                    return;
                }
                let (shares, width, goal, moving, window) = (shares.clone(), width.clone(), goal.clone(), moving.clone(), window.clone());
                let last = Cell::new(None::<i64>);
                row.add_tick_callback(move |row, clock| {
                    let now = clock.frame_time();
                    let passed = last.replace(Some(now)).map_or(0.0, |l| (now - l) as f64 / 1e6);
                    // Two thirds of the way in each 60 ms, however often the screen is drawn.
                    let share = 1.0 - (-passed / 0.055).exp();
                    let (to, wide) = goal.borrow().clone();
                    let mut now = shares.borrow_mut();
                    now.resize(to.len(), 1.0);
                    let mut done = true;
                    for (n, t) in now.iter_mut().zip(&to) {
                        *n += (t - *n) * share;
                        if (t - *n).abs() < 0.01 { *n = *t } else { done = false }
                    }
                    let w = width.get() + (wide - width.get()) * share;
                    if (wide - w).abs() < 0.5 {
                        width.set(wide)
                    } else {
                        width.set(w);
                        done = false
                    }
                    row.queue_resize();
                    if let Some(w) = window.upgrade() {
                        w.set_default_size(
                            if upright { width.get().round() as i32 } else { -1 },
                            if upright { -1 } else { width.get().round() as i32 },
                        );
                    }
                    if done {
                        moving.set(false);
                        return glib::ControlFlow::Break;
                    }
                    glib::ControlFlow::Continue
                });
            })
        };

        // Programs are only shown while there is room for them.
        let hover = gtk::EventControllerMotion::new();
        let (thin, wide) = (f64::from(set.width), f64::from(set.wide));
        for on in [true, false] {
            let (row, goal, glide) = (row.downgrade(), goal.clone(), glide.clone());
            let change = move || {
                let Some(row) = row.upgrade() else { return };
                goal.borrow_mut().1 = if on { wide } else { thin };
                mark(&row, "wide", on);
                let mut child = row.first_child();
                while let Some(b) = child {
                    if let Some(icons) = b.first_child() {
                        icons.set_visible(on);
                    }
                    child = b.next_sibling();
                }
                glide();
            };
            if on {
                hover.connect_enter(move |_, _, _| change());
            } else {
                hover.connect_leave(move |_| change());
            }
        }
        row.add_controller(hover);

        let screen = monitor.connector().map(|c| c.to_string()).unwrap_or_default();
        let kept: Kept<gtk::Box> = Kept::default();
        type Look = Vec<(u32, String, bool, Vec<String>)>;
        let shown: RefCell<Look> = RefCell::default();
        let out = row.clone();
        let update = move |s: &State| {
            let now: Look = s
                .desktops
                .iter()
                .map(|d| {
                    let mut apps: Vec<String> = Vec::new();
                    for w in s.windows.iter().filter(|w| w.desktop == d.number && w.hidden_desktop.is_none()) {
                        let id = shell().apps.id_of(&w.app);
                        if !apps.contains(&id) {
                            apps.push(id);
                        }
                    }
                    apps.truncate(4);
                    (d.number, d.name.clone(), d.shown_on.contains(&screen), apps)
                })
                .collect();
            if *shown.borrow() == now {
                return;
            }
            let keys: Vec<String> = now.iter().map(|d| d.0.to_string()).collect();
            let make = |i: usize| {
                let icons = gtk::Box::new(if upright { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal }, 6);
                icons.set_halign(gtk::Align::Center);
                icons.set_valign(gtk::Align::Center);
                icons.set_visible(out.has_css_class("wide"));
                let b = gtk::Button::builder().child(&icons).focus_on_click(false).overflow(gtk::Overflow::Hidden).build();
                let n = keys[i].clone();
                b.connect_clicked(move |_| shell().desk.do_to("desktop", &n));
                (b.upcast(), icons)
            };
            kept.show(&out, &keys, make, |i, b, icons| {
                let (n, name, here, apps) = &now[i];
                let label = if name.is_empty() { format!("{} {n}", tr("Desktop")) } else { name.clone() };
                let words = apps.iter().map(|a| shell().apps.name(a)).collect::<Vec<_>>().join(", ");
                b.update_property(&[Property::Label(&if words.is_empty() { label } else { format!("{label}: {words}") })]);
                mark(b, "here", *here);
                mark(b, "full", !apps.is_empty());
                panel::clear(icons);
                for a in apps {
                    icons.append(&gtk::Image::builder().gicon(&shell().apps.icon(a)).pixel_size(26).build());
                }
            });
            goal.borrow_mut().0 = now.iter().map(|d| if d.2 { LONG } else { 1.0 }).collect();
            *shown.borrow_mut() = now;
            glide();
        };
        update(&shell().desk.state());
        let guard = shell().desk.on_state(update);
        window.set_default_size(if upright { set.width as i32 } else { -1 }, if upright { -1 } else { set.width as i32 });
        window.present();
        Self { window, _guard: guard }
    }
}

/// The time in large letters on the wallpaper, while no window lies there.
pub struct Clock {
    window: gtk::Window,
    _guard: Guard,
}

impl Part for Clock {
    fn close(&self) {
        self.window.destroy();
    }
    fn toggle(&self) {}
    fn window(&self) -> &gtk::Window {
        &self.window
    }
}

impl Clock {
    pub fn new(app: &gtk::Application, monitor: &gdk::Monitor, set: &DesktopClock) -> Self {
        let window = panel::surface(app, "clock", Layer::Bottom);
        window.set_monitor(Some(monitor));
        for e in [Edge::Top, Edge::Left] {
            window.set_anchor(e, true);
        }
        window.set_margin(Edge::Left, 30);
        window.set_margin(Edge::Top, 20);
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.add_css_class("desktop-clock");
        let time = gtk::Label::builder().xalign(0.0).build();
        time.add_css_class("time");
        // The size is a setting, so it can't be in the style sheet.
        let size = pango::AttrSize::new_size_absolute(set.size as i32 * pango::SCALE);
        let line = pango::AttrFloat::new_line_height(0.92);
        let all = pango::AttrList::new();
        all.insert(size);
        all.insert(line);
        time.set_attributes(Some(&all));
        let date = gtk::Label::builder().xalign(0.0).margin_top(4).margin_start(8).build();
        date.add_css_class("date");
        column.append(&time);
        column.append(&date);
        let sky = gtk::Label::builder().xalign(0.0).margin_start(8).visible(false).build();
        sky.add_css_class("sky");
        column.append(&sky);
        let l = sky.downgrade();
        shell().sky.follow(move |w, fahrenheit| {
            let Some(l) = l.upgrade() else { return false };
            l.set_visible(w.is_some());
            if let Some(w) = w {
                l.set_label(&format!("{}, {}", w.degrees(fahrenheit), tr(w.words()).to_lowercase()));
            }
            true
        });
        window.set_child(Some(&column));
        window.update_property(&[Property::Label(&tr("Clock"))]);
        let (formats, weak) = ((set.time.clone(), set.date.clone()), window.downgrade());
        let update = move || {
            if weak.upgrade().is_none() {
                return false;
            }
            let now = glib::DateTime::now_local().ok();
            let text = |f: &str| now.as_ref().and_then(|n| n.format(f).ok()).map(String::from).unwrap_or_default();
            time.set_label(&text(&formats.0));
            date.set_label(&text(&formats.1));
            date.set_visible(!formats.1.is_empty());
            true
        };
        update();
        fn next(f: impl Fn() -> bool + 'static) {
            let seconds = glib::DateTime::now_local().map_or(0.0, |t| t.seconds());
            glib::timeout_add_local_once(Duration::from_secs_f64((60.0 - seconds).max(0.05) + 0.01), move || {
                if f() {
                    next(f);
                }
            });
        }
        next(update);
        let screen = monitor.connector().map(|c| c.to_string()).unwrap_or_default();
        let c = column.clone();
        let gone = std::rc::Rc::new(std::cell::Cell::new(false));
        let hide = move |s: &State| {
            let away = s.windows.iter().any(|w| w.visible && w.screen == screen);
            if gone.replace(away) == away {
                return;
            }
            if !away {
                c.set_visible(true);
            }
            mark(&c, "away", away);
            // Once it has faded nothing of it is drawn any more.
            let (c, gone) = (c.clone(), gone.clone());
            glib::timeout_add_local_once(Duration::from_millis(320), move || c.set_visible(!gone.get()));
        };
        hide(&shell().desk.state());
        let guard = shell().desk.on_state(hide);
        window.present();
        // Clicks go to what lies behind it.
        if let Some(surface) = window.surface() {
            surface.set_input_region(Some(&gtk::cairo::Region::create()));
        }
        Self { window, _guard: guard }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_fill_the_strip() {
        for shares in [vec![LONG, 1.0, 1.0, 1.0], vec![1.0], vec![1.0, 2.1, 2.1]] {
            for room in [40, 777, 1000] {
                let p = places(&shares, room);
                assert_eq!(p.len(), shares.len());
                assert_eq!(p[0].0, 0);
                let (at, length) = p[p.len() - 1];
                assert!((at + length - room).abs() <= 1, "{shares:?} {room}: {p:?}");
                assert!(p.windows(2).all(|w| w[1].0 - (w[0].0 + w[0].1) >= GAP - 1), "{p:?}");
            }
        }
        let p = places(&[LONG, 1.0, 1.0, 1.0], 900);
        assert!(p[0].1 > 3 * p[1].1, "the current one is longest: {p:?}");
        assert!(places(&[1.0; 20], 10).iter().all(|(_, l)| *l > 0), "even without room");
    }
}
