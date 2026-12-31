// SPDX-License-Identifier: GPL-3.0-or-later
//! Screens as they stand on the desk. They are dragged to their place, or moved with the arrow keys.
//! The same as `iterumctl screens`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, prelude::*};
use iterum_components::screens::{Place, Side, change, put_beside, settle};
use iterum_components::{Rotation, Screens};
use iterum_ipc::{Client, Reply, Request, Screen};
use iterum_schema::Value;
use iterum_ui::controls::{fact, name_list, named_button};
use iterum_ui::{Live, tr};

use crate::look::card;

const HEIGHT: f64 = 210.0;
/// After this many seconds a resolution nobody confirmed goes back. It may show nothing at all.
const PATIENCE: u32 = 15;

#[derive(Clone, Debug, Default, PartialEq)]
struct Now {
    on: Vec<Screen>,
    off: Vec<Screen>,
}

struct Page {
    live: Live,
    desk: gtk::Fixed,
    rows: gtk::Box,
    error: gtk::Label,
    shown: RefCell<Option<Now>>,
    chosen: RefCell<String>,
    busy: Cell<bool>,
    dragging: Cell<bool>,
    /// How many points of the page one point of a screen takes, and where the leftmost one begins.
    view: Cell<(f64, f64, f64)>,
}

fn place(s: &Screen) -> Place {
    (s.x, s.y, s.width, s.height)
}

pub fn page(live: &Live) -> gtk::Widget {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let desk = gtk::Fixed::builder().height_request(HEIGHT as i32).overflow(gtk::Overflow::Hidden).build();
    desk.set_accessible_role(gtk::AccessibleRole::Group);
    desk.update_property(&[Property::Label(&tr("Where your screens stand. Drag them, or move them with the arrow keys."))]);
    desk.add_css_class("card");
    let error = gtk::Label::builder().wrap(true).xalign(0.0).visible(false).accessible_role(gtk::AccessibleRole::Alert).build();
    error.add_css_class("bad");
    let rows = gtk::Box::new(gtk::Orientation::Vertical, 12);
    column.append(&desk);
    column.append(&error);
    column.append(&rows);
    let p = Rc::new(Page {
        live: live.clone(),
        desk,
        rows,
        error,
        shown: RefCell::default(),
        chosen: RefCell::default(),
        busy: Cell::default(),
        dragging: Cell::default(),
        view: Cell::new((0.1, 0.0, 0.0)),
    });
    p.look();
    let weak = Rc::downgrade(&p);
    glib::timeout_add_local(Duration::from_millis(700), move || {
        let Some(p) = weak.upgrade() else { return glib::ControlFlow::Break };
        if p.desk.is_mapped() {
            p.look();
        }
        glib::ControlFlow::Continue
    });
    // The first drawing needs the width.
    let weak = Rc::downgrade(&p);
    p.desk.connect_map(move |_| {
        let weak = weak.clone();
        glib::idle_add_local_once(move || {
            if let Some(p) = weak.upgrade() {
                p.draw();
            }
        });
    });
    let keep = RefCell::new(Some(p));
    column.connect_unrealize(move |_| drop(keep.take()));
    column.upcast()
}

impl Page {
    fn look(self: &Rc<Self>) {
        if self.busy.replace(true) {
            return;
        }
        let me = self.clone();
        glib::spawn_future_local(async move {
            let now = gio::spawn_blocking(|| {
                let Ok(Reply::State(s)) = Client::connect().and_then(|mut c| c.ask(&Request::State)) else { return Now::default() };
                // What changes all the time isn't needed here.
                let calm = |s: &Screen| Screen { usable: (0, 0, 0, 0), desktop: 0, hidden_desktop: None, focused: false, ..s.clone() };
                Now { on: s.screens.iter().map(calm).collect(), off: s.screens_off.iter().map(calm).collect() }
            })
            .await
            .unwrap_or_default();
            me.busy.set(false);
            if me.shown.borrow().as_ref() != Some(&now) && !me.dragging.get() {
                me.shown.replace(Some(now));
                me.draw();
            }
        });
    }

