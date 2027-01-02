// SPDX-License-Identifier: GPL-3.0-or-later
//! The visual editor (SPEC section 5.3): every part of the desktop can be clicked and is changed where it is.
//! What isn't on the screen now, such as the Start menu, stands in a row at the top.
//!
//! Each change is there at once and goes into the same files as everything else. "Take it all back" undoes
//! what was done since the editor opened.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::accessible::Property;
use gtk::{gdk, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use iterum_ipc::{Reply, Request};
use iterum_schema::ComponentInfo;
use iterum_ui::tr;

use crate::{panel, shell};

const CARD: i32 = 480;

/// What a panel on the screen is called in the settings.
fn component(panel: &str) -> Option<&'static str> {
    Some(match panel.strip_prefix("iterum-")? {
        a if a.starts_with("addon-") => "addons",
        "taskbar" => "taskbar",
        "dock" => "dock",
        "menubar" => "menu-bar",
        "strip" => "desktop-strip",
        "clock" => "desktop-clock",
        "notifications" => "notifications",
        _ => return None,
    })
}

/// Something that can be clicked, and where it is on this screen.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    component: &'static str,
    /// Which add-on it is, if it is one on the desktop.
    addon: Option<String>,
    /// Tells two windows apart.
    number: u64,
    at: (i32, i32, i32, i32),
}

pub struct Editor {
    window: gtk::Window,
    screen: String,
    fixed: gtk::Fixed,
    card: gtk::Box,
    shown: RefCell<Vec<Part>>,
    chosen: Cell<Option<&'static str>>,
    /// How many changes there were when it opened.
    before: usize,
    open: Cell<bool>,
    /// One of the handles is being pulled.
    pulling: Rc<Cell<bool>>,
}

thread_local! {
    static OPEN: RefCell<Option<Rc<Editor>>> = const { RefCell::new(None) };
}

fn info(name: &str) -> Option<&'static ComponentInfo> {
    iterum_components::all().into_iter().find(|i| i.name == name)
}

/// Opens it, or closes it when it is open. With the name of a part, that is chosen at once.
pub fn toggle(part: &str) {
    if let Some(e) = OPEN.with_borrow_mut(Option::take) {
        e.close();
        return;
    }
    let s = shell();
    let screen = s.desk.active_screen();
    let window = panel::surface(&s.app, "edit", Layer::Overlay);
    window.set_monitor(panel::monitor(&screen).as_ref());
    for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        window.set_anchor(e, true);
    }
    panel::stretch(&window);
    window.set_exclusive_zone(-1);
    window.set_keyboard_mode(KeyboardMode::Exclusive);
    window.update_property(&[Property::Label(&tr("Change the desktop"))]);
    let fixed = gtk::Fixed::new();
    let over = gtk::Overlay::builder().child(&fixed).build();
    over.add_css_class("edit");
    let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).visible(false).build();
    card.add_css_class("sheet");
    card.set_size_request(CARD, -1);
    card.set_halign(gtk::Align::Start);
    card.set_valign(gtk::Align::Start);
    window.set_child(Some(&over));
    let me = Rc::new(Editor {
        window,
        screen,
        fixed,
        card,
        shown: RefCell::default(),
        chosen: Cell::new(None),
        before: s.live.with(|c| c.history().len()),
        open: Cell::new(true),
        pulling: Rc::default(),
    });
    over.add_overlay(&me.row_of_parts());
    over.add_overlay(&me.card);
    let keys = gtk::EventControllerKey::new();
    let weak = Rc::downgrade(&me);
    keys.connect_key_pressed(move |_, k, _, _| {
        let Some(e) = weak.upgrade().filter(|_| k == gdk::Key::Escape) else { return glib::Propagation::Proceed };
        // First back to the choice, then out.
        if e.chosen.get().is_some() {
            e.choose(None)
        } else {
            end()
        }
        glib::Propagation::Stop
    });
    me.window.add_controller(keys);
    me.look();
    me.window.present();
    // A change can move or resize the parts.
    let weak = Rc::downgrade(&me);
    glib::timeout_add_local(Duration::from_millis(350), move || {
        let Some(e) = weak.upgrade().filter(|e| e.open.get()) else { return glib::ControlFlow::Break };
        e.look();
        glib::ControlFlow::Continue
    });
    if let Some(i) = info(part) {
        me.choose(Some(i.name));
    }
    OPEN.set(Some(me));
}

fn end() {
    if let Some(e) = OPEN.with_borrow_mut(Option::take) {
        e.close();
    }
}

