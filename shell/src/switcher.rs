// SPDX-License-Identifier: GPL-3.0-or-later
//! The window switcher (Alt+Tab) and the overview of all windows and desktops.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{glib, pango, prelude::*};
use gtk4_layer_shell::{KeyboardMode, Layer, LayerShell};
use iterum_components::{Edge as Side, Overview, Switcher as Settings, SwitcherStyle};
use iterum_ipc::{Request, State, Target, Window};
use iterum_ui::tr;

use crate::panel::{self, Menu, Place, clear};
use crate::shell;

pub struct Switcher {
    window: gtk::Window,
    sheet: gtk::FlowBox,
    title: gtk::Label,
    items: RefCell<Vec<(u64, gtk::Widget)>>,
    /// Counts the times it opened, so a late timer doesn't show an old one.
    round: Cell<u32>,
    open: Cell<bool>,
    all: Rc<Menu>,
    page: gtk::Box,
}

fn head(w: &Window, chars: i32) -> gtk::Box {
    let s = shell();
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    line.append(&gtk::Image::builder().gicon(&s.apps.icon(&w.app)).pixel_size(20).build());
    let title = if w.title.is_empty() { s.apps.name(&w.app) } else { w.title.clone() };
    line.append(&gtk::Label::builder().label(&title).xalign(0.0).ellipsize(pango::EllipsizeMode::End).max_width_chars(chars).build());
    line
}

/// A size with the shape of the window, no higher or wider than allowed.
fn fitted(w: &Window, height: f64, widest: f64) -> (i32, i32) {
    let shape = f64::from(w.width.max(1)) / f64::from(w.height.max(1));
    let width = (height * shape).clamp(height * 0.6, widest);
    (width.round() as i32, (width / shape).min(height).round() as i32)
}

impl Switcher {
    pub fn new(app: &gtk::Application) -> Rc<Self> {
        let window = panel::surface(app, "switcher", Layer::Overlay);
        window.set_keyboard_mode(KeyboardMode::None);
        window.update_property(&[Property::Label(&tr("Window switcher"))]);
        let sheet =
            gtk::FlowBox::builder().selection_mode(gtk::SelectionMode::None).column_spacing(6).row_spacing(6).homogeneous(false).build();
        let title = gtk::Label::builder().ellipsize(pango::EllipsizeMode::End).max_width_chars(60).build();
        let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
        column.add_css_class("sheet");
        column.add_css_class("switcher");
        column.append(&sheet);
        column.append(&title);
        let around = gtk::Grid::new();
        around.attach(&column, 1, 1, 1, 1);
        window.set_child(Some(&around));
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page.add_css_class("overview");
        let all = Menu::new(app, "overview", Place::Full, &page);
        all.window.update_property(&[Property::Label(&tr("All windows and desktops"))]);
        let me = Rc::new(Self { window, sheet, title, items: RefCell::default(), round: Cell::new(0), open: Cell::new(false), all, page });
        let weak = Rc::downgrade(&me);
        glib::idle_add_local_once(move || {
            shell().desk.on_switcher(move |what| {
                let Some(m) = weak.upgrade() else { return };
                match what {
                    Some((windows, selected)) => m.show(windows, *selected),
                    None => m.hide(),
                }
            });
        });
        me
    }