    fn set(self: &Rc<Self>, changes: &[(&str, &str, Value)]) {
        let Value::Records(mut all) = self.live.value("screens", "screen") else { return };
        for (screen, key, v) in changes {
            change(&mut all, screen, key, v.clone());
        }
        let r = self.live.set("screens", "screen", Some(Value::Records(all)));
        self.error.set_visible(r.is_err());
        self.error.set_label(&r.err().map_or(String::new(), |e| e.to_string()));
    }

    /// Writes where every screen is, so that those placed by themselves don't move away.
    fn put(self: &Rc<Self>, name: &str, at: Place) {
        let on = self.shown.borrow().as_ref().map(|n| n.on.clone()).unwrap_or_default();
        let all: Vec<(&str, &str, Value)> = on
            .iter()
            .map(|s| {
                let (x, y) = if s.name == name { (at.0, at.1) } else { (s.x, s.y) };
                (s.name.as_str(), "position", Value::Text(format!("{x},{y}")))
            })
            .collect();
        self.set(&all);
    }

    fn draw(self: &Rc<Self>) {
        let Some(now) = self.shown.borrow().clone() else { return };
        let had = self.desk.focus_child().is_some();
        while let Some(c) = self.desk.first_child() {
            self.desk.remove(&c);
        }
        let known = now.on.iter().chain(&now.off).any(|s| s.name == *self.chosen.borrow());
        if !known {
            let first = now.on.iter().find(|s| s.main).or(now.on.first()).map(|s| s.name.clone()).unwrap_or_default();
            self.chosen.replace(first);
        }
        let width = f64::from(self.desk.width()).max(300.0);
        let edge = |f: fn(&Screen) -> i32| now.on.iter().map(f);
        let (left, top) = (edge(|s| s.x).min().unwrap_or(0), edge(|s| s.y).min().unwrap_or(0));
        let (right, bottom) = (edge(|s| s.x + s.width).max().unwrap_or(1), edge(|s| s.y + s.height).max().unwrap_or(1));
        let (w, h) = (f64::from((right - left).max(1)), f64::from((bottom - top).max(1)));
        // Around them stays room to drag one to the other side.
        let zoom = ((width * 0.62) / w).min((HEIGHT * 0.66) / h);
        let (x0, y0) = ((width - w * zoom) / 2.0 - f64::from(left) * zoom, (HEIGHT - h * zoom) / 2.0 - f64::from(top) * zoom);
        self.view.set((zoom, x0, y0));
        for (n, s) in now.on.iter().enumerate() {
            let t = self.tile(n + 1, s, now.on.len() > 1);
            self.desk.put(&t, x0 + f64::from(s.x) * zoom, y0 + f64::from(s.y) * zoom);
            if had && s.name == *self.chosen.borrow() {
                t.grab_focus();
            }
        }
        self.mark();
        self.fill_rows();
    }

    fn choose(self: &Rc<Self>, name: &str) {
        self.chosen.replace(name.to_string());
        self.mark();
        self.fill_rows();
    }

    /// Shows which tile the settings below belong to.
    fn mark(&self) {
        let mut c = self.desk.first_child();
        while let Some(t) = c {
            let is = t.widget_name() == *self.chosen.borrow();
            if is {
                t.set_state_flags(gtk::StateFlags::CHECKED, false);
            } else {
                t.unset_state_flags(gtk::StateFlags::CHECKED);
            }
            t.update_state(&[gtk::accessible::State::Checked(if is {
                gtk::AccessibleTristate::True
            } else {
                gtk::AccessibleTristate::False
            })]);
            c = t.next_sibling();
        }
    }