impl Editor {
    fn close(&self) {
        self.open.set(false);
        self.window.destroy();
    }

    /// What is on this screen now, the smallest last so that it lies on top.
    fn parts(&self) -> Vec<Part> {
        let s = shell();
        let state = s.desk.state();
        let Some(screen) = state.screens.iter().find(|x| x.name == self.screen) else { return vec![] };
        let mut all = vec![Part { component: "wallpaper", addon: None, number: 0, at: (0, 0, screen.width, screen.height) }];
        for w in state.windows.iter().filter(|w| w.visible && !w.fullscreen && w.screen == self.screen) {
            let (x, y) = (w.x - screen.x, w.y - screen.y);
            all.push(Part { component: "windows", addon: None, number: w.id, at: (x, y, w.width, w.height) });
            all.push(Part { component: "title-bar", addon: None, number: w.id, at: (x, y, w.width, 40.min(w.height)) });
        }
        let corner = (screen.x, screen.y);
        drop(state);
        if let Some(Reply::Panels(panels)) = s.desk.ask(&Request::Panels) {
            for p in panels.iter().filter(|p| p.screen == self.screen) {
                if let Some(c) = component(&p.name) {
                    let addon = p.name.strip_prefix("iterum-addon-").map(String::from);
                    // Several add-ons are told apart by where they are.
                    let number = if addon.is_some() { (p.x * 100_000 + p.y).unsigned_abs().into() } else { 0 };
                    all.push(Part { component: c, addon, number, at: (p.x - corner.0, p.y - corner.1, p.width, p.height) });
                }
            }
        }
        all
    }

    /// Puts a frame around everything that can be clicked.
    fn look(self: &Rc<Self>) {
        // What is held in the hand must not be made anew.
        if self.pulling.get() {
            return;
        }
        let new = self.parts();
        if *self.shown.borrow() == new {
            return;
        }
        let had = self.fixed.focus_child().map(|w| w.widget_name());
        while let Some(c) = self.fixed.first_child() {
            self.fixed.remove(&c);
        }
        for p in &new {
            let Some(i) = info(p.component) else { continue };
            let b = gtk::Button::builder().width_request(p.at.2).height_request(p.at.3).build();
            b.add_css_class("edit-part");
            b.set_widget_name(&format!("{} {}", p.component, p.number));
            if p.component == "wallpaper" {
                b.add_css_class("ground");
            }
            if self.chosen.get() == Some(p.component) {
                b.add_css_class("chosen");
            }
            b.update_property(&[Property::Label(&tr(i.title)), Property::Description(&tr(i.help))]);
            b.set_tooltip_text(Some(&tr(i.title)));
            if let Some(a) = &p.addon {
                // It can be put somewhere else, also back on the bar.
                crate::add::dragged(&b, &crate::add::New::Addon(a.clone()));
            }
            let (me, name) = (Rc::downgrade(self), p.component);
            b.connect_clicked(move |_| {
                if let Some(e) = me.upgrade() {
                    e.choose(Some(name));
                }
            });
            self.fixed.put(&b, p.at.0.into(), p.at.1.into());
            if had.as_ref().is_some_and(|h| *h == b.widget_name()) {
                b.grab_focus();
            }
        }
        self.shown.replace(new);
        self.place_card();
        self.place_handles();
    }

    fn place_handles(&self) {
        let old: Vec<gtk::Widget> =
            std::iter::successors(self.fixed.first_child(), WidgetExt::next_sibling).filter(|w| w.has_css_class("pull")).collect();
        old.iter().for_each(|w| self.fixed.remove(w));
        let Some(name) = self.chosen.get() else { return };
        let Some(m) = panel::monitor(&self.screen) else { return };
        let screen = (m.geometry().width(), m.geometry().height());
        // Of several windows the one in front.
        let at = self.shown.borrow().iter().rev().find(|p| p.component == name).map(|p| p.at);
        for h in at.map(|at| crate::pull::handles(name, at, screen)).unwrap_or_default() {
            let (x, y) = (f64::from(h.x), f64::from(h.y));
            // In the middle of the edge, and never outside of the screen.
            let half = f64::from(crate::pull::SIZE) / 2.0;
            let (w, far) = (crate::pull::make(h, self.pulling.clone()), |all: i32| f64::from(all) - half * 2.0);
            self.fixed.put(&w, (x - half).clamp(0.0, far(screen.0)), (y - half).clamp(0.0, far(screen.1)));
        }
    }