    fn show(self: &Rc<Self>, windows: &[u64], selected: u64) {
        let set = shell().live.get::<Settings>();
        let same = self.open.get() && self.items.borrow().iter().map(|(i, _)| *i).eq(windows.iter().copied());
        if !same {
            self.fill(windows, &set);
        }
        self.mark(selected);
        if self.open.replace(true) {
            return;
        }
        // A quick Alt+Tab switches without anything flashing up.
        let round = self.round.get() + 1;
        self.round.set(round);
        let me = self.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(u64::from(set.delay)), move || {
            if me.open.get() && me.round.get() == round {
                me.place(&set);
                me.window.set_monitor(panel::monitor(&shell().desk.active_screen()).as_ref());
                me.window.present();
            }
        });
    }

    /// In the middle of the screen, or as a piece of the frame at its lower edge.
    fn place(&self, set: &Settings) {
        let frame = crate::style::frame_of(&shell().live);
        self.window.set_anchor(gtk4_layer_shell::Edge::Bottom, set.at_edge);
        self.window.set_exclusive_zone(if set.at_edge { -1 } else { 0 });
        let Some(around) = self.window.child().and_downcast::<gtk::Grid>() else { return };
        let Some(sheet) = around.child_at(1, 1) else { return };
        match frame.filter(|_| set.at_edge) {
            Some((frame, bar)) => panel::grow_from(&around, &sheet, Side::Bottom, frame.size as i32, bar),
            None => panel::flat(&around, &sheet),
        }
    }

    fn hide(&self) {
        self.open.set(false);
        self.window.set_visible(false);
        self.sheet.remove_all();
        self.items.borrow_mut().clear();
    }

    fn mark(&self, selected: u64) {
        for (id, w) in self.items.borrow().iter() {
            if *id == selected {
                w.add_css_class("here");
                let title = shell().desk.state().windows.iter().find(|w| w.id == selected).map(|w| w.title.clone()).unwrap_or_default();
                self.title.set_label(&title);
            } else {
                w.remove_css_class("here");
            }
        }
    }

    fn fill(self: &Rc<Self>, windows: &[u64], set: &Settings) {
        self.sheet.remove_all();
        let s = shell();
        let state: State = s.desk.state().clone();
        let screen = state.screens.iter().find(|x| x.focused).or(state.screens.first()).map_or(1280, |x| x.width);
        let size = f64::from(set.size);
        let mut items = Vec::new();
        let mut row_width = 0.0;
        for id in windows {
            let Some(w) = state.windows.iter().find(|w| w.id == *id) else { continue };
            let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
            column.add_css_class("item");
            match set.style {
                SwitcherStyle::Thumbnails => {
                    column.append(&head(w, 22));
                    let (width, height) = fitted(w, size, f64::from(screen) * 0.3);
                    let picture = gtk::Picture::builder()
                        .content_fit(gtk::ContentFit::Contain)
                        .width_request(width)
                        .height_request(height)
                        .valign(gtk::Align::Center)
                        .vexpand(true)
                        .build();
                    picture.set_paintable(s.desk.picture(Target::Window(*id), width as u32 * 2, height as u32 * 2).as_ref());
                    column.append(&picture);
                    row_width += f64::from(width) + 30.0;
                }
                SwitcherStyle::Icons => {
                    column.append(&gtk::Image::builder().gicon(&s.apps.icon(&w.app)).pixel_size(set.size as i32).build());
                    row_width += size + 30.0;
                }
                SwitcherStyle::List => {
                    let h = head(w, 60);
                    h.set_width_request(460);
                    column.append(&h);
                    row_width += 10_000.0;
                }
            }
            column.update_property(&[Property::Label(&format!("{}: {}", s.apps.name(&w.app), w.title))]);
            let click = gtk::GestureClick::new();
            let id = *id;
            click.connect_released(move |_, _, _, _| {
                shell().desk.ask(&Request::Switcher { select: Some(id), done: true });
            });
            column.add_controller(click);
            self.sheet.insert(&column, -1);
            items.push((id, column.upcast()));
        }
        let rows = (row_width / (f64::from(screen) * 0.86)).ceil().max(1.0);
        let each = if set.style == SwitcherStyle::List { 1 } else { ((items.len() as f64 / rows).ceil() as u32).max(1) };
        self.sheet.set_max_children_per_line(each);
        self.sheet.set_min_children_per_line(each);
        self.title.set_visible(set.style == SwitcherStyle::Icons);
        *self.items.borrow_mut() = items;
    }

    // -- overview

    pub fn overview(self: &Rc<Self>, one_program: bool) {
        if !self.all.is_open() {
            self.fill_overview(one_program);
        }
        self.all.toggle();
    }

    fn fill_overview(self: &Rc<Self>, one_program: bool) {
        clear(&self.page);
        let s = shell();
        let set = s.live.get::<Overview>();
        let state: State = s.desk.state().clone();
        let Some(screen) = state.screens.iter().find(|x| x.focused).or(state.screens.first()).cloned() else { return };
        let app = state.windows.iter().find(|w| Some(w.id) == state.focused).map(|w| w.app.clone());
        let windows: Vec<&Window> = state
            .windows
            .iter()
            .filter(|w| {
                w.hidden_desktop.is_none() && (w.desktop == screen.desktop || w.all_desktops || one_program) && w.screen == screen.name
            })
            .filter(|w| !one_program || app.as_ref() == Some(&w.app))
            .collect();
        let desks = self.desks(&state, &screen);
        let top = matches!(set.desktops_position, Side::Top | Side::Left);
        if set.desktops && top {
            self.page.append(&desks);
        }
        if set.search {
            let hint = gtk::Label::builder().label(tr("Type to search")).margin_top(14).build();
            hint.add_css_class("muted");
            self.page.append(&hint);
        }
        // Windows are as large as the space allows.
        let count = windows.len().max(1) as f64;
        let columns = (count.sqrt() * 1.25).ceil().max(1.0);
        let rows = (count / columns).ceil().max(1.0);
        let gap = f64::from(set.gap);
        let width = ((f64::from(screen.width) - 80.0) / columns - gap - 24.0).max(120.0);
        let height = ((f64::from(screen.height) - 260.0) / rows - gap - 50.0).max(90.0);
        let grid = gtk::FlowBox::builder()
            .max_children_per_line(columns as u32)
            .min_children_per_line(columns as u32)
            .selection_mode(gtk::SelectionMode::None)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .vexpand(true)
            .column_spacing(set.gap)
            .row_spacing(set.gap)
            .build();
        for w in windows {
            let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
            let top = head(w, 26);
            top.set_hexpand(true);
            let close = iterum_ui::controls::icon_button("window-close-symbolic", &format!("{} {}", tr("Close"), w.title));
            let bar = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            bar.append(&top);
            bar.append(&close);
            column.append(&bar);
            let (pw, ph) = fitted(w, height, width);
            let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).width_request(pw).height_request(ph).build();
            picture.set_paintable(s.desk.picture(Target::Window(w.id), pw as u32 * 2, ph as u32 * 2).as_ref());
            column.append(&picture);
            let b = gtk::Button::builder().child(&column).build();
            b.add_css_class("item");
            b.update_property(&[Property::Label(&format!("{}: {}", s.apps.name(&w.app), w.title))]);
            // Dragging a window onto a desktop moves it there.
            let drag = gtk::DragSource::new();
            drag.set_content(Some(&gtk::gdk::ContentProvider::for_value(&w.id.to_value())));
            b.add_controller(drag);
            let (id, all) = (w.id, Rc::downgrade(&self.all));
            b.connect_clicked(move |_| {
                if let Some(a) = all.upgrade() {
                    a.close();
                }
                shell().desk.do_on("focus", id);
            });
            let (g, child) = (grid.downgrade(), b.downgrade());
            close.connect_clicked(move |_| {
                shell().desk.do_on("close", id);
                if let (Some(g), Some(c)) = (g.upgrade(), child.upgrade().and_then(|c| c.parent())) {
                    g.remove(&c);
                }
            });
            grid.insert(&b, -1);
        }
        if count < 2.0 && state.windows.is_empty() {
            let l = gtk::Label::builder().label(tr("No windows are open")).vexpand(true).build();
            l.add_css_class("title");
            self.page.append(&l);
        } else {
            self.page.append(&grid);
        }
        if set.desktops && !top {
            self.page.append(&desks);
        }
        self.wire(&grid, set.search);
    }

    /// Clicking beside a window closes the overview, and typing starts a search.
    fn wire(self: &Rc<Self>, grid: &gtk::FlowBox, search: bool) {
        let click = gtk::GestureClick::new();
        let all = Rc::downgrade(&self.all);
        click.connect_released(move |g, _, x, y| {
            let hit = g.widget().and_then(|w| w.pick(x, y, gtk::PickFlags::DEFAULT));
            if hit.is_none_or(|h| h.ancestor(gtk::Button::static_type()).is_none() && !h.is::<gtk::Button>())
                && let Some(a) = all.upgrade()
            {
                a.close();
            }
        });
        grid.add_controller(click);
        if !search {
            return;
        }
        let keys = gtk::EventControllerKey::new();
        let all = Rc::downgrade(&self.all);
        keys.connect_key_pressed(move |_, key, _, state| {
            let plain = !state
                .intersects(gtk::gdk::ModifierType::CONTROL_MASK | gtk::gdk::ModifierType::ALT_MASK | gtk::gdk::ModifierType::SUPER_MASK);
            if plain && key.to_unicode().is_some_and(char::is_alphanumeric) {
                if let Some(a) = all.upgrade() {
                    a.close();
                }
                shell().search.toggle();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        self.page.add_controller(keys);
    }

    fn desks(self: &Rc<Self>, state: &State, screen: &iterum_ipc::Screen) -> gtk::Widget {
        let row = gtk::Box::builder().spacing(12).halign(gtk::Align::Center).margin_top(18).margin_bottom(18).build();
        for d in &state.desktops {
            let name = if d.name.is_empty() { format!("{} {}", tr("Desktop"), d.number) } else { d.name.clone() };
            let inside = gtk::Fixed::new();
            // A small plan of the desktop with a block for each window.
            let k = 146.0 / f64::from(screen.width.max(1));
            for w in state.windows.iter().filter(|w| w.desktop == d.number && !w.minimized && w.screen == screen.name) {
                let block = gtk::Image::builder()
                    .gicon(&shell().apps.icon(&w.app))
                    .pixel_size(16)
                    .width_request((f64::from(w.width) * k) as i32)
                    .height_request((f64::from(w.height) * k) as i32)
                    .build();
                block.add_css_class("card");
                inside.put(&block, (f64::from(w.x - screen.x) * k).max(0.0), (f64::from(w.y - screen.y) * k).max(0.0));
            }
            inside.set_overflow(gtk::Overflow::Hidden);
            let b = gtk::Button::builder().child(&inside).tooltip_text(&name).build();
            b.add_css_class("desk");
            if d.number == screen.desktop {
                b.add_css_class("here");
            }
            b.update_property(&[Property::Label(&name)]);
            let (n, all) = (d.number.to_string(), Rc::downgrade(&self.all));
            let go = n.clone();
            b.connect_clicked(move |_| {
                if let Some(a) = all.upgrade() {
                    a.close();
                }
                shell().desk.do_to("desktop", &go);
            });
            let drop = gtk::DropTarget::new(u64::static_type(), gtk::gdk::DragAction::COPY);
            let me = Rc::downgrade(self);
            drop.connect_drop(move |_, v, _, _| {
                if let Ok(id) = v.get::<u64>() {
                    shell().desk.act(iterum_ipc::Do {
                        action: "send-to-desktop".into(),
                        to: n.clone(),
                        window: Some(id),
                        ..Default::default()
                    });
                    if let Some(m) = me.upgrade() {
                        glib::timeout_add_local_once(std::time::Duration::from_millis(60), move || m.fill_overview(false));
                    }
                }
                true
            });
            b.add_controller(drop);
            let column = gtk::Box::new(gtk::Orientation::Vertical, 4);
            column.append(&b);
            let l = gtk::Label::new(Some(&name));
            l.add_css_class("small");
            column.append(&l);
            row.append(&column);
        }
        let new = iterum_ui::controls::icon_button("list-add-symbolic", &tr("New desktop"));
        let all = Rc::downgrade(&self.all);
        new.connect_clicked(move |_| {
            if let Some(a) = all.upgrade() {
                a.close();
            }
            shell().desk.do_to("new-desktop", "");
        });
        row.append(&new);
        row.upcast()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_keep_the_shape_of_the_window() {
        let w = |width, height| Window { width, height, ..Window::default() };
        assert_eq!(fitted(&w(1600, 900), 90.0, 400.0), (160, 90));
        assert_eq!(fitted(&w(4000, 500), 100.0, 300.0), (300, 38), "a wide window becomes lower");
        let tall = fitted(&w(300, 1200), 100.0, 300.0);
        assert!(tall.0 >= 60 && tall.1 <= 100, "{tall:?}");
        assert!(fitted(&w(0, 0), 100.0, 300.0).0 > 0);
    }
}