    /// A screen. It looks like a button, but isn't one, because a button keeps every press for itself.
    fn tile(self: &Rc<Self>, number: usize, s: &Screen, movable: bool) -> gtk::Box {
        let zoom = self.view.get().0;
        let words = gtk::Box::new(gtk::Orientation::Vertical, 0);
        words.set_valign(gtk::Align::Center);
        let big = gtk::Label::new(Some(&number.to_string()));
        big.add_css_class("title-2");
        let small = gtk::Label::builder().label(&s.name).ellipsize(gtk::pango::EllipsizeMode::End).build();
        small.add_css_class("small");
        words.append(&big);
        words.append(&small);
        words.set_hexpand(true);
        let t = gtk::Box::builder()
            .css_name("button")
            .accessible_role(gtk::AccessibleRole::Radio)
            .focusable(true)
            .overflow(gtk::Overflow::Hidden)
            .width_request(((f64::from(s.width) * zoom) as i32 - 4).max(24))
            .height_request(((f64::from(s.height) * zoom) as i32 - 4).max(24))
            .build();
        t.append(&words);
        t.set_widget_name(&s.name);
        t.set_tooltip_text(Some(&s.description));
        t.update_property(&[Property::Label(&format!("{} {number}: {} {}", tr("Screen"), s.name, s.description))]);
        let drag = gtk::GestureDrag::new();
        let (me, name, w) = (Rc::downgrade(self), s.name.clone(), t.downgrade());
        drag.connect_drag_begin(move |_, _, _| {
            if let (Some(me), Some(t)) = (me.upgrade(), w.upgrade()) {
                t.grab_focus();
                me.choose(&name);
            }
        });
        let (me, w) = (Rc::downgrade(self), t.downgrade());
        drag.connect_drag_update(move |_, dx, dy| {
            let (Some(me), Some(t)) = (me.upgrade(), w.upgrade()) else { return };
            // A click that shakes a little is still a click.
            if !movable || (!me.dragging.get() && dx.hypot(dy) < 6.0) {
                return;
            }
            me.dragging.set(true);
            // The offset is measured from the tile, which moves along, so it is added to where it is now.
            let (x, y) = me.desk.child_position(&t);
            me.desk.move_(&t, x + dx, y + dy);
        });
        let (me, s2, w) = (Rc::downgrade(self), s.clone(), t.downgrade());
        drag.connect_drag_end(move |_, _, _| {
            let (Some(me), Some(t)) = (me.upgrade(), w.upgrade()) else { return };
            if !me.dragging.replace(false) {
                return;
            }
            let (x, y) = me.desk.child_position(&t);
            let (zoom, x0, y0) = me.view.get();
            let to = (((x - x0) / zoom) as i32, ((y - y0) / zoom) as i32, s2.width, s2.height);
            me.put(&s2.name, settle(to, &me.others(&s2.name)));
            // It goes to its place even when that is where it was.
            me.shown.replace(None);
            me.look();
        });
        t.add_controller(drag);
        let keys = gtk::EventControllerKey::new();
        let (me, s2) = (Rc::downgrade(self), s.clone());
        keys.connect_key_pressed(move |_, k, _, _| {
            let Some(me) = me.upgrade() else { return glib::Propagation::Proceed };
            let side = match k {
                gdk::Key::space | gdk::Key::Return | gdk::Key::KP_Enter => {
                    me.choose(&s2.name);
                    return glib::Propagation::Stop;
                }
                _ if !movable => return glib::Propagation::Proceed,
                gdk::Key::Left => Side::Left,
                gdk::Key::Right => Side::Right,
                gdk::Key::Up => Side::Above,
                gdk::Key::Down => Side::Below,
                _ => return glib::Propagation::Proceed,
            };
            let others = me.others(&s2.name);
            let middle = |p: &Place| (p.0 + p.2 / 2, p.1 + p.3 / 2);
            let here = middle(&place(&s2));
            let near = others.iter().min_by_key(|o| (middle(o).0 - here.0).abs() + (middle(o).1 - here.1).abs());
            if let Some(o) = near {
                me.chosen.replace(s2.name.clone());
                me.put(&s2.name, put_beside(place(&s2), *o, side, &others));
                me.look();
            }
            glib::Propagation::Stop
        });
        t.add_controller(keys);
        t
    }

    fn others(&self, name: &str) -> Vec<Place> {
        self.shown.borrow().iter().flat_map(|n| &n.on).filter(|s| s.name != name).map(place).collect()
    }

    /// What can be set on the chosen screen, and those that are off.
    fn fill_rows(self: &Rc<Self>) {
        while let Some(c) = self.rows.first_child() {
            self.rows.remove(&c);
        }
        let Some(now) = self.shown.borrow().clone() else { return };
        let name = self.chosen.borrow().clone();
        if let Some(s) = now.on.iter().find(|s| s.name == name) {
            self.rows.append(&card(self.settings_of(s, now.on.len() > 1)));
        }
        if !now.off.is_empty() {
            self.rows.append(&card(now.off.iter().map(|s| {
                let b = named_button(&tr("Switch on"), &format!("{}: {}", tr("Switch on"), s.name));
                let (me, name) = (Rc::downgrade(self), s.name.clone());
                b.connect_clicked(move |_| {
                    if let Some(me) = me.upgrade() {
                        me.set(&[(&name, "enabled", Value::Bool(true))]);
                    }
                });
                fact(&s.name, &format!("{} · {}", s.description, tr("Off")), &b)
            })));
        }
    }