    /// Something from the row, or an add-on that stands on the desktop, is let go over the screen.
    fn takes_what_is_dropped(self: &Rc<Self>, question: &gtk::Box) {
        let to = gtk::DropTarget::new(glib::Type::STRING, gdk::DragAction::COPY | gdk::DragAction::MOVE);
        let (me, question) = (Rc::downgrade(self), question.clone());
        to.connect_drop(move |_, v, x, y| {
            let new = v.get::<String>().ok().and_then(|t| crate::add::New::parse(&t));
            let (Some(e), Some(new)) = (me.upgrade(), new) else { return false };
            let inside = |p: &&Part| {
                let (px, py, w, h) = p.at;
                x >= f64::from(px) && y >= f64::from(py) && x < f64::from(px + w) && y < f64::from(py + h)
            };
            let bar = e.shown.borrow().iter().find(|p| p.component == "taskbar" && inside(p)).map(|p| p.at);
            let place = if let Some((bx, by, w, h)) = bar {
                let share = if h > w { (y - f64::from(by)) / f64::from(h) } else { (x - f64::from(bx)) / f64::from(w.max(1)) };
                crate::add::To::Bar(shell().slot_on_bar(&e.screen, share))
            } else {
                let (w, h) = (f64::from(e.fixed.width().max(1)), f64::from(e.fixed.height().max(1)));
                crate::add::To::Desktop(x / w, y / h)
            };
            crate::add::put(&new, place, &question);
            true
        });
        self.fixed.add_controller(to);
    }

    fn row_of_parts(self: &Rc<Self>) -> gtk::Widget {
        let all = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Start)
            .margin_top(54)
            .build();
        all.add_css_class("sheet");
        let title = gtk::Label::builder().label(tr("Click what you want to change")).accessible_role(gtk::AccessibleRole::Heading).build();
        title.add_css_class("heading");
        all.append(&title);
        let more = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .max_children_per_line(6)
            .min_children_per_line(3)
            .column_spacing(4)
            .row_spacing(4)
            .build();
        for name in [
            "theme",
            "start-menu",
            "search",
            "switcher",
            "quick-settings",
            "notifications",
            "animations",
            "tiling",
            "shortcuts",
            "automation",
        ] {
            let Some(i) = info(name) else { continue };
            let b = gtk::Button::with_label(&tr(i.title));
            b.add_css_class("flat");
            let me = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(e) = me.upgrade() {
                    e.choose(Some(name));
                }
            });
            more.insert(&b, -1);
        }
        all.append(&more);
        let question = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).visible(false).build();
        question.add_css_class("card");
        question.add_css_class("question");
        all.append(&crate::add::row(&question));
        all.append(&question);
        self.takes_what_is_dropped(&question);
        let ends = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).build();
        let back = gtk::Button::with_label(&tr("Take it all back"));
        let before = self.before;
        back.connect_clicked(move |_| {
            let s = shell();
            // Never more than was done since it opened.
            while s.live.with(|c| c.history().len()) > before && s.live.undo().is_ok() {}
        });
        let done = gtk::Button::with_label(&tr("Done"));
        done.add_css_class("suggested-action");
        done.connect_clicked(|_| end());
        ends.append(&back);
        ends.append(&done);
        all.append(&ends);
        all.upcast()
    }

    fn choose(self: &Rc<Self>, name: Option<&'static str>) {
        self.chosen.set(name);
        let mut c = self.fixed.first_child();
        while let Some(w) = c {
            let is = name.is_some_and(|n| w.widget_name().split(' ').next() == Some(n));
            if is {
                w.add_css_class("chosen")
            } else {
                w.remove_css_class("chosen")
            }
            c = w.next_sibling();
        }
        while let Some(c) = self.card.first_child() {
            self.card.remove(&c);
        }
        self.card.set_visible(name.is_some());
        if let Some(all) = self.fixed.parent() {
            if name.is_some() { all.add_css_class("busy") } else { all.remove_css_class("busy") }
        }
        let Some(i) = name.and_then(info) else { return self.place_handles() };
        let s = shell();
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let title =
            gtk::Label::builder().label(tr(i.title)).xalign(0.0).hexpand(true).accessible_role(gtk::AccessibleRole::Heading).build();
        title.add_css_class("heading");
        head.append(&title);
        let close = iterum_ui::controls::icon_button("window-close-symbolic", &tr("Close"));
        let me = Rc::downgrade(self);
        close.connect_clicked(move |_| {
            if let Some(e) = me.upgrade() {
                e.choose(None);
            }
        });
        head.append(&close);
        self.card.append(&head);
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        list.add_css_class("card");
        for set in i.settings.iter().filter(|x| !x.advanced) {
            list.append(&iterum_ui::controls::row(&s.live, i, set));
        }
        let height = panel::monitor(&self.screen).map_or(800, |m| m.geometry().height());
        self.card.append(
            &gtk::ScrolledWindow::builder()
                .child(&list)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .propagate_natural_height(true)
                .max_content_height((height / 2 - 60).clamp(220, 460))
                .build(),
        );
        let all = gtk::Button::builder().label(tr("Everything about it")).halign(gtk::Align::End).build();
        all.add_css_class("flat");
        all.connect_clicked(move |_| {
            end();
            shell().open_settings(i.name);
        });
        self.card.append(&all);
        self.place_card();
        self.place_handles();
        let first = list.clone();
        glib::idle_add_local_once(move || {
            first.child_focus(gtk::DirectionType::TabForward);
        });
    }

    /// Beside the part it belongs to, and never over it if there is room.
    fn place_card(&self) {
        let Some(name) = self.chosen.get() else { return };
        let Some(m) = panel::monitor(&self.screen) else { return };
        let (w, h) = (m.geometry().width(), m.geometry().height());
        let (_, tall, _, _) = self.card.measure(gtk::Orientation::Vertical, CARD);
        let at = self.shown.borrow().iter().rev().find(|p| p.component == name && p.component != "wallpaper").map(|p| p.at);
        let (x, y) = beside(at, (CARD, tall), (w, h));
        self.card.set_margin_start(x);
        self.card.set_margin_top(y);
    }
}

