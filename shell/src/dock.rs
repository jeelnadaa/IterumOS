// SPDX-License-Identifier: GPL-3.0-or-later
//! The Dock: a row of programs that grow under the pointer.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::accessible::Property;
use gtk::{gdk, prelude::*};
use gtk4_layer_shell::{Layer, LayerShell};
use iterum_components::{Dock, Edge as Side, Hiding, Taskbar};
use iterum_ipc::{State, Window};
use iterum_ui::tr;

use crate::desk::Guard;
use crate::panel::{self, Hider, Kept, Part, mark};
use crate::{bar, shell};

pub struct DockWindow {
    window: gtk::Window,
    _guards: Vec<Guard>,
    _hider: Option<Rc<Hider>>,
}

impl Part for DockWindow {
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

/// How large an icon is with the pointer this far away. 1 is the usual size.
fn growth(distance: f64, reach: f64, most: f64) -> f64 {
    let t = (1.0 - (distance / reach).abs()).clamp(0.0, 1.0);
    // A smooth hill, flat at the top and at the foot.
    1.0 + (most - 1.0) * t * t * (3.0 - 2.0 * t)
}

impl DockWindow {
    pub fn new(app: &gtk::Application, monitor: &gdk::Monitor, set: &Dock) -> Self {
        let window = panel::surface(app, "dock", Layer::Top);
        window.set_monitor(Some(monitor));
        let upright = matches!(set.position, Side::Left | Side::Right);
        window.set_anchor(panel::edge(set.position), true);
        window.set_margin(panel::edge(set.position), 9);
        // 12 above and below the icons, as in the design.
        let thick = set.icon_size as i32 + 24;
        window.set_exclusive_zone(if set.autohide == Hiding::Never { thick + 9 } else { 0 });
        let way = if upright { gtk::Orientation::Vertical } else { gtk::Orientation::Horizontal };
        let row = gtk::Box::new(way, 8);
        row.add_css_class("dock");
        row.update_property(&[Property::Label(&tr("Dock"))]);
        window.set_child(Some(&row));
        let screen = monitor.connector().map(|c| c.to_string()).unwrap_or_default();

        let images: Rc<RefCell<Vec<gtk::Image>>> = Rc::default();
        let shown: RefCell<Vec<(String, Vec<u64>, bool)>> = RefCell::default();
        let kept: Kept<Option<Parts>> = Kept::default();
        let update = {
            let (set, row, images, window) = (set.clone(), row.clone(), images.clone(), window.clone());
            move |s: &State| {
                let apps = &shell().apps;
                let mut list: Vec<(String, Vec<Window>)> =
                    set.pins.iter().filter(|p| apps.find(p).is_some()).map(|p| (p.clone(), vec![])).collect();
                let mut windows: Vec<&Window> = s.windows.iter().filter(|w| w.hidden_desktop.is_none()).collect();
                windows.sort_by_key(|w| w.id);
                for w in windows {
                    match list.iter_mut().find(|(id, _)| apps.same(id, &w.app)) {
                        Some((_, l)) => l.push(w.clone()),
                        None => list.push((apps.id_of(&w.app), vec![w.clone()])),
                    }
                }
                let look: Vec<_> =
                    list.iter().map(|(id, w)| (id.clone(), w.iter().map(|w| w.id).collect(), w.iter().any(|w| w.urgent))).collect();
                if *shown.borrow() == look && row.first_child().is_some() {
                    return;
                }
                *shown.borrow_mut() = look;
                let mut keys: Vec<String> = list.iter().map(|(id, _)| id.clone()).collect();
                if set.trash {
                    keys.extend([LINE.to_string(), TRASH.to_string()]);
                }
                let make = |i: usize| match keys[i].as_str() {
                    LINE => {
                        let way = if upright { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical };
                        (gtk::Separator::new(way).upcast(), None)
                    }
                    TRASH => trash(&set),
                    id => one(id, &set, upright),
                };
                kept.show(&row, &keys, make, |i, _, parts: &Option<Parts>| {
                    if let (Some(p), Some((_, windows))) = (parts, list.get(i)) {
                        mark(&p.mark, "running", set.indicators && !windows.is_empty());
                        p.windows.replace(windows.clone());
                    }
                });
                images.replace(kept.values().into_iter().flatten().map(|p| p.image).collect());
                bar::tell_places(&row, &window, &screen, &Taskbar::default());
            }
        };
        update(&shell().desk.state());
        let guards = vec![shell().desk.on_state(update)];
        if set.magnify && set.magnified_size > set.icon_size {
            magnify(&row, images, set, upright);
        }
        window.present();
        let hider = (set.autohide != Hiding::Never).then(|| Hider::new(&window, set.position, thick + 9));
        if let Some(h) = &hider {
            h.show(false);
        }
        Self { window, _guards: guards, _hider: hider }
    }
}

// Names no program can have.
const LINE: &str = "|";
const TRASH: &str = "|trash";

/// What changes on a button while it stays.
#[derive(Clone)]
struct Parts {
    image: gtk::Image,
    mark: gtk::Box,
    windows: Rc<RefCell<Vec<Window>>>,
}

fn trash(set: &Dock) -> (gtk::Widget, Option<Parts>) {
    let image = gtk::Image::builder().icon_name("user-trash").pixel_size(set.icon_size as i32).build();
    let b = bar::button(&tr("Trash"), &image);
    b.add_css_class("it-trash");
    b.connect_clicked(|_| {
        let mut c = iterum_ui::alone::command("iterum-files");
        c.arg("trash:///");
        crate::apps::spawn(c);
    });
    (b.upcast(), Some(Parts { image, mark: gtk::Box::default(), windows: Rc::default() }))
}

fn one(id: &str, set: &Dock, upright: bool) -> (gtk::Widget, Option<Parts>) {
    let s = shell();
    let image = gtk::Image::builder().gicon(&s.apps.icon(id)).pixel_size(set.icon_size as i32).build();
    let mark = gtk::Box::builder().halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    mark.add_css_class("mark");
    // The dot lies in the space below the icon and takes no room of its own.
    let column = gtk::Overlay::builder().child(&image).build();
    mark.set_valign(if upright { gtk::Align::Center } else { gtk::Align::End });
    mark.set_halign(if upright { gtk::Align::Start } else { gtk::Align::Center });
    column.add_overlay(&mark);
    let b = bar::button(&s.apps.name(id), &column);
    b.set_valign(gtk::Align::End);
    b.set_widget_name(id);
    b.add_css_class("it-app");
    bar::program_class(&b, id);
    let name = id.to_string();
    b.connect_clicked(move |_| {
        // As on a Mac, a click never hides a program.
        let s = shell();
        let last = s.desk.state().windows.iter().filter(|w| s.apps.same(&w.app, &name)).max_by_key(|w| w.used).map(|w| w.id);
        match last {
            Some(w) => s.desk.do_on("focus", w),
            None => s.apps.launch(&name),
        }
    });
    let click = gtk::GestureClick::builder().button(3).build();
    let windows: Rc<RefCell<Vec<Window>>> = Rc::default();
    let (name, now) = (id.to_string(), windows.clone());
    click.connect_pressed(move |g, _, _, _| {
        if let Some(w) = g.widget() {
            bar::task_menu(&w, &name, &now.borrow().clone());
        }
    });
    b.add_controller(click);
    (b.upcast(), Some(Parts { image, mark, windows }))
}

fn magnify(row: &gtk::Box, images: Rc<RefCell<Vec<gtk::Image>>>, set: &Dock, upright: bool) {
    let (small, most) = (f64::from(set.icon_size), f64::from(set.magnified_size) / f64::from(set.icon_size));
    let pointer: Rc<Cell<Option<f64>>> = Rc::default();
    let motion = gtk::EventControllerMotion::new();
    let resize = {
        let row = row.downgrade();
        let pointer = pointer.clone();
        move || {
            let Some(row) = row.upgrade() else { return };
            let images = images.borrow();
            // Places as they are without growing, or icons would run away from the pointer.
            let step = small + 8.0;
            let whole = step * images.len() as f64;
            let length = f64::from(if upright { row.height() } else { row.width() });
            for (i, image) in images.iter().enumerate() {
                let k = pointer.get().map_or(1.0, |p| {
                    let middle = length / 2.0 - whole / 2.0 + step * (i as f64 + 0.5);
                    growth(p - middle, step * 2.6, most)
                });
                image.set_pixel_size((small * k).round() as i32);
            }
        }
    };
    let r = Rc::new(resize);
    let follow = {
        let (r, p) = (r.clone(), pointer.clone());
        move |_: &gtk::EventControllerMotion, x: f64, y: f64| {
            p.set(Some(if upright { y } else { x }));
            r();
        }
    };
    motion.connect_enter(follow.clone());
    motion.connect_motion(follow);
    motion.connect_leave(move |_| {
        pointer.set(None);
        r();
    });
    row.add_controller(motion);
}

#[cfg(test)]
mod tests {
    use super::growth;

    #[test]
    fn icons_grow_most_under_the_pointer() {
        assert_eq!(growth(0.0, 100.0, 1.5), 1.5);
        assert_eq!(growth(100.0, 100.0, 1.5), 1.0);
        assert_eq!(growth(-500.0, 100.0, 1.5), 1.0);
        assert!(growth(20.0, 100.0, 1.5) > growth(60.0, 100.0, 1.5));
        assert_eq!(growth(30.0, 100.0, 1.5), growth(-30.0, 100.0, 1.5));
    }
}
