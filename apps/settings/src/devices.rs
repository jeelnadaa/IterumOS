// SPDX-License-Identifier: GPL-3.0-or-later
//! Each keyboard, mouse, pen and controller by itself: what is different for it, buttons that become others, and a
//! place to try it. The same as `device` in the files, and `iterumctl devices`.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::mpsc::{TrySendError, sync_channel};
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{gdk, gio, glib, prelude::*};
use iterum_components::{Devices, codes, matches};
use iterum_schema::{Kind, Record, Setting, Value};
use iterum_system::controllers::{self, Controller, Told};
use iterum_ui::controls::{fact, icon_button, named_button};
use iterum_ui::{Live, records, tr};

use crate::look::card;
use crate::pc::says;

/// One that is connected, whoever found it.
#[derive(Clone, Debug)]
struct Found {
    name: String,
    kinds: Vec<String>,
    pad: Option<Controller>,
    ago: Option<u64>,
}

fn connected() -> Vec<Found> {
    let desktop = iterum_ipc::Client::connect().and_then(|mut c| c.ask(&iterum_ipc::Request::Devices));
    let mut all: Vec<Found> = match desktop {
        Ok(iterum_ipc::Reply::Devices(d)) => d.into_iter().map(|d| Found { name: d.name, kinds: d.kinds, pad: None, ago: d.ago }).collect(),
        _ => vec![],
    };
    // Buttons of the PC's case, such as the one that switches it off, are no device to anybody.
    all.retain(|d| d.kinds.iter().any(|k| k != "switch") && !["Power Button", "Sleep Button", "Video Bus"].contains(&d.name.as_str()));
    all.extend(controllers::all().into_iter().map(|c| Found {
        name: c.name.clone(),
        kinds: vec!["controller".into()],
        pad: Some(c),
        ago: None,
    }));
    // Many keyboards are several devices with one name.
    let mut one: Vec<Found> = vec![];
    for d in all {
        match one.iter_mut().find(|o| o.name == d.name) {
            Some(o) => {
                o.kinds.extend(d.kinds.into_iter().filter(|k| !o.kinds.contains(k)).collect::<Vec<_>>());
                o.ago = o.ago.into_iter().chain(d.ago).min();
            }
            None => one.push(d),
        }
    }
    one
}

fn kind(k: &str) -> String {
    match k {
        "keyboard" => tr("Keyboard"),
        "pointer" => tr("Mouse"),
        "touch" => tr("Touch screen"),
        "pen" => tr("Pen"),
        "gestures" => tr("Touchpad"),
        "controller" => tr("Controller"),
        k => k.to_string(),
    }
}

fn axis(a: &str) -> String {
    match a {
        "Left stick, across" => tr("Left stick, across"),
        "Left stick, down" => tr("Left stick, down"),
        "Right stick, across" => tr("Right stick, across"),
        "Right stick, down" => tr("Right stick, down"),
        "Left trigger" => tr("Left trigger"),
        "Right trigger" => tr("Right trigger"),
        "Cross, across" => tr("Cross, across"),
        "Cross, down" => tr("Cross, down"),
        a => a.to_string(),
    }
}

fn kinds(d: &Found) -> String {
    let pad = d.kinds.iter().any(|k| k == "gestures");
    d.kinds.iter().filter(|k| *k != "switch" && !(pad && *k == "pointer")).map(|k| kind(k)).collect::<Vec<_>>().join(", ")
}