    /// A list where choosing a line runs `f` with its number.
    fn list(
        self: &Rc<Self>,
        title: &str,
        screen: &str,
        lines: &[String],
        now: usize,
        f: impl Fn(&Rc<Self>, usize) + 'static,
    ) -> gtk::DropDown {
        let d = gtk::DropDown::from_strings(&lines.iter().map(String::as_str).collect::<Vec<_>>());
        d.set_valign(gtk::Align::Center);
        d.set_selected(now as u32);
        name_list(&d, &format!("{title}: {screen}"));
        let me = Rc::downgrade(self);
        d.connect_selected_notify(move |d| {
            if let Some(me) = me.upgrade() {
                f(&me, d.selected() as usize);
            }
        });
        d
    }

    fn settings_of(self: &Rc<Self>, s: &Screen, several: bool) -> Vec<gtk::ListBoxRow> {
        let mut rows = Vec::new();
        let set: iterum_components::Screen = self.live.get::<Screens>().screens.into_iter().find(|x| x.name == s.name).unwrap_or_default();
        let name = s.name.clone();
        if several {
            let main = gtk::Switch::builder().active(s.main).sensitive(!s.main).valign(gtk::Align::Center).build();
            main.update_property(&[Property::Label(&format!("{}: {}", tr("Main screen"), s.name))]);
            let (me, all) = (Rc::downgrade(self), self.names());
            let n = name.clone();
            main.connect_active_notify(move |_| {
                if let Some(me) = me.upgrade() {
                    let changes: Vec<_> = all.iter().map(|x| (x.as_str(), "main", Value::Bool(*x == n))).collect();
                    me.set(&changes);
                }
            });
            rows.push(fact(&tr("Main screen"), &tr("Programs and messages open here"), &main));
        }
        // "1920x1080@59.94", sorted into sizes and how often each is drawn in a second.
        let modes: Vec<(String, f64)> =
            s.modes.iter().filter_map(|m| m.split_once('@').and_then(|(a, r)| Some((a.to_string(), r.parse().ok()?)))).collect();
        let mut sizes: Vec<String> = Vec::new();
        for (m, _) in &modes {
            if !sizes.contains(m) {
                sizes.push(m.clone());
            }
        }
        sizes.sort_by_key(|m| std::cmp::Reverse(m.split('x').filter_map(|n| n.parse::<i64>().ok()).product::<i64>()));
        let (size, rate) = match set.mode.split_once('@') {
            Some((a, r)) => (a.to_string(), r.parse().unwrap_or(s.refresh)),
            None if set.mode.contains('x') => (set.mode.clone(), s.refresh),
            None => (String::new(), s.refresh),
        };
        if !sizes.is_empty() {
            let lines: Vec<String> = std::iter::once(tr("Best")).chain(sizes.iter().map(|m| m.replace('x', " × "))).collect();
            let at = sizes.iter().position(|m| *m == size).map_or(0, |i| i + 1);
            let (n, sizes2) = (name.clone(), sizes.clone());
            let d = self.list(&tr("Resolution"), &s.name, &lines, at, move |me, i| {
                let v = i.checked_sub(1).and_then(|i| sizes2.get(i)).map_or("best".into(), Clone::clone);
                me.try_mode(&n, v);
            });
            rows.push(fact(&tr("Resolution"), &tr("Best is the sharpest"), &d));
        }
        let of_size = if size.is_empty() {
            modes.iter().find(|m| (m.1 - s.refresh).abs() < 0.01).map_or(String::new(), |m| m.0.clone())
        } else {
            size
        };
        let mut rates: Vec<f64> = modes.iter().filter(|m| m.0 == of_size).map(|m| m.1).collect();
        rates.sort_by(|a, b| b.total_cmp(a));
        if rates.len() > 1 {
            let lines: Vec<String> = rates.iter().map(|r| format!("{} Hz", (r * 100.0).round() / 100.0)).collect();
            let at = rates.iter().position(|r| (r - rate).abs() < 0.01).unwrap_or(0);
            let n = name.clone();
            let d = self.list(&tr("Pictures in a second"), &s.name, &lines, at, move |me, i| {
                if let Some(r) = rates.get(i) {
                    me.try_mode(&n, format!("{of_size}@{r}"));
                }
            });
            rows.push(fact(&tr("Pictures in a second"), &tr("More looks smoother and needs more power"), &d));
        }
        let scales = [0.0, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
        let mut lines: Vec<String> = scales.iter().map(|x| format!("{:.0} %", x * 100.0)).collect();
        lines[0] = format!("{} ({:.0} %)", tr("Automatic"), s.scale * 100.0);
        if set.scale > 0.0 {
            lines[0] = tr("Automatic");
        }
        let at = scales.iter().position(|x| (x - set.scale).abs() < 0.01);
        if at.is_none() {
            lines.push(format!("{:.0} %", set.scale * 100.0));
        }
        let n = name.clone();
        let d = self.list(&tr("Size of everything"), &s.name, &lines, at.unwrap_or(lines.len() - 1), move |me, i| {
            if let Some(x) = scales.get(i) {
                me.set(&[(&n, "scale", Value::Float(*x))]);
            }
        });
        rows.push(fact(&tr("Size of everything"), &tr("Larger is easier to read, smaller has more room"), &d));
        let turns = [
            (Rotation::Normal, "normal", tr("Not turned")),
            (Rotation::Left, "left", tr("To the left")),
            (Rotation::Right, "right", tr("To the right")),
            (Rotation::Half, "half", tr("Upside down")),
            (Rotation::Flipped, "flipped", tr("Mirrored")),
        ];
        let at = turns.iter().position(|t| t.0 == set.rotation).unwrap_or(0);
        let lines: Vec<String> = turns.iter().map(|t| t.2.clone()).collect();
        let n = name.clone();
        let d = self.list(&tr("Turned"), &s.name, &lines, at, move |me, i| {
            if let Some(t) = turns.get(i) {
                me.set(&[(&n, "rotation", Value::Text(t.1.into()))]);
            }
        });
        rows.push(fact(&tr("Turned"), &tr("When the screen itself stands on its side"), &d));
        if several {
            let b = named_button(&tr("Switch off"), &format!("{}: {}", tr("Switch off"), s.name));
            let me = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(me) = me.upgrade() {
                    me.set(&[(&name, "enabled", Value::Bool(false))]);
                }
            });
            rows.push(fact(&tr("Use this screen"), &tr("Its windows go to another one until it is on again"), &b));
        }
        rows
    }

    fn names(&self) -> Vec<String> {
        self.shown.borrow().iter().flat_map(|n| n.on.iter().chain(&n.off)).map(|s| s.name.clone()).collect()
    }

    /// Changes the resolution, and goes back when nobody says that the picture is fine.
    fn try_mode(self: &Rc<Self>, name: &str, mode: String) {
        let before = self.live.value("screens", "screen");
        self.set(&[(name, "mode", Value::Text(mode))]);
        if self.live.value("screens", "screen") == before {
            return;
        }
        let q = gtk::AlertDialog::builder()
            .message(tr("Can you see this?"))
            .detail(format!("{} {PATIENCE} {}", tr("Without an answer it goes back in"), tr("seconds.")))
            .buttons([tr("Go back"), tr("Keep it")])
            .cancel_button(0)
            .default_button(1)
            .modal(true)
            .build();
        let window = self.desk.root().and_downcast::<gtk::Window>();
        let enough = gio::Cancellable::new();
        let late = enough.clone();
        glib::timeout_add_local_once(Duration::from_secs(PATIENCE.into()), move || late.cancel());
        let me = self.clone();
        q.choose(window.as_ref(), Some(&enough), move |r| {
            if r != Ok(1) {
                if let Err(e) = me.live.set("screens", "screen", Some(before)) {
                    me.error.set_label(&e.to_string());
                    me.error.set_visible(true);
                }
                me.shown.replace(None);
                me.look();
            }
        });
    }
}