/// Where a card of this size goes: above or below what it belongs to, else beside it, else the middle.
fn beside(part: Option<(i32, i32, i32, i32)>, card: (i32, i32), screen: (i32, i32)) -> (i32, i32) {
    const GAP: i32 = 12;
    let fit = |v: i32, size: i32, all: i32| v.clamp(GAP, (all - size - GAP).max(GAP));
    let Some((x, y, w, h)) = part else {
        return (fit((screen.0 - card.0) / 2, card.0, screen.0), fit((screen.1 - card.1) / 2, card.1, screen.1));
    };
    let middle = (fit(x + (w - card.0) / 2, card.0, screen.0), fit(y + (h - card.1) / 2, card.1, screen.1));
    if y - GAP - card.1 >= GAP && h < screen.1 / 2 {
        (middle.0, y - GAP - card.1)
    } else if y + h + GAP + card.1 <= screen.1 - GAP {
        (middle.0, y + h + GAP)
    } else if x + w + GAP + card.0 <= screen.0 - GAP {
        (x + w + GAP, middle.1)
    } else if x - GAP - card.0 >= GAP {
        (x - GAP - card.0, middle.1)
    } else {
        middle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_never_covers_its_part_if_there_is_room() {
        let (card, screen) = ((480, 400), (1280, 800));
        let clear = |p: (i32, i32, i32, i32)| {
            let (x, y) = beside(Some(p), card, screen);
            assert!(x >= 0 && y >= 0 && x + card.0 <= screen.0 && y + card.1 <= screen.1, "{p:?}: {x},{y} is off the screen");
            let over = x < p.0 + p.2 && p.0 < x + card.0 && y < p.1 + p.3 && p.1 < y + card.1;
            assert!(!over, "{p:?} is covered by {x},{y}");
        };
        clear((10, 735, 1260, 55)); // a taskbar
        clear((0, 0, 1280, 30)); // a menu bar
        clear((0, 0, 64, 800)); // a bar on the left
        clear((1216, 0, 64, 800)); // and on the right
        let (x, y) = beside(Some((0, 0, 1280, 800)), card, screen);
        assert!(x > 0 && y > 0, "something as large as the screen has it in the middle");
        assert_eq!(beside(None, card, screen), (400, 200));
        assert_eq!(beside(Some((0, 0, 100, 100)), (900, 900), (640, 480)), (12, 12), "too large for the screen starts at its corner");
    }

    #[test]
    fn every_name_is_a_part_of_the_settings() {
        for p in ["taskbar", "dock", "menubar", "strip", "clock", "notifications"] {
            assert!(info(component(&format!("iterum-{p}")).unwrap()).is_some(), "{p}");
        }
        assert!(component("iterum-menu-start").is_none() && component("other").is_none());
        for n in ["wallpaper", "windows", "title-bar"] {
            assert!(info(n).is_some());
        }
    }
}