pub fn page(live: &Live) -> gtk::Widget {
    let to = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let live = live.clone();
    let weak = to.downgrade();
    let busy = Rc::new(Cell::new(false));
    let look = move || {
        let Some(to) = weak.upgrade() else { return glib::ControlFlow::Break };
        if busy.replace(true) || (to.first_child().is_some() && !to.is_mapped()) {
            return glib::ControlFlow::Continue;
        }
        let (live, busy) = (live.clone(), busy.clone());
        glib::spawn_future_local(async move {
            let all = gio::spawn_blocking(connected).await.unwrap_or_default();
            busy.set(false);
            let names = all.iter().map(|d| format!("{}\n{}\n", d.name, kinds(d))).collect::<String>();
            // Only what changed is drawn, so a button doesn't go away under somebody's finger.
            if to.widget_name() != names.as_str() {
                to.set_widget_name(&names);
                while let Some(c) = to.first_child() {
                    to.remove(&c);
                }
                let mut rows = Vec::new();
                for d in &all {
                    let b = named_button(&tr("Try and change"), &format!("{}: {}", tr("Try and change"), d.name));
                    let (live, d2) = (live.clone(), d.clone());
                    b.connect_clicked(move |b| open(b, &live, &d2));
                    let row = fact(&d.name, &kinds(d), &b);
                    row.set_widget_name(&d.name);
                    rows.push(row);
                }
                if rows.is_empty() {
                    rows.push(fact(&tr("Devices"), &tr("The desktop doesn't say which there are"), &says("")));
                }
                to.append(&card(rows));
            }
            // The one that is used now is marked, so it is found among several with odd names.
            if let Some(list) = to.first_child() {
                let mut row = list.first_child();
                while let Some(r) = row {
                    let now = all.iter().any(|d| r.widget_name() == d.name && d.ago.is_some_and(|a| a < 1500));
                    if now {
                        r.add_css_class("used-now")
                    } else {
                        r.remove_css_class("used-now")
                    }
                    row = r.next_sibling();
                }
            }
        });
        glib::ControlFlow::Continue
    };
    look();
    glib::timeout_add_local(Duration::from_millis(700), look);
    to.upcast()
}

/// The entry of one device in the settings, and changing it.
#[derive(Clone)]
struct Own {
    live: Live,
    name: String,
}

impl Own {
    fn all(&self) -> Vec<Record> {
        if let Value::Records(r) = self.live.value("devices", "device") { r } else { vec![] }
    }

    fn is_it(&self, r: &Record) -> bool {
        matches!(r.get("name"), Some(Value::Text(n)) if matches(n, &self.name))
    }

    fn get(&self) -> Record {
        self.all().into_iter().find(|r| self.is_it(r)).unwrap_or_else(|| [("name".into(), Value::Text(self.name.clone()))].into())
    }

    fn set(&self, new: Record) {
        let mut all = self.all();
        let at = all.iter().position(|r| self.is_it(r));
        // Only its name is left: nothing is different any more.
        match (at, new.len() > 1) {
            (Some(i), true) => all[i] = new,
            (Some(i), false) => drop(all.remove(i)),
            (None, true) => all.push(new),
            (None, false) => return,
        }
        if let Err(e) = self.live.set("devices", "device", Some(Value::Records(all))) {
            eprintln!("{e}");
        }
    }

    fn changes(&self) -> Vec<String> {
        self.live.get::<Devices>().devices.into_iter().find(|d| matches(&d.name, &self.name)).map_or_else(Vec::new, |d| d.change)
    }

    fn set_changes(&self, all: Vec<String>) {
        let mut r = self.get();
        if all.is_empty() {
            r.remove("change")
        } else {
            r.insert("change".into(), Value::List(all))
        };
        self.set(r);
    }
}

fn settings() -> &'static [Setting] {
    iterum_components::all()
        .iter()
        .find(|i| i.name == "devices")
        .and_then(|i| i.settings.first())
        .and_then(|s| if let Kind::Records { settings, .. } = s.kind { Some(settings) } else { None })
        .unwrap_or(&[])
}

/// What can be different for a device of this kind.
fn fitting(kinds: &[String], key: &str) -> bool {
    let is = |k: &str| kinds.iter().any(|x| x == k);
    match key {
        "enabled" => !is("controller"),
        "layout" | "variant" | "options" => is("keyboard"),
        "speed" | "acceleration" | "natural-scroll" | "scroll-speed" | "left-handed" => is("pointer"),
        "tap-to-click" => is("gestures"),
        "screen" | "tablet-area" | "screen-area" | "turn" => is("pen") || is("touch"),
        "softness" | "lightest" | "heaviest" | "like-mouse" => is("pen"),
        _ => false,
    }
}

fn heading(text: &str) -> gtk::Label {
    let l = gtk::Label::builder().label(text).xalign(0.0).accessible_role(gtk::AccessibleRole::Heading).build();
    l.add_css_class("heading");
    l
}

fn open(from: &gtk::Button, live: &Live, d: &Found) {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for m in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom, gtk::Widget::set_margin_start, gtk::Widget::set_margin_end] {
        m(column.upcast_ref(), 16);
    }
    let own = Own { live: live.clone(), name: d.name.clone() };
    column.append(&heading(&tr("Try it")));
    // The last thing that was pressed, for "what does it become".
    let last: Rc<dyn Fn(u32)>;
    let changes = heading(&tr("Buttons and keys that do something else"));
    let (editor, heard) = changer(&own, d);
    last = heard;
    match &d.pad {
        Some(c) => column.append(&try_pad(c, last)),
        None => column.append(&try_here(d, last)),
    }
    column.append(&changes);
    column.append(&editor);
    let fits = d.kinds.clone();
    if settings().iter().any(|s| fitting(&fits, s.key)) {
        column.append(&heading(&tr("Only for this device")));
        let (get, set) = (own.clone(), own.clone());
        let grid = records::fields(settings(), move |s| fitting(&fits, s.key), Rc::new(move || get.get()), Rc::new(move |r| set.set(r)));
        grid.set_margin_start(0);
        column.append(&grid);
    }
    let scroll = gtk::ScrolledWindow::builder()
        .child(&column)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .max_content_height(620)
        .build();
    let w = gtk::Window::builder().title(&d.name).modal(true).default_width(560).child(&scroll).build();
    w.set_transient_for(from.root().and_downcast::<gtk::Window>().as_ref());
    w.present();
}

/// Shows the changes of a device and makes new ones. Gives back what has to hear of each press.
fn changer(own: &Own, d: &Found) -> (gtk::Widget, Rc<dyn Fn(u32)>) {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.add_css_class("card");
    all.append(&list);
    let fill = {
        let (list, own) = (list.clone(), own.clone());
        move || {
            list.remove_all();
            let now = own.changes();
            for t in &now {
                let words = codes::change(t).map_or_else(
                    || format!("{t}: {}", tr("there is no such key")),
                    |(from, to)| format!("{} → {}", codes::name(from), to.map_or_else(|| tr("nothing"), codes::name)),
                );
                let b = icon_button("list-remove-symbolic", &format!("{}: {words}", tr("Remove")));
                let (own, t, now) = (own.clone(), t.clone(), now.clone());
                b.connect_clicked(move |_| own.set_changes(now.iter().filter(|x| **x != t).cloned().collect()));
                list.append(&fact(&words, "", &b));
            }
            list.set_visible(!now.is_empty());
        }
    };
    fill();
    own.live.follow(&all, move |_| fill());

    let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let from: Rc<Cell<Option<u32>>> = Rc::default();
    let pressed = gtk::Label::builder().label(tr("Press it above")).xalign(0.0).hexpand(true).build();
    pressed.set_widget_name("pressed");
    line.append(&pressed);
    // A key can become a button of the mouse, but nothing of it a button of a controller, which only games know.
    let pad = d.pad.is_some();
    let names: Rc<Vec<String>> = Rc::new(
        std::iter::once(codes::NOTHING.to_string())
            .chain(codes::CODES.iter().filter(|c| (0x120..0x140).contains(&c.1) == pad && c.1 != 0x14b).map(|c| c.0.to_string()))
            .collect(),
    );
    let shown: Vec<String> = names.iter().map(|n| if n == codes::NOTHING { tr("nothing") } else { n.clone() }).collect();
    let to = gtk::DropDown::from_strings(&shown.iter().map(String::as_str).collect::<Vec<_>>());
    to.set_enable_search(true);
    to.set_expression(Some(&gtk::PropertyExpression::new(gtk::StringObject::static_type(), gtk::Expression::NONE, "string")));
    iterum_ui::controls::name_list(&to, &tr("Becomes"));
    line.append(&gtk::Label::new(Some("→")));
    line.append(&to);
    let add = gtk::Button::with_label(&tr("Add"));
    add.set_sensitive(false);
    let (f, own2, names2, to2) = (from.clone(), own.clone(), names, to);
    add.connect_clicked(move |_| {
        let (Some(c), Some(t)) = (f.get(), names2.get(to2.selected() as usize)) else { return };
        let mut now: Vec<String> = own2.changes().into_iter().filter(|x| codes::change(x).is_some_and(|x| x.0 != c)).collect();
        now.push(format!("{}={t}", codes::name(c)));
        own2.set_changes(now);
    });
    line.append(&add);
    all.append(&line);
    let help = gtk::Label::builder()
        .label(if pad {
            tr("Counts in games that are started afterwards.")
        } else {
            tr("What is pressed here already has its change. To change a key again, remove its line first.")
        })
        .xalign(0.0)
        .wrap(true)
        .build();
    help.add_css_class("muted");
    help.add_css_class("help");
    all.append(&help);
    let heard = Rc::new(move |c: u32| {
        from.set(Some(c));
        pressed.set_label(&codes::name(c));
        add.set_sensitive(true);
    });
    (all.upcast(), heard)
}

/// Shows one more press.
type Show = Rc<dyn Fn(&str)>;

/// A point of a line and how hard the pen pressed there, or the end of a line.
type Point = Option<(f64, f64, f64)>;

/// The last presses, newest first.
fn presses() -> (gtk::Box, Show) {
    let line = gtk::Box::builder().spacing(6).height_request(30).accessible_role(gtk::AccessibleRole::Status).build();
    line.update_property(&[Property::Label(&tr("What arrived"))]);
    let l = line.clone();
    let add = Rc::new(move |t: &str| {
        let c = gtk::Label::new(Some(t));
        c.add_css_class("keycap");
        l.prepend(&c);
        let mut n = 0;
        let mut at = l.first_child();
        while let Some(c) = at {
            at = c.next_sibling();
            n += 1;
            if n > 7 {
                l.remove(&c);
            }
        }
    });
    (line, add)
}

/// A field that shows every key, button, turn of the wheel and how hard a pen presses.
fn try_here(d: &Found, heard: Rc<dyn Fn(u32)>) -> gtk::Widget {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let field = gtk::DrawingArea::builder().content_height(130).focusable(true).focus_on_click(true).build();
    field.set_accessible_role(gtk::AccessibleRole::Img);
    field.update_property(&[Property::Label(&tr("Press keys, click, scroll or draw here"))]);
    field.add_css_class("card");
    let over = gtk::Overlay::builder().child(&field).build();
    let hint = gtk::Label::builder().label(tr("Press keys, click, scroll or draw here")).can_target(false).build();
    hint.add_css_class("muted");
    over.add_overlay(&hint);
    all.append(&over);
    let (line, add) = presses();
    all.append(&line);

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let (h, a) = (heard.clone(), add.clone());
    keys.connect_key_pressed(move |_, _, code, _| {
        let c = code.saturating_sub(8);
        a(&codes::name(c));
        h(c);
        // Tab and Esc are tried too. To leave, there is the mouse, or F6 as everywhere in GTK.
        if code == 72 { glib::Propagation::Proceed } else { glib::Propagation::Stop }
    });
    field.add_controller(keys);

    // Where the pen or the mouse drew, and how hard.
    let drawn: Rc<RefCell<Vec<Point>>> = Rc::default();
    let d2 = drawn.clone();
    field.set_draw_func(move |f, cr, _, _| {
        let c = f.color();
        cr.set_source_rgb(c.red().into(), c.green().into(), c.blue().into());
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        let all = d2.borrow();
        for p in all.windows(2) {
            if let [Some(a), Some(b)] = p {
                cr.set_line_width(1.0 + b.2 * 14.0);
                cr.move_to(a.0, a.1);
                cr.line_to(b.0, b.1);
                let _ = cr.stroke();
            }
        }
    });
    let click = gtk::GestureClick::builder().button(0).build();
    click.set_propagation_phase(gtk::PropagationPhase::Capture);
    let (h, a, f) = (heard, add.clone(), field.downgrade());
    click.connect_pressed(move |g, _, _, _| {
        if let Some(f) = f.upgrade() {
            f.grab_focus();
        }
        let c = match g.current_button() {
            1 => 0x110,
            2 => 0x112,
            3 => 0x111,
            8 => 0x113,
            9 => 0x114,
            _ => return,
        };
        a(&codes::name(c));
        h(c);
    });
    field.add_controller(click);
    let drag = gtk::GestureDrag::new();
    drag.set_propagation_phase(gtk::PropagationPhase::Capture);
    let d2 = drawn.clone();
    drag.connect_drag_begin(move |_, _, _| {
        let mut d = d2.borrow_mut();
        if d.len() > 4000 {
            d.clear();
        }
        d.push(None);
    });
    let (d2, f, seen) = (drawn, field.downgrade(), Rc::new(Cell::new(false)));
    let (hint, a) = (hint, add.clone());
    drag.connect_drag_update(move |g, x, y| {
        let Some((x0, y0)) = g.start_point() else { return };
        let force = g.last_event(g.current_sequence().as_ref()).and_then(|e| e.axis(gdk::AxisUse::Pressure)).unwrap_or(0.15);
        if force > 0.9 && !seen.replace(true) {
            a(&tr("Full force"));
        }
        hint.set_visible(false);
        d2.borrow_mut().push(Some((x0 + x, y0 + y, force)));
        if let Some(f) = f.upgrade() {
            f.queue_draw();
        }
    });
    field.add_controller(drag);
    let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
    let moved = Cell::new((0.0f64, 0.0f64));
    wheel.connect_scroll(move |_, x, y| {
        let (a0, b0) = moved.get();
        let (x, y) = (a0 + x, b0 + y);
        moved.set((x, y));
        // A touchpad sends many small ones.
        if x.abs() >= 1.0 || y.abs() >= 1.0 {
            moved.set((0.0, 0.0));
            add(if y.abs() >= x.abs() {
                if y > 0.0 { "↓" } else { "↑" }
            } else if x > 0.0 {
                "→"
            } else {
                "←"
            });
        }
        glib::Propagation::Stop
    });
    field.add_controller(wheel);
    let _ = d;
    all.upcast()
}

/// Every stick and button of a controller, as it is now.
fn try_pad(c: &Controller, heard: Rc<dyn Fn(u32)>) -> gtk::Widget {
    let all = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let hint = gtk::Label::builder().label(tr("Press its buttons and move its sticks")).xalign(0.0).build();
    hint.add_css_class("muted");
    all.append(&hint);
    let (line, add) = presses();
    all.append(&line);
    let grid = gtk::Grid::builder().column_spacing(12).row_spacing(4).build();
    let mut bars = BTreeMap::new();
    for (i, a) in c.axes.iter().enumerate() {
        let (x, y) = ((i % 2) as i32 * 2, (i / 2) as i32);
        let l = gtk::Label::builder().label(axis(a)).xalign(0.0).build();
        let bar = gtk::LevelBar::builder().min_value(0.0).max_value(1.0).width_request(150).valign(gtk::Align::Center).build();
        bar.update_property(&[Property::Label(&axis(a))]);
        bar.set_value(0.5);
        grid.attach(&l, x, y, 1, 1);
        grid.attach(&bar, x + 1, y, 1, 1);
        bars.insert(a.clone(), bar);
    }
    all.append(&grid);
    let (tell, told) = sync_channel::<Told>(256);
    let path = c.path.clone();
    std::thread::spawn(move || {
        controllers::watch(&path, |t| match tell.try_send(t) {
            Err(TrySendError::Disconnected(_)) => false,
            // Too much at once to show. The next one says where it stands.
            Ok(()) | Err(_) => true,
        });
    });
    let weak = all.downgrade();
    glib::timeout_add_local(Duration::from_millis(16), move || {
        // The window was closed, and with this the thread hears of it too.
        if weak.upgrade().is_none_or(|w| w.root().is_none()) {
            return glib::ControlFlow::Break;
        }
        for t in told.try_iter() {
            match t {
                Told::Button(b, true) => {
                    add(&codes::name(b));
                    heard(b);
                }
                Told::Axis(a, v) => {
                    if let Some(b) = bars.get(&a) {
                        // Triggers begin at their end, sticks in the middle.
                        b.set_value(if a.ends_with("trigger") { v } else { f64::midpoint(v, 1.0) });
                    }
                }
                Told::Gone => hint.set_label(&tr("It isn't connected any more")),
                Told::Button(..) => {}
            }
        }
        glib::ControlFlow::Continue
    });
    all.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_of_a_device_has_its_place() {
        let every: Vec<String> = ["keyboard", "pointer", "gestures", "pen", "touch"].map(String::from).into();
        for s in settings().iter().filter(|s| !["name", "change"].contains(&s.key)) {
            assert!(fitting(&every, s.key), "{} is on no page", s.key);
        }
        assert!(!settings().is_empty());
    }
}
